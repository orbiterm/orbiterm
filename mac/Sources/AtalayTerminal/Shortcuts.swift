import AppKit
import WebKit

/// The keyboard shortcuts the user can change (the dashboard's Settings › Shortcuts): the menu's actions with the keys
/// they come with (iTerm2's, mostly) or the ones the user set. Kept in UserDefaults ("shortcuts": action id → combo),
/// a combo being "cmd+shift+t" (modifiers, then the key); "" takes the key off the action. The shortcut wheel can take a
/// mouse button instead of a key: "ctrl+mouse2" (NSEvent.buttonNumber 2, the middle one). The system's own (Quit,
/// Hide, Copy, Paste, Select All, Minimize) and ⌘1–⌘9 (a window's tabs) stay as they are.
@MainActor
enum Shortcuts {
    struct Action {
        let id: String
        /// Short key of the group: `shortcuts.group.<group>`.
        let group: String
        let combo: String
        var groupName: String { L("shortcuts.group.\(group)") }
        var title: String { L("shortcuts.\(id)") }
    }

    static let actions: [Action] = [
        // ⌘N is VS Code's new file (Source Control's editor); a terminal takes ⇧⌘N, VS Code's new window.
        Action(id: "newTerminal", group: "chats", combo: "shift+cmd+n"),
        Action(id: "newWorktree", group: "chats", combo: "opt+shift+cmd+n"),
        Action(id: "moveToWorktree", group: "chats", combo: ""),
        // Conductor's key for it; the window in front must be in a worktree (WorktreeShip.swift).
        Action(id: "createPR", group: "chats", combo: "shift+cmd+p"),
        Action(id: "newFile", group: "editor", combo: "cmd+n"),
        Action(id: "newTab", group: "chats", combo: "cmd+t"),
        Action(id: "newTabNext", group: "chats", combo: "opt+cmd+t"),
        Action(id: "splitVertically", group: "chats", combo: "cmd+d"),
        Action(id: "splitHorizontally", group: "chats", combo: "shift+cmd+d"),
        // Its second way to open (the first is the trackpad's four-finger click): keys, or a mouse button with modifiers.
        Action(id: "shortcutsWheel", group: "chats", combo: "ctrl+mouse2"),
        // The header's env button: the env files under the terminal's folder (EnvView.swift).
        Action(id: "envFiles", group: "chats", combo: "shift+cmd+e"),
        Action(id: "copyReply", group: "chats", combo: "shift+cmd+c"),
        // Speed reading (RSVP) of the last reply, over the pane (SpeedReader.swift); Safari's Reader key.
        Action(id: "speedRead", group: "chats", combo: "shift+cmd+r"),
        Action(id: "closePane", group: "chats", combo: "cmd+w"),
        Action(id: "closeWindow", group: "chats", combo: "shift+cmd+w"),
        Action(id: "undoClose", group: "chats", combo: "shift+cmd+t"),
        Action(id: "nextTab", group: "tabs", combo: "shift+cmd+]"),
        Action(id: "previousTab", group: "tabs", combo: "shift+cmd+["),
        Action(id: "moveTabLeft", group: "tabs", combo: "opt+shift+cmd+["),
        Action(id: "moveTabRight", group: "tabs", combo: "opt+shift+cmd+]"),
        Action(id: "moveTabToNewWindow", group: "tabs", combo: ""),
        Action(id: "mergeAllWindows", group: "tabs", combo: ""),
        Action(id: "nextPane", group: "tabs", combo: "cmd+]"),
        Action(id: "previousPane", group: "tabs", combo: "cmd+["),
        Action(id: "paneAbove", group: "tabs", combo: "opt+cmd+up"),
        Action(id: "paneBelow", group: "tabs", combo: "opt+cmd+down"),
        Action(id: "paneLeft", group: "tabs", combo: "opt+cmd+left"),
        Action(id: "paneRight", group: "tabs", combo: "opt+cmd+right"),
        Action(id: "dividerUp", group: "tabs", combo: "ctrl+cmd+up"),
        Action(id: "dividerDown", group: "tabs", combo: "ctrl+cmd+down"),
        Action(id: "dividerLeft", group: "tabs", combo: "ctrl+cmd+left"),
        Action(id: "dividerRight", group: "tabs", combo: "ctrl+cmd+right"),
        Action(id: "maximizePane", group: "tabs", combo: "shift+cmd+return"),
        Action(id: "reloadDashboard", group: "view", combo: "cmd+r"),
        Action(id: "chatsList", group: "view", combo: "cmd+b"),
        Action(id: "biggerText", group: "view", combo: "cmd+="),
        Action(id: "smallerText", group: "view", combo: "cmd+-"),
        Action(id: "defaultText", group: "view", combo: "cmd+0"),
        Action(id: "fullScreen", group: "view", combo: "cmd+return"),
        // Every shortcut at a glance (Help → Keyboard Shortcuts, web/cheatsheet.js): no key of its own, it's clicked
        // (Atalay, 2026-11-15); one can be set in Settings › Shortcuts. Never ⌘?, the system's (it opens the Help menu).
        Action(id: "keyboardShortcuts", group: "view", combo: ""),
        // Clean Up (the app menu, below Settings): no key of its own, it is clicked; one can be set in Settings › Shortcuts.
        Action(id: "cleanUp", group: "view", combo: ""),
        // iTerm2's own: find in the terminal, clear it, move through its history.
        Action(id: "find", group: "terminal", combo: "cmd+f"),
        Action(id: "findNext", group: "terminal", combo: "cmd+g"),
        Action(id: "findPrevious", group: "terminal", combo: "shift+cmd+g"),
        Action(id: "findSelection", group: "terminal", combo: "cmd+e"),
        Action(id: "clearBuffer", group: "terminal", combo: "cmd+k"),
        Action(id: "scrollLineUp", group: "terminal", combo: "cmd+up"),
        Action(id: "scrollLineDown", group: "terminal", combo: "cmd+down"),
        Action(id: "scrollPageUp", group: "terminal", combo: "cmd+pageup"),
        Action(id: "scrollPageDown", group: "terminal", combo: "cmd+pagedown"),
        Action(id: "scrollTop", group: "terminal", combo: "cmd+home"),
        Action(id: "scrollBottom", group: "terminal", combo: "cmd+end"),
    ]

