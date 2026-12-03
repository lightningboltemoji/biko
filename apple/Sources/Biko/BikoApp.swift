import AppKit
import BikoCore
import BikoKit
import SwiftUI

/// The window's view of the note: the outline and word count biko-core reads
/// off its text, the section being read, and the editors themselves.
@MainActor
final class EditorBridge: ObservableObject {
    @Published var outline: [OutlineItem] = []
    @Published var words = 0
    @Published var section = -1
    /// The note is nothing but an empty title line.
    @Published var blank = false
    /// The note is still the text New note made it with (`start`).
    @Published var unchanged = false
    /// What a fresh note started as, for `unchanged`; nil for any other note.
    var start: String?
    @Published var progress: CGFloat = 0
    weak var controller: EditorController?
    weak var raw: EditorController?
    private var pending: DispatchWorkItem?

    /// Reads the outline and word count, a moment after the text settles.
    func read(_ text: String) {
        let blank = (text as NSString).length <= 8 && text.range(of: #"^\s*(#[ \t]*)?\s*$"#, options: .regularExpression) != nil
        if self.blank != blank { self.blank = blank }
        let unchanged = start.map { blank || $0 == text } ?? false
        if self.unchanged != unchanged { self.unchanged = unchanged }
        pending?.cancel()
        let work = DispatchWorkItem { [weak self] in
            guard let self else { return }
            let items = decodeJSON([OutlineItem].self, noteOutline(text: text)) ?? []
            if items != self.outline { self.outline = items }
            let w = Int(wordCount(text: text))
            if w != self.words { self.words = w }
        }
        pending = work
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.15, execute: work)
    }

    func top(_ pos: Int) {
        let at = outline.lastIndex { $0.from <= pos } ?? -1
        if at != section { section = at }
        if let c = controller {
            let p = c.scrollFraction()
            if abs(p - progress) > 0.005 { progress = p }
        }
    }

    func scroll(to item: OutlineItem) { controller?.scroll(toHeadingAt: item.from) }

    /// The heading the reader is on, for a link that opens there.
    var currentSlug: String? { section >= 0 && section < outline.count ? outline[section].slug : nil }

    func clear() {
        outline = []
        words = 0
        section = -1
        blank = false
        unchanged = false
        start = nil
    }

    /// A page or dialog took over: the note lets go of the keyboard.
    func release() {
        guard let tv = controller?.textView, let w = tv.window, w.firstResponder === tv else { return }
        w.makeFirstResponder(nil)
    }

    func focus() {
        guard let tv = controller?.textView, let w = tv.window else { return }
        w.makeFirstResponder(tv)
    }
}

/// How the note is shown: rendered, raw, or both side by side.
enum AppViewMode: String {
    case rendered, raw, split
}

/// A line in the status bar, with at most one action (Undo).
struct StatusLine: Equatable {
    let id = UUID()
    var text: String
    var action: String?
    var run: (() -> Void)?
    static func == (a: StatusLine, b: StatusLine) -> Bool { a.id == b.id }
}

struct Follow: Equatable {
    var account: String
    var name: String
}

/// A question asked in a small dialog.
struct Question: Equatable {
    let id = UUID()
    var title: String
    var body: String
    var action: String
    var danger = false
    var run: () -> Void
    static func == (a: Question, b: Question) -> Bool { a.id == b.id }
}

enum Overlay: Equatable {
    case goTo
    case move([String])
    case launcher(String, CGPoint)
    case browse(String?)
    case share
    case newSpace
    case renameSpace
    case rename(String)
    case nameVersion(note: String, seq: UInt64, current: String)
    case confirm(Question)
    case folderSettings(String?)
    case account
    case theme
}

/// What the window shows, shared with the menu commands.
@MainActor
final class AppModel: ObservableObject {
    static let shared = AppModel()

