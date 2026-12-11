import AppKit
import BikoKit
import SwiftUI

struct MainView: View {
    @EnvironmentObject var model: AppModel
    @EnvironmentObject var host: BikoHost
    @EnvironmentObject var tabs: TabsModel
    /// In Focus, the pointer at the top or bottom edge brings the bars back.
    @State private var peek = false

    var body: some View {
        let bars = !model.focus || peek
        VStack(spacing: 0) {
            if model.currentSpace == nil {
                Text(host.spaces.isEmpty ? "Loading…" : "")
                    .font(.mono(11.5)).foregroundStyle(Color.muted)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                if bars { TabStrip() }
                page.frame(maxWidth: .infinity, maxHeight: .infinity)
                if bars, !isHistory { StatusBar() }
            }
        }
        .background(Color.page)
        .overlay { OverlayHost() }
        .background(WindowHook { point, height in
            guard model.focus else { return }
            if point.y < 8 || point.y > height - 8 { if !peek { peek = true } } else if point.y > 60 && point.y < height - 48, peek { peek = false }
        })
        .ignoresSafeArea()
        .onChange(of: model.focus) { _, on in if !on { peek = false } }
        .onChange(of: model.overlay) { _, o in
            if o == nil { DispatchQueue.main.async { model.editor.focus() } } else { model.editor.release() }
        }
        .onExitCommand {
            if model.overlay != nil { model.overlay = nil } else if model.follow != nil { model.follow = nil } else if model.focus { model.focus = false }
        }
    }

    private var isHistory: Bool {
        if case .note(_, true) = model.place { return true }
        return false
    }

    @ViewBuilder
    private var page: some View {
        if let space = model.currentSpace {
            if !space.ready {
                Text("Syncing…").font(.mono(11.5)).foregroundStyle(Color.muted).frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                switch model.place {
                case let .note(n, history):
                    if history { HistoryPage(note: n).id("history-\(n)") } else { NotePage(note: n).id("\(space.id)/\(n)") }
                case let .folder(f): FolderPage(folder: f).id(f)
                case .trash: TrashPage()
                case .settings: SettingsPage()
                case .home: HomePage()
                }
            }
        }
    }
}

// ---------------------------------------------------------------- tab strip

struct TabStrip: View {
    @EnvironmentObject var model: AppModel
    @EnvironmentObject var host: BikoHost
    @EnvironmentObject var tabs: TabsModel
    /// The traffic lights are centred on it too (`TrafficLights`).
    static let height: CGFloat = 42

    var body: some View {
        HStack(spacing: 2) {
            // Room for the traffic lights.
            Color.clear.frame(width: 70, height: 1)
            WorkspaceMenu()
            let t = tabs.tabs(model.space ?? "")
            PinsThenTabs {
                let pins = model.pins
                if !pins.isEmpty {
                    HStack(spacing: 2) {
                        ViewThatFits(in: .horizontal) {
                            HStack(spacing: 2) {
                                ForEach(pins) { p in PinButton(item: p, active: t.active == "pin:\(p.note ?? "")") }
                            }
                            PinsMenu(pins: pins, active: t.active)
                        }
                        Rectangle().fill(Color.control).frame(width: 1, height: 16).padding(.horizontal, 6)
                    }
                }
                TabRail(tabs: t, items: model.items)
            }
            .layoutPriority(1)
            IconButton(symbol: "plus", label: "New tab (⌘T)", size: 28) { model.open(.home, newTab: true) }
            Spacer(minLength: 12)
            // Whole: the tabs give way instead.
            HStack(spacing: 2) {
                People()
                Button("Share") { model.overlay = model.overlay == .share ? nil : .share }
                    .buttonStyle(ConsoleButtonStyle())
                Button { model.overlay = .goTo } label: {
                    HStack(spacing: 10) {
                        Image(systemName: "magnifyingglass").font(.system(size: 11, weight: .medium))
                        Text("Go to…")
                        Kbd(keys: "⌘K", chip: true)
                    }
                    .foregroundStyle(Color.muted)
                }
                .buttonStyle(ConsoleButtonStyle())
                AccountButton()
            }
            .fixedSize()
        }
        .padding(.leading, 6)
        .padding(.trailing, 10)
        .frame(height: Self.height)
        .background(WindowDragArea())
        .hairline(.bottom)
    }
}

/// Pins, then the tabs' rail: the pins are offered half the room the two
/// share, and the rail the rest.
struct PinsThenTabs: Layout {
    var spacing: CGFloat = 2

