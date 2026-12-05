import AppKit
import Foundation
import WebKit

/// The app's UI language (contract: araştırma/multi-language/CONTRACT.md §3). The catalogs are the web folder's
/// i18n/<lang>/<namespace>.json (flat objects, merged under "<namespace>." as one dictionary per language), the same
/// files the pages read through `window.__i18n`.
func L(_ key: String, _ params: [String: Any] = [:]) -> String { I18n.t(key, params) }

enum I18n {
    /// Posted after the setting changes (the pages' scripts are already replaced by then).
    static let changed = Notification.Name("I18nChanged")
    private static let key = "language"
    private static let marker = "/* atalay-i18n */"

    /// "system" | a language code: the choice in Settings. Default "system".
    static var setting: String {
        get {
            let v = UserDefaults.standard.string(forKey: key) ?? "system"
            return v == "system" || languages.contains(where: { $0.code == v }) ? v : "system"
        }
        set {
            let v = newValue == "system" || languages.contains(where: { $0.code == newValue }) ? newValue : "system"
            UserDefaults.standard.set(v, forKey: key)
            reinstall()
            NotificationCenter.default.post(name: changed, object: nil)
        }
    }

    /// The language in use: the choice, or for "system" the first of the Mac's languages the app has, else English.
    static var lang: String {
        let s = setting
        if s != "system" { return s }
        for pref in Locale.preferredLanguages {
            let code = String(pref.split(separator: "-").first ?? "").lowercased()
            if languages.contains(where: { $0.code == code }) { return code }
        }
        return "en"
    }

    /// The BCP-47 locale of the language, for dates and numbers.
    static var locale: Locale { Locale(identifier: localeId(lang)) }
    private static func localeId(_ code: String) -> String { code == "en" ? "en_US" : code == "tr" ? "tr_TR" : code }

    /// The languages the app has, in the picker's order (i18n/languages.json).
    static let languages: [(code: String, name: String)] = {
        let url = RadarView.webDirectory().appendingPathComponent("i18n/languages.json")
        let list = (try? JSONSerialization.jsonObject(with: Data(contentsOf: url))) as? [[String: String]] ?? []
        let out = list.compactMap { d in d["code"].map { ($0, d["name"] ?? $0) } }
        return out.isEmpty ? [("en", "English"), ("tr", "Türkçe")] : out
    }()

    // MARK: catalogs

    private static let lock = NSLock()
    nonisolated(unsafe) private static var cache: [String: [String: String]] = [:]

    /// Every key of a language, loaded once from the app's web folder.
    static func dictionary(_ code: String) -> [String: String] {
        lock.lock(); defer { lock.unlock() }
        if let d = cache[code] { return d }
        var all: [String: String] = [:]
        let dir = RadarView.webDirectory().appendingPathComponent("i18n/\(code)")
        let files = ((try? FileManager.default.contentsOfDirectory(atPath: dir.path)) ?? []).filter { $0.hasSuffix(".json") }.sorted()
        for file in files {
            let ns = String(file.dropLast(5))
            guard let data = try? Data(contentsOf: dir.appendingPathComponent(file)),
                  let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else {
                NSLog("i18n: %@/%@ unreadable", code, file)
                continue
            }
            for (k, v) in obj { if let s = v as? String { all["\(ns).\(k)"] = s } }
        }
        cache[code] = all
        return all
    }

    private static func pluralSuffix(_ lang: String, _ n: Int) -> String {
        // English and Turkish: 1 is "one", everything else "other".
        n == 1 ? "one" : "other"
    }

    private static func lookup(_ key: String, count: Int?) -> String? {
        let l = lang
        for code in l == "en" ? ["en"] : [l, "en"] {
            let d = dictionary(code)
            if let n = count {
                if let s = d["\(key)_\(pluralSuffix(code, n))"] ?? d["\(key)_other"] { return s }
            }
            if let s = d[key] { return s }
        }
        return nil
    }

    nonisolated(unsafe) private static var warned = Set<String>()

    /// Same fallback and plural rules as the web's `t`: this language, then English, then the key itself.
    static func t(_ key: String, _ params: [String: Any] = [:]) -> String {
        var count: Int?
        if let c = params["count"] { count = (c as? Int) ?? (c as? Double).map { Int($0) } ?? (c as? NSNumber)?.intValue }
        guard var s = lookup(key, count: count) else {
            lock.lock()
            let first = warned.insert(key).inserted
            lock.unlock()
            if first { NSLog("i18n: missing key %@", key) }
            return key
        }
        guard s.contains("{"), !params.isEmpty else { return s }
        // One pass, as the web's and Windows' `t`: a value that itself holds "{name}" (a chat title) is never filled again,
        // and a placeholder without a value stays as it is.
        var out = ""
        var i = s.startIndex
        while i < s.endIndex {
            if s[i] == "{", let close = s[s.index(after: i)...].firstIndex(of: "}") {
                let name = String(s[s.index(after: i)..<close])
                if !name.isEmpty, name.allSatisfy({ $0.isLetter || $0.isNumber || $0 == "_" }), let v = params[name] {
                    if name == "count", let n = count {
                        let f = NumberFormatter()
                        f.locale = locale
                        f.numberStyle = .decimal // grouped like Intl.NumberFormat on the web and Windows ("1,234" / "1.234")
                        out += f.string(from: NSNumber(value: n)) ?? String(n)
                    } else {
                        out += "\(v)"
                    }
                    i = s.index(after: close)
                    continue
                }
            }
            out.append(s[i])
            i = s.index(after: i)
        }
        s = out
        return s
    }

    // MARK: the pages

    /// Only touched on the main thread (pages are attached, and the setting changes, from the UI).
    nonisolated(unsafe) private static let pages = NSHashTable<WKWebView>.weakObjects()

    /// `window.__i18n = {setting, lang, languages, en, <lang>}` at document start (English is the fallback, so it always goes).
    static func userScript() -> WKUserScript {
        let l = lang
        var payload: [String: Any] = [
            "setting": setting, "lang": l,
            "languages": languages.map { ["code": $0.code, "name": $0.name] },
            "en": dictionary("en"),
        ]
        if l != "en" { payload[l] = dictionary(l) }
        let json = (try? JSONSerialization.data(withJSONObject: payload, options: [.withoutEscapingSlashes]))
            .flatMap { String(data: $0, encoding: .utf8) } ?? "{}"
        // U+2028/2029 are line breaks in older JS; keep the literal safe.
        let safe = json.replacingOccurrences(of: "\u{2028}", with: "\\u2028").replacingOccurrences(of: "\u{2029}", with: "\\u2029")
        return WKUserScript(source: "\(marker)window.__i18n = \(safe);", injectionTime: .atDocumentStart, forMainFrameOnly: true)
    }

    /// Gives a page the dictionaries before it loads and keeps them current (replaced when the language changes). Call
    /// before the page loads (ThemeStore.attach does for the pages that have a theme).
    static func attach(_ page: WKWebView) {
        install(userScript(), in: page.configuration.userContentController)
        pages.add(page)
    }

    /// Replaces the page's i18n script (pages reload after a crash or ⌘R, and must load with the current language).
    static func install(_ script: WKUserScript, in ucc: WKUserContentController) {
        let others = ucc.userScripts.filter { !$0.source.hasPrefix(marker) }
        ucc.removeAllUserScripts()
        others.forEach(ucc.addUserScript)
        ucc.addUserScript(script)
    }

    /// Every attached page takes the new language's script for its next load.
    private static func reinstall() {
        let script = userScript()
        for page in pages.allObjects { install(script, in: page.configuration.userContentController) }
    }
}
