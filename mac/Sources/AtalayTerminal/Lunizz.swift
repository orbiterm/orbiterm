import AppKit
import SwiftUI

/// LuNiZz (themes.json) in the chat windows, which are native here rather than a page: what web/themes/lunizz.css gives
/// the dashboard (and windows/pages/lunizz.css the Windows app's chat windows). Frames of thin lines instead of glowing
/// boxes, square corners, a double line between two terminals, bars solid where they're full and dotted where they
/// aren't. Nothing here shows under any other theme.
@MainActor
enum Lunizz {
    nonisolated static let id = "lunizz"
    static var on: Bool { ThemeStore.shared.current.id == id }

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

    /// The line between two terminals: across, one; up and down, two side by side, drawn like stacked │ characters.
    static func divide(_ gap: NSRect, vertical: Bool) {
        rule.setFill()
        guard vertical else {
            NSRect(x: gap.minX, y: gap.midY - 0.5, width: gap.width, height: 1).fill()
            return
        }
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

    var body: some View {
        Canvas { ctx, size in
            let color = Color(nsColor: Lunizz.fill(frac))
            let full = (size.width * frac).rounded()
            ctx.fill(Path(CGRect(x: 0, y: 0, width: full, height: size.height)), with: .color(color))
            var rest = Path()
            rest.addRects(Lunizz.dots(in: CGRect(x: full, y: 0, width: size.width - full, height: size.height)))
            ctx.fill(rest, with: .color(color.opacity(0.6)))
        }
    }
}