    private func widths(_ proposal: ProposedViewSize, _ subviews: Subviews) -> [CGFloat] {
        guard let rail = subviews.last else { return [] }
        let room = proposal.width ?? .infinity
        var out = subviews.dropLast().map { $0.sizeThatFits(ProposedViewSize(width: room / 2, height: proposal.height)).width }
        let used = out.reduce(0) { $0 + $1 + spacing }
        out.append(rail.sizeThatFits(ProposedViewSize(width: max(0, room - used), height: proposal.height)).width)
        return out
    }

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let w = widths(proposal, subviews)
        let height = proposal.height ?? subviews.map { $0.sizeThatFits(.unspecified).height }.max() ?? 0
        return CGSize(width: w.reduce(0, +) + spacing * CGFloat(max(0, w.count - 1)), height: height)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        var x = bounds.minX
        for (v, w) in zip(subviews, widths(proposal, subviews)) {
            v.place(at: CGPoint(x: x, y: bounds.midY), anchor: .leading, proposal: ProposedViewSize(width: w, height: bounds.height))
            x += w + spacing
        }
    }
}

/// The tabs, scrolling once they can't narrow any further, and faded at
/// whichever end has more. The active one is kept in view.
struct TabRail: View {
    let tabs: SpaceTabs
    let items: [TreeItem]
    @State private var rail = RailScroll()
    @State private var position = ScrollPosition()
    /// The row's width before any tab narrows, which the scroll view hugs.
    @State private var natural: CGFloat = 0
    private static let row = "tab-row"

    var body: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            TabRow(width: rail.width) {
                ForEach(tabs.tabs) { tab in
                    TabButton(tab: tab, active: tab.id == tabs.active, items: items)
                        .onGeometryChange(for: CGRect.self) { $0.frame(in: .named(Self.row)) } action: { placed(tab.id, $0) }
                        .layoutValue(key: TabRow.Yields.self, value: tab.id != tabs.active)
                }
                Color.clear
                    .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { natural = $0 }
                    .accessibilityHidden(true)
                    .layoutValue(key: TabRow.Ruler.self, value: true)
            }
            .coordinateSpace(.named(Self.row))
        }
        .scrollPosition($position)
        .scrollBounceBehavior(.basedOnSize, axes: .horizontal)
        .onScrollGeometryChange(for: RailScroll.Geometry.self) { g in
            .init(offset: g.contentOffset.x, width: g.containerSize.width, content: g.contentSize.width)
        } action: { _, g in
            if rail.update(g) { reveal(tabs.active) }
        }
        .onChange(of: tabs.active) { _, id in reveal(id) }
        .mask { RailFade(rail: rail) }
        .background(SidewaysWheel())
        .frame(maxWidth: natural)
    }

    private func placed(_ id: String, _ frame: CGRect) {
        rail.frames[id] = frame
        if id == tabs.active { reveal(id) }
    }

    private func reveal(_ id: String?) {
        guard let id, let frame = rail.frames[id], let x = rail.offset(revealing: frame) else { return }
        position.scrollTo(x: x)
    }
}

/// Where the rail is scrolled. Only the fades read the offset, so a scroll
/// redraws them and not the tabs.
@Observable
final class RailScroll {
    struct Geometry: Equatable {
        var offset: CGFloat
        var width: CGFloat
        var content: CGFloat
    }

    private(set) var offset: CGFloat = 0
    private(set) var width: CGFloat = 0
    private(set) var content: CGFloat = 0
    @ObservationIgnored var frames: [String: CGRect] = [:]
    static let fade: CGFloat = 40

    /// Whether the row or its room changed size.
    func update(_ g: Geometry) -> Bool {
        let resized = g.width != width || g.content != content
        if g.offset != offset { offset = g.offset }
        if g.width != width { width = g.width }
        if g.content != content { content = g.content }
        return resized
    }

    /// How far to scroll for `frame` to clear the fades, or nil if it does.
    func offset(revealing frame: CGRect) -> CGFloat? {
        guard width > 0, content > width else { return nil }
        let x: CGFloat
        if frame.minX - Self.fade < offset {
            x = frame.minX - Self.fade
        } else if frame.maxX + Self.fade > offset + width {
            x = frame.maxX + Self.fade - width
        } else {
            return nil
        }
        return min(max(0, x), content - width)
    }
}

/// A fade's length follows how much more there is that way, so it grows in
/// as the row leaves an end rather than appearing all at once.
private struct RailFade: View {
    let rail: RailScroll

    var body: some View {
        HStack(spacing: 0) {
            LinearGradient(colors: [.clear, .black], startPoint: .leading, endPoint: .trailing)
                .frame(width: min(max(0, rail.offset), RailScroll.fade))
            Color.black
            LinearGradient(colors: [.black, .clear], startPoint: .leading, endPoint: .trailing)
                .frame(width: min(max(0, rail.content - rail.width - rail.offset), RailScroll.fade))
        }
    }
}

/// Tabs in a row `width` wide. Each keeps its own width while they all fit;
/// past that the widest of those that yield narrow first, to no less than
/// `least`, and then the row runs wider than `width`.
struct TabRow: Layout {
    var width: CGFloat
    var spacing: CGFloat = 2
    static let least: CGFloat = 120