    /// Keys the system or the app keeps for itself, with what they do.
    private static var reserved: [String: String] {
        var r = ["cmd+q": L("shortcuts.reserved.quit"), "cmd+h": L("shortcuts.reserved.hide"), "opt+cmd+h": L("shortcuts.reserved.hideOthers"),
                 "cmd+c": L("shortcuts.reserved.copy"), "cmd+v": L("shortcuts.reserved.paste"), "cmd+a": L("shortcuts.reserved.selectAll"),
                 "cmd+m": L("shortcuts.reserved.minimize"), "cmd+,": L("shortcuts.reserved.settings")]
        for n in 1...9 { r["cmd+\(n)"] = L("shortcuts.reserved.tab", ["n": n]) }
        return r
    }

    private static let key = "shortcuts"
    private static var items: [String: NSMenuItem] = [:]
    private static var saved: [String: String] { UserDefaults.standard.dictionary(forKey: key) as? [String: String] ?? [:] }

    static func action(_ id: String) -> Action? { actions.first { $0.id == id } }
    static func combo(_ id: String) -> String { saved[id] ?? action(id)?.combo ?? "" }

    /// A menu item for an action, with its keys; kept so a change applies to it at once.
    static func item(_ id: String, title: String, action: Selector, target: AnyObject?) -> NSMenuItem {
        let item = NSMenuItem(title: title, action: action, keyEquivalent: "")
        item.target = target
        items[id] = item
        apply(id)
        return item
    }

    private static func apply(_ id: String) {
        guard let item = items[id] else { return }
        // A mouse button isn't the menu's: the app's mouse monitor opens the wheel (wheelOpens).
        let (key, mods) = isMouse(combo(id)) ? ("", []) : parse(combo(id))
        item.keyEquivalent = key
        item.keyEquivalentModifierMask = mods
    }

