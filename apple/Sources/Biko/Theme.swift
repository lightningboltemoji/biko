// Console in SwiftUI (.agents/docs/decisions/biko.md §2.1): the tokens as
// Colors and Fonts, the controls the design repeats (bordered and primary
// buttons, quiet icon buttons, mono labels, fields, popover cards), and window
// plumbing.

import AppKit
import BikoCore
import BikoKit
import SwiftUI

extension Color {
    /// A colour of the theme on screen (BikoKit/Theme.swift). A view that reads
    /// one redraws when the theme changes, and eases into it when the change
    /// is animated.
    static func token(_ name: String, opacity: Double = 1) -> Color {
        rgb(Appearance.shared.tokens[name], opacity: opacity)
    }

    private static func rgb(_ c: ThemeRGB, opacity: Double = 1) -> Color {
        Color(.sRGB, red: c.r / 255, green: c.g / 255, blue: c.b / 255, opacity: opacity)
    }

    static var page: Color { token("page") }
    static var well: Color { token("well") }
    static var wash: Color { token("wash") }
    static var pop: Color { token("pop") }
    static var raise: Color { token("raise") }
    static var track: Color { token("track") }
    static var press: Color { token("press") }
    static var menuGround: Color { token("menu") }
    static var hover: Color { token("hover") }
    static var selectedRow: Color { token("sel") }
    static var chrome: Color { token("chrome") }
    static var rule: Color { token("rule") }
    static var control: Color { token("ctl") }
    static var menuLine: Color { token("menu-line") }
    static var controlHover: Color { token("ctl-hover") }
    static var head: Color { token("head") }
    static var ink: Color { token("ink") }
    static var bodyInk: Color { token("body") }
    static var ink2: Color { token("ink2") }
    static var muted: Color { token("muted") }
    static var faint: Color { token("faint") }
    static var separatorInk: Color { token("sep") }
    static var accent: Color { token("accent") }
    static var accentTint: Color { token("accent", opacity: 0.12) }
    static var accentHover: Color { token("accent-hover") }
    static var ok: Color { token("ok") }
    static var danger: Color { token("danger") }
    /// Behind a dialog or palette.
    static var scrim: Color { Color(nsColor: Console.scrim) }

    /// The colour an account wears; you are the accent.
    static func person(_ account: String?, me: String?) -> Color {
        guard let account else { return .muted }
        if let me, account == me { return .accent }
        let people = Appearance.shared.tokens.people
        return rgb(people[Int(personColor(accountId: account)) % people.count])
    }
}

extension Font {
    static func sans(_ size: CGFloat, weight: CGFloat = 400) -> Font { Font(Console.sans(size, weight: weight)) }
    static func mono(_ size: CGFloat, weight: CGFloat = 400) -> Font { Font(Console.mono(size, weight: weight)) }
}

/// An 11-point mono label in capitals, spaced, as the design heads things.
struct MonoLabel: View {
    let text: String
    var body: some View {
        Text(text.uppercased())
            .font(.mono(11))
            .tracking(0.9)
            .foregroundStyle(Color.muted)
    }
}

/// A shortcut, faint beside its control.
struct Kbd: View {
    let keys: String
    var chip = false
    var body: some View {
        Text(keys)
            .font(.mono(11))
            .foregroundStyle(chip ? Color.ink2 : Color.muted)
            .padding(.horizontal, chip ? 5 : 0)
            .padding(.vertical, chip ? 1 : 0)
            .background(chip ? Color.press : .clear, in: RoundedRectangle(cornerRadius: 4))
    }
}

/// A menu item ticked when it's the current choice, as on the web: a native
/// menu shows a toggle's state as ✓, and drops a Label's image.
struct MenuChoice: View {
    let title: String
    let on: Bool
    let action: () -> Void

    init(_ title: String, on: Bool, action: @escaping () -> Void) {
        self.title = title
        self.on = on
        self.action = action
    }

    var body: some View {
        Toggle(title, isOn: Binding(get: { on }, set: { _ in action() }))
    }
}

/// A menu item that deletes or removes, in the danger colour as on the web: a
/// native menu ignores a button's destructive role, but keeps its text's colour.
struct DangerItem: View {
    @Environment(\.isEnabled) private var enabled
    let title: String
    let action: () -> Void

    init(_ title: String, action: @escaping () -> Void) {
        self.title = title
        self.action = action
    }

