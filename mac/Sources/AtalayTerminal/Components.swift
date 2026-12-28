import SwiftUI

/// Status light: orange = working, cyan = your turn, red = needs you, grey = ended.
/// A working or waiting light pulses through Core Animation, which runs the pulse without SwiftUI: a SwiftUI animation
/// re-rendered the whole sidebar on every frame of the display, about a quarter of a core even behind other windows.
struct StatusDot: View {
    let status: String?
    var size: CGFloat = 7
    var hollow = false

    var body: some View {
        // The layer is bigger than the light by its glow's room, and takes only the light's place in the row.
        StatusDotLayer(status: status, size: size, hollow: hollow)
            .frame(width: size + 2 * StatusDotLayer.margin, height: size + 2 * StatusDotLayer.margin)
            .padding(-StatusDotLayer.margin)
            // Clicks, hover and the context menu stay the row's, as with the SwiftUI circle the light was.
            .allowsHitTesting(false)
    }
}

/// The light itself, a layer of its own (StatusDot).
struct StatusDotLayer: NSViewRepresentable {
    let status: String?
    let size: CGFloat
    let hollow: Bool
    /// Room for the glow (radius 5) around the light inside the view: a view clips to its bounds (on macOS 13 always,
    /// later after AppKit's first update of its own backing layer), which cut the glow off at the light's edge.
    static let margin: CGFloat = 10

    func makeNSView(context: Context) -> NSView {
        let view = NSView()
        // A shape layer of our own (a layer-hosting view), so a hollow light's ring sits on the circle's edge as
        // SwiftUI's stroke did (a border would sit inside it, a point smaller).
        view.layer = CAShapeLayer()
        view.wantsLayer = true
        return view
    }

    func updateNSView(_ view: NSView, context: Context) {
        guard let layer = view.layer as? CAShapeLayer else { return }
        Self.style(layer, status: status, size: size, hollow: hollow)
    }

    /// The light's colours (the theme's, so set at each update) and its pulse: the glow 1 to 5, and a waiting light's
    /// opacity 0.35 to 1, back and forth.
    static func style(_ layer: CAShapeLayer, status: String?, size: CGFloat, hollow: Bool) {
        let color = NSColor(hex: Theme.statusHex[status ?? ""] ?? Theme.endedHex).cgColor
        let light = CGRect(x: margin, y: margin, width: size, height: size)
        layer.path = Lunizz.square ? CGPath(rect: light, transform: nil) : CGPath(ellipseIn: light, transform: nil)
        layer.fillColor = hollow ? nil : color
        layer.strokeColor = hollow ? color : nil
        layer.lineWidth = 1
        layer.shadowColor = color
        layer.shadowOpacity = hollow || Lunizz.square ? 0 : 0.9
        layer.shadowOffset = .zero
        layer.shadowRadius = 1
        let duration = status == "waiting" ? 0.5 : 0.9
        func pulse(_ key: String, _ keyPath: String, from: CGFloat, to: CGFloat, while on: Bool) {
            guard on else { return layer.removeAnimation(forKey: key) }
            // Kept while it runs at this status's pace: added again at each update, it would restart.
            if (layer.animation(forKey: key) as? CABasicAnimation)?.duration == duration { return }
            let a = CABasicAnimation(keyPath: keyPath)
            a.fromValue = from
            a.toValue = to
            a.duration = duration
            a.autoreverses = true
            a.repeatCount = .infinity
            a.timingFunction = CAMediaTimingFunction(name: .easeInEaseOut)
            layer.add(a, forKey: key)
        }
        pulse("glow", "shadowRadius", from: 1, to: 5, while: status == "busy" || status == "waiting")
        pulse("fade", "opacity", from: 0.35, to: 1, while: status == "waiting")
    }
}

// MARK: - shapes, icons, glows

// The app's rounded shapes, by SwiftUI's own names (a type of this module is found before the imported one), so that a
// theme of square corners (LuNiZz) needs nothing said where they're used. Under every other theme they are SwiftUI's.

struct RoundedRectangle: InsettableShape {
    var cornerRadius: CGFloat
    var style: RoundedCornerStyle = .circular
    private var inset: CGFloat = 0
    private let square = Lunizz.square

    init(cornerRadius: CGFloat, style: RoundedCornerStyle = .circular) {
        self.cornerRadius = cornerRadius
        self.style = style
    }

    func path(in rect: CGRect) -> Path {
        square ? Path(rect.insetBy(dx: inset, dy: inset))
            : SwiftUI.RoundedRectangle(cornerRadius: max(0, cornerRadius - inset), style: style).path(in: rect.insetBy(dx: inset, dy: inset))
    }

    func inset(by amount: CGFloat) -> RoundedRectangle {
        var s = self
        s.inset += amount
        return s
    }
}

