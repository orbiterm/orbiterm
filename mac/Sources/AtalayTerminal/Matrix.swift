import AppKit
import CoreText
import QuartzCore

/// MATRIX (themes.json) in the chat windows, which are native here rather than a page: the part of what
/// windows/pages/matrix.css gives the Windows app's chat windows. Its terminal font, and falling digits in a margin
/// either side of the terminals. Nothing here shows under any other theme.
enum Matrix {
    static let id = "matrix"
    static var on: Bool { ThemeStore.shared.current.id == id }

    /// The room beside the terminals for the digits.
    static let margin: CGFloat = 40

    /// JetBrains Mono (web/themes/fonts, SIL Open Font License), read from its file and not registered: the other themes
    /// and the font list in Settings don't see it.
    private static let descriptor: CTFontDescriptor? = {
        let url = RadarView.webDirectory().appendingPathComponent("themes/fonts/JetBrainsMono-Medium.ttf")
        return (CTFontManagerCreateFontDescriptorsFromURL(url as CFURL) as? [CTFontDescriptor])?.first
    }()

    /// The terminals' font while the theme is on, nil otherwise.
    static func font(_ size: CGFloat) -> NSFont? {
        guard on, let descriptor else { return nil }
        return CTFontCreateWithFontDescriptor(descriptor, size, nil) as NSFont
    }
}

/// The falling digits. Each column is a still text layer behind a moving mask, so Core Animation does all the moving: a
/// chat window has no per-frame work on the main thread.
final class MatrixRainView: NSView {
    private static let glyphs = Array("0123456789ABCDEF<>/{}[]=+*#$;:")
    private static let cell: CGFloat = 14
    private var laidOut = NSSize.zero

    override init(frame: NSRect) {
        super.init(frame: frame)
        wantsLayer = true
        layer?.masksToBounds = true
        isHidden = true
    }

    required init?(coder: NSCoder) { fatalError("not used") }

    /// Clicks go to what is behind it.
    override func hitTest(_ point: NSPoint) -> NSView? { nil }

    /// Shown with the theme, and emptied without it.
    func sync() {
        isHidden = !Matrix.on
        laidOut = .zero
        if Matrix.on { needsLayout = true } else { layer?.sublayers = nil }
    }

    override func layout() {
        super.layout()
        guard Matrix.on, bounds.size != laidOut, bounds.width > 0, bounds.height > 0 else { return }
        laidOut = bounds.size
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        layer?.sublayers = nil
        for i in 0..<2 {
            let x = 8 + CGFloat(i) * Self.cell
            addColumn(at: x)
            addColumn(at: bounds.width - x - Self.cell)
        }
        CATransaction.commit()
    }

    private func addColumn(at x: CGFloat) {
        let h = bounds.height, rows = Int((h / Self.cell).rounded(.up))
        let style = NSMutableParagraphStyle()
        style.minimumLineHeight = Self.cell
        style.maximumLineHeight = Self.cell
        let text = (0..<rows).map { _ in String(Self.glyphs.randomElement() ?? "0") }.joined(separator: "\n")
        let font = Matrix.font(12) ?? Theme.mono(12)
        let tail = Self.cell * CGFloat(Int.random(in: 8...27))
        let seconds = Double(h + tail) / Double.random(in: 55...170)
        let started = Double.random(in: 0..<seconds)
        // The tail fades upwards; the digit at its foot is nearly white.
        for (color, length, lead) in [(NSColor(hex: 0x00FF41), tail, tail / 2), (NSColor(hex: 0xEAFFF0), Self.cell, Self.cell / 2)] {
            let column = CATextLayer()
            column.frame = CGRect(x: x, y: 0, width: Self.cell, height: h)
            column.contentsScale = window?.backingScaleFactor ?? 2
            column.string = NSAttributedString(string: text, attributes: [.font: font, .foregroundColor: color, .paragraphStyle: style])
            let mask = CAGradientLayer()
            mask.colors = length == tail ? [NSColor.black.cgColor, NSColor.clear.cgColor] : [NSColor.black.cgColor, NSColor.black.cgColor]
            mask.startPoint = CGPoint(x: 0.5, y: 0)
            mask.endPoint = CGPoint(x: 0.5, y: 1)
            mask.bounds = CGRect(x: 0, y: 0, width: Self.cell, height: length)
            // `lead` keeps both masks' feet on the same line.
            let from = h + lead, to = lead - tail
            mask.position = CGPoint(x: Self.cell / 2, y: from + (to - from) * CGFloat(started / seconds))
            column.mask = mask
            layer?.addSublayer(column)
            if NSWorkspace.shared.accessibilityDisplayShouldReduceMotion { continue }
            let fall = CABasicAnimation(keyPath: "position.y")
            fall.fromValue = from
            fall.toValue = to
            fall.duration = seconds
            fall.timeOffset = started
            fall.repeatCount = .infinity
            fall.isRemovedOnCompletion = false
            mask.add(fall, forKey: "fall")
        }
    }
}