    /// A tab that narrows when room is short: every one but the active tab.
    struct Yields: LayoutValueKey { static let defaultValue = false }
    /// Given the row's width before anything narrows. A scroll view proposes
    /// its content no width, so this is how the rail learns how wide to be.
    struct Ruler: LayoutValueKey { static let defaultValue = false }

    struct Cache {
        var natural: [CGFloat] = []
        var yields: [Bool] = []
        var height: CGFloat = 0
        var ruler: Int?
    }

    func makeCache(subviews: Subviews) -> Cache {
        var c = Cache()
        for (i, v) in subviews.enumerated() {
            if v[Ruler.self] { c.ruler = i }
            let s = v.sizeThatFits(.unspecified)
            c.natural.append(v[Ruler.self] ? 0 : s.width)
            c.yields.append(v[Yields.self])
            c.height = max(c.height, v[Ruler.self] ? 0 : s.height)
        }
        return c
    }

    private func gaps(_ c: Cache) -> CGFloat {
        spacing * CGFloat(max(0, c.natural.count - (c.ruler == nil ? 1 : 2)))
    }

    private func widths(_ c: Cache) -> [CGFloat] {
        var room = width - gaps(c) - zip(c.natural, c.yields).filter { !$0.1 }.map(\.0).reduce(0, +)
        let yielding = zip(c.natural, c.yields).filter(\.1).map(\.0).sorted()
        var cap = CGFloat.infinity
        for (i, w) in yielding.enumerated() {
            let share = room / CGFloat(yielding.count - i)
            if w > share { cap = share.rounded(.down); break }
            room -= w
        }
        cap = max(cap, Self.least)
        return zip(c.natural, c.yields).map { $1 ? min($0, cap) : $0 }
    }

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout Cache) -> CGSize {
        CGSize(width: widths(cache).reduce(0, +) + gaps(cache), height: proposal.height ?? cache.height)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout Cache) {
        var x = bounds.minX
        for (i, w) in widths(cache).enumerated() where i != cache.ruler {
            subviews[i].place(at: CGPoint(x: x, y: bounds.midY), anchor: .leading, proposal: ProposedViewSize(width: w, height: bounds.height))
            x += w + spacing
        }
        if let r = cache.ruler {
            subviews[r].place(at: bounds.origin, proposal: ProposedViewSize(width: cache.natural.reduce(0, +) + gaps(cache), height: 0))
        }
    }
}

/// A vertical wheel or swipe over the view scrolls the scroll view in front of
/// it sideways: a mouse's wheel has no other way to.
struct SidewaysWheel: NSViewRepresentable {
    final class WheelView: NSView {
        private var monitor: Any?
        /// Whether the trackpad gesture under way began over the view: its
        /// later events, momentum included, go wherever it began.
        private var gesture = false

        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            if let monitor { NSEvent.removeMonitor(monitor) }
            monitor = nil
            guard window != nil else { return }
            monitor = NSEvent.addLocalMonitorForEvents(matching: .scrollWheel) { [weak self] e in
                guard let self, e.window === self.window else { return e }
                let over = self.bounds.contains(self.convert(e.locationInWindow, from: nil))
                if !e.phase.isDisjoint(with: [.mayBegin, .began]) { self.gesture = over }
                let ours = e.phase.isEmpty && e.momentumPhase.isEmpty ? over : self.gesture
                guard ours, abs(e.scrollingDeltaY) > abs(e.scrollingDeltaX) else { return e }
                return Self.sideways(e) ?? e
            }
        }

        /// The same event, phases and momentum included, with its vertical
        /// deltas moved to the horizontal axis. Setting the line delta
        /// recomputes the other two from it, so it goes first and the exact
        /// ones after.
        private static func sideways(_ e: NSEvent) -> NSEvent? {
            guard let c = e.cgEvent?.copy() else { return nil }
            let line = c.getIntegerValueField(.scrollWheelEventDeltaAxis1)
            let fixed = c.getDoubleValueField(.scrollWheelEventFixedPtDeltaAxis1)
            let point = c.getIntegerValueField(.scrollWheelEventPointDeltaAxis1)
            c.setIntegerValueField(.scrollWheelEventDeltaAxis1, value: 0)
            c.setDoubleValueField(.scrollWheelEventFixedPtDeltaAxis1, value: 0)
            c.setIntegerValueField(.scrollWheelEventPointDeltaAxis1, value: 0)
            c.setIntegerValueField(.scrollWheelEventDeltaAxis2, value: line)
            c.setDoubleValueField(.scrollWheelEventFixedPtDeltaAxis2, value: fixed)
            c.setIntegerValueField(.scrollWheelEventPointDeltaAxis2, value: point)
            return NSEvent(cgEvent: c)
        }

