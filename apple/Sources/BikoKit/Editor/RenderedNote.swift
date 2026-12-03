// A note's text set as the rendered view sets it, read-only and at any size,
// with no note in the engine behind it: a template's preview in folder
// settings (decisions/biko.md §2.4). It's the editor's own text view, Styler
// and layout fragments, so what it shows is what the note will open as.

import AppKit

@MainActor
public final class RenderedNoteView: NSView, @preconcurrency NSTextLayoutManagerDelegate {
    /// Its size against the editor's: 1 is the note's own.
    public let scale: CGFloat
    private let textView = MarkdownTextView.make()
    private let overlay = PeersOverlay()
    private var themeObserver: NSObjectProtocol?

    /// The note's markdown, its title line included.
    public var text = "" {
        didSet {
            guard text != oldValue else { return }
            textView.string = text
            restyle()
        }
    }

    /// Where a caret is drawn, in the accent (UTF-16), as where typing starts.
    public var caret: Int? {
        get { overlay.caret }
        set { overlay.caret = newValue }
    }

    public init(scale: CGFloat = 1) {
        self.scale = scale
        super.init(frame: .zero)
        textView.focusWhenShown = false
        textView.isEditable = false
        textView.isSelectable = false
        textView.isRichText = false
        textView.drawsBackground = false
        textView.textContainerInset = .zero
        textView.isVerticallyResizable = false
        textView.isHorizontallyResizable = false
        textView.textContainer?.widthTracksTextView = false
        textView.textLayoutManager?.delegate = self
        addSubview(textView)
        overlay.textView = textView
        textView.addSubview(overlay)
    }

    required init?(coder: NSCoder) { fatalError("unused") }

    public override var isFlipped: Bool { true }
    public override func hitTest(_ point: NSPoint) -> NSView? { nil }

    /// Restyled in a new theme's colours while it's in a window.
    public override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        if let themeObserver { NotificationCenter.default.removeObserver(themeObserver) }
        themeObserver = nil
        guard window != nil else { return }
        themeObserver = NotificationCenter.default.addObserver(forName: Appearance.didChange, object: nil, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated { self?.restyle() }
        }
        restyle()
    }

    /// How tall the text sets at a width, at this size.
    public func height(forWidth width: CGFloat) -> CGFloat {
        fit(width)
        guard let tlm = textView.textLayoutManager else { return 0 }
        tlm.ensureLayout(for: tlm.documentRange)
        return ceil(tlm.usageBoundsForTextContainer.height * scale)
    }

    public override func layout() {
        super.layout()
        let h = height(forWidth: bounds.width)
        // The container reaches `Console.hang` past the column on both sides,
        // so the text view does too, and the column is this view's width.
        let side = Console.hang * scale
        textView.frame = CGRect(x: -side, y: 0, width: bounds.width + 2 * side, height: max(h, bounds.height))
        textView.bounds = CGRect(origin: .zero, size: CGSize(width: textView.frame.width / scale, height: textView.frame.height / scale))
        overlay.frame = textView.bounds
    }

    private func fit(_ width: CGFloat) {
        let w = max(0, width) / scale + 2 * Console.hang
        guard let container = textView.textContainer, container.size.width != w else { return }
        container.size = NSSize(width: w, height: .greatestFiniteMagnitude)
        // A table's grid is measured at the column's width.
        if text.contains("|") { restyle() }
    }

    /// No selection, so every marker is hidden, as on a page being read.
    private func restyle() {
        guard let storage = textView.textStorage else { return }
        let text = storage.string
        Styler.style(text: text as NSString, spans: Styler.spans(text), selection: [], mode: .rendered, tableWidth: textView.tableWidth).apply(to: storage)
        overlay.needsDisplay = true
        textView.needsDisplay = true
        needsLayout = true
    }

    public func textLayoutManager(_ m: NSTextLayoutManager, textLayoutFragmentFor location: NSTextLocation, in element: NSTextElement) -> NSTextLayoutFragment {
        if let p = element as? NSTextParagraph, p.attributedString.length > 0,
           let info = p.attributedString.attribute(.bikoBlock, at: 0, effectiveRange: nil) as? BlockInfo {
            // Images aren't fetched: a template's show as their placeholder.
            return BlockFragment(textElement: element, range: element.elementRange, info: info) { nil }
        }
        return NSTextLayoutFragment(textElement: element, range: element.elementRange)
    }
}