    let host = BikoHost()
    let tabs = TabsModel()
    let editor = EditorBridge()
    @Published var space: String?
    @Published var mode: AppViewMode = .rendered
    @Published var focus = false
    @Published var outlineOn = UserDefaults.standard.object(forKey: "outline") as? Bool ?? true {
        didSet { UserDefaults.standard.set(outlineOn, forKey: "outline") }
    }
    @Published var authorsOn = UserDefaults.standard.bool(forKey: "authors") {
        didSet { UserDefaults.standard.set(authorsOn, forKey: "authors") }
    }
    @Published var follow: Follow?
    @Published var overlay: Overlay?
    @Published var line: StatusLine?
    /// The account's theme (ThemeViews.swift).
    @Published var theme = ThemeChoice.standard
    /// The row picked in the columns while they have the keyboard: Pin and
    /// Move to Trash act on it rather than the page.
    var picked: TreeItem?
    /// Notes made by New note and not yet left, with the text each started
    /// as: one is discarded if it's closed still as it was made.
    var freshNotes: [String: NewNoteText] = [:]
    /// Opens the main window again after it was closed (the app keeps syncing).
    var openMainWindow: (() -> Void)?
    private var lastOpen: [String: String] = [:]

    var currentSpace: SpaceSummary? { host.spaces.first { $0.id == space } }
    var canWrite: Bool { currentSpace.map { $0.role != .viewer } ?? false }
    var me: String? { host.accountId }

    var place: Place {
        guard let space else { return .home }
        return tabs.activePlace(space) ?? .home
    }

    var items: [TreeItem] {
        _ = host.treeRev
        guard let space else { return [] }
        return host.tree(space)
    }

    var pins: [TreeItem] {
        _ = host.settingsRev
        guard let space else { return [] }
        let all = items
        return host.pins(space).compactMap { id in all.first { $0.id == id } }
    }

    /// The node on screen: the open note's, or the folder tab's.
    var currentNode: TreeItem? {
        switch place {
        case let .note(n, _): return items.first { $0.note == n }
        case let .folder(f): return items.first { $0.id == f }
        default: return nil
        }
    }

    /// The folder you're in, where new notes go.
    var hereFolder: String? {
        switch place {
        case .folder(let f): return f
        case .note: return currentNode?.parent
        case .home:
            // The folder Home is browsing, if it's still there.
            guard let space, let f = homeFolder[space] ?? lastFolder(space) else { return nil }
            return items.contains { $0.id == f && $0.isFolder } ? f : nil
        default: return nil
        }
    }

    /// Where each workspace's Home is browsing.
    var homeAt: [String: ColumnsAt] = [:]
    /// The folder Home is in: the right column's, else the left's.
    var homeFolder: [String: String] {
        homeAt.compactMapValues { $0.sel ?? $0.base.last }
    }

    /// The folder last written or browsed in on this Mac, per workspace.
    func lastFolder(_ space: String) -> String? {
        UserDefaults.standard.string(forKey: "lastFolder.\(space)")
    }

    func rememberFolder(_ folder: String?) {
        guard let space else { return }
        if let folder { UserDefaults.standard.set(folder, forKey: "lastFolder.\(space)") } else { UserDefaults.standard.removeObject(forKey: "lastFolder.\(space)") }
    }

    // ------------------------------------------------------------ status

    func say(_ text: String, action: String? = nil, run: (() -> Void)? = nil) {
        let l = StatusLine(text: text, action: action, run: run)
        line = l
        DispatchQueue.main.asyncAfter(deadline: .now() + (run == nil ? 5 : 8)) { [weak self] in
            if self?.line == l { self?.line = nil }
        }
    }

    private func attempt(_ f: () throws -> Void) -> Bool {
        do {
            try f()
            return true
        } catch {
            say(error.localizedDescription)
            return false
        }
    }

    // ------------------------------------------------------------ navigation

    func open(_ p: Place, newTab: Bool = false) {
        guard let space else { return }
        tabs.open(space, p, newTab: newTab)
        placeChanged()
    }

    func openPinned(note: String) {
        guard let space else { return }
        tabs.open(space, .note(note: note), pinned: true)
        placeChanged()
    }

    func open(item it: TreeItem, newTab: Bool = false) {
        if it.isFolder { open(.folder(it.id), newTab: newTab) } else if let n = it.note { open(.note(note: n), newTab: newTab) }
    }