    var body: some View {
        Button(role: .destructive, action: action) {
            // A colour would also outlast the dimming of a disabled item.
            if enabled { Text(title).foregroundStyle(Color.danger) } else { Text(title) }
        }
    }
}

/// The design's buttons: bordered, primary (amber), danger, or quiet.
struct ConsoleButtonStyle: ButtonStyle {
    enum Kind { case bordered, primary, danger, quiet }
    var kind: Kind = .bordered
    var height: CGFloat = 28
    /// Inter 12.5 unless given. The style sets the label's font, so a `.font`
    /// outside the button doesn't reach it: the status bar passes its mono here.
    var font: Font?

    func makeBody(configuration: Configuration) -> some View {
        Styled(configuration: configuration, kind: kind, height: height, font: font)
    }

    struct Styled: View {
        let configuration: Configuration
        let kind: Kind
        let height: CGFloat
        let font: Font?
        @Environment(\.isEnabled) private var enabled
        @State private var hover = false

        var body: some View {
            let pressed = configuration.isPressed
            configuration.label
                .font(font ?? .sans(12.5, weight: kind == .primary ? 600 : 400))
                .lineLimit(1)
                .padding(.horizontal, kind == .quiet ? 7 : 10)
                .frame(height: height)
                .foregroundStyle(foreground)
                .background(background(pressed), in: RoundedRectangle(cornerRadius: 6))
                .overlay {
                    if kind == .bordered || kind == .danger {
                        RoundedRectangle(cornerRadius: 6).strokeBorder(hover ? Color.controlHover : .control, lineWidth: 1)
                    }
                }
                .opacity(enabled ? 1 : 0.4)
                .contentShape(Rectangle())
                .onHover { hover = $0 }
        }

        private var foreground: Color {
            switch kind {
            case .primary: .page
            case .danger: .danger
            case .quiet: hover ? .ink : .muted
            case .bordered: .ink
            }
        }

        private func background(_ pressed: Bool) -> Color {
            switch kind {
            case .primary: (hover || pressed ? Color.accentHover : Color.accent).opacity(pressed ? 0.9 : 1)
            case .quiet, .bordered, .danger: (hover || pressed) ? .press : .clear
            }
        }
    }
}

/// A square icon button that lights on hover.
struct IconButton: View {
    let symbol: String
    let label: String
    var size: CGFloat = 24
    var on = false
    let action: () -> Void
    @State private var hover = false

    var body: some View {
        Button(action: action) {
            Image(systemName: symbol)
                .font(.system(size: size * 0.5, weight: .medium))
                .frame(width: size, height: size)
                .foregroundStyle(on || hover ? Color.ink : Color.muted)
                .background(on || hover ? Color.press : .clear, in: RoundedRectangle(cornerRadius: 5))
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .onHover { hover = $0 }
        .help(label)
        .accessibilityLabel(label)
    }
}

/// A row in a popover or list that lights on hover.
struct HoverRow<Content: View>: View {
    var selected = false
    var active = false
    var height: CGFloat = 34
    let action: () -> Void
    @ViewBuilder let content: () -> Content
    @State private var hover = false

    var body: some View {
        Button(action: action) {
            HStack(spacing: 10) { content() }
                .padding(.horizontal, 8)
                .frame(maxWidth: .infinity, minHeight: height, alignment: .leading)
                .background(
                    selected ? Color.selectedRow : (hover || active) ? Color.hover : .clear,
                    in: RoundedRectangle(cornerRadius: 6)
                )
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .onHover { hover = $0 }
    }
}

/// The dark card popovers and palettes sit on.
struct PopoverCard: ViewModifier {
    var radius: CGFloat = 10
    func body(content: Content) -> some View {
        content
            .background(Color.pop, in: RoundedRectangle(cornerRadius: radius))
            .overlay(RoundedRectangle(cornerRadius: radius).strokeBorder(Color.control, lineWidth: 1))
            .clipShape(RoundedRectangle(cornerRadius: radius))
            .shadow(color: .black.opacity(Console.dark ? 0.5 : 0.14), radius: 24, y: 16)
    }
}

extension View {
    func popoverCard(radius: CGFloat = 10) -> some View { modifier(PopoverCard(radius: radius)) }

