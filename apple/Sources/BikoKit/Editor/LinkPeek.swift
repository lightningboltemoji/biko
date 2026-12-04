import AppKit

/// A link as the editor shows it: where it goes, and the text it's drawn on
/// (UTF-16).
struct TextLink: Equatable {
    var url: String
    var range: NSRange
}

/// What one click on a link shows instead of opening it: a tint on the link
/// and a bubble saying where it goes, either of which opens it on a click.
@MainActor
final class LinkPeek {
    private(set) var link: TextLink
    /// Where the click was, in the text view.
    let point: NSPoint
    private weak var textView: MarkdownTextView?
    private let glow = PeekGlow()
    private let bubble: PeekBubble
    private var below = true
    private var lingered = false
    private var hovering = false
    private var timer: Timer?

    init(link: TextLink, label: String, at point: NSPoint, in textView: MarkdownTextView) {
        self.link = link
        self.point = point
        self.textView = textView
        bubble = PeekBubble(label: label)
        bubble.onHover = { [weak self] in self?.hover($0) }
        bubble.onClick = { [weak self] in self?.open() }
    }

    /// How a bubble names an address: without the https:// or mailto: in
    /// front. http:// stays, as a warning.
    static func label(for url: String) -> String {
        var s = url
        if let p = ["https://", "mailto:"].first(where: { s.lowercased().hasPrefix($0) }) { s.removeFirst(p.count) }
        if s.hasSuffix("/") { s.removeLast() }
        return s
    }

    func show() {
        guard let tv = textView else { return }
        tv.addSubview(glow)
        tv.addSubview(bubble)
        place()
        let end = bubble.frame.origin
        glow.alphaValue = 0
        bubble.alphaValue = 0
        if !Console.reduceMotion { bubble.setFrameOrigin(NSPoint(x: end.x, y: end.y + (below ? -4 : 4))) }
        NSAnimationContext.runAnimationGroup { ctx in
            ctx.duration = 0.14
            ctx.timingFunction = CAMediaTimingFunction(name: .easeOut)
            glow.animator().alphaValue = 1
            bubble.animator().alphaValue = 1
            bubble.animator().setFrameOrigin(end)
        }
        timer = Timer.scheduledTimer(withTimeInterval: 1, repeats: false) { [weak self] _ in
            MainActor.assumeIsolated {
                guard let self else { return }
                self.lingered = true
                if !self.hovering { self.dismiss() }
            }
        }
    }

    private func hover(_ on: Bool) {
        hovering = on
        if !on, lingered { dismiss() }
    }

    func open() {
        dismiss()
        textView?.controller?.openLink(link.url)
    }

    func dismiss() {
        timer?.invalidate()
        if textView?.peek === self { textView?.peek = nil }
        NSAnimationContext.runAnimationGroup({ ctx in
            ctx.duration = 0.15
            glow.animator().alphaValue = 0
            bubble.animator().alphaValue = 0
        }, completionHandler: {
            MainActor.assumeIsolated {
                self.glow.removeFromSuperview()
                self.bubble.removeFromSuperview()
            }
        })
    }

    /// Follows the link through an edit about to replace `range` with
    /// `inserting` characters; one that touches the link dismisses the peek.
    func textWillChange(_ range: NSRange, inserting: Int) {
        if range.location > NSMaxRange(link.range) { return }
        if NSMaxRange(range) < link.range.location {
            link.range.location += inserting - range.length
        } else {
            dismiss()
        }
    }

    /// Lays both out on the link where it's drawn now: a reveal moves it, and
    /// so does a change in width.
    func place() {
        guard let tv = textView, let tlm = tv.textLayoutManager, let tcm = tlm.textContentManager,
              NSMaxRange(link.range) <= (tv.string as NSString).length,
              let a = tcm.location(tcm.documentRange.location, offsetBy: link.range.location),
              let b = tcm.location(a, offsetBy: link.range.length),
              let range = NSTextRange(location: a, end: b) else { return }
        let origin = tv.textContainerOrigin
        var rects: [CGRect] = []
        tlm.enumerateTextSegments(in: range, type: .standard, options: []) { _, r, _, _ in
            if r.width > 0 { rects.append(r.offsetBy(dx: origin.x, dy: origin.y)) }
            return true
        }
        guard let first = rects.first else { return }
        glow.rects = rects.map { $0.insetBy(dx: -5, dy: 1) }
        // Under the line that was clicked, when the link wraps.
        let line = rects.first { $0.minY <= point.y && point.y < $0.maxY }
            ?? rects.min { abs($0.midY - point.y) < abs($1.midY - point.y) } ?? first
        let size = bubble.fittingSize
        let visible = tv.visibleRect
        let x = min(max(line.midX - size.width / 2, visible.minX + 8), visible.maxX - 8 - size.width)
        var y = line.maxY + 2
        below = y + size.height <= visible.maxY - 8 || line.minY - 2 - size.height < visible.minY + 8
        if !below { y = line.minY - 2 - size.height }
        bubble.frame = CGRect(x: x, y: y, width: size.width, height: size.height).integral
    }
}

/// The tint behind a peeked link, a rounded rect on each line it's drawn on.
final class PeekGlow: NSView {
    var rects: [CGRect] = [] {
        didSet {
            frame = rects.reduce(CGRect.null) { $0.union($1) }
            needsDisplay = true
        }
    }