    func open(space id: String) {
        space = id
        follow = nil
        if tabs.tabs(id).tabs.isEmpty && tabs.tabs(id).active == nil {
            if let last = try? host.engine.lastOpen(spaceId: id) {
                tabs.open(id, .note(note: last))
            } else {
                tabs.open(id, .home)
            }
        }
        placeChanged()
    }

    /// After the place on screen changes: discard a fresh note left empty.
    func placeChanged() {
        objectWillChange.send()
        if case .note = place { rememberFolder(currentNode?.parent) } else if case .folder(let f) = place { rememberFolder(f) }
        let open = tabs.openNotes
        for (note, space) in lastOpen where open[note] == nil {
            guard let fresh = freshNotes.removeValue(forKey: note),
                  let text = try? host.engine.noteText(spaceId: space, note: note) else { continue }
            let blank = text.range(of: #"^\s*(#[ \t]*)?\s*$"#, options: .regularExpression) != nil
            // Blank and still Untitled (not renamed meanwhile), or just its template.
            guard blank || text == fresh.text,
                  let info = host.noteInfo(space, note), !info.trashed, !blank || info.title == "Untitled" else { continue }
            try? host.call {
                try $0.trashNode(spaceId: space, node: info.node)
                try $0.deleteNode(spaceId: space, node: info.node)
            }
        }
        lastOpen = open
    }

    /// Keeps the selection valid as workspaces come and go.
    func spacesChanged() {
        if host.phase == .unlocked, space == nil || currentSpace == nil, let first = host.spaces.first {
            open(space: first.id)
        }
        if let v = host.engine.pref(key: "view"), let m = AppViewMode(rawValue: v) { mode = m }
    }

    func signedIn(account: String) {
        tabs.load(account: account)
    }

    func signedOut() {
        tabs.forget()
        space = nil
        follow = nil
        focus = false
        overlay = nil
    }

    func setMode(_ m: AppViewMode) {
        mode = m
        host.call { $0.setPref(key: "view", value: m.rawValue) }
    }

    func switchToSpace(index: Int) {
        guard index < host.spaces.count else { return }
        open(space: host.spaces[index].id)
    }

    // ------------------------------------------------------------ making

    /// The slot for a new or moved note in a folder: after its notes, before
    /// its folders.
    private func noteSlot(_ parent: String?) -> String? {
        items.first { $0.parent == parent && $0.isFolder }?.id
    }

    /// A new note in a folder, opened in a new tab: its folder's template
    /// filled in, or an empty title line to type first.
    @discardableResult
    func newNote(in parent: String? = nil, body: String? = nil) -> String? {
        guard let space, canWrite else { return nil }
        let start = body == nil ? (host.newNoteText(space, parent) ?? NewNoteText(text: "# ", cursor: 2)) : nil
        do {
            let json = try host.call { try $0.createNote(spaceId: space, parent: parent, before: noteSlot(parent)) }
            guard let made = decodeJSON([String: String].self, json), let id = made["note"] else { return nil }
            _ = try? host.call { try $0.openNote(spaceId: space, note: id) }
            let change = [TextChange(from: 0, to: 0, insert: body ?? start?.text ?? "# ")]
            if let data = try? JSONEncoder().encode(change), let s = String(data: data, encoding: .utf8) {
                try? host.call { try $0.applyLocal(spaceId: space, note: id, changes: s) }
            }
            try? host.call { try $0.closeNote(spaceId: space, note: id) }
            if let start { freshNotes[id] = start }
            open(.note(note: id), newTab: true)
            return id
        } catch {
            say(error.localizedDescription)
            return nil
        }
    }

    /// A note titled `title`, as Go to's Create note makes it, with its
    /// folder's template's body.
    func newNote(titled title: String, in parent: String?) {
        guard let space, canWrite else { return }
        let text = host.newNoteText(space, parent, title: title)?.text ?? "# \(title)\n\n"
        _ = attempt {
            let json = try host.call { try $0.createNoteWithText(spaceId: space, parent: parent, before: noteSlot(parent), text: text) }
            if let made = decodeJSON([String: String].self, json), let id = made["note"] { open(.note(note: id), newTab: true) }
        }
    }

    func newFolder(in parent: String?) {
        guard let space, canWrite else { return }
        _ = attempt {
            let id = try host.call { try $0.createFolder(spaceId: space, parent: parent, before: nil, name: "New folder") }
            overlay = .rename(id)
        }
    }

    func rename(_ id: String, to name: String) {
        guard let space, let it = items.first(where: { $0.id == id }) else { return }
        let v = name.trimmingCharacters(in: .whitespaces)
        guard !v.isEmpty, v != it.title else { return }
        _ = attempt { try host.call { try $0.renameNode(spaceId: space, node: id, name: v) } }
    }

    // ------------------------------------------------------------ organising

    private func nextSibling(_ it: TreeItem, in all: [TreeItem]) -> String? {
        guard let at = all.firstIndex(where: { $0.id == it.id }) else { return nil }
        for o in all[(at + 1)...] {
            if o.depth < it.depth { return nil }
            if o.depth == it.depth { return o.id }
        }
        return nil
    }

    private func subtree(_ id: String, in all: [TreeItem]) -> Set<String> {
        var out: Set<String> = [id]
        guard let at = all.firstIndex(where: { $0.id == id }) else { return out }
        let depth = all[at].depth
        for o in all[(at + 1)...] {
            if o.depth <= depth { break }
            out.insert(o.id)
        }
        return out
    }

    /// Moves items into a folder (or the top), and says where in the status
    /// bar, with Undo.
    func move(_ ids: [String], to parent: String?) {
        guard let space else { return }
        let all = items
        let moving = ids.compactMap { id in all.first { $0.id == id } }.filter { $0.parent != parent && $0.id != parent }
        guard !moving.isEmpty else { return }
        let undo = moving.map { ($0, $0.parent, nextSibling($0, in: all)) }
        let ok = attempt {
            for it in moving {
                try host.call { try $0.moveNode(spaceId: space, node: it.id, parent: parent, before: it.isFolder ? nil : noteSlot(parent)) }
            }
        }
        guard ok else { return }
        rememberDestination(parent)
        let what = moving.count == 1 ? "“\(moving[0].title)”" : "\(moving.count) items"
        let whereTo = parent.flatMap { p in all.first { $0.id == p }?.title } ?? (currentSpace?.name ?? "the workspace")
        say("Moved \(what) to \(whereTo)", action: "UNDO") { [weak self] in
            _ = self?.attempt {
                for (it, from, back) in undo.reversed() {
                    try self?.host.call { try $0.moveNode(spaceId: space, node: it.id, parent: from, before: back) }
                }
            }
        }
    }

    /// Puts `ids` just before `before` among `parent`'s children (last with
    /// none), for arranging a folder by hand. Anything that changed folder
    /// says so, with Undo.
    func arrange(_ ids: [String], in parent: String?, before: String?) {
        guard let space, canWrite else { return }
        let all = items
        let moving = ids.compactMap { id in all.first { $0.id == id } }.filter { $0.id != before && $0.id != parent }
        guard !moving.isEmpty else { return }
        let undo = moving.map { ($0, $0.parent, nextSibling($0, in: all)) }
        guard attempt({ for it in moving { try host.call { try $0.moveNode(spaceId: space, node: it.id, parent: parent, before: before) } } }) else { return }
        let moved = moving.filter { $0.parent != parent }
        guard !moved.isEmpty else { return }
        let what = moved.count == 1 ? "“\(moved[0].title)”" : "\(moved.count) items"
        let whereTo = parent.flatMap { p in all.first { $0.id == p }?.title } ?? (currentSpace?.name ?? "the workspace")
        say("Moved \(what) to \(whereTo)", action: "UNDO") { [weak self] in
            _ = self?.attempt {
                for (it, from, back) in undo.reversed() {
                    try self?.host.call { try $0.moveNode(spaceId: space, node: it.id, parent: from, before: back) }
                }
            }
        }
    }

    /// Sets how a folder (or, for nil, the workspace) sorts; nil follows the one above.
    func setSort(_ folder: String?, _ sort: FolderSort?) {
        guard let space else { return }
        _ = attempt { try host.call { try $0.setFolderSort(spaceId: space, folder: folder, sort: sort?.rawValue) } }
    }

    /// Moves to the trash, with Undo. Tabs showing what went close.
    func trash(_ ids: [String]) {
        guard let space, canWrite else { return }
        let all = items
        let going = ids.compactMap { id in all.first { $0.id == id } }
        guard !going.isEmpty else { return }
        var gone: Set<String> = []
        for it in going { gone.formUnion(subtree(it.id, in: all)) }
        let goneNotes = Set(all.filter { gone.contains($0.id) }.compactMap(\.note))
        guard attempt({ for it in going { try host.call { try $0.trashNode(spaceId: space, node: it.id) } } }) else { return }
        tabs.closeWhere(space) { p in
            switch p {
            case let .note(n, _): return goneNotes.contains(n)
            case let .folder(f): return gone.contains(f)
            default: return false
            }
        }
        placeChanged()
        let what = going.count == 1 ? "“\(going[0].title)”" : "\(going.count) items"
        say("Moved \(what) to Trash", action: "UNDO") { [weak self] in
            _ = self?.attempt { for it in going { try self?.host.call { try $0.restoreNode(spaceId: space, node: it.id) } } }
        }
    }

    func duplicate(_ ids: [String]) {
        guard let space, canWrite else { return }
        for id in ids where items.first(where: { $0.id == id })?.isFolder == false {
            _ = attempt { _ = try host.call { try $0.duplicateNote(spaceId: space, node: id) } }
        }
        if ids.count == 1 { say("Duplicated") }
    }

    func isPinned(_ id: String) -> Bool {
        guard let space else { return false }
        return host.pins(space).contains(id)
    }

    func togglePin(_ id: String) {
        guard let space else { return }
        _ = attempt {
            if isPinned(id) { try host.call { try $0.unpinNode(spaceId: space, node: id) } } else { try host.call { try $0.pinNode(spaceId: space, node: id) } }
        }
    }

    func pinAll(_ ids: [String]) {
        guard let space else { return }
        _ = attempt { for id in ids { try host.call { try $0.pinNode(spaceId: space, node: id) } } }
    }

    /// A biko: link to a note, opening at a heading when one is given.
    func copyLink(note: String, slug: String? = nil) {
        guard let space else { return }
        let url = "biko://open/\(space)/\(note)" + (slug.map { "#\($0)" } ?? "")
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(url, forType: .string)
        say("Link copied")
    }

    func history(note: String) { open(.note(note: note, history: true)) }

    // ------------------------------------------------------------ recent destinations

    var recentDestinations: [String?] {
        guard let space else { return [] }
        return (UserDefaults.standard.array(forKey: "moveRecent.\(space)") as? [String] ?? []).map { $0.isEmpty ? nil : $0 }
    }

    private func rememberDestination(_ folder: String?) {
        guard let space else { return }
        var list = recentDestinations.filter { $0 != folder }
        list.insert(folder, at: 0)
        UserDefaults.standard.set(list.prefix(5).map { $0 ?? "" }, forKey: "moveRecent.\(space)")
    }

    // ------------------------------------------------------------ links

    /// `biko://new?text=…` from the share extension; `biko://open/<space>/<note>#slug`.
    func handle(url: URL) {
        guard url.scheme == "biko" else { return }
        if url.host == "new",
           let text = URLComponents(url: url, resolvingAgainstBaseURL: false)?.queryItems?.first(where: { $0.name == "text" })?.value {
            newNote(in: hereFolder, body: text)
            NSApp.activate(ignoringOtherApps: true)
        } else if url.host == "open" {
            let parts = url.pathComponents.filter { $0 != "/" }
            guard parts.count >= 2, host.spaces.contains(where: { $0.id == parts[0] }) else { return }
            open(space: parts[0])
            open(.note(note: parts[1]))
            NSApp.activate(ignoringOtherApps: true)
        }
    }
}

final class AppDelegate: NSObject, NSApplicationDelegate {
    func applicationWillFinishLaunching(_ notification: Notification) {
        Console.registerFonts()
        MainActor.assumeIsolated { AppModel.showCachedTheme() }
    }