        deinit {
            if let monitor { NSEvent.removeMonitor(monitor) }
        }
    }

    func makeNSView(context: Context) -> NSView { WheelView() }
    func updateNSView(_ nsView: NSView, context: Context) {}
}

struct WorkspaceMenu: View {
    @EnvironmentObject var model: AppModel
    @EnvironmentObject var host: BikoHost
    @State private var hover = false
    /// Its menu is open: the whole switcher stays lit.
    @State private var open = false

    var body: some View {
        let space = model.currentSpace
        Menu {
            ForEach(Array(host.spaces.enumerated()), id: \.element.id) { i, s in
                let item = MenuChoice(s.name, on: s.id == model.space) { model.open(space: s.id) }
                if i < 9 {
                    item.keyboardShortcut(KeyEquivalent(Character("\(i + 1)")), modifiers: .control)
                } else {
                    item
                }
            }
            Divider()
            Button("New Workspace…") { model.overlay = .newSpace }
            Button("Rename…") { model.overlay = .renameSpace }.disabled(space?.role == .viewer)
            Button("Workspace Template…") { model.overlay = .folderSettings(nil) }
            Button("Share…") { model.overlay = .share }
            Divider()
            Button("Import Folder…") { importFolder(model) }.disabled(space?.role == .viewer)
            Button("Export…") { exportSpace(model) }
            Divider()
            DangerItem(space?.role == .owner ? "Delete Workspace…" : "Leave Workspace…") {
                guard let space else { return }
                let owner = space.role == .owner
                model.overlay = .confirm(Question(
                    title: owner ? "Delete “\(space.name)”?" : "Leave “\(space.name)”?",
                    body: owner
                        ? "Every note, folder and file in it is deleted, for everyone it's shared with. This can't be undone."
                        : "Someone with access can add you back.",
                    action: owner ? "Delete workspace" : "Leave", danger: true
                ) { Task { _ = await model.host.op { try $0.deleteSpace(op: $1, spaceId: space.id) } } })
            }
            Divider()
            Button("Settings…") { model.open(.settings, newTab: true) }
            Button("Lock") { host.lock() }
        } label: {
            // A menu's label keeps only one image and one text, so the tile,
            // the name and the chevron go in as one picture of them.
            if let image = Self.label(space?.name ?? "", lit: hover || open) {
                Image(nsImage: image)
            } else {
                Text(space?.name ?? "")
            }
        }
        .menuStyle(.borderlessButton)
        .menuIndicator(.hidden)
        .fixedSize()
        .background(hover || open ? Color.press : .clear, in: RoundedRectangle(cornerRadius: 6))
        .onHover { hover = $0 }
        .onReceive(NotificationCenter.default.publisher(for: NSMenu.didBeginTrackingNotification)) { _ in
            if hover { open = true }
        }
        .onReceive(NotificationCenter.default.publisher(for: NSMenu.didEndTrackingNotification)) { _ in
            open = false
        }
        // A pointer control (⌃1–⌃9 and the menu bar switch by keyboard): it
        // mustn't hold the keyboard, or Go to's field can't take it.
        .focusable(false)
        .padding(.trailing, 8)
        .accessibilityIdentifier("space-switcher")
        .accessibilityLabel("Workspace: \(space?.name ?? ""). Switch workspace")
    }
}

extension WorkspaceMenu {
    @MainActor static func label(_ name: String, lit: Bool) -> NSImage? {
        let face = HStack(spacing: 8) {
            Text(String((name.isEmpty ? "W" : name).prefix(1)).uppercased())
                .font(.sans(11, weight: 700)).foregroundStyle(Color.ink)
                .frame(width: 20, height: 20)
                .background(Color.rule, in: RoundedRectangle(cornerRadius: 5))
            Text(name).font(.sans(12.5, weight: 600)).foregroundStyle(Color.ink).lineLimit(1)
            Image(systemName: "chevron.down").font(.system(size: 8, weight: .bold)).foregroundStyle(lit ? Color.ink : Color.muted)
        }
        .frame(maxWidth: 220)
        .fixedSize()
        .padding(.leading, 5)
        .padding(.trailing, 8)
        .frame(height: 30)
        return picture(face)
    }
}

/// A view drawn as an image, for a menu's label: one keeps only one image and
/// one text.
@MainActor func picture(_ view: some View) -> NSImage? {
    let r = ImageRenderer(content: view.environment(\.colorScheme, Console.dark ? .dark : .light))
    r.scale = NSScreen.main?.backingScaleFactor ?? 2
    return r.nsImage
}

/// How many notes under `folder` someone else changed since you looked.
func unreadNotes(under folder: String, in items: [TreeItem]) -> Int {
    let parents = Dictionary(items.map { ($0.id, $0.parent) }, uniquingKeysWith: { a, _ in a })
    return items.filter { item in
        guard item.unread else { return false }
        var p = item.parent
        while let id = p {
            if id == folder { return true }
            p = parents[id] ?? nil
        }
        return false
    }.count
}