    /// Sets an action's keys ("" for none): nil, or why not (another action has them, or the system does).
    static func set(_ id: String, _ combo: String) -> String? {
        guard action(id) != nil else { return L("shortcuts.err.unknown") }
        if isMouse(combo), id != "shortcutsWheel" { return L("shortcuts.err.mouseOnlyRing") }
        if !combo.isEmpty, !isMouse(combo) {
            if let what = reserved[combo] { return L("shortcuts.err.reserved", ["key": label(combo), "what": what]) }
            if let other = actions.first(where: { $0.id != id && Self.combo($0.id) == combo }) {
                return L("shortcuts.err.taken", ["key": label(combo), "what": other.title.lowercased(with: I18n.locale)])
            }
        }
        var all = saved
        if combo == action(id)?.combo { all[id] = nil } else { all[id] = combo }
        UserDefaults.standard.set(all, forKey: key)
        apply(id)
        return nil
    }

    static func reset(_ id: String?) {
        var all = saved
        if let id { all[id] = nil } else { all = [:]; escCloses = false }
        UserDefaults.standard.set(all, forKey: key)
        for a in actions where id == nil || a.id == id { apply(a.id) }
        // The Ring's trackpad click goes back with "reset all" (its own row has its own ↺), not with the keys row's.
        if id == nil { UserDefaults.standard.removeObject(forKey: fingersKey) }
    }

    // MARK: the Ring's trackpad click

    private static let fingersKey = "ringFingers"
    /// The fingers that open the Ring with a click: 4 (it came so), 3, or 0 for none.
    static var ringFingers: Int {
        let n = UserDefaults.standard.object(forKey: fingersKey) as? Int ?? 4
        return [0, 3, 4].contains(n) ? n : 4
    }
    static func setRingFingers(_ n: Int) {
        if n == 4 { UserDefaults.standard.removeObject(forKey: fingersKey) }
        else if [0, 3].contains(n) { UserDefaults.standard.set(n, forKey: fingersKey) }
    }
    /// How the Ring opens now, for its caption: the trackpad click and the keys set, or where else to find it.
    static var ringHint: String {
        var parts: [String] = []
        if ringFingers > 0 { parts.append(L("shortcuts.ring.fingers", ["n": ringFingers])) }
        let l = label(combo("shortcutsWheel"))
        if !l.isEmpty { parts.append(l) }
        return parts.isEmpty ? "\(L("menu.title.chat")) › \(L("menu.shortcutsWheel"))" : parts.joined(separator: L("shortcuts.ring.or"))
    }
    /// Whether the fingers on the trackpad now are the ones set for the Ring.
    static var fingersOpen: Bool {
        switch ringFingers {
        case 3: return Trackpad.threeFingersDown
        case 4: return Trackpad.fourFingersDown
        default: return false
        }
    }

    // MARK: Esc closes too (Settings › Shortcuts, under Close the tab or pane; EscClose.swift)
    private static let escKey = "escClosesTerminal"
    /// Off until the user turns it on and confirms what Esc still does in Claude, Codex and vim.
    static var escCloses: Bool {
        get { UserDefaults.standard.bool(forKey: escKey) }
        set { UserDefaults.standard.set(newValue, forKey: escKey) }
    }

    static func state() -> [String: Any] { ["shortcuts": list(), "ringFingers": ringFingers, "escClose": escCloses] }

    static func list() -> [[String: Any]] {
        actions.map { a in
            let c = combo(a.id)
            return ["id": a.id, "group": a.groupName, "title": a.title, "combo": c, "label": label(c), "changed": c != a.combo]
        }
    }

    // MARK: combos

    private static let named: [String: String] = [
        "up": String(Character(UnicodeScalar(UInt32(NSUpArrowFunctionKey))!)),
        "down": String(Character(UnicodeScalar(UInt32(NSDownArrowFunctionKey))!)),
        "left": String(Character(UnicodeScalar(UInt32(NSLeftArrowFunctionKey))!)),
        "right": String(Character(UnicodeScalar(UInt32(NSRightArrowFunctionKey))!)),
        "pageup": String(Character(UnicodeScalar(UInt32(NSPageUpFunctionKey))!)),
        "pagedown": String(Character(UnicodeScalar(UInt32(NSPageDownFunctionKey))!)),
        "home": String(Character(UnicodeScalar(UInt32(NSHomeFunctionKey))!)),
        "end": String(Character(UnicodeScalar(UInt32(NSEndFunctionKey))!)),
        "return": "\r", "tab": "\t", "space": " ",
    ]
    private static let fKeys: [UInt16: Int] = [122: 1, 120: 2, 99: 3, 118: 4, 96: 5, 97: 6, 98: 7, 100: 8, 101: 9, 109: 10, 103: 11, 111: 12]

