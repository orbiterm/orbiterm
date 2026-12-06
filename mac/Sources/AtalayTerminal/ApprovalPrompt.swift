import CryptoKit
import Foundation

/// An approval menu at the bottom of an AI session's screen (Claude Code's, Codex's, Antigravity's or Gemini CLI's), read for what it asks (a Gemini CLI's
/// question marks its session as waiting; the web remote control that once offered Yes and No is gone). Only a menu in the
/// exact form checked by hand is read; anything else (another tool, another layout) is nil. An option too long for the terminal wraps onto lines indented under its label: they're read as its rest.
///
/// Checked by hand on 2026-12-05, in a real pty with SwiftTerm's terminal (as the app's chat views), screens in
/// tests/approval/fixtures:
///   Claude Code 2.1.337  footer "Esc to cancel · …", options "N. label", the question "Do you want to …?" right above.
///                        The digit alone picks and confirms: 1 (Yes) ran the Bash command, 3 (No) refused the write.
///   Codex 0.174.0        footer "Press enter to confirm or esc to cancel", options "N. label (key)", the question
///                        "Would you like to …?" above its details. "y" ran the command and applied the edit; Esc refused.
///   Antigravity 1.5.23   footer "esc to cancel …", the hint "↑/↓ Navigate · …" above, options "N. label" with the question
///                        right above ("Run this command?", "Allow creation of this file?", "Accept this file edit?"). The
///                        digit picks and confirms: 1 ran the command, created the file; 4 (cancel), 2 (deny, reject)
///                        refused. In its default mode only: its auto and accept-edits modes ask for less.
///   Gemini CLI 0.68.0    a box ("╭…╮" to "╰…╯") last on the screen (its update notice may follow): "? <tool>  …", the
///                        command or the file in a box of its own, the question, options "N. label" with ● on the chosen
///                        one. 1 (Allow once) ran the command and wrote the file; Esc (No, suggest changes) refused both.
///                        Shell and WriteFile only (the ones checked); in a trusted and an untrusted folder.
///   Cursor's CLI wasn't checked (its account had no requests left), so it gets no buttons.
/// Only Yes and No are ever offered, never an option that keeps a permission ("always allow", "don't ask again"), switches
/// a mode ("auto mode", "accept edits") or that a later version adds: a list of what's allowed, not of what isn't.
struct ApprovalPrompt: Equatable {
    struct Option: Equatable {
        let n: Int
        let label: String
        /// What to type into the session to pick it.
        let key: String
    }

    let question: String
    /// The lines that say what's asked (the command, the file), as on the screen.
    let detail: [String]
    let options: [Option]
    /// The whole menu (every option, offered or not, the question, the details): the same menu, the same value.
    let fingerprint: String
    /// The screen above the menu. The bypass check reads the screen's last lines, and an option's words ("auto-approve
    /// file edits") aren't the session's mode.
    let above: String

    private static let deny = ["always", "don't ask", "dont ask", "do not ask", "bypass", "auto", "accept edits", "allow all",
                               "remember", "session", "permanent", "trust"]