/// The pins folded into one menu, when they'd take more than their half of
/// the strip.
struct PinsMenu: View {
    @EnvironmentObject var model: AppModel
    let pins: [TreeItem]
    /// The tabs' active ID: "pin:<note>" while a pinned note is showing.
    let active: String?
    @State private var hover = false
    @State private var open = false
    /// Where it is in the window, for a pinned folder's launcher to open under it.
    @State private var frame = CGRect.zero

    var body: some View {
        let showing = pins.contains { $0.note != nil && active == "pin:\($0.note ?? "")" }
        let unread = pins.contains { $0.isFolder ? unreadNotes(under: $0.id, in: model.items) > 0 : $0.unread }
        Menu {
            ForEach(pins) { p in
                MenuChoice(title(p), on: p.note != nil && active == "pin:\(p.note ?? "")") { choose(p) }
            }
        } label: {
            if let image = picture(face(showing: showing, lit: showing || hover || open, unread: unread)) {
                Image(nsImage: image)
            } else {
                Text("Pins")
            }
        }
        .menuStyle(.borderlessButton)
        .menuIndicator(.hidden)
        .fixedSize()
        .background(showing ? Color.press : hover || open ? Color.raise : .clear, in: RoundedRectangle(cornerRadius: 6))
        .onGeometryChange(for: CGRect.self) { $0.frame(in: .global) } action: { frame = $0 }
        .onHover { hover = $0 }
        .onReceive(NotificationCenter.default.publisher(for: NSMenu.didBeginTrackingNotification)) { _ in
            if hover { open = true }
        }
        .onReceive(NotificationCenter.default.publisher(for: NSMenu.didEndTrackingNotification)) { _ in
            open = false
        }
        .focusable(false)
        .help(unread ? "Pins · some updated by others" : "Pins")
        .accessibilityLabel(unread ? "Pins, some updated since you last looked" : "Pins")
    }

    private func face(showing: Bool, lit: Bool, unread: Bool) -> some View {
        HStack(spacing: 7) {
            Image(systemName: "pin").font(.system(size: 11)).foregroundStyle(Color.muted)
            Text("Pins")
            if unread { Circle().fill(Color.ink).frame(width: 5, height: 5) }
            Image(systemName: "chevron.down").font(.system(size: 8, weight: .bold)).foregroundStyle(Color.muted)
        }
        .font(.sans(12.5, weight: showing ? 500 : 400))
        .foregroundStyle(lit ? Color.ink : Color.ink2)
        .padding(.horizontal, 10)
        .frame(height: 28)
    }

    /// A folder's ends in "…", as it opens its launcher, and a pin with changes
    /// since you looked has the dot it would have in the strip.
    private func title(_ p: TreeItem) -> String {
        let changed = p.isFolder ? unreadNotes(under: p.id, in: model.items) > 0 : p.unread
        return p.title + (p.isFolder ? "…" : "") + (changed ? "  •" : "")
    }

    private func choose(_ p: TreeItem) {
        if p.isFolder {
            model.overlay = .launcher(p.id, CGPoint(x: frame.minX, y: frame.maxY + 6))
        } else if let n = p.note {
            model.openPinned(note: n)
        }
    }
}

struct PinButton: View {
    @EnvironmentObject var model: AppModel
    let item: TreeItem
    let active: Bool
    @State private var hover = false
    @State private var dropping = false
    /// Where it is in the window, for the launcher to open under it.
    @State private var frame = CGRect.zero

    var body: some View {
        let unread = item.isFolder ? unreadNotes(under: item.id, in: model.items) : 0
        Button {
            if item.isFolder {
                if NSEvent.modifierFlags.contains(.command) { model.open(.folder(item.id), newTab: true); return }
                let at = CGPoint(x: frame.minX, y: frame.maxY + 6)
                model.overlay = model.overlay == .launcher(item.id, at) ? nil : .launcher(item.id, at)
            } else if let n = item.note {
                model.openPinned(note: n)
            }
        } label: { label(unread: unread) }
        .buttonStyle(.plain)
        .onGeometryChange(for: CGRect.self) { $0.frame(in: .global) } action: { frame = $0 }
        .frame(height: 28)
        .onHover { hover = $0 }
        .help(item.isFolder ? "Pinned folder · ⌘-click to open as a tab" : item.unread ? "Pinned note · updated by \(item.changed_by_name ?? "someone")" : "Pinned note")
        .dropDestination(for: String.self) { ids, _ in
            guard item.isFolder, model.canWrite else { return false }
            model.move(ids.flatMap { $0.split(separator: ",").map(String.init) }, to: item.id)
            return true
        } isTargeted: { dropping = $0 }
    }