    /// The menu item's key and modifiers for a combo.
    private static func parse(_ combo: String) -> (String, NSEvent.ModifierFlags) {
        guard !combo.isEmpty else { return ("", []) }
        var parts = combo.split(separator: "+", omittingEmptySubsequences: false).map(String.init)
        // "cmd++" would split into an empty last part: the key is "+".
        if parts.last == "" { parts.removeLast(); parts[parts.count - 1] = "+" }
        let k = parts.removeLast()
        var mods: NSEvent.ModifierFlags = []
        for m in parts {
            switch m {
            case "ctrl": mods.insert(.control)
            case "opt": mods.insert(.option)
            case "shift": mods.insert(.shift)
            case "cmd": mods.insert(.command)
            default: break
            }
        }
        if let n = named[k] { return (n, mods) }
        if k.hasPrefix("f"), let n = Int(k.dropFirst()), (1...12).contains(n) {
            return (String(Character(UnicodeScalar(UInt32(NSF1FunctionKey + n - 1))!)), mods)
        }
        return (k, mods)
    }

    /// How a combo reads: ⌃⌥⇧⌘ and the key (⌘T, ⇧⌘], ⌥⌘↑), or a mouse button (⌃ + middle click).
    static func label(_ combo: String) -> String {
        guard !combo.isEmpty else { return "" }
        var parts = combo.split(separator: "+", omittingEmptySubsequences: false).map(String.init)
        if parts.last == "" { parts.removeLast(); parts[parts.count - 1] = "+" }
        let k = parts.removeLast()
        let glyphs = ["ctrl": "⌃", "opt": "⌥", "shift": "⇧", "cmd": "⌘"]
        let mods = ["ctrl", "opt", "shift", "cmd"].filter(parts.contains).compactMap { glyphs[$0] }.joined()
        if let n = mouseButton(k) {
            let name = [2: L("shortcuts.key.middle"), 3: L("shortcuts.key.back"), 4: L("shortcuts.key.forward")][n] ?? L("shortcuts.key.mouse", ["n": n + 1])
            return mods.isEmpty ? name : mods + " + " + name
        }
        let keys = ["up": "↑", "down": "↓", "left": "←", "right": "→", "return": "↩", "tab": "⇥", "space": L("shortcuts.key.space"),
                    "pageup": "⇞", "pagedown": "⇟", "home": "↖", "end": "↘"]
        return mods + (keys[k] ?? k.uppercased())
    }

    /// The combo a key press makes, or nil when it can't be a shortcut (no ⌘, ⌃ or ⌥, except the F keys).
    static func combo(of event: NSEvent) -> String? {
        let mods = event.modifierFlags.intersection([.control, .option, .shift, .command])
        let key: String
        switch event.keyCode {
        case 126: key = "up"
        case 125: key = "down"
        case 123: key = "left"
        case 124: key = "right"
        case 36, 76: key = "return"
        case 48: key = "tab"
        case 49: key = "space"
        case 116: key = "pageup"
        case 121: key = "pagedown"
        case 115: key = "home"
        case 119: key = "end"
        default:
            if let n = fKeys[event.keyCode] { key = "f\(n)" } else {
                // The key itself, not what Shift or Option make of it (⇧⌘] stays "]").
                guard let c = event.characters(byApplyingModifiers: [])?.lowercased(), c.count == 1,
                      let s = c.unicodeScalars.first, s.value >= 0x20, s.value < 0xF700 else { return nil }
                key = c
            }
        }
        guard !mods.intersection([.control, .option, .command]).isEmpty || key.hasPrefix("f") && key.count > 1 else { return nil }
        return (modifiers(mods) + [key]).joined(separator: "+")
    }

    // MARK: the shortcut wheel's mouse button

    private static func mouseButton(_ key: String) -> Int? {
        key.hasPrefix("mouse") ? Int(key.dropFirst(5)).flatMap { $0 >= 2 ? $0 : nil } : nil
    }

    private static func isMouse(_ combo: String) -> Bool {
        combo.split(separator: "+").last.map { mouseButton(String($0)) != nil } ?? false
    }

