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
    /// Where the bubble grows from, in its own coordinates: the point on its
    /// edge nearest the link.
    private var origin = CGPoint.zero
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
        // The tint flashes as the press lands, then settles.
        glow.alphaValue = PeekGlow.rest
        let flash = CAKeyframeAnimation(keyPath: "opacity")
        flash.values = [0, 1, PeekGlow.rest]
        flash.keyTimes = [0, 0.2, 1]
        flash.timingFunctions = [CAMediaTimingFunction(name: .easeOut), CAMediaTimingFunction(name: .easeInEaseOut)]
        flash.duration = 0.45
        glow.layer?.add(flash, forKey: "flash")
        bubble.layer?.add(Self.fadeIn(after: 0), forKey: "fade")
        if !Console.reduceMotion {
            // It pops out of the link, and its arrow follows a beat behind.
            let pop = Self.spring("transform")
            pop.fromValue = Self.transform(bubble, scale: 0.86, about: origin, down: below ? -6 : 6)
            pop.toValue = CATransform3DIdentity
            bubble.layer?.add(pop, forKey: "pop")
            if let arrow = bubble.arrow.layer {
                let nudge = Self.spring("transform")
                nudge.fromValue = CATransform3DMakeTranslation(-3, (arrow.superlayer?.isGeometryFlipped ?? true) ? 3 : -3, 0)
                nudge.toValue = CATransform3DIdentity
                nudge.beginTime = CACurrentMediaTime() + 0.07
                nudge.fillMode = .backwards
                arrow.add(nudge, forKey: "nudge")
                arrow.add(Self.fadeIn(after: 0.07), forKey: "fade")
            }
        }
        timer = Timer.scheduledTimer(withTimeInterval: 1, repeats: false) { [weak self] _ in
            MainActor.assumeIsolated {
                guard let self else { return }
                self.lingered = true
                if !self.hovering { self.dismiss() }
            }
        }
    }

    /// Whether the bubble is under a point in the text view.
    func covers(_ point: NSPoint) -> Bool {
        bubble.superview != nil && bubble.frame.contains(point)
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
        if !Console.reduceMotion, let layer = bubble.layer {
            let shrink = CABasicAnimation(keyPath: "transform")
            shrink.fromValue = layer.presentation()?.transform ?? CATransform3DIdentity
            shrink.toValue = Self.transform(bubble, scale: 0.96, about: origin, down: 0)
            shrink.duration = 0.12
            shrink.timingFunction = CAMediaTimingFunction(name: .easeIn)
            shrink.fillMode = .forwards
            shrink.isRemovedOnCompletion = false
            layer.add(shrink, forKey: "pop")
        }
        NSAnimationContext.runAnimationGroup({ ctx in
            ctx.duration = 0.12
            ctx.timingFunction = CAMediaTimingFunction(name: .easeIn)
            glow.animator().alphaValue = 0
            bubble.animator().alphaValue = 0
        }, completionHandler: {
            MainActor.assumeIsolated {
                self.glow.removeFromSuperview()
                self.bubble.removeFromSuperview()
            }
        })
    }

    /// The bubble's spring. The web's peek-pop curve is sampled from it.
    private static func spring(_ keyPath: String) -> CASpringAnimation {
        let a = CASpringAnimation(keyPath: keyPath)
        a.mass = 1
        a.stiffness = 380
        a.damping = 22
        a.duration = a.settlingDuration
        return a
    }

    private static func fadeIn(after delay: CFTimeInterval) -> CABasicAnimation {
        let a = CABasicAnimation(keyPath: "opacity")
        a.fromValue = 0
        a.duration = 0.09
        a.timingFunction = CAMediaTimingFunction(name: .easeOut)
        a.beginTime = delay > 0 ? CACurrentMediaTime() + delay : 0
        a.fillMode = .backwards
        return a
    }

    /// A view's layer scaled by `s` about `o` and moved down by `dy`, both in
    /// the view's own flipped coordinates.
    private static func transform(_ view: NSView, scale s: CGFloat, about o: CGPoint, down dy: CGFloat) -> CATransform3D {
        guard let layer = view.layer else { return CATransform3DIdentity }
        let size = view.bounds.size
        let flipped = layer.superlayer?.isGeometryFlipped ?? true
        let ax = o.x - layer.anchorPoint.x * size.width
        let ay = (flipped ? o.y : size.height - o.y) - layer.anchorPoint.y * size.height
        let t = CATransform3DMakeTranslation(ax * (1 - s), ay * (1 - s) + (flipped ? dy : -dy), 0)
        return CATransform3DScale(t, s, s, 1)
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
        let inset = tv.textContainerOrigin
        var rects: [CGRect] = []
        tlm.enumerateTextSegments(in: range, type: .standard, options: []) { _, r, _, _ in
            if r.width > 0 { rects.append(r.offsetBy(dx: inset.x, dy: inset.y)) }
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
        origin = CGPoint(x: min(max(line.midX - bubble.frame.minX, 12), size.width - 12), y: below ? 0 : size.height)
    }
}

/// The tint behind a peeked link, a rounded rect on each line it's drawn on.
final class PeekGlow: NSView {
    /// Drawn at the flash's strength; at rest it's 10% accent.
    static let rest: CGFloat = 0.42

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
        Console.token("accent", alpha: 0.24).setFill()
        for r in rects {
            NSBezierPath(roundedRect: r.offsetBy(dx: -frame.minX, dy: -frame.minY), xRadius: 6, yRadius: 6).fill()
        }
    }
}

/// Where a peeked link goes.
final class PeekBubble: NSView {
    let arrow = PeekArrow()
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
        let s = NSAttributedString(string: label, attributes: [
            .font: Console.sans(12.5, weight: 500), .foregroundColor: Console.page, .paragraphStyle: para,
        ])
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
        arrow.frame = CGRect(x: Self.pad.left, y: Self.pad.top + (Self.line - Self.icon) / 2, width: Self.icon, height: Self.icon)
        addSubview(arrow)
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

/// The bubble's ↗, a view of its own so it can move on its own.
final class PeekArrow: NSView {
    override init(frame: NSRect) {
        super.init(frame: frame)
        wantsLayer = true
    }

    required init?(coder: NSCoder) { fatalError("unused") }

    override var isFlipped: Bool { true }
    override func hitTest(_ point: NSPoint) -> NSView? { nil }

    override func draw(_ dirtyRect: NSRect) {
        let s = bounds.width / 12
        let arrow = NSBezierPath()
        arrow.move(to: CGPoint(x: 3.5 * s, y: 8.5 * s))
        arrow.line(to: CGPoint(x: 8.5 * s, y: 3.5 * s))
        arrow.move(to: CGPoint(x: 4.5 * s, y: 3.5 * s))
        arrow.line(to: CGPoint(x: 8.5 * s, y: 3.5 * s))
        arrow.line(to: CGPoint(x: 8.5 * s, y: 7.5 * s))
        arrow.lineWidth = 1.6 * s
        arrow.lineCapStyle = .round
        arrow.lineJoinStyle = .round
        Console.page.setStroke()
        arrow.stroke()
    }
}