    private func label(unread: Int) -> some View {
        HStack(spacing: 7) {
            Image(systemName: item.isFolder ? "folder" : "doc").font(.system(size: 11)).foregroundStyle(Color.muted)
            Text(item.title).lineLimit(1)
            if item.unread { Circle().fill(Color.ink).frame(width: 5, height: 5).accessibilityLabel("Updated since you last looked") }
            if unread > 0 {
                Text("\(unread)").font(.mono(10.5, weight: 600)).foregroundStyle(Color.page)
                    .padding(.horizontal, 4).frame(minWidth: 16, minHeight: 16)
                    .background(Color.ink, in: Capsule())
            }
            if item.isFolder { Image(systemName: "chevron.down").font(.system(size: 8, weight: .bold)).foregroundStyle(Color.muted) }
        }
        .font(.sans(12.5, weight: active ? 500 : 400))
        .foregroundStyle(active || hover ? Color.ink : Color.ink2)
        .padding(.horizontal, 10)
        .frame(height: 28)
        .background(active ? Color.press : hover ? Color.raise : .clear, in: RoundedRectangle(cornerRadius: 6))
        .overlay { if dropping { RoundedRectangle(cornerRadius: 6).strokeBorder(Color.accent) } }
        .fixedSize()
    }
}

struct TabButton: View {
    @EnvironmentObject var model: AppModel
    let tab: Tab
    let active: Bool
    let items: [TreeItem]
    @State private var hover = false

    private var node: TreeItem? {
        switch tab.place {
        case let .note(n, _): items.first { $0.note == n }
        case let .folder(f): items.first { $0.id == f }
        default: nil
        }
    }

    private var title: String {
        switch tab.place {
        case .note: node?.title ?? "Untitled"
        case .folder: node?.title ?? "Folder"
        case .trash: "Trash"
        case .settings: "Settings"
        case .home: "Home"
        }
    }

    private var symbol: String? {
        switch tab.place {
        case .note(_, true): "clock.arrow.circlepath"
        case .folder: "folder"
        case .trash: "trash"
        case .settings: "gearshape"
        case .home: "house"
        default: nil
        }
    }

    var body: some View {
        HStack(spacing: 7) {
            if let symbol { Image(systemName: symbol).font(.system(size: 11)).foregroundStyle(Color.muted) }
            Text(title).lineLimit(1).truncationMode(.tail)
            // Whole: the title gives way when tabs are tight.
            if case .note(_, true) = tab.place { Text("history").font(.mono(11)).foregroundStyle(Color.muted).fixedSize() }
            Button {
                guard let s = model.space else { return }
                model.tabs.close(s, tab.id)
                model.placeChanged()
            } label: {
                Image(systemName: "xmark").font(.system(size: 8, weight: .bold))
                    .frame(width: 18, height: 18)
                    .foregroundStyle(Color.muted)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .opacity(active || hover ? 1 : 0)
            .accessibilityLabel("Close \(title)")
            .help("Close  ⌘W")
        }
        .font(.sans(12.5, weight: active ? 500 : 400))
        .foregroundStyle(active || hover ? Color.ink : Color.muted)
        .padding(.leading, 10)
        .padding(.trailing, 5)
        .frame(height: 28)
        .background(active ? Color.press : hover ? Color.raise : .clear, in: RoundedRectangle(cornerRadius: 6))
        .contentShape(Rectangle())
        .onTapGesture { if let s = model.space { model.tabs.activate(s, tab.id); model.placeChanged() } }
        .onHover { hover = $0 }
        .draggable(node?.id ?? tab.id)
        .dropDestination(for: String.self) { ids, _ in
            guard let s = model.space, let id = ids.first, let to = model.tabs.tabs(s).tabs.firstIndex(where: { $0.id == tab.id }),
                  model.tabs.tabs(s).tabs.contains(where: { $0.id == id }) else { return false }
            model.tabs.move(s, id, to: to)
            return true
        }
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(active ? [.isSelected, .isButton] : .isButton)
    }
}

struct People: View {
    @EnvironmentObject var model: AppModel
    @EnvironmentObject var host: BikoHost

    var body: some View {
        if let space = model.space, let note = model.place.note {
            let people = host.people(space, note)
            if !people.isEmpty {
                HStack(spacing: -6) {
                    ForEach(people, id: \.account) { p in
                        let on = model.follow?.account == p.account
                        let c = Color.person(p.account, me: model.me)
                        Button { model.follow = on ? nil : Follow(account: p.account, name: p.name) } label: {
                            Avatar(name: p.name, color: c, ring: on ? c : nil)
                        }
                        .buttonStyle(.plain)
                        .help(on ? "Following \(p.name) · click to stop" : "\(p.name) · follow")
                        .zIndex(on ? 1 : 0)
                    }
                }
                .padding(.trailing, 4)
            }
        }
    }
}

// ---------------------------------------------------------------- status bar

struct StatusBar: View {
    @EnvironmentObject var model: AppModel
    @EnvironmentObject var host: BikoHost
    @EnvironmentObject var editor: EditorBridge