    private static func modifiers(_ flags: NSEvent.ModifierFlags) -> [String] {
        var parts: [String] = []
        if flags.contains(.control) { parts.append("ctrl") }
        if flags.contains(.option) { parts.append("opt") }
        if flags.contains(.shift) { parts.append("shift") }
        if flags.contains(.command) { parts.append("cmd") }
        return parts
    }

    /// The combo a mouse button makes with the modifiers held (not the left or right button: they're the mouse's own).
    static func mouseCombo(of event: NSEvent) -> String? {
        guard event.type == .otherMouseDown, event.buttonNumber >= 2 else { return nil }
        return (modifiers(event.modifierFlags) + ["mouse\(event.buttonNumber)"]).joined(separator: "+")
    }

    /// Whether this press opens the shortcut wheel (its second way, when that's a mouse button).
    static func wheelOpens(_ event: NSEvent) -> Bool {
        guard recorder == nil, let c = mouseCombo(of: event) else { return false }
        return c == combo("shortcutsWheel")
    }

    // MARK: recording a new one

    private static var recorder: Any?
    private static var recordReply: ((Any?, String?) -> Void)?

    /// The next keys pressed, for the settings page: nothing else gets them (the menus neither). Esc cancels,
    /// Delete takes the keys off; keys that can't be a shortcut are passed over. Ten seconds at most. `mouse`: a mouse
    /// button pressed (with the modifiers held) counts too, for the shortcut wheel.
    static func record(mouse: Bool = false, _ reply: @escaping (Any?, String?) -> Void) {
        stopRecording(["cancel": true])
        recordReply = reply
        recorder = NSEvent.addLocalMonitorForEvents(matching: mouse ? [.keyDown, .otherMouseDown] : .keyDown) { event in
            if event.type == .otherMouseDown {
                if let c = mouseCombo(of: event) { stopRecording(["combo": c, "label": label(c)]) }
                return nil
            }
            let plain = event.modifierFlags.intersection([.control, .option, .shift, .command]).isEmpty
            if plain && event.keyCode == 53 { stopRecording(["cancel": true]) }
            else if plain && (event.keyCode == 51 || event.keyCode == 117) { stopRecording(["combo": ""]) }
            else if let c = combo(of: event) { stopRecording(["combo": c, "label": label(c)]) }
            return nil
        }
        DispatchQueue.main.asyncAfter(deadline: .now() + 10) {
            if recordReply != nil { stopRecording(["cancel": true]) }
        }
    }

    private static func stopRecording(_ answer: [String: Any]) {
        if let r = recorder { NSEvent.removeMonitor(r) }
        recorder = nil
        let reply = recordReply
        recordReply = nil
        reply?(answer, nil)
    }
}

/// The settings page's shortcut requests (web/cloud.js, Settings › Shortcuts): the list, recording keys, setting and
/// resetting. The list of every shortcut (web/cheatsheet.js) reads the list too.
final class KeysBridge: NSObject, WKScriptMessageHandlerWithReply {
    func userContentController(_ ucc: WKUserContentController, didReceive message: WKScriptMessage,
                               replyHandler: @escaping @MainActor @Sendable (Any?, String?) -> Void) {
        let body = message.body as? [String: Any] ?? [:]
        let id = body["id"] as? String ?? ""
        MainActor.assumeIsolated {
            switch body["type"] as? String {
            case "list": replyHandler(Shortcuts.state(), nil)
            case "record": Shortcuts.record(mouse: body["mouse"] as? Bool == true) { value, error in replyHandler(value, error) }
            case "set":
                if let why = Shortcuts.set(id, body["combo"] as? String ?? "") { replyHandler(["error": why], nil) }
                else { replyHandler(Shortcuts.state(), nil) }
            case "fingers":
                Shortcuts.setRingFingers(body["fingers"] as? Int ?? 4)
                replyHandler(Shortcuts.state(), nil)
            case "reset":
                Shortcuts.reset(id.isEmpty ? nil : id)
                replyHandler(Shortcuts.state(), nil)
            case "escClose":
                Shortcuts.escCloses = body["on"] as? Bool == true
                replyHandler(Shortcuts.state(), nil)
            default: replyHandler(nil, "unknown request")
            }
            // The chats list's fold bar names ⌘B's keys (`chatsKey` in its snapshot): a new set goes to it at once.
            if ["set", "reset"].contains(body["type"] as? String ?? "") { MainWindowController.shared?.pushChats() }
        }
    }
}