    /// Keep syncing with no window open; the Dock icon brings it back.
    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool { false }

    /// Edits out, then the server inside the app (if the notes live on this
    /// Mac) stopped cleanly.
    func applicationWillTerminate(_ notification: Notification) {
        MainActor.assumeIsolated { AppModel.shared.host.shutdown() }
    }

    func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows flag: Bool) -> Bool {
        if !flag { MainActor.assumeIsolated { AppModel.shared.openMainWindow?() } }
        return true
    }

    func application(_ application: NSApplication, open urls: [URL]) {
        MainActor.assumeIsolated {
            for u in urls { AppModel.shared.handle(url: u) }
        }
    }
}

@main
struct BikoApp: App {
    @NSApplicationDelegateAdaptor(AppDelegate.self) var delegate
    @StateObject private var model = AppModel.shared

    var body: some Scene {
        // No title bar or toolbar: the traffic lights sit at the left of the
        // tab strip (decisions/biko.md §2.2).
        Window("bikō", id: "main") {
            RootView()
                .environmentObject(model)
                .environmentObject(model.host)
                .environmentObject(model.tabs)
                .environmentObject(model.editor)
                .frame(minWidth: 720, minHeight: 460)
        }
        .windowStyle(.hiddenTitleBar)
        .defaultSize(width: 1440, height: 900)
        .commands { BikoCommands(model: model) }
    }
}

