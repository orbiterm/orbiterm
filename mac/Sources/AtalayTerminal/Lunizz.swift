import AppKit
import SwiftUI

/// LuNiZz (themes.json) in the chat windows, which are native here rather than a page: what web/themes/lunizz.css gives
/// the dashboard (and windows/pages/lunizz.css the Windows app's chat windows). Frames of thin lines instead of glowing
/// boxes, square corners, a double line between two terminals, bars solid where they're full and dotted where they
/// aren't. Marcus7z, a trading desk of a game, builds on the same places with a look of its own: whole frames for the
/// brackets, what is picked or on filled, a chat's letter in a filled square, rails with checkpoints for bars, charts in
/// dots, icons in lines (Marcus7zGlyphs). Nothing here shows under any other theme.
@MainActor
enum Lunizz {
    nonisolated static let id = "lunizz", gameId = "marcus7z"
    nonisolated static func has(_ theme: String) -> Bool { theme == id || theme == gameId }
    static var on: Bool { has(ThemeStore.shared.current.id) }
    /// Marcus7z.
    static var game: Bool { ThemeStore.shared.current.id == gameId }
    /// The same two, for shapes: they are made and drawn off the main thread too. ThemeStore keeps them.
    nonisolated(unsafe) static var square = false, whole = false

    /// What the pointer is on and what is picked: LuNiZz's amber, Marcus7z's magenta (the pages' --lz-on).
    static var pick: NSColor { ThemeStore.shared.color(game ? "--magenta" : "--amber") }
    static var cPick: Color { ThemeStore.shared.swiftUI(game ? "--magenta" : "--amber") }

    /// The frames' lines (the pages' --line).
    static var rule: NSColor { ThemeStore.shared.color("--rule", alpha: 0.6) }
    static var ruleSoft: NSColor { ThemeStore.shared.color("--rule", alpha: 0.24) }
    static var cRule: Color { ThemeStore.shared.swiftUI("--rule", opacity: 0.6) }
    static var cRuleSoft: Color { ThemeStore.shared.swiftUI("--rule", opacity: 0.24) }

    /// A context bar's colour, as the dashboard's cards have it (app.js): from half full amber, from 80% red.
    static func fill(_ frac: Double) -> NSColor {
        ThemeStore.shared.color(frac < 0.5 ? "--accent" : frac < 0.8 ? "--amber" : "--red")
    }

    /// The bar's empty part: every second point of `r`, a terminal's ▒.
    static let restAlpha = 0.6
    static func dots(in r: CGRect) -> [CGRect] {
        var out: [CGRect] = []
        for row in 0..<max(0, Int(r.height)) {
            var x = r.minX + CGFloat(row % 2)
            while x < r.maxX {
                out.append(CGRect(x: x, y: r.minY + CGFloat(row), width: min(1, r.maxX - x), height: 1))
                x += 2
            }
        }
        return out
    }

    /// Marcus7z's bar: a rail with checkpoints on it, `lit` up to `frac` of it and `rest` after.
    static func rail(in r: CGRect, frac: Double) -> (lit: [CGRect], rest: [CGRect]) {
        let s = min(r.height, 7).rounded(.down), y = r.minY + ((r.height - s) / 2).rounded(), n = r.width >= 90 ? 10 : r.width >= 60 ? 6 : 4
        let line = CGRect(x: r.minX, y: y + ((s - 1) / 2).rounded(.down), width: r.width, height: 1)
        let all = [line] + (0...n).map { CGRect(x: r.minX + ((r.width - s) * CGFloat($0) / CGFloat(n)).rounded(), y: y, width: s, height: s) }
        let at = r.minX + (r.width * min(1, max(0, frac))).rounded()
        return (all.compactMap { $0.minX < at ? CGRect(x: $0.minX, y: $0.minY, width: min($0.maxX, at) - $0.minX, height: $0.height) : nil },
                all.compactMap { $0.maxX > at ? CGRect(x: max($0.minX, at), y: $0.minY, width: $0.maxX - max($0.minX, at), height: $0.height) : nil })
    }

    /// The rail's rest (the pages' `.bar > i::after`).
    static var railRest: NSColor { ThemeStore.shared.color("--rule", alpha: 0.4) }

    /// The line between two terminals: across, one; up and down, two side by side, drawn like stacked │ characters.
    static func divide(_ gap: NSRect, vertical: Bool) {
        rule.setFill()
        guard vertical else {
            NSRect(x: gap.minX, y: gap.midY - 0.5, width: gap.width, height: 1).fill()
            return
        }
        if game { return NSRect(x: gap.midX - 0.5, y: gap.minY, width: 1, height: gap.height).fill() }
        for x in [gap.minX, gap.maxX - 1] {
            var y = gap.minY
            while y < gap.maxY {
                NSRect(x: x, y: y, width: 1, height: min(16, gap.maxY - y)).fill()
                y += 18
            }
        }
    }
}

/// A chat window's title row: no light and no grid behind it, a line under it.
struct LunizzBackdrop: View {
    var body: some View {
        Canvas { ctx, size in
            ctx.fill(Path(CGRect(x: 0, y: 31, width: size.width, height: 1)), with: .color(Lunizz.cRuleSoft))
        }
    }
}