struct Capsule: InsettableShape {
    private var inset: CGFloat = 0
    private let square = Lunizz.square

    init() {}

    func path(in rect: CGRect) -> Path {
        let r = rect.insetBy(dx: inset, dy: inset)
        return square ? Path(r) : SwiftUI.Capsule().path(in: r)
    }

    func inset(by amount: CGFloat) -> Capsule {
        var s = self
        s.inset += amount
        return s
    }
}

struct Circle: InsettableShape {
    private var inset: CGFloat = 0
    private let square = Lunizz.square

    init() {}

    func path(in rect: CGRect) -> Path {
        guard square else { return SwiftUI.Circle().path(in: rect.insetBy(dx: inset, dy: inset)) }
        let side = min(rect.width, rect.height)
        return Path(CGRect(x: rect.midX - side / 2, y: rect.midY - side / 2, width: side, height: side).insetBy(dx: inset, dy: inset))
    }

    func inset(by amount: CGFloat) -> Circle {
        var s = self
        s.inset += amount
        return s
    }

    func sizeThatFits(_ proposal: ProposedViewSize) -> CGSize { SwiftUI.Circle().sizeThatFits(proposal) }
}

/// The line round a button: a rounded rectangle (a capsule without a radius); under LuNiZz the two brackets of [ text ],
/// under Marcus7z a whole frame.
struct ButtonFrame: InsettableShape {
    var cornerRadius: CGFloat?
    private var inset: CGFloat = 0
    private let brackets = Lunizz.square, whole = Lunizz.whole

    init(_ cornerRadius: CGFloat? = nil) { self.cornerRadius = cornerRadius }

    func path(in rect: CGRect) -> Path {
        guard brackets else {
            return cornerRadius.map { RoundedRectangle(cornerRadius: $0).inset(by: inset).path(in: rect) } ?? Capsule().inset(by: inset).path(in: rect)
        }
        let r = rect.insetBy(dx: max(inset, 0.5), dy: max(inset, 0.5)), arm = min(4, r.width / 3)
        if whole { return Path(r) }
        var p = Path()
        p.addLines([CGPoint(x: r.minX + arm, y: r.minY), CGPoint(x: r.minX, y: r.minY), CGPoint(x: r.minX, y: r.maxY), CGPoint(x: r.minX + arm, y: r.maxY)])
        p.addLines([CGPoint(x: r.maxX - arm, y: r.minY), CGPoint(x: r.maxX, y: r.minY), CGPoint(x: r.maxX, y: r.maxY), CGPoint(x: r.maxX - arm, y: r.maxY)])
        return p
    }

    func inset(by amount: CGFloat) -> ButtonFrame {
        var s = self
        s.inset += amount
        return s
    }
}

/// An SF Symbol at a size in points; under LuNiZz the same thing drawn in one character cell (LunizzGlyphs).
struct Icon: View {
    let name: String
    let size: CGFloat
    let weight: Font.Weight

    init(_ name: String, _ size: CGFloat, _ weight: Font.Weight = .regular) {
        self.name = name
        self.size = size
        self.weight = weight
    }

    var body: some View {
        if let g = Lunizz.glyph(name) {
            let side = Lunizz.glyphSide(size)
            LunizzGlyph(rows: g).frame(width: side, height: side)
        } else {
            Image(systemName: name).font(.system(size: size, weight: weight))
        }
    }
}

/// A sentence behind its icon.
struct IconLabel: View {
    let text: String
    let icon: String
    let size: CGFloat

    init(_ text: String, _ icon: String, _ size: CGFloat) {
        self.text = text
        self.icon = icon
        self.size = size
    }

    var body: some View {
        Label { Text(text) } icon: { Icon(icon, size) }
    }
}

extension NSImage {
    /// The same for AppKit's own buttons: a template image, so the button's tint colours it.
    @MainActor
    static func icon(_ name: String, _ size: CGFloat, _ weight: NSFont.Weight = .regular, description: String?) -> NSImage? {
        guard let g = Lunizz.glyph(name) else {
            return NSImage(systemSymbolName: name, accessibilityDescription: description)?.withSymbolConfiguration(.init(pointSize: size, weight: weight))
        }
        let side = Lunizz.glyphSide(size)
        let img = NSImage(size: NSSize(width: side, height: side), flipped: true) { r in
            NSColor.black.setFill()
            for cell in Lunizz.cells(g, in: r) { cell.fill() }
            return true
        }
        img.isTemplate = true
        img.accessibilityDescription = description
        return img
    }
}

extension View {
    /// The light round a mark or a word. LuNiZz has none: characters on a plain ground.
    @ViewBuilder
    func glow(color: Color, radius: CGFloat, x: CGFloat = 0, y: CGFloat = 0) -> some View {
        shadow(color: Lunizz.square ? .clear : color, radius: Lunizz.square ? 0 : radius, x: x, y: y)
    }
}