    static func parse(_ screen: String, kind: String) -> ApprovalPrompt? {
        if kind == "gemini" { return gemini(screen) }
        let blank = CharacterSet.whitespaces.union(.init(charactersIn: "\u{a0}"))
        var lines = screen.components(separatedBy: "\n").map { $0.trimmingCharacters(in: blank) }
        while let l = lines.last, l.isEmpty { lines.removeLast() }
        // How far each line is indented (a wrapped option's rest is, deeper than any option's number).
        let indent = screen.components(separatedBy: "\n").prefix(lines.count).map { $0.prefix(while: { $0 == " " || $0 == "\u{a0}" }).count }
        guard let footer = lines.last else { return nil }
        let menu: (marker: Character, question: String, footer: (String) -> Bool)
        switch kind {
        case "claude": menu = ("❯", "Do you want to ", { $0.hasPrefix("Esc to cancel") })
        case "codex": menu = ("›", "Would you like to ", { $0 == "Press enter to confirm or esc to cancel" })
        case "agy": menu = (">", "", { $0.hasPrefix("esc to cancel") })
        default: return nil
        }
        guard menu.footer(footer) else { return nil }

        // The options, bottom up, from just above the footer (at most one empty line between; Antigravity's hint line too).
        var i = lines.count - 2
        if i >= 0, lines[i].isEmpty { i -= 1 }
        if kind == "agy" {
            guard i >= 0, lines[i].hasPrefix("↑/↓ Navigate") else { return nil }
            i -= 1
            if i >= 0, lines[i].isEmpty { i -= 1 }
        }
        var raw: [(n: Int, label: String, line: String)] = []
        var rest: [String] = [] // lines under an option not reached yet: its wrapped rest
        while i >= 0 {
            if let o = option(lines[i], marker: menu.marker) {
                let tail = rest.joined(separator: " ")
                raw.insert((o.n, tail.isEmpty ? o.label : o.label + " " + tail, ([lines[i]] + rest).joined(separator: "\n")), at: 0)
                rest = []
            } else if !lines[i].isEmpty, indent[i] >= 5, raw.count + rest.count < 30 {
                rest.insert(lines[i], at: 0)
            } else {
                break
            }
            i -= 1
        }
        guard rest.isEmpty, !raw.isEmpty, raw.count <= 9, raw.map(\.n) == Array(1 ... raw.count) else { return nil }

        // The question: right above for Claude; above its details (Environment, Reason, the command) for Codex.
        var q = i
        if kind == "codex" {
            while q >= 0, q > i - 16, !lines[q].hasPrefix(menu.question) { q -= 1 }
        }
        guard q >= 0, q > i - 16, lines[q].hasPrefix(menu.question), lines[q].hasSuffix("?") else { return nil }
        if kind == "agy", !agyQuestions.contains(lines[q]) { return nil }

        var detail: [String] = []
        var top = q
        if kind == "codex" {
            detail = q < i ? lines[(q + 1) ... i].filter { !$0.isEmpty } : []
        } else {
            // Claude's and Antigravity's dialog starts at a rule of ─ across; ╌ rules frame the command or the file inside
            // Claude's. Antigravity's hint to switch its mode isn't what's asked.
            var r = q - 1
            while r >= 0, r > q - 40, !isRule(lines[r], "─") { r -= 1 }
            guard r >= 0, isRule(lines[r], "─") else { return nil }
            top = r
            detail = lines[(r + 1) ..< q].filter { !$0.isEmpty && !isRule($0, "╌") && !$0.hasPrefix("shift+tab to ") }
        }

        var options: [Option] = []
        for o in raw {
            let low = o.label.lowercased()
            guard !deny.contains(where: { low.contains($0) }) else { continue }
            switch kind {
            case "claude":
                if o.label == "Yes" || o.label == "No" || o.label.hasPrefix("No, and tell Claude what to do differently") {
                    options.append(Option(n: o.n, label: o.label.hasPrefix("No") ? "No" : "Yes", key: String(o.n)))
                }
            case "agy":
                if let yes = agyLabels[o.label] { options.append(Option(n: o.n, label: yes ? "Yes" : "No", key: String(o.n))) }
            default:
                guard let k = shortcut(o.label) else { continue }
                if k.label == "Yes, proceed", k.key == "y" { options.append(Option(n: o.n, label: "Yes", key: "y")) }
                if k.label.hasPrefix("No, and tell Codex what to do differently"), k.key == "esc" {
                    options.append(Option(n: o.n, label: "No", key: "\u{1b}"))
                }
            }
        }
        guard !options.isEmpty else { return nil }
        return make(question: lines[q], detail: detail, raw: raw.map(\.line), options: options, above: lines[..<top].joined(separator: "\n"))
    }

    private static func make(question: String, detail: [String], raw: [String], options: [Option], above: String) -> ApprovalPrompt {
        let whole = ([question] + detail + raw).joined(separator: "\n")
        let fp = SHA256.hash(data: Data(whole.utf8)).map { String(format: "%02x", $0) }.joined()
        return ApprovalPrompt(question: question, detail: Array(detail.prefix(12)), options: options, fingerprint: fp, above: above)
    }

    /// Antigravity's questions checked by hand, and its labels: true for Yes, false for No.
    private static let agyQuestions: Set<String> = ["Run this command?", "Allow creation of this file?", "Accept this file edit?"]
    private static let agyLabels: [String: Bool] = ["Yes, run command": true, "Yes, allow creation": true, "Yes, accept this change": true,
                                                    "No, cancel": false, "No, deny creation": false, "No, reject this change": false]

    /// Gemini CLI's dialog: the box last on the screen (only empty lines after it). Its lines inside the frame (each
    /// "│ … │", the frame cut off and the rest kept as it is, for its indents) and where it starts. Nil when the screen
    /// ends otherwise.
    static func geminiBox(_ screen: String) -> (inner: [String], top: Int, lines: [String])? {
        let lines = screen.components(separatedBy: "\n").map { String($0.reversed().drop(while: { $0 == " " || $0 == "\u{a0}" }).reversed()) }
        var b = lines.count - 1
        while b >= 0, lines[b].trimmingCharacters(in: .whitespaces).isEmpty { b -= 1 }
        func isEdge(_ l: String, _ open: Character, _ close: Character) -> Bool {
            l.count >= 22 && l.first == open && l.last == close && l.dropFirst().dropLast().allSatisfy { $0 == "─" }
        }
        guard b >= 0, isEdge(lines[b], "╰", "╯") else { return nil }
        let width = lines[b].count
        var inner: [String] = []
        var t = b - 1
        while t >= 0, b - t <= 80 {
            let l = lines[t]
            if isEdge(l, "╭", "╮"), l.count == width { return (inner, t, lines) }
            guard l.count == width, l.first == "│", l.last == "│" else { return nil }
            inner.insert(String(l.dropFirst().dropLast()), at: 0)
            t -= 1
        }
        return nil
    }