    var body: some View {
        let place = model.place
        let isNote: Bool = { if case .note(_, false) = place { return true }; return false }()
        HStack(spacing: 4) {
            if isNote {
                IconButton(symbol: "sidebar.left", label: "Outline (⌘\\)", on: model.outlineOn && model.mode != .split) { model.outlineOn.toggle() }
                Rectangle().fill(Color.rule).frame(width: 1, height: 14).padding(.horizontal, 4)
            }
            if let f = model.follow {
                following(f)
            } else {
                PathBar()
                if let line = model.line {
                    HStack(spacing: 8) {
                        Text("·").foregroundStyle(Color.separatorInk)
                        homed(line.text).foregroundStyle(Color.ink2).lineLimit(1)
                        if let action = line.action, let run = line.run {
                            Button(action) { model.line = nil; run() }
                                .buttonStyle(ConsoleButtonStyle(height: 22, font: .mono(11)))
                                .tracking(0.44)
                        }
                    }
                    .padding(.leading, 4)
                }
            }
            Spacer(minLength: 8)
            HStack(spacing: 14) {
                if isNote, let node = model.currentNode, !editor.blank, !(node.note.map { model.freshNotes[$0] != nil } == true && editor.unchanged),
                   let who = node.changed_by_name {
                    Button { if let n = node.note { model.history(note: n) } } label: {
                        HStack(spacing: 6) {
                            Image(systemName: "clock").font(.system(size: 10, weight: .semibold))
                            Text(node.changed_by_me ? "you" : who).foregroundStyle(Color.person(node.changed_by, me: model.me))
                            Text("· \(ago(node.changed_at))")
                        }
                    }
                    .buttonStyle(ConsoleButtonStyle(kind: .quiet, height: 24, font: .mono(11.5)))
                    .help("History  ⌘Y")
                }
                if isNote, case let .note(n, _) = place, model.freshNotes[n] != nil, editor.blank || editor.unchanged {
                    Text("\(editor.blank ? "empty" : "unchanged") · discarded on close")
                }
                if isNote { Text("\(editor.words.formatted()) \(editor.words == 1 ? "word" : "words")").monospacedDigit() }
                if case .folder(let f) = place {
                    let n = model.items.filter { $0.note != nil && isUnder($0, f) }.count
                    Text("\(n) \(n == 1 ? "note" : "notes")")
                }
                SyncState()
                if isNote { ViewSwitch() }
                if isNote { IconButton(symbol: "arrow.up.left.and.arrow.down.right", label: "Focus (⌘.)") { model.focus = true } }
            }
        }
        .font(.mono(11.5))
        .foregroundStyle(Color.muted)
        .padding(.horizontal, 8)
        .frame(height: 32)
        .hairline(.top)
    }

    private func isUnder(_ n: TreeItem, _ folder: String) -> Bool {
        var p = n.parent
        while let id = p {
            if id == folder { return true }
            p = model.items.first { $0.id == id }?.parent
        }
        return false
    }

    private func following(_ f: Follow) -> some View {
        let c = Color.person(f.account, me: model.me)
        return HStack(spacing: 10) {
            Circle().fill(c).frame(width: 6, height: 6)
            Text("FOLLOWING \(f.name.uppercased())").tracking(0.7).foregroundStyle(c)
            Button("STOP") { model.follow = nil }.buttonStyle(ConsoleButtonStyle(height: 22, font: .mono(11))).tracking(0.44)
        }
        .padding(.leading, 4)
    }
}

struct PathBar: View {
    @EnvironmentObject var model: AppModel
    /// Observed so a note's title here follows the tree as it's typed.
    @EnvironmentObject var host: BikoHost

    var body: some View {
        let node = model.currentNode
        let folders = ancestors(of: node?.id, in: model.items)
        let here: String = {
            switch model.place {
            case .note: return node?.title ?? "Untitled"
            case .folder: return node?.title ?? ""
            case .trash: return "Trash"
            case .settings: return "Settings"
            case .home: return "Home"
            }
        }()
        HStack(spacing: 2) {
            if model.place == .home {
                // The place is the top itself: the house and its name, as one.
                segment(nil, "Home", here: true)
            } else {
                // Settings and Trash aren't in the tree: Settings are the account's, Trash is
                // the whole workspace's.
                if model.place != .settings && model.place != .trash {
                    segment(nil, nil)
                    Text("/").foregroundStyle(Color.separatorInk)
                }
                ForEach(folders, id: \.id) { f in
                    segment(f.id, f.title)
                    Text("/").foregroundStyle(Color.separatorInk)
                }
                Text(here).foregroundStyle(Color.ink).lineLimit(1).padding(.horizontal, 7)
                    .accessibilityIdentifier("note-title")
            }
        }
    }