    /// A 1-point hairline along an edge.
    func hairline(_ edge: Edge, _ color: Color = .chrome) -> some View {
        overlay(alignment: edge == .top ? .top : edge == .bottom ? .bottom : edge == .leading ? .leading : .trailing) {
            if edge == .top || edge == .bottom {
                Rectangle().fill(color).frame(height: 1)
            } else {
                Rectangle().fill(color).frame(width: 1)
            }
        }
    }
}

/// A labelled text field in a bordered box.
struct ConsoleField: View {
    let label: String
    @Binding var text: String
    var placeholder = ""
    var secure = false
    var hint: String?
    var mono = false

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            MonoLabel(text: label)
            Group {
                if secure {
                    SecureField(placeholder, text: $text)
                } else {
                    TextField(placeholder, text: $text)
                }
            }
            .textFieldStyle(.plain)
            .font(mono ? .mono(13) : .sans(13))
            .foregroundStyle(Color.ink)
            .padding(.horizontal, 10)
            .frame(height: 32)
            .background(Color.page, in: RoundedRectangle(cornerRadius: 6))
            .overlay(RoundedRectangle(cornerRadius: 6).strokeBorder(Color.control, lineWidth: 1))
            .accessibilityLabel(label)
            if let hint {
                Text(hint).font(.sans(12)).foregroundStyle(Color.muted).fixedSize(horizontal: false, vertical: true)
            }
        }
    }
}

/// A person: their initial on their colour.
struct Avatar: View {
    let name: String
    let color: Color
    var size: CGFloat = 22
    var ring: Color? = nil

    var body: some View {
        Text(String(name.prefix(1)).uppercased())
            .font(.sans(size * 0.48, weight: 600))
            .foregroundStyle(Color.page)
            .frame(width: size, height: size)
            .background(color, in: Circle())
            .overlay(Circle().strokeBorder(Color.page, lineWidth: 2).padding(-2))
            .overlay {
                if let ring { Circle().strokeBorder(ring, lineWidth: 2).padding(-4) }
            }
    }
}

/// "now", "2m ago", "1h ago", "yesterday", "Nov 18".
func ago(_ ms: Int64) -> String {
    guard ms > 0 else { return "" }
    let date = Date(timeIntervalSince1970: Double(ms) / 1000)
    let d = Date().timeIntervalSince(date)
    if d < 45 { return "now" }
    if d < 3600 { return "\(max(1, Int((d / 60).rounded())))m ago" }
    if Calendar.current.isDateInToday(date) { return "\(Int((d / 3600).rounded()))h ago" }
    if Calendar.current.isDateInYesterday(date) { return "yesterday" }
    return date.formatted(.dateTime.month(.abbreviated).day())
}

/// "Today 16:02", "Yesterday 18:30", "Nov 21 09:02".
func when(_ ms: Int64) -> String {
    let date = Date(timeIntervalSince1970: Double(ms) / 1000)
    let hm = date.formatted(.dateTime.hour(.twoDigits(amPM: .omitted)).minute(.twoDigits))
    if Calendar.current.isDateInToday(date) { return "Today \(hm)" }
    if Calendar.current.isDateInYesterday(date) { return "Yesterday \(hm)" }
    return "\(date.formatted(.dateTime.month(.abbreviated).day())) \(hm)"
}

struct FlowLayout: Layout {
    var spacing: CGFloat = 14
    var lineSpacing: CGFloat = 4

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let width = proposal.width ?? .infinity
        var x: CGFloat = 0, y: CGFloat = 0, line: CGFloat = 0, widest: CGFloat = 0
        for v in subviews {
            let s = v.sizeThatFits(.unspecified)
            if x > 0 && x + s.width > width {
                y += line + lineSpacing
                x = 0
                line = 0
            }
            x += s.width + spacing
            line = max(line, s.height)
            widest = max(widest, x - spacing)
        }
        return CGSize(width: min(widest, width), height: y + line)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        var x = bounds.minX, y = bounds.minY, line: CGFloat = 0
        for v in subviews {
            let s = v.sizeThatFits(.unspecified)
            if x > bounds.minX && x + s.width > bounds.maxX {
                y += line + lineSpacing
                x = bounds.minX
                line = 0
            }
            v.place(at: CGPoint(x: x, y: y), proposal: ProposedViewSize(s))
            x += s.width + spacing
            line = max(line, s.height)
        }
    }
}

/// The tab strip drags the window, and a double click zooms it, as a title
/// bar would.
struct WindowDragArea: NSViewRepresentable {
    final class DragView: NSView {
        override var mouseDownCanMoveWindow: Bool { true }
        override func mouseDown(with event: NSEvent) {
            if event.clickCount == 2 {
                window?.performZoom(nil)
            } else {
                window?.performDrag(with: event)
            }
        }
    }