struct BikoCommands: Commands {
    @ObservedObject var model: AppModel

    private func send(_ action: Selector) {
        NSApp.sendAction(action, to: nil, from: nil)
    }

    private var note: String? { model.place.note }
    private var node: TreeItem? { model.picked ?? model.currentNode }
    private var unlocked: Bool { model.host.phase == .unlocked }
    /// The text being typed in, when the item's own key (not a click, or
    /// VoiceOver) chose it: a shortcut the text has a use for, or that would
    /// act on the note underneath, leaves it alone, as on the web.
    private func typing(key: UInt16) -> NSTextView? {
        guard let e = NSApp.currentEvent, e.type == .keyDown, e.keyCode == key else { return nil }
        return NSApp.keyWindow?.firstResponder as? NSTextView
    }

    var body: some Commands {
        CommandGroup(before: .windowList) {
            MainWindowCommand()
            Divider()
        }
        CommandGroup(replacing: .newItem) {
            Button("New Note") { model.newNote(in: model.hereFolder) }.keyboardShortcut("n").disabled(!unlocked)
            Button("New Folder") { model.newFolder(in: model.hereFolder) }.keyboardShortcut("n", modifiers: [.command, .shift]).disabled(!unlocked)
            Button("New Tab") { model.open(.home, newTab: true) }.keyboardShortcut("t").disabled(!unlocked)
            Button("New Workspace…") { model.overlay = .newSpace }.disabled(!unlocked)
            Divider()
            Button("Close Tab") {
                guard let s = model.space, let a = model.tabs.tabs(s).active, !a.hasPrefix("pin:") else { return }
                model.tabs.close(s, a)
                model.placeChanged()
            }
            .keyboardShortcut("w")
            .disabled(!unlocked)
            Divider()
            Button("Import Folder…") { importFolder(model) }.disabled(!unlocked)
            Button("Export Workspace…") { exportSpace(model) }.disabled(!unlocked)
        }
        CommandGroup(after: .textEditing) {
            Divider()
            Button("Bold") { send(#selector(MarkdownTextView.toggleBold(_:))) }.keyboardShortcut("b")
            Button("Italic") { send(#selector(MarkdownTextView.toggleItalic(_:))) }.keyboardShortcut("i")
            Button("Link") { send(#selector(MarkdownTextView.insertLink(_:))) }.keyboardShortcut("k", modifiers: [.command, .shift])
        }
        CommandMenu("Note") {
            Button("Go to…") { model.overlay = .goTo }.keyboardShortcut("k").disabled(!unlocked)
            Divider()
            Button(node.map { model.isPinned($0.id) ? "Unpin" : "Pin" } ?? "Pin") { if let n = node { model.togglePin(n.id) } }
                .keyboardShortcut("p").disabled(node == nil)
            Button("Rename…") { if let n = node, typing(key: 120 /* F2 */) == nil { model.overlay = .rename(n.id) } }
                .keyboardShortcut(KeyEquivalent(Character(UnicodeScalar(NSF2FunctionKey)!)), modifiers: [])
                .disabled(node == nil || !model.canWrite)
            Button("Move to…") { if let n = node { model.overlay = .move([n.id]) } }
                .keyboardShortcut("m", modifiers: [.command, .shift]).disabled(node == nil || !model.canWrite)
            Button("Duplicate") { if let n = node { model.duplicate([n.id]) } }
                .keyboardShortcut("d").disabled(node?.isFolder != false || !model.canWrite)
            Button("Copy Link") { if let n = note { model.copyLink(note: n, slug: model.editor.currentSlug) } }
                .keyboardShortcut("c", modifiers: [.command, .shift]).disabled(note == nil)
            Button("History") { if let n = note { model.history(note: n) } }
                .keyboardShortcut("y").disabled(note == nil)
            Divider()
            Button("Move to Trash") {
                // The menu sees ⌘⌫ before the text does: while typing it
                // deletes to the line's start, as everywhere else on the Mac.
                if let tv = typing(key: 51 /* ⌫ */) {
                    tv.doCommand(by: #selector(NSResponder.deleteToBeginningOfLine(_:)))
                    return
                }
                if let n = node { model.trash([n.id]) }
            }
            .keyboardShortcut(.delete).disabled(node == nil || !model.canWrite)
        }
        CommandGroup(after: .sidebar) {
            Button(model.mode == .raw ? "Show Rendered" : "Show Raw") { model.setMode(model.mode == .raw ? .rendered : .raw) }
                .keyboardShortcut("e")
            Button(model.mode == .split ? "Close Split" : "Split") { model.setMode(model.mode == .split ? .rendered : .split) }
                .keyboardShortcut("e", modifiers: [.command, .shift])
            Button(model.authorsOn ? "Hide Authors" : "Show Authors") {
                model.authorsOn.toggle()
                if model.mode == .rendered { model.setMode(.raw) }
            }
            .keyboardShortcut("b", modifiers: [.command, .shift])
            Button(model.outlineOn ? "Hide Outline" : "Show Outline") { model.outlineOn.toggle() }.keyboardShortcut("\\")
            Button(model.focus ? "Leave Focus" : "Focus") { model.focus.toggle() }.keyboardShortcut(".")
        }
        CommandMenu("Go") {
            Button("Back") { if let s = model.space { model.tabs.back(s); model.placeChanged() } }.keyboardShortcut("[")
            Button("Forward") { if let s = model.space { model.tabs.forward(s); model.placeChanged() } }.keyboardShortcut("]")
            Button("Next Tab") { if let s = model.space { model.tabs.cycle(s, pins: model.pins.compactMap(\.note), by: 1); model.placeChanged() } }
                .keyboardShortcut(.tab, modifiers: .control)
            Button("Previous Tab") { if let s = model.space { model.tabs.cycle(s, pins: model.pins.compactMap(\.note), by: -1); model.placeChanged() } }
                .keyboardShortcut(.tab, modifiers: [.control, .shift])
            Divider()
            Button("Home") { model.open(.home) }.disabled(!unlocked)
            Button("Trash") { model.open(.trash, newTab: true) }.disabled(!unlocked)
            Divider()
            ForEach(Array(model.host.spaces.prefix(9).enumerated()), id: \.element.id) { i, s in
                Button(s.name.isEmpty ? "Untitled workspace" : s.name) { model.switchToSpace(index: i) }
                    .keyboardShortcut(KeyEquivalent(Character("\(i + 1)")), modifiers: .control)
            }
        }
        CommandGroup(replacing: .appSettings) {
            Button("Settings…") { model.open(.settings, newTab: true) }
                .keyboardShortcut(",")
                .disabled(!unlocked)
        }
        CommandGroup(after: .appSettings) {
            Button("Lock") { model.host.lock() }
                .keyboardShortcut("l", modifiers: [.command, .control])
                .disabled(!unlocked)
        }
    }
}

/// Window ▸ bikō (⌘0): the main window, also after it was closed.
private struct MainWindowCommand: View {
    @Environment(\.openWindow) private var openWindow
    var body: some View {
        Button("bikō") { openWindow(id: "main") }.keyboardShortcut("0")
    }
}