    override init(frame: NSRect) {
        super.init(frame: frame)
        wantsLayer = true
    }

    required init?(coder: NSCoder) { fatalError("unused") }

    override var isFlipped: Bool { true }
    override func hitTest(_ point: NSPoint) -> NSView? { nil }

    override func draw(_ dirtyRect: NSRect) {
        Console.token("accent", alpha: 0.1).setFill()
        for r in rects {
            NSBezierPath(roundedRect: r.offsetBy(dx: -frame.minX, dy: -frame.minY), xRadius: 6, yRadius: 6).fill()
        }
    }
}

/// Where a peeked link goes, and that a click opens it.
final class PeekBubble: NSView {
    var onHover: ((Bool) -> Void)?
    var onClick: (() -> Void)?
    private let text: NSAttributedString
    private let textSize: CGSize
    private static let pad = NSEdgeInsets(top: 5, left: 10, bottom: 6, right: 11)
    private static let line: CGFloat = 18
    private static let icon: CGFloat = 11
    private static let iconGap: CGFloat = 6

    init(label: String) {
        let para = NSMutableParagraphStyle()
        para.minimumLineHeight = Self.line
        para.maximumLineHeight = Self.line
        para.lineBreakMode = .byWordWrapping
        let s = NSMutableAttributedString(string: label, attributes: [
            .font: Console.sans(12.5, weight: 500), .foregroundColor: Console.page, .paragraphStyle: para,
        ])
        // The address wraps, but never inside "click again".
        s.append(NSAttributedString(string: "\u{2002}click\u{00A0}again", attributes: [
            .font: Console.sans(12.5), .foregroundColor: Console.page.blended(withFraction: 0.26, of: Console.ink) ?? Console.page,
            .paragraphStyle: para,
        ]))
        text = s
        let maxWidth = 420 - Self.pad.left - Self.pad.right - Self.icon - Self.iconGap
        let fit = s.boundingRect(with: CGSize(width: maxWidth, height: .greatestFiniteMagnitude), options: [.usesLineFragmentOrigin])
        textSize = CGSize(width: ceil(fit.width), height: min(ceil(fit.height), 3 * Self.line))
        super.init(frame: .zero)
        wantsLayer = true
        layer?.shadowColor = NSColor.black.cgColor
        layer?.shadowOpacity = Console.dark ? 0.4 : 0.18
        layer?.shadowRadius = 9
        layer?.shadowOffset = CGSize(width: 0, height: -5)
        setAccessibilityElement(true)
        setAccessibilityRole(.button)
        setAccessibilityLabel("Open \(label)")
    }

    required init?(coder: NSCoder) { fatalError("unused") }

    override var isFlipped: Bool { true }

    override var fittingSize: NSSize {
        NSSize(width: Self.pad.left + Self.icon + Self.iconGap + textSize.width + Self.pad.right,
               height: Self.pad.top + textSize.height + Self.pad.bottom)
    }

    override func layout() {
        super.layout()
        layer?.shadowPath = CGPath(roundedRect: bounds, cornerWidth: 8, cornerHeight: 8, transform: nil)
    }

    override func draw(_ dirtyRect: NSRect) {
        Console.ink.setFill()
        NSBezierPath(roundedRect: bounds, xRadius: 8, yRadius: 8).fill()
        // ↗, on the first line.
        let s = Self.icon / 12
        let o = CGPoint(x: Self.pad.left, y: Self.pad.top + (Self.line - Self.icon) / 2)
        let arrow = NSBezierPath()
        arrow.move(to: CGPoint(x: o.x + 3.5 * s, y: o.y + 8.5 * s))
        arrow.line(to: CGPoint(x: o.x + 8.5 * s, y: o.y + 3.5 * s))
        arrow.move(to: CGPoint(x: o.x + 4.5 * s, y: o.y + 3.5 * s))
        arrow.line(to: CGPoint(x: o.x + 8.5 * s, y: o.y + 3.5 * s))
        arrow.line(to: CGPoint(x: o.x + 8.5 * s, y: o.y + 7.5 * s))
        arrow.lineWidth = 1.6 * s
        arrow.lineCapStyle = .round
        arrow.lineJoinStyle = .round
        Console.page.setStroke()
        arrow.stroke()
        let box = CGRect(x: Self.pad.left + Self.icon + Self.iconGap, y: Self.pad.top, width: textSize.width, height: textSize.height)
        text.draw(with: box, options: [.usesLineFragmentOrigin, .truncatesLastVisibleLine])
    }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        for t in trackingAreas { removeTrackingArea(t) }
        addTrackingArea(NSTrackingArea(rect: .zero, options: [.mouseEnteredAndExited, .cursorUpdate, .activeAlways, .inVisibleRect], owner: self))
    }

    override func mouseEntered(with event: NSEvent) { onHover?(true) }
    override func mouseExited(with event: NSEvent) { onHover?(false) }
    override func cursorUpdate(with event: NSEvent) { NSCursor.pointingHand.set() }
    override func mouseDown(with event: NSEvent) { onClick?() }
    override func accessibilityPerformPress() -> Bool {
        onClick?()
        return true
    }
}