    func makeNSView(context: Context) -> NSView { DragView() }
    func updateNSView(_ nsView: NSView, context: Context) {}
}

/// Sets up the window once it exists: in the theme's ground and appearance
/// (light or dark), and told about mouse moves, so Focus can bring the bars
/// back at an edge.
struct WindowHook: NSViewRepresentable {
    let moved: (NSPoint, CGFloat) -> Void

    final class HookView: NSView {
        var moved: ((NSPoint, CGFloat) -> Void)?
        private var monitor: Any?
        private var themeObserver: NSObjectProtocol?
        private var lights: TrafficLights?

        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            guard let window else { return }
            paint(window)
            if lights?.window !== window { lights = TrafficLights(window: window) }
            window.acceptsMouseMovedEvents = true
            window.isMovableByWindowBackground = false
            if themeObserver == nil {
                themeObserver = NotificationCenter.default.addObserver(forName: Appearance.didChange, object: nil, queue: .main) { [weak self] _ in
                    MainActor.assumeIsolated { if let w = self?.window { self?.paint(w) } }
                }
            }
            if monitor == nil {
                monitor = NSEvent.addLocalMonitorForEvents(matching: [.mouseMoved]) { [weak self] e in
                    if let w = self?.window, e.window === w {
                        let h = w.contentView?.bounds.height ?? 0
                        self?.moved?(NSPoint(x: e.locationInWindow.x, y: h - e.locationInWindow.y), h)
                    }
                    return e
                }
            }
        }

        private func paint(_ window: NSWindow) {
            window.backgroundColor = Console.page
            window.appearance = NSAppearance(named: Console.dark ? .darkAqua : .aqua)
        }

        deinit {
            if let monitor { NSEvent.removeMonitor(monitor) }
            if let themeObserver { NotificationCenter.default.removeObserver(themeObserver) }
        }
    }

    func makeNSView(context: Context) -> NSView {
        let v = HookView()
        v.moved = moved
        return v
    }

    func updateNSView(_ nsView: NSView, context: Context) {
        (nsView as? HookView)?.moved = moved
    }
}

/// The traffic lights, centred on the tab strip rather than on AppKit's
/// shorter title bar: the title bar's container grows to the strip's height
/// and the buttons sit in its middle. AppKit puts them back whenever it lays
/// the title bar out (a resize, full screen, a new appearance), so they move
/// again whenever it does.
@MainActor
final class TrafficLights {
    private(set) weak var window: NSWindow?
    private var observers: [NSObjectProtocol] = []
    private var placing = false

    init(window: NSWindow) {
        self.window = window
        let center = NotificationCenter.default
        // Synchronously (no queue), so a button AppKit moved back never draws there.
        let watch = { [weak self] (name: Notification.Name, object: AnyObject?) in
            self?.observers.append(center.addObserver(forName: name, object: object, queue: nil) { _ in
                MainActor.assumeIsolated { self?.place() }
            })
        }
        if let close = window.standardWindowButton(.closeButton) {
            for view in [close, close.superview?.superview].compactMap({ $0 }) {
                view.postsFrameChangedNotifications = true
                watch(NSView.frameDidChangeNotification, view)
            }
        }
        for name in [NSWindow.didResizeNotification, NSWindow.didEndLiveResizeNotification, NSWindow.didExitFullScreenNotification] {
            watch(name, window)
        }
        place()
    }

    deinit {
        for o in observers { NotificationCenter.default.removeObserver(o) }
    }

    private func place() {
        // In full screen the lights belong to the menu bar's strip.
        guard !placing, let window, !window.styleMask.contains(.fullScreen),
              let container = window.standardWindowButton(.closeButton)?.superview?.superview else { return }
        placing = true
        defer { placing = false }
        let height = TabStrip.height
        if container.frame.height != height {
            var f = container.frame
            f.size.height = height
            f.origin.y = window.frame.height - height
            container.frame = f
        }
        for kind in [NSWindow.ButtonType.closeButton, .miniaturizeButton, .zoomButton] {
            guard let b = window.standardWindowButton(kind) else { continue }
            let y = ((height - b.frame.height) / 2).rounded()
            if b.frame.origin.y != y { b.setFrameOrigin(NSPoint(x: b.frame.origin.x, y: y)) }
        }
    }
}