    /// What a Gemini CLI waits for, when its screen ends with a dialog that asks (a question, numbered options): its question.
    /// For the session's status; whether the web may answer it is `parse`'s, stricter.
    static func geminiWaiting(_ screen: String) -> String? {
        guard let box = geminiBox(screen) else { return nil }
        let inner = box.inner.map { $0.trimmingCharacters(in: .whitespaces) }
        guard inner.contains(where: { option($0, marker: "●") != nil }),
              let q = inner.last(where: { $0.hasSuffix("?") }) else { return nil }
        return q
    }

    private static func gemini(_ screen: String) -> ApprovalPrompt? {
        guard let box = geminiBox(screen) else { return nil }
        let inner = box.inner.map { $0.trimmingCharacters(in: .whitespaces) }
        let indent = box.inner.map { $0.prefix(while: { $0 == " " }).count }
        guard let header = inner.first, header.hasPrefix("? ") else { return nil }
        let tool = header.dropFirst(2).prefix(while: { $0 != " " })
        guard tool == "Shell" || tool == "WriteFile" else { return nil }
        // The options, bottom up, from the frame's end (empty lines between allowed).
        var i = inner.count - 1
        while i >= 0, inner[i].isEmpty { i -= 1 }
        var raw: [(n: Int, label: String, line: String)] = []
        var rest: [String] = []
        while i >= 0 {
            if let o = option(inner[i], marker: "●") {
                let tail = rest.joined(separator: " ")
                raw.insert((o.n, tail.isEmpty ? o.label : o.label + " " + tail, ([inner[i]] + rest).joined(separator: "\n")), at: 0)
                rest = []
            } else if !inner[i].isEmpty, indent[i] >= 6, raw.count + rest.count < 30 {
                rest.insert(inner[i], at: 0)
            } else {
                break
            }
            i -= 1
        }
        guard rest.isEmpty, !raw.isEmpty, raw.count <= 9, raw.map(\.n) == Array(1 ... raw.count) else { return nil }
        if i >= 0, inner[i].isEmpty { i -= 1 }
        guard i >= 1 else { return nil }
        let question = inner[i]
        guard tool == "Shell" ? question.hasPrefix("Allow execution of ") && question.hasSuffix("?") : question == "Apply this change?" else { return nil }
        // What's asked: the header, and what its own box shows (the command, the file's lines).
        var detail = [String(header.dropFirst(2))]
        for l in inner[1 ..< i] where !l.isEmpty && !l.hasPrefix("╭") && !l.hasPrefix("╰") {
            var t = Substring(l)
            if t.first == "│" { t = t.dropFirst() }
            if t.last == "│" { t = t.dropLast() }
            let s = t.trimmingCharacters(in: .whitespaces)
            if !s.isEmpty { detail.append(s) }
        }
        var options: [Option] = []
        for o in raw {
            let low = o.label.lowercased()
            guard !deny.contains(where: { low.contains($0) }) else { continue }
            if o.n == 1, o.label == "Allow once" { options.append(Option(n: o.n, label: "Yes", key: "1")) }
            if o.label.hasPrefix("No, suggest changes"), o.label.hasSuffix("(esc)") { options.append(Option(n: o.n, label: "No", key: "\u{1b}")) }
        }
        guard !options.isEmpty else { return nil }
        return make(question: question, detail: detail, raw: raw.map(\.line), options: options,
                    above: box.lines[..<box.top].map { $0.trimmingCharacters(in: .whitespaces) }.joined(separator: "\n"))
    }

    /// "❯ 2. Yes, and …" or "3. No": the number and the label.
    private static func option(_ line: String, marker: Character) -> (n: Int, label: String)? {
        var l = Substring(line)
        if l.first == marker { l = l.dropFirst().drop(while: { $0 == " " }) }
        guard let d = l.first, let n = d.wholeNumberValue, d.isASCII, l.dropFirst().hasPrefix(". ") else { return nil }
        let label = l.dropFirst(3).trimmingCharacters(in: .whitespaces)
        return label.isEmpty ? nil : (n, label)
    }

    /// Codex's "Yes, proceed (y)": the label and its key.
    private static func shortcut(_ label: String) -> (label: String, key: String)? {
        guard label.hasSuffix(")"), let open = label.lastIndex(of: "(") else { return nil }
        let key = String(label[label.index(after: open) ..< label.index(before: label.endIndex)])
        guard !key.isEmpty, key.count <= 5, key.allSatisfy({ $0.isASCII && $0.isLowercase }) else { return nil }
        return (label[..<open].trimmingCharacters(in: .whitespaces), key)
    }

    private static func isRule(_ line: String, _ ch: Character) -> Bool { line.count >= 20 && line.allSatisfy { $0 == ch } }
}
