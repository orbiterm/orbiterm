import AppKit
import SwiftUI

/// Speed reading (RSVP): the AI's last reply one word (or a few) at a time, over one terminal pane. It follows SwiftRead's
/// legacy reader rule for rule (araştırma/hizli-okuma/swiftread-kurallari.md): the focus letter sits on the pane's centre,
/// the pace is words per minute (25-2000, saved at once), and the keys belong to the reader while it is open.

// MARK: - the words

struct RToken: Equatable {
    enum Style { case normal, bold, code, card }
    var text: String
    var style: Style
    /// The next token starts a new paragraph (a blank line, a heading, a list item or a card comes after this one).
    var paraEnd = false
    /// A list number ("1."): it never pauses.
    var marker = false
}

/// What is shown at once: one word, or a few (the "words at a time" setting), or a code / table card.
struct RUnit: Equatable {
    var start: Int
    /// Exclusive.
    var end: Int
    var text: String
    var style: RToken.Style
}

enum SpeedReaderText {
    /// A reply's markdown as the words to show.
    static func parse(_ markdown: String) -> [RToken] {
        var out: [RToken] = []
        func paragraphEnd() { if let i = out.indices.last { out[i].paraEnd = true } }
        let lines = markdown.replacingOccurrences(of: "\r\n", with: "\n").components(separatedBy: "\n")
        var i = 0
        while i < lines.count {
            let line = lines[i].trimmingCharacters(in: .whitespaces)
            if let (mark, length, tag) = fence(line) {
                i += 1
                let first = i
                // The same mark alone on its line, at least as long, closes it: a longer fence can hold shorter ones.
                while i < lines.count {
                    let l = lines[i].trimmingCharacters(in: .whitespaces)
                    if l.count >= length, l.allSatisfy({ $0 == mark }) { break }
                    i += 1
                }
                let block = lines[first..<i]
                i += 1
                paragraphEnd()
                if isWriting(tag, block) {
                    out += parse(block.joined(separator: "\n"))
                    paragraphEnd()
                } else {
                    out.append(RToken(text: L("chat.reader.code", ["count": block.count]), style: .card, paraEnd: true))
                }
                continue
            }
            // A quote (a draft is often one) is read as its own text: its lists, headings and tables too.
            if line.hasPrefix(">") {
                var quote: [String] = []
                while i < lines.count {
                    let l = lines[i].trimmingCharacters(in: .whitespaces)
                    guard l.hasPrefix(">") else { break }
                    quote.append(l.replacingOccurrences(of: #"^(>\s?)+"#, with: "", options: .regularExpression))
                    i += 1
                }
                paragraphEnd()
                out += parse(quote.joined(separator: "\n"))
                paragraphEnd()
                continue
            }
            if line.isEmpty { paragraphEnd(); i += 1; continue }
            if line.hasPrefix("|") {
                var rows = 0
                while i < lines.count, lines[i].trimmingCharacters(in: .whitespaces).hasPrefix("|") {
                    let row = lines[i].trimmingCharacters(in: CharacterSet(charactersIn: "|: -\t"))
                    if !row.isEmpty { rows += 1 }
                    i += 1
                }
                paragraphEnd()
                out.append(RToken(text: L("chat.reader.table", ["count": rows]), style: .card, paraEnd: true))
                continue
            }
            i += 1
            if line.allSatisfy({ "-*_= ".contains($0) }), line.count >= 3 { paragraphEnd(); continue }
            var body = line
            var bold = false
            if let r = body.range(of: #"^#{1,6}\s+"#, options: .regularExpression) {
                paragraphEnd()
                body.removeSubrange(r)
                bold = true
            } else if let r = body.range(of: #"^[-*+]\s+"#, options: .regularExpression) {
                paragraphEnd()
                body.removeSubrange(r)
            } else if let r = body.range(of: #"^\d+[.)]\s+"#, options: .regularExpression) {
                paragraphEnd()
                // The number stays ("1."), and doesn't pause.
                let marker = body[r].trimmingCharacters(in: .whitespaces)
                out.append(RToken(text: marker, style: .normal, marker: true))
                body.removeSubrange(r)
            }
            inline(body, bold: bold, into: &out)
            if bold { paragraphEnd() }
        }
        return out
    }

    /// A fence's opening line: its mark, how many of them, and the word after (the language, if any).
    private static func fence(_ line: String) -> (mark: Character, length: Int, tag: String)? {
        guard let mark = line.first, mark == "`" || mark == "~" else { return nil }
        let length = line.prefix { $0 == mark }.count
        let rest = line.dropFirst(length)
        // ```like this``` on one line is a code span.
        guard length >= 3, mark == "~" || !rest.contains("`") else { return nil }
        return (mark, length, rest.split(whereSeparator: \.isWhitespace).first.map { $0.lowercased() } ?? "")
    }

    private static let plainWord = try! NSRegularExpression(pattern: #"^[("'“‘«*_@#]*\p{L}[\p{L}\p{M}\p{N}'’-]*[)"'”’»*_.,!?:;…]*$"#)
    private static let sentenceEnd = try! NSRegularExpression(pattern: #"[.!?…][)"'”’»*_]*$"#)
    private static let address = try! NSRegularExpression(pattern: #"^(https?://|www\.)|^[^\s@]+@[^\s@]+\.\p{L}"#)
    private static let columnGap = try! NSRegularExpression(pattern: #"\S(?: {3,}|\t)\S"#)
    private static let command = try! NSRegularExpression(pattern: #"^[!$%]\s|^\{|\s(&&|\|\|)\s"#)
    private static func matches(_ r: NSRegularExpression, _ s: String) -> Bool {
        r.firstMatch(in: s, range: NSRange(s.startIndex..., in: s)) != nil
    }

    /// Whether a fenced block holds writing (a post, a message, a mail to copy), read like the rest of the reply, and not
    /// code, commands, output or columns, which stay a card. A language tells; without one the words do: nearly all of them
    /// plain, and a sentence that ends or a line of six words. Numbers, signs, links and addresses count for neither.
    static func isWriting(_ tag: String, _ lines: ArraySlice<String>) -> Bool {
        if tag == "md" || tag == "markdown" { return true }
        guard ["", "text", "txt", "plain", "plaintext"].contains(tag) else { return false }
        var words = 0, plain = 0, full = 0, columns = 0
        var sentence = false
        for raw in lines {
            let line = raw.trimmingCharacters(in: .whitespaces)
            if line.isEmpty { continue }
            if matches(command, line) { return false }
            full += 1
            if matches(columnGap, line) { columns += 1 }
            var n = 0, p = 0
            for part in line.split(whereSeparator: \.isWhitespace) {
                let w = String(part)
                if w.rangeOfCharacter(from: .letters) == nil || matches(address, w) { continue }
                n += 1
                guard matches(plainWord, w) else { continue }
                p += 1
                if matches(sentenceEnd, w) { sentence = true }
            }
            words += n
            plain += p
            if n >= 6, p * 20 >= n * 17 { sentence = true }
        }
        return sentence && words >= 3 && plain * 4 >= words * 3 && columns * 2 <= full
    }

    /// One line's words: emphasis, code spans and link syntax stripped, bold kept as a style. Like SwiftRead's legacy
    /// reader, bare URLs and numeric citations ([12]) are dropped.
    private static func inline(_ s: String, bold bold0: Bool, into out: inout [RToken]) {
        let text = s
            .replacingOccurrences(of: #"!?\[([^\]]*)\]\([^)]*\)"#, with: "$1", options: .regularExpression)
            .replacingOccurrences(of: #"https?://\S+|www\.\S+"#, with: "", options: .regularExpression)
            .replacingOccurrences(of: #"\[\d+\]"#, with: "", options: .regularExpression)
        let chars = Array(text)
        var bold = bold0
        var inCode = false
        var word = ""
        func flush() {
            defer { word = "" }
            var w = word
            if !inCode { w = w.trimmingCharacters(in: CharacterSet(charactersIn: "*_~")) }
            guard !w.isEmpty else { return }
            out.append(RToken(text: w, style: inCode ? .code : bold ? .bold : .normal))
        }
        var i = 0
        while i < chars.count {
            let c = chars[i]
            if c == "`" { flush(); inCode.toggle(); i += 1; continue }
            if inCode {
                if c.isWhitespace { flush() } else { word.append(c) }
                i += 1
                continue
            }
            if c == "*" || c == "_", i + 1 < chars.count, chars[i + 1] == c { flush(); bold.toggle(); i += 2; continue }
            if c.isWhitespace { flush() } else { word.append(c) }
            i += 1
        }
        flush()
    }

    /// The tokens grouped `chunk` at a time; a paragraph break ends a group early, a card is alone.
    static func units(_ tokens: [RToken], chunk: Int) -> [RUnit] {
        var out: [RUnit] = []
        var i = 0
        while i < tokens.count {
            if tokens[i].style == .card {
                out.append(RUnit(start: i, end: i + 1, text: tokens[i].text, style: .card))
                i += 1
                continue
            }
            var j = i
            while true {
                j += 1
                if j - i >= chunk || tokens[j - 1].paraEnd || j >= tokens.count || tokens[j].style == .card { break }
            }
            let words = tokens[i..<j]
            out.append(RUnit(start: i, end: j, text: words.map(\.text).joined(separator: " "),
                             style: words.count == 1 ? words[i].style : .normal))
            i = j
        }
        return out
    }

    /// The letter on the centre line, counted from 0 among the characters of the unit (spaces not counted, punctuation
    /// counted): SwiftRead's rule (legacy/js/focus_anchor.js), floor(n / 2). Returns the position in `chars`.
    static func focusPosition(_ chars: [Character]) -> Int {
        let letters = chars.indices.filter { !chars[$0].isWhitespace }
        guard !letters.isEmpty else { return 0 }
        return letters[letters.count / 2]
    }
}

// MARK: - the model

@MainActor
final class SpeedReaderModel: ObservableObject {
    static let wpmKey = "readerWpm"
    static let fontKey = "readerFontSize"
    static let chunkKey = "readerChunk"
    static let defaultWpm = 275
    static let wpmRange = 25...2000
    static let fontRange = 10...200
    static let chunkRange = 1...6
    /// Posted when the pace is set from outside (Settings sync): an open reader takes it.
    static let wpmChanged = Notification.Name("orbiterm.readerWpmChanged")

    @Published private(set) var tokens: [RToken] = []
    @Published private(set) var units: [RUnit] = []
    /// The shown unit.
    @Published private(set) var index = 0 { didSet { if units.indices.contains(index) { maxToken = max(maxToken, units[index].end - 1) } } }
    @Published private(set) var playing = true
    @Published private(set) var wpm: Int
    /// The word's size in points; 0 = automatic (from the pane's size).
    @Published private(set) var fontSize: Int
    @Published private(set) var chunk: Int
    @Published private(set) var hint: String?
    @Published private(set) var busy = false
    @Published private(set) var atEnd = false
    @Published private(set) var empty = false

    /// The reply's text and whether the AI is still working, delivered on the main thread (the window finds it).
    var source: ((@escaping (String?, Bool) -> Void) -> Void)?
    var onClose: (() -> Void)?
    /// Gives the reader the keyboard again (a click on a button took it).
    var reclaim: (() -> Void)?
    var isVisible: (() -> Bool)?
    /// The size shown now (set by the view), what the = and - keys step from while the size is automatic.
    private(set) var shownFont = 60
    func noteFont(_ v: Int) { shownFont = v }

    private var next: DispatchWorkItem?
    private var closeWork: DispatchWorkItem?
    private var hintWork: DispatchWorkItem?
    private var timer: Timer?
    private var loading = false

    /// For the reading stats sent when it closes (POST /v1/reader/sessions): the AI whose reply it is, when it opened, how
    /// far it got.
    var ai = "claude"
    private var openedAt = Date()
    private var maxToken = 0
    private var reported = false
    private var wpmObserver: NSObjectProtocol?

    init() {
        let d = UserDefaults.standard
        let saved = d.integer(forKey: Self.wpmKey)
        wpm = saved == 0 ? Self.defaultWpm : Self.clamp(saved, Self.wpmRange)
        let font = d.integer(forKey: Self.fontKey)
        fontSize = font == 0 ? 0 : Self.clamp(font, Self.fontRange)
        let c = d.integer(forKey: Self.chunkKey)
        chunk = c == 0 ? 1 : Self.clamp(c, Self.chunkRange)
        wpmObserver = NotificationCenter.default.addObserver(forName: Self.wpmChanged, object: nil, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated {
                guard let self else { return }
                let v = UserDefaults.standard.integer(forKey: Self.wpmKey)
                if v != 0, v != self.wpm { self.wpm = Self.clamp(v, Self.wpmRange) }
            }
        }
    }

    deinit { if let wpmObserver { NotificationCenter.default.removeObserver(wpmObserver) } }

    private static func clamp(_ v: Int, _ r: ClosedRange<Int>) -> Int { min(r.upperBound, max(r.lowerBound, v)) }

    var progress: Double { units.count > 1 ? Double(index) / Double(units.count - 1) : 0 }
    /// Minutes left: the words after the shown ones over the pace (SwiftRead's estimate, pauses not counted).
    var remainingMinutes: Double { units.indices.contains(index) ? Double(tokens.count - units[index].end) / Double(wpm) : 0 }
    var current: RUnit? { units.indices.contains(index) ? units[index] : nil }

    func start() {
        openedAt = Date()
        timer = Timer.scheduledTimer(withTimeInterval: 1, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated { self?.tick() }
        }
        read()
    }

    func stop() {
        next?.cancel(); closeWork?.cancel(); hintWork?.cancel()
        next = nil; closeWork = nil; hintWork = nil
        timer?.invalidate()
        timer = nil
        report()
    }

    /// Once, when the reader closes and showed a word: fire and forget, errors ignored.
    private func report() {
        guard !reported, !tokens.isEmpty else { return }
        reported = true
        let words = min(100_000, tokens.count)
        let body: [String: Any] = [
            "ai": ai, "words": words, "wordsRead": min(words, maxToken + 1), "wpm": wpm,
            "ms": min(86_400_000, Int(Date().timeIntervalSince(openedAt) * 1000)),
            "finished": maxToken >= tokens.count - 1,
        ]
        Task { _ = await Cloud.shared.social("POST", "v1/reader/sessions", body: body) }
    }

    // MARK: text

    private func read() {
        guard !loading, let source else { return }
        loading = true
        source { [weak self] text, busy in
            guard let self else { return }
            self.loading = false
            self.apply(text, busy: busy)
        }
    }

    private func tick() {
        if isVisible?() == false { return onClose?() ?? () }
        if busy || tokens.isEmpty { read() }
    }

    /// The unit that holds token `t`.
    private func unit(containing t: Int) -> Int {
        units.firstIndex { t < $0.end } ?? max(0, units.count - 1)
    }

    private func apply(_ text: String?, busy b: Bool) {
        busy = b
        let new = (text?.trimmingCharacters(in: .whitespacesAndNewlines)).map { $0.isEmpty ? [] : SpeedReaderText.parse($0) } ?? []
        if new.isEmpty {
            // Nothing yet: while the AI is writing, wait for it; otherwise say so and leave.
            if tokens.isEmpty, !b, !empty {
                empty = true
                DispatchQueue.main.asyncAfter(deadline: .now() + 1.2) { [weak self] in
                    MainActor.assumeIsolated { self?.onClose?() }
                }
            }
            return
        }
        if tokens.isEmpty {
            tokens = new
            units = SpeedReaderText.units(new, chunk: chunk)
            index = 0
            schedule(plain: true)
            return
        }
        if new != tokens {
            let old = tokens.count
            let at = units.indices.contains(index) ? units[index].start : 0
            tokens = new
            units = SpeedReaderText.units(new, chunk: chunk)
            index = unit(containing: min(at, new.count - 1))
            if atEnd, new.count > old {
                // New words after the last one shown: on from there.
                atEnd = false
                closeWork?.cancel(); closeWork = nil
                if playing { index = unit(containing: old); schedule() }
                return
            }
        }
        if atEnd, !b, playing, closeWork == nil { scheduleClose() }
    }

    // MARK: time

    /// SwiftRead's legacy timing (app.js:2679-2889): the unit's base time is 60 / wpm, times 1 + the pauses, added up:
    /// +1.1 for . ! ? anywhere in the last word, else +0.9 for , ; : ) or a "(" at the next word; +0.5 for a number of
    /// three or more characters (then no other word pause); +0.5 * ceil(length / (8 * chunk)) for a long unit; +1.1 when
    /// a new paragraph (or a card) comes next. No pauses at all when chunk * wpm <= 100.
    func multiplier(of u: RUnit) -> Double {
        guard chunk * wpm > 100 else { return 1 }
        var m = 1.0
        let last = tokens[u.end - 1]
        if last.paraEnd { m += 1.1 }
        if u.style == .card { return m }
        var numberChars = 0
        for t in tokens[u.start..<u.end] where t.text.range(of: #"^\d+([.,]\d+)*$"#, options: .regularExpression) != nil {
            numberChars += t.text.count
        }
        if numberChars > 0 {
            // 1 and 2 characters: no pause.
            if numberChars >= 3 { m += 0.5 }
            return m
        }
        if !last.marker {
            if last.text.contains(where: { ".!?".contains($0) }) {
                m += 1.1
            } else if last.text.contains(where: { ",;:)".contains($0) }) || (u.end < tokens.count && tokens[u.end].text.contains("(")) {
                m += 0.9
            }
        }
        let len = u.text.count + 1
        if len > 8 * chunk { m += 0.5 * (Double(len) / Double(8 * chunk)).rounded(.up) }
        return m
    }

    func duration(of u: RUnit) -> Double { 60 / Double(wpm) * multiplier(of: u) }

    /// `plain`: the word on screen stays for the plain base time (when it opens and on resume), no pauses.
    private func schedule(plain: Bool = false) {
        next?.cancel()
        guard playing, let u = current else { return }
        let d = plain ? 60 / Double(wpm) : duration(of: u)
        let work = DispatchWorkItem { [weak self] in
            MainActor.assumeIsolated { self?.advance() }
        }
        next = work
        DispatchQueue.main.asyncAfter(deadline: .now() + d, execute: work)
    }

    private func advance() {
        guard playing else { return }
        if index + 1 < units.count {
            index += 1
            schedule()
        } else {
            atEnd = true
            if !busy { scheduleClose() }
        }
    }

    private func scheduleClose() {
        closeWork?.cancel()
        let work = DispatchWorkItem { [weak self] in
            MainActor.assumeIsolated { self?.onClose?() }
        }
        closeWork = work
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.6, execute: work)
    }

    // MARK: controls

    func requestClose() { onClose?() }

    func togglePlay() {
        reclaim?()
        guard !units.isEmpty else { return }
        if playing {
            pause()
        } else {
            playing = true
            atEnd = false
            schedule(plain: true)
        }
    }

    private func pause() {
        playing = false
        next?.cancel(); closeWork?.cancel(); closeWork = nil
    }

    /// Two seconds back or on (legacy movePacer): floor(wpm / 60 / chunk * 2) units; outside the text, nothing happens.
    func back() { move(-2) }
    func forward() { move(2) }

    private func move(_ seconds: Int) {
        reclaim?()
        guard !units.isEmpty else { return }
        let step = Int((Double(wpm) / 60 / Double(chunk) * Double(seconds)).rounded(.down))
        let target = index + step
        guard units.indices.contains(target) else { return }
        go(target)
    }

    /// The mouse wheel: one unit per step, paused first.
    func scroll(_ steps: Int) {
        reclaim?()
        guard !units.isEmpty, steps != 0 else { return }
        if playing { pause() }
        go(index + steps)
    }

    /// A click on a word of the pause screen: stays paused.
    func jump(toToken t: Int) {
        reclaim?()
        guard !units.isEmpty else { return }
        go(unit(containing: t))
    }

    private func go(_ target: Int) {
        index = min(max(0, target), units.count - 1)
        atEnd = false
        closeWork?.cancel(); closeWork = nil
        if playing { schedule() }
    }

    /// Back to the first unit, and paused (legacy app.js:2400-2410).
    func restart() {
        reclaim?()
        guard !units.isEmpty else { return }
        pause()
        go(0)
    }

    /// The progress slider: a place from 0 to 1 (the reader stays as it is, paused or not).
    func seek(_ fraction: Double) {
        reclaim?()
        guard units.count > 1 else { return }
        go(Int((min(1, max(0, fraction)) * Double(units.count - 1)).rounded()))
    }

    /// The keys 1-9 and 0: 0 % to 90 % of the text (legacy app.js:3443-3479), keeping the play state.
    func seek(digit: Int) {
        reclaim?()
        guard !units.isEmpty else { return }
        let n = digit == 0 ? 10 : digit
        go(Int((Double(n - 1) * 0.1 * Double(units.count - 1)).rounded()))
    }

    /// The word's size, 10 to 200 in steps of 5; `effective` is what is shown now (when the size is automatic).
    func bumpFont(_ delta: Int, from effective: Int) {
        reclaim?()
        let v = Self.clamp((fontSize == 0 ? effective : fontSize) + delta, Self.fontRange)
        guard v != fontSize else { return }
        fontSize = v
        UserDefaults.standard.set(v, forKey: Self.fontKey)
    }

    /// Words at a time, 1 to 6. The reader stays on the word it was on.
    func bumpChunk(_ delta: Int) {
        reclaim?()
        let v = Self.clamp(chunk + delta, Self.chunkRange)
        guard v != chunk else { return }
        let at = units.indices.contains(index) ? units[index].start : 0
        chunk = v
        UserDefaults.standard.set(v, forKey: Self.chunkKey)
        units = SpeedReaderText.units(tokens, chunk: v)
        if !units.isEmpty { index = unit(containing: at) }
        atEnd = false
        closeWork?.cancel(); closeWork = nil
        if playing { schedule() }
        flash("\(L("chat.reader.chunk")) \(v)")
    }

    func bump(_ delta: Int) {
        reclaim?()
        let v = Self.clamp(wpm + delta, Self.wpmRange)
        guard v != wpm else { return }
        wpm = v
        UserDefaults.standard.set(v, forKey: Self.wpmKey)
        flash("\(delta > 0 ? "+" : "\u{2212}") WPM (\(v) WPM)")
    }

    private func flash(_ text: String) {
        hint = text
        hintWork?.cancel()
        let work = DispatchWorkItem { [weak self] in
            MainActor.assumeIsolated { self?.hint = nil }
        }
        hintWork = work
        DispatchQueue.main.asyncAfter(deadline: .now() + 1.2, execute: work)
    }
}

// MARK: - the view

/// A small icon button that goes from the dim colour to the text colour under the mouse.
private struct HoverIcon: View {
    let symbol: String
    let size: CGFloat
    var weight: Font.Weight = .regular
    let dim: Color
    let hot: Color
    let box: CGSize
    let help: String
    let action: () -> Void
    @State private var hover = false

    var body: some View {
        Button(action: action) {
            Image(systemName: symbol).font(.system(size: size, weight: weight)).foregroundColor(hover ? hot : dim)
                .frame(width: box.width, height: box.height).contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .help(help)
        .onHover { hover = $0 }
    }
}

private struct BreakBefore: LayoutValueKey { static let defaultValue = false }

/// Words flowing left to right in lines of a fixed height; a word marked BreakBefore starts a new line.
private struct WordFlow: Layout {
    var lineHeight: CGFloat
    var gap: CGFloat

    private func frames(_ width: CGFloat, _ subviews: Subviews) -> (frames: [CGRect], height: CGFloat) {
        var out: [CGRect] = []
        var x: CGFloat = 0, y: CGFloat = 0
        for sv in subviews {
            let s = sv.sizeThatFits(.unspecified)
            if x > 0, sv[BreakBefore.self] || x + s.width > width { x = 0; y += lineHeight }
            out.append(CGRect(x: x, y: y + (lineHeight - s.height) / 2, width: s.width, height: s.height))
            x += s.width + gap
        }
        return (out, subviews.isEmpty ? 0 : y + lineHeight)
    }

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let w = proposal.width ?? 600
        return CGSize(width: w, height: frames(w, subviews).height)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        let f = frames(bounds.width, subviews).frames
        for (sv, r) in zip(subviews, f) {
            sv.place(at: CGPoint(x: bounds.minX + r.minX, y: bounds.minY + r.minY), anchor: .topLeading, proposal: .unspecified)
        }
    }
}

struct SpeedReaderView: View {
    @ObservedObject var model: SpeedReaderModel
    @ObservedObject var theme = ThemeStore.shared
    @State private var hoverTop = false
    @State private var hoverBottom = false

    private var bg: Color { Color(nsColor: Theme.terminalBg.withAlphaComponent(1)) }
    private var fg: Color { Color(nsColor: Theme.text) }
    /// The text colour blended 55 % toward the background: icons.
    private var dim: Color { Color(nsColor: Theme.text.blended(withFraction: 0.55, of: Theme.terminalBg.withAlphaComponent(1)) ?? Theme.text) }
    private var accent: Color { Theme.cAccent }
    private var reduceMotion: Bool { NSWorkspace.shared.accessibilityDisplayShouldReduceMotion }

    private static let kern: CGFloat = 1.5
    private static let margin: CGFloat = 30

    var body: some View {
        GeometryReader { geo in
            let w = geo.size.width, h = geo.size.height
            let auto = min(60, min(72, max(18, min(w * 0.08, h * 0.18))))
            let base = model.fontSize > 0 ? CGFloat(model.fontSize) : auto
            let _: Void = model.noteFont(Int(base.rounded()))
            let showTop = h >= 160
            let showBottom = h >= 220
            // The reading area sits between the bars, reserved while they are hidden, so the word never jumps.
            let areaTop: CGFloat = showTop ? 64 : 8
            let areaBottom: CGFloat = showBottom ? h - 110 : h - 8
            let cy = (areaTop + areaBottom) / 2
            ZStack(alignment: .topLeading) {
                bg
                Color.clear.contentShape(Rectangle()).frame(width: w, height: h)
                    .onTapGesture { model.togglePlay() }
                if model.empty {
                    Text(L("chat.reader.empty")).font(.system(size: max(12, min(72, base) * 0.55), design: .serif))
                        .foregroundColor(dim).position(x: w / 2, y: cy)
                } else if let u = model.current {
                    if !model.playing {
                        pauseLayer(u, base: base, w: w, cy: cy, top: areaTop, bottom: areaBottom)
                            .transition(.opacity)
                    }
                    wordView(u, base: base, w: w, cy: cy)
                    if showTop { barArea(top: true, w: w, h: h) { topBar(base: base, w: w) } }
                    if showBottom { barArea(top: false, w: w, h: h) { bottom(w: w, h: h) } }
                    if model.playing, let hint = model.hint {
                        Text(hint.uppercased()).font(.system(size: 11, weight: .semibold)).tracking(1.3)
                            .foregroundColor(dim)
                            .position(x: w / 2, y: cy + base * 1.2 + 14)
                            .allowsHitTesting(false)
                    }
                } else if model.busy {
                    blinking.font(.system(size: base, design: .serif)).foregroundColor(fg).position(x: w / 2, y: cy)
                }
            }
            .frame(width: w, height: h)
            .animation(reduceMotion ? nil : .easeInOut(duration: 0.25), value: model.playing)
            .animation(reduceMotion ? nil : .easeInOut(duration: 0.25), value: hoverTop)
            .animation(reduceMotion ? nil : .easeInOut(duration: 0.25), value: hoverBottom)
        }
        .clipped()
    }

    /// A bar: hidden while playing, except under the mouse (legacy), faded in on pause.
    @ViewBuilder
    private func barArea<Content: View>(top: Bool, w: CGFloat, h: CGFloat, @ViewBuilder _ content: () -> Content) -> some View {
        let hover = top ? hoverTop : hoverBottom
        let height: CGFloat = top ? 64 : 110
        ZStack(alignment: .topLeading) {
            Color.clear.frame(width: w, height: height).contentShape(Rectangle())
                .onHover { if top { hoverTop = $0 } else { hoverBottom = $0 } }
                .onTapGesture { model.togglePlay() }
                .position(x: w / 2, y: top ? height / 2 : h - height / 2)
            content().opacity(model.playing && !hover ? 0 : 1)
        }
        .frame(width: w, height: h, alignment: .topLeading)
    }

    private var blinking: some View {
        TimelineView(.periodic(from: .now, by: 0.5)) { tl in
            let on = NSWorkspace.shared.accessibilityDisplayShouldReduceMotion || Int(tl.date.timeIntervalSinceReferenceDate * 2) % 2 == 0
            Text("\u{2026}").opacity(on ? 1 : 0.15)
        }
    }

    // MARK: the word

    /// Georgia (SwiftRead's default), the system serif when it is missing; code stays monospaced.
    private func nsFont(_ size: CGFloat, _ style: RToken.Style) -> NSFont {
        if style == .code { return NSFont.monospacedSystemFont(ofSize: size, weight: .regular) }
        if let f = NSFont(name: style == .bold ? "Georgia-Bold" : "Georgia", size: size) { return f }
        let base = NSFont.systemFont(ofSize: size, weight: style == .bold ? .bold : .regular)
        if let d = base.fontDescriptor.withDesign(.serif), let f = NSFont(descriptor: d, size: size) { return f }
        return base
    }

    private func width(_ s: String, _ f: NSFont) -> CGFloat {
        (s as NSString).size(withAttributes: [.font: f, .kern: Self.kern]).width
    }

    /// Where the shown unit sits: the focus letter on the pane's centre, shrunk when it would overflow the pane.
    private struct WordLayout {
        var size: CGFloat
        var font: NSFont
        var left: CGFloat
        var total: CGFloat
        var pre: String
        var mid: String
        var post: String
    }

    private func layout(_ u: RUnit, base: CGFloat, w: CGFloat) -> WordLayout {
        if u.style == .card {
            let size = max(14, base * 0.6)
            let f = nsFont(size, .normal)
            let total = width(u.text, f)
            return WordLayout(size: size, font: f, left: w / 2 - total / 2, total: total, pre: u.text, mid: "", post: "")
        }
        let chars = Array(u.text)
        let at = SpeedReaderText.focusPosition(chars)
        let pre = String(chars[..<at]), mid = String(chars[at]), post = String(chars[(at + 1)...])
        let f0 = nsFont(base, u.style)
        let over = max(width(pre, f0) + width(mid, f0) / 2, width(mid, f0) / 2 + width(post, f0))
        let limit = w * 0.46
        let size = over > limit ? max(10, base * limit / over) : base
        let f = nsFont(size, u.style)
        let a = width(pre, f), m = width(mid, f), total = width(u.text, f)
        return WordLayout(size: size, font: f, left: w / 2 - (a + m / 2), total: total, pre: pre, mid: mid, post: post)
    }

    @ViewBuilder
    private func wordView(_ u: RUnit, base: CGFloat, w: CGFloat, cy: CGFloat) -> some View {
        let l = layout(u, base: base, w: w)
        let flat = u.style == .code || u.style == .card
        let k = Self.kern
        let body = Text(l.pre).kerning(k).foregroundColor(flat ? accent : fg)
            + Text(l.mid).kerning(k).foregroundColor(accent)
            + Text(l.post).kerning(k).foregroundColor(flat ? accent : fg)
        ZStack(alignment: .topLeading) {
            body.font(Font(l.font as CTFont)).fixedSize()
                .position(x: l.left + l.total / 2, y: cy)
            if model.atEnd && model.busy {
                blinking.font(Font(l.font as CTFont)).foregroundColor(flat ? accent : fg)
                    .position(x: l.left + l.total + l.size * 0.6, y: cy)
            }
        }
        .allowsHitTesting(false)
    }

    // MARK: the pause screen

    private func pauseLayer(_ u: RUnit, base: CGFloat, w: CGFloat, cy: CGFloat, top: CGFloat, bottom: CGFloat) -> some View {
        let l = layout(u, base: base, w: w)
        let toks = model.tokens
        let sp = width(" ", l.font)
        let m = Self.margin
        // The centre line: as many neighbours as fit on it, at the same size.
        var leftWords: [(i: Int, x: CGFloat, f: NSFont)] = []
        var x = l.left - sp
        var k = u.start - 1
        while k >= 0 {
            let f = nsFont(l.size, toks[k].style)
            let ww = width(toks[k].text, f)
            if x - ww < m { break }
            leftWords.append((k, x - ww / 2, f))
            x -= ww + sp
            k -= 1
        }
        var rightWords: [(i: Int, x: CGFloat, f: NSFont)] = []
        x = l.left + l.total + sp
        k = u.end
        while k < toks.count {
            let f = nsFont(l.size, toks[k].style)
            let ww = width(toks[k].text, f)
            if x + ww > w - m { break }
            rightWords.append((k, x + ww / 2, f))
            x += ww + sp
            k += 1
        }
        let firstShown = leftWords.last?.i ?? u.start
        let lastShown = rightWords.last?.i ?? (u.end - 1)
        let half = l.size * 0.6
        let col = max(60, w - m * 2)
        let aboveBottom = cy - half - 25
        let belowTop = cy + half + 25
        let aboveH = max(0, aboveBottom - top)
        let belowH = max(0, bottom - belowTop)
        let aboveRange = max(0, firstShown - 150)..<firstShown
        let belowRange = (lastShown + 1)..<min(toks.count, lastShown + 1 + 150)
        let small = nsFont(16, .normal)
        let gap = width(" ", small)

        func flowWord(_ i: Int) -> some View {
            Text(toks[i].text).kerning(Self.kern).font(Font(nsFont(16, toks[i].style) as CTFont)).foregroundColor(fg).opacity(0.5)
                .fixedSize()
                .contentShape(Rectangle())
                .onTapGesture { model.jump(toToken: i) }
                .layoutValue(key: BreakBefore.self, value: i > 0 && toks[i - 1].paraEnd)
        }

        return ZStack(alignment: .topLeading) {
            ForEach(leftWords, id: \.i) { w0 in contextWord(w0.i, w0.f).position(x: w0.x, y: cy) }
            ForEach(rightWords, id: \.i) { w0 in contextWord(w0.i, w0.f).position(x: w0.x, y: cy) }
            if aboveH > 24, !aboveRange.isEmpty {
                WordFlow(lineHeight: 24, gap: gap) { ForEach(aboveRange, id: \.self) { flowWord($0) } }
                    .frame(width: col, alignment: .leading)
                    .frame(width: col, height: aboveH, alignment: .bottomLeading)
                    .clipped()
                    .position(x: w / 2, y: top + aboveH / 2)
            }
            if belowH > 24, !belowRange.isEmpty {
                WordFlow(lineHeight: 24, gap: gap) { ForEach(belowRange, id: \.self) { flowWord($0) } }
                    .frame(width: col, alignment: .leading)
                    .frame(width: col, height: belowH, alignment: .topLeading)
                    .clipped()
                    .position(x: w / 2, y: belowTop + belowH / 2)
            }
        }
        .frame(width: w, alignment: .topLeading)
    }

    private func contextWord(_ i: Int, _ f: NSFont) -> some View {
        Text(model.tokens[i].text).kerning(Self.kern).font(Font(f as CTFont)).foregroundColor(fg).opacity(0.5)
            .fixedSize()
            .contentShape(Rectangle())
            .onTapGesture { model.jump(toToken: i) }
    }

    private var remainingText: String {
        let m = model.remainingMinutes
        return m < 1 ? L("chat.reader.lessThanMin") : L("chat.reader.minutes", ["n": Int(m.rounded())])
    }

    private func chevrons(_ up: @escaping () -> Void, _ down: @escaping () -> Void, upHelp: String, downHelp: String) -> some View {
        VStack(spacing: 0) {
            HoverIcon(symbol: "chevron.up", size: 8, weight: .bold, dim: dim, hot: fg, box: CGSize(width: 18, height: 10), help: upHelp, action: up)
            HoverIcon(symbol: "chevron.down", size: 8, weight: .bold, dim: dim, hot: fg, box: CGSize(width: 18, height: 10), help: downHelp, action: down)
        }
    }

    private func topBar(base: CGFloat, w: CGFloat) -> some View {
        let font = Font.system(size: 13, weight: .medium)
        let effective = Int(base.rounded())
        return HStack(spacing: 18) {
            if w >= 300 {
                Text(remainingText).font(font).italic().foregroundColor(dim).lineLimit(1).fixedSize()
            }
            HStack(spacing: 6) {
                Text(L("chat.reader.wpm")).foregroundColor(dim)
                Text("\(model.wpm)").foregroundColor(fg)
                chevrons({ model.bump(25) }, { model.bump(-25) }, upHelp: L("chat.reader.faster"), downHelp: L("chat.reader.slower"))
            }
            .font(font).lineLimit(1).fixedSize()
            if w >= 440 {
                HStack(spacing: 6) {
                    Text(L("chat.reader.chunk")).foregroundColor(dim)
                    Text("\(model.chunk)").foregroundColor(fg)
                    chevrons({ model.bumpChunk(1) }, { model.bumpChunk(-1) }, upHelp: L("chat.reader.moreWords"), downHelp: L("chat.reader.fewerWords"))
                }
                .font(font).lineLimit(1).fixedSize()
            }
            if w >= 580 {
                HStack(spacing: 6) {
                    Text(L("chat.reader.fontSize")).foregroundColor(dim)
                    Text("\(effective)").foregroundColor(fg)
                    chevrons({ model.bumpFont(5, from: effective) }, { model.bumpFont(-5, from: effective) },
                             upHelp: L("chat.reader.bigger"), downHelp: L("chat.reader.smaller"))
                }
                .font(font).lineLimit(1).fixedSize()
            }
            if model.busy, w >= 720 {
                Text(L("chat.reader.writing")).font(font).foregroundColor(accent).lineLimit(1).fixedSize()
            }
            Spacer(minLength: 0)
            HoverIcon(symbol: "xmark", size: 12, weight: .semibold, dim: dim, hot: fg, box: CGSize(width: 28, height: 28),
                      help: L("chat.reader.close")) { model.requestClose() }
        }
        .frame(width: max(0, w - 48), height: 28)
        .position(x: w / 2, y: 40)
    }

    private func bottom(w: CGFloat, h: CGFloat) -> some View {
        let side: CGFloat = min(70, w * 0.1)
        let tw = max(1, w - side * 2)
        let knob: CGFloat = 12
        let sliderY = h - 60
        return ZStack(alignment: .topLeading) {
            ZStack(alignment: .leading) {
                Rectangle().fill(dim).frame(width: tw, height: 2)
                Rectangle().fill(fg).frame(width: tw * model.progress, height: 2)
                Circle().fill(fg).frame(width: knob, height: knob).offset(x: tw * model.progress - knob / 2)
            }
            .frame(width: tw + knob, height: 24)
            .contentShape(Rectangle())
            .gesture(DragGesture(minimumDistance: 0).onChanged { v in
                model.seek(Double((v.location.x - knob / 2) / tw))
            })
            .position(x: w / 2, y: sliderY)
            HStack(spacing: 14) {
                Spacer(minLength: 0)
                HoverIcon(symbol: model.playing ? "pause.fill" : "play.fill", size: 20, dim: dim, hot: fg, box: CGSize(width: 32, height: 32),
                          help: L("chat.reader.play")) { model.togglePlay() }
                HoverIcon(symbol: "chevron.left.2", size: 20, dim: dim, hot: fg, box: CGSize(width: 32, height: 32),
                          help: L("chat.reader.back")) { model.back() }
                HoverIcon(symbol: "chevron.right.2", size: 20, dim: dim, hot: fg, box: CGSize(width: 32, height: 32),
                          help: L("chat.reader.forward")) { model.forward() }
                HoverIcon(symbol: "arrow.counterclockwise", size: 20, dim: dim, hot: fg, box: CGSize(width: 32, height: 32),
                          help: L("chat.reader.restart")) { model.restart() }
            }
            .frame(width: tw + knob, height: 32)
            .position(x: w / 2, y: sliderY + 36)
        }
    }
}

// MARK: - the keys

/// Hosts the reader over a pane and owns its keys (the way EnvHostingView does): none of them reach the terminal, except
/// those with Command, which the menu takes.
final class SpeedReaderHostingView: NSHostingView<SpeedReaderView> {
    weak var model: SpeedReaderModel?
    /// The reader has closed (by itself or from a key): the window takes the keyboard back.
    var onClosed: (() -> Void)?
    private var closing = false
    private var started = false
    private var wheel: CGFloat = 0

    override var acceptsFirstResponder: Bool { true }

    @MainActor
    func present() {
        guard let model else { return }
        model.reclaim = { [weak self] in
            guard let self, !self.closing else { return }
            self.window?.makeFirstResponder(self)
        }
        model.isVisible = { [weak self] in
            guard let self else { return false }
            return self.window != nil && !self.isHiddenOrHasHiddenAncestor
        }
        model.onClose = { [weak self] in self?.dismiss() }
        started = true
        refuseDrops()
        alphaValue = 0
        window?.makeFirstResponder(self)
        model.start()
        fade(to: 1) {}
    }

    @MainActor
    func dismiss() {
        guard !closing else { return }
        closing = true
        started = false
        model?.stop()
        fade(to: 0) { [weak self] in
            guard let self else { return }
            self.removeFromSuperview()
            self.onClosed?()
        }
    }

    @MainActor
    private func fade(to value: CGFloat, _ done: @escaping () -> Void) {
        if NSWorkspace.shared.accessibilityDisplayShouldReduceMotion {
            alphaValue = value
            return done()
        }
        NSAnimationContext.runAnimationGroup({ ctx in
            ctx.duration = 0.12
            self.animator().alphaValue = value
        }, completionHandler: { MainActor.assumeIsolated { done() } })
    }

    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        // The pane, tab or window went away with it: nothing is left to read to.
        if window == nil, started { MainActor.assumeIsolated { model?.stop() } }
    }

    override func performKeyEquivalent(with event: NSEvent) -> Bool {
        guard window?.firstResponder === self, !event.modifierFlags.contains(.command) else { return false }
        return handle(event)
    }

    // The pane under it would take Edit › Paste (⌘V) through the responder chain, and a file dropped here, and type them
    // into the AI it covers: while the reader is open, both stop here.
    @objc func paste(_ sender: Any?) {}

    func refuseDrops() { registerForDraggedTypes([.fileURL, .URL, .string, .tiff, .png]) }
    override func draggingEntered(_ sender: NSDraggingInfo) -> NSDragOperation { [] }
    override func draggingUpdated(_ sender: NSDraggingInfo) -> NSDragOperation { [] }
    override func performDragOperation(_ sender: NSDraggingInfo) -> Bool { false }

    override func keyDown(with event: NSEvent) {
        if event.modifierFlags.contains(.command) { return }
        _ = handle(event)
    }

    /// The mouse wheel / trackpad: one unit a step (a trackpad every 10 points), paused first.
    override func scrollWheel(with event: NSEvent) {
        guard let model, !closing, event.momentumPhase.isEmpty else { return }
        wheel += event.scrollingDeltaY
        let unit: CGFloat = event.hasPreciseScrollingDeltas ? 10 : 1
        let steps = Int((wheel / unit).rounded(.towardZero))
        guard steps != 0 else { return }
        wheel -= CGFloat(steps) * unit
        MainActor.assumeIsolated { model.scroll(steps) }
    }

    /// SwiftRead's legacy keys (settings_store.js:128-144), playing or paused, with the pace and size keys swapped (Kerem,
    /// Dec 8, as on Windows): up and down change the pace by 25, = and - the word's size by 5; anything else closes the reader.
    private func handle(_ event: NSEvent) -> Bool {
        guard let model, !closing else { return true }
        let key = event.charactersIgnoringModifiers?.lowercased() ?? ""
        MainActor.assumeIsolated {
            switch event.keyCode {
            case 49: model.togglePlay()
            case 53: model.requestClose()
            case 123: model.back()
            case 124: model.forward()
            case 126: model.bump(25)
            case 125: model.bump(-25)
            default:
                switch key {
                case "q": model.requestClose()
                case "j": model.back()
                case "l": model.forward()
                case ";": model.restart()
                case "=": model.bumpFont(5, from: model.shownFont)
                case "-": model.bumpFont(-5, from: model.shownFont)
                case "[": model.bumpChunk(-1)
                case "]": model.bumpChunk(1)
                case "0", "1", "2", "3", "4", "5", "6", "7", "8", "9": model.seek(digit: Int(key) ?? 0)
                default: model.requestClose()
                }
            }
        }
        return true
    }
}