    /// A folder in the path, or the house (`folder` nil, named only on Home): each opens
    /// Browse there and takes drops. `here` when it's the place on screen.
    private func segment(_ folder: String?, _ title: String?, here: Bool = false) -> some View {
        Button {
            model.overlay = model.overlay == .browse(folder) ? nil : .browse(folder)
        } label: {
            let label = HStack(spacing: 5) {
                if folder == nil { Image(systemName: "house").font(.system(size: 11)) }
                if let title { Text(title) }
            }
            // Only the place on screen sets its own ink: the style colours the rest, hover included.
            if here { label.foregroundStyle(Color.ink) } else { label }
        }
        .buttonStyle(ConsoleButtonStyle(kind: .quiet, height: 24, font: .mono(11.5)))
        .accessibilityLabel(title ?? "Home")
        .accessibilityIdentifier(here ? "note-title" : "")
        .dropDestination(for: String.self) { ids, _ in
            model.move(ids.flatMap { $0.split(separator: ",").map(String.init) }, to: folder)
            return true
        }
    }
}

/// The house in text: wherever the top of the tree is named it's drawn as the
/// Home tab's symbol (see `homed`), and plain text still shows a house.
enum Home {
    static let house = "\u{2302}"
    /// The top of the tree, named.
    static let named = "\(house) Home"
}

/// Text that may name the top, its house drawn as the Home tab's symbol.
func homed(_ s: String) -> Text {
    guard let r = s.range(of: Home.house) else { return Text(verbatim: s) }
    let before = String(s[..<r.lowerBound])
    var after = String(s[r.upperBound...])
    if after.hasPrefix(" ") { after.removeFirst() }
    let house = Image(systemName: "house")
    return after.isEmpty ? Text("\(before)\(house)") : Text("\(before)\(house) \(after)")
}

func ancestors(of id: String?, in items: [TreeItem]) -> [TreeItem] {
    var out: [TreeItem] = []
    var cur = id.flatMap { i in items.first { $0.id == i }?.parent }
    while let c = cur, let f = items.first(where: { $0.id == c }) {
        out.insert(f, at: 0)
        cur = f.parent
    }
    return out
}

struct SyncState: View {
    @EnvironmentObject var model: AppModel
    @EnvironmentObject var host: BikoHost

    var body: some View {
        let mine = host.banners.filter { $0.space == nil || $0.space == model.space }
        let has = { (k: String) in mine.contains { $0.kind == k } }
        let (text, color, help): (String, Color, String) = {
            if has("session_ended") { return ("signed out", .danger, "This session ended. Sign in again to send what's waiting.") }
            // On this Mac there's no network to lose and no quota. Rollback
            // detection stays: restoring the folder from a backup older than
            // this cache is what it catches.
            if host.onThisMac {
                if has("rollback_detected") { return ("folder behind", .accent, "bikō's folder on this Mac has less than this window has seen, as after restoring an older backup. Edits stay here until it catches up.") }
                if !host.status.online { return ("opening…", .muted, "Opening bikō's folder on this Mac.") }
                if host.status.pending > 0 || host.status.syncing > 0 { return ("saving…", .accent, "") }
                return ("saved", .ok, "Every edit is saved on this Mac, sealed.")
            }
            if has("rollback_detected") { return ("server behind", .accent, "The server has less than this device has seen. Edits stay here until it catches up.") }
            if has("quota_exceeded") { return ("storage full", .danger, "The server's storage for this account is full. Edits stay on this Mac.") }
            if !host.status.online { return ("offline", .muted, "Offline. Edits stay on this Mac and send when it's back.") }
            if host.status.pending > 0 { return ("sending…", .accent, "") }
            if host.status.syncing > 0 { return ("syncing…", .accent, "") }
            return ("synced", .ok, "Every edit is on the server, sealed.")
        }()
        HStack(spacing: 6) {
            Circle().fill(color).frame(width: 6, height: 6)
            Text(text)
        }
        .help(help)
    }
}

struct ViewSwitch: View {
    @EnvironmentObject var model: AppModel

    var body: some View {
        HStack(spacing: 2) {
            seg("RENDERED", .rendered, "Rendered  ⌘E")
            seg("RAW", .raw, "Raw  ⌘E")
            seg("SPLIT", .split, "Split  ⇧⌘E")
        }
    }

    private func seg(_ label: String, _ m: AppViewMode, _ help: String) -> some View {
        let on = model.mode == m
        return Button(label) { model.setMode(m) }
            .buttonStyle(.plain)
            .tracking(0.5)
            .foregroundStyle(on ? Color.accent : Color.muted)
            .padding(.horizontal, 8)
            .frame(height: 22)
            .background(on ? Color.accentTint : .clear, in: RoundedRectangle(cornerRadius: 4))
            .help(help)
            .accessibilityAddTraits(on ? .isSelected : [])
    }
}