/// The header's context bar.
struct LunizzBar: View {
    let frac: Double
    /// The context's own colours when none is given.
    var color: Color? = nil

    var body: some View {
        Canvas { ctx, size in
            let color = color ?? Color(nsColor: Lunizz.fill(frac))
            if Lunizz.game {
                let rail = Lunizz.rail(in: CGRect(origin: .zero, size: size), frac: frac)
                var lit = Path(), rest = Path()
                lit.addRects(rail.lit)
                rest.addRects(rail.rest)
                ctx.fill(rest, with: .color(Color(nsColor: Lunizz.railRest)))
                ctx.fill(lit, with: .color(color))
                return
            }
            let full = (size.width * frac).rounded()
            ctx.fill(Path(CGRect(x: 0, y: 0, width: full, height: size.height)), with: .color(color))
            var rest = Path()
            rest.addRects(Lunizz.dots(in: CGRect(x: full, y: 0, width: size.width - full, height: size.height)))
            ctx.fill(rest, with: .color(color.opacity(Lunizz.restAlpha)))
        }
    }
}

// MARK: - the icons

extension Lunizz {
    /// The app's SF Symbols by the character that stands for each (scripts/lunizz/glyphs.txt). A name without one keeps its symbol.
    private static let names: [String: String] = [
        "apple.terminal": "terminal", "arrow.clockwise": "sync", "arrow.counterclockwise": "discard", "arrow.triangle.2.circlepath": "sync",
        "arrow.triangle.branch": "branch", "arrow.triangle.merge": "branch", "arrow.triangle.pull": "branch", "arrow.up.forward.square": "out",
        "arrow.uturn.backward": "discard", "checkmark": "check", "checkmark.circle": "check", "checkmark.circle.fill": "check", "checkmark.shield": "shield",
        "chevron.down": "chev-d", "chevron.left": "chev-l", "chevron.left.2": "back", "chevron.right.2": "forward", "chevron.up": "chev-u",
        "clock": "clock", "clock.arrow.circlepath": "clock", "envelope": "mail", "crown": "crown", "doc": "files", "doc.badge.ellipsis": "files", "doc.badge.gearshape": "gear",
        "doc.badge.plus": "files", "doc.on.doc": "copy", "doc.text": "note", "ellipsis": "ellipsis", "exclamationmark.circle": "error",
        "exclamationmark.shield": "shield", "exclamationmark.triangle": "warn", "exclamationmark.triangle.fill": "warn", "eye": "eye", "eye.slash": "eye-off",
        "folder": "folder", "gauge.with.dots.needle.0percent": "clock", "hand.point.right": "arrow-r", "hexagon": "hex", "info.circle": "info", "key": "key",
        "link": "link", "list.bullet": "collapse", "lock": "lock", "lock.fill": "lock", "magnifyingglass": "search", "pause.fill": "pause",
        "person": "person", "person.2.fill": "people", "person.badge.minus": "person", "person.badge.plus": "person-plus", "person.crop.circle.badge.xmark": "ban",
        "personalhotspot.slash": "ban", "pin": "pin", "pin.fill": "pin-on", "play.fill": "play", "plus": "plus", "power": "power",
        "rectangle.portrait.and.arrow.right": "sign-out", "star": "star-o", "star.fill": "star", "stop.circle": "ban", "terminal": "terminal",
        "trash": "trash", "wifi.slash": "ban", "xmark": "x",
    ]

    /// A symbol's blocks, a row each from the top, a bit a block: 8 x 8, Marcus7z's 16 x 16; nil under any other theme.
    static func glyph(_ symbol: String) -> [UInt16]? {
        guard on, let name = names[symbol] else { return nil }
        if game { return Marcus7zGlyphs.rows[name] }
        return LunizzGlyphs.rows[name].map { bits in (0..<8).map { UInt16(bits >> UInt64(56 - $0 * 8) & 0xff) } }
    }

    /// A symbol's size in points as a character's: whole points a cell, or a half (12 pt), which a Retina screen draws sharp.
    static func glyphSide(_ size: CGFloat) -> CGFloat {
        if game { return size < 9 ? 8 : max(16, (size / 16).rounded() * 16) }
        return size < 10.5 ? 8 : size < 14 ? 12 : (size / 8).rounded() * 8
    }

    nonisolated static func cells(_ rows: [UInt16], in r: CGRect) -> [CGRect] {
        let n = rows.count, u = min(r.width, r.height) / CGFloat(n)
        var out: [CGRect] = []
        for y in 0..<n {
            for x in 0..<n where rows[y] >> UInt16(n - 1 - x) & 1 == 1 {
                out.append(CGRect(x: r.minX + CGFloat(x) * u, y: r.minY + CGFloat(y) * u, width: u, height: u))
            }
        }
        return out
    }
}

struct LunizzGlyph: Shape {
    let rows: [UInt16]

    func path(in r: CGRect) -> Path {
        var p = Path()
        p.addRects(Lunizz.cells(rows, in: r))
        return p
    }
}
