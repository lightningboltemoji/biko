// A note's page (decisions/biko.md §2.2–2.3): the outline beside the note,
// the raw pane beside it in split view, Focus's progress line and
// collaborator ticks, and the frame round the page while following someone.

import AppKit
import BikoCore
import BikoKit
import SwiftUI
import UniformTypeIdentifiers

/// Where the note's text starts below the top of its area.
private let topInset: CGFloat = 48
/// The text column (the design's 680 less 40 either side).
private let textColumn: CGFloat = 600

struct NotePage: View {
    @EnvironmentObject var model: AppModel
    @EnvironmentObject var host: BikoHost
    @EnvironmentObject var editor: EditorBridge
    let note: String

    private var info: NoteInfo? {
        _ = host.treeRev
        guard let s = model.space else { return nil }
        return host.noteInfo(s, note)
    }

    var body: some View {
        if let space = model.currentSpace {
            let canWrite = info?.can_write ?? (space.role != .viewer)
            if info?.trashed == true {
                VStack(spacing: 14) {
                    Text("“\(info?.title ?? "")” is in the Trash.").font(.sans(15)).foregroundStyle(Color.ink)
                    Button("Restore") {
                        if let n = info?.node { try? host.call { try $0.restoreNode(spaceId: space.id, node: n) } }
                    }
                    .buttonStyle(ConsoleButtonStyle())
                    .disabled(!canWrite)
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                content(space: space, canWrite: canWrite)
            }
        }
    }

    @ViewBuilder
    private func content(space: SpaceSummary, canWrite: Bool) -> some View {
        // A new note, still as New note made it: blank, or its folder's template.
        let fresh = model.freshNotes[note] != nil && (editor.blank || editor.unchanged)
        // The page's top; a new note's location row above the title (and split
        // view's label) pushes the title down, and its hints follow the title.
        let top = model.focus ? 96 : topInset
        let title = top + (fresh ? 40 : 0) + (model.mode == .split ? 40 : 0)
        let column = model.mode == .raw ? 680 : textColumn
        ZStack(alignment: .topLeading) {
            HStack(spacing: 0) {
                if model.mode == .split {
                    RawPane(space: space.id, note: note, canWrite: canWrite)
                    Rectangle().fill(Color.chrome).frame(width: 1)
                } else if model.outlineOn && !model.focus {
                    OutlineColumn(space: space.id, note: note)
                        .frame(width: Console.outline)
                }
                EditorView(
                    space: space.id, note: note,
                    mode: model.mode == .raw ? .raw : .rendered,
                    canWrite: canWrite,
                    top: title,
                    column: column
                )
                .id("\(space.id)/\(note)")
                .overlay(alignment: .top) {
                    // Below a new note's location row, as on the web.
                    if model.mode == .split {
                        MonoLabel(text: "Rendered").frame(maxWidth: .infinity, alignment: .leading)
                            .frame(width: textColumn).padding(.top, 36 + (fresh ? 40 : 0))
                    }
                }
                .overlay(alignment: .top) {
                    // On the text's left edge: the column plus the text container's 5-point line padding.
                    if fresh {
                        FreshNote(space: space, node: model.currentNode, blank: editor.blank, top: top - 4, title: title)
                            .padding(.leading, 5)
                            .frame(width: column, alignment: .leading)
                    }
                }
            }
            if model.focus { FocusMarks(space: space.id, note: note) }
            if let f = model.follow {
                Rectangle().strokeBorder(Color.person(f.account, me: model.me), lineWidth: 2).allowsHitTesting(false)
            }
        }
        .onChange(of: host.presence) { _, _ in follow() }
    }

    /// Following someone: their cursor stays in view.
    private func follow() {
        guard let f = model.follow, let space = model.space,
              let p = host.people(space, note).first(where: { $0.account == f.account }),
              let sel = p.selection, sel.count == 2 else { return }
        editor.controller?.reveal(location: sel[1])
    }
}

// ---------------------------------------------------------------- outline

struct OutlineColumn: View {
    @EnvironmentObject var model: AppModel
    @EnvironmentObject var host: BikoHost
    @EnvironmentObject var editor: EditorBridge
    let space: String
    let note: String

    var body: some View {
        let people = host.people(space, note)
        ScrollView(.vertical, showsIndicators: false) {
            VStack(alignment: .leading, spacing: 0) {
                MonoLabel(text: "Outline").padding(.bottom, 12)
                if editor.outline.isEmpty {
                    Text("No headings").font(.mono(12)).foregroundStyle(Color.muted)
                }
                // The numbers' column fits the longest, so "2.10.3" doesn't run into its title.
                let numberWidth = max(26, CGFloat(editor.outline.map(\.number.count).max() ?? 0) * 7.3 + 2)
                ForEach(Array(editor.outline.enumerated()), id: \.element.id) { i, h in
                    let here = people.filter { p in
                        guard let s = p.selection, s.count == 2 else { return false }
                        return (editor.outline.lastIndex { $0.from <= s[1] } ?? -1) == i
                    }
                    let followed = here.first { $0.account == model.follow?.account }
                    let current = i == editor.section
                    Button { editor.scroll(to: h) } label: {
                        HStack(spacing: 10) {
                            Text(h.number).monospacedDigit().lineLimit(1).frame(width: numberWidth, alignment: .leading)
                                .foregroundStyle(followed.map { Color.person($0.account, me: model.me) } ?? (current ? Color.accent : Color.faint))
                            Text(h.title).lineLimit(1).foregroundStyle(current ? Color.head : Color.ink2)
                            Spacer(minLength: 4)
                            HStack(spacing: 3) {
                                ForEach(here, id: \.account) { p in
                                    Circle().fill(Color.person(p.account, me: model.me)).frame(width: 7, height: 7).help("\(p.name) is here")
                                }
                            }
                        }
                        .font(.mono(12))
                        .frame(height: 28)
                        .padding(.horizontal, 8)
                        .background(followed.map { Color.person($0.account, me: model.me).opacity(0.1) } ?? .clear, in: RoundedRectangle(cornerRadius: 5))
                        .padding(.horizontal, -8)
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                }
            }
            // Flush left however short its lines: a scroll view centres what
            // doesn't fill it.
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.top, 52)
            .padding(.leading, 24)
            .padding(.trailing, 16)
        }
    }
}

// ---------------------------------------------------------------- a new note

/// A new note: where it lives and who can see it above the title, and, while
/// it's blank, how markdown works and notes to start from below it.
struct FreshNote: View {
    @EnvironmentObject var model: AppModel
    @EnvironmentObject var host: BikoHost
    @EnvironmentObject var editor: EditorBridge
    let space: SpaceSummary
    let node: TreeItem?
    /// Still empty; a note its folder's template filled in has no hints.
    var blank = true
    /// Where the location row sits, and where the title line starts.
    let top: CGFloat
    let title: CGFloat
    @State private var importHover = false

    var body: some View {
        let others = (host.members[space.id] ?? []).filter { !$0.is_me }
        let path = ([space.name] + ancestors(of: node?.id, in: model.items).map(\.title)).joined(separator: " / ")
        ZStack(alignment: .topLeading) {
            HStack(spacing: 8) {
                Text("in")
                Button { if let n = node { model.overlay = .move([n.id]) } } label: {
                    HStack(spacing: 6) {
                        Image(systemName: "folder").font(.system(size: 10))
                        Text(path)
                        Image(systemName: "chevron.down").font(.system(size: 7, weight: .bold))
                    }
                    .foregroundStyle(Color.ink)
                }
                .buttonStyle(ConsoleButtonStyle(height: 24))
                .help("Change location  ⇧⌘M")
                Text("·").foregroundStyle(Color.separatorInk)
                if others.isEmpty {
                    Text("only you")
                } else {
                    HStack(spacing: -4) {
                        ForEach(others.prefix(5), id: \.account_id) { m in
                            Avatar(name: m.username, color: Color.person(m.account_id, me: model.me), size: 16)
                        }
                    }
                }
            }
            .font(.mono(11.5))
            .foregroundStyle(Color.muted)
            .padding(.top, top)
            // Below the empty title line.
            if blank { hints.padding(.top, title + 54) }
        }
        .task { await host.refreshMembers(space.id) }
    }

    @ViewBuilder
    private var hints: some View {
        VStack(alignment: .leading, spacing: 0) {
            Group {
                Text("#").font(.mono(13)) + Text(" heading · ") + Text("-").font(.mono(13)) + Text(" list · ")
                    + Text("[ ]").font(.mono(13)) + Text(" task · ") + Text("```").font(.mono(13)) + Text(" code")
            }
            .font(.sans(15))
            .foregroundStyle(Color.faint)
            HStack(spacing: 6) {
                MonoLabel(text: "Start from").padding(.trailing, 6)
                ForEach(templates) { t in
                    Button(t.name) { use(t.body) }.buttonStyle(ConsoleButtonStyle()).disabled(!model.canWrite)
                }
                Button { importFiles() } label: {
                    Text("or drop .md").font(.mono(11.5)).foregroundStyle(importHover ? Color.ink : Color.muted)
                }
                .buttonStyle(.plain)
                .onHover { importHover = $0 }
                .disabled(!model.canWrite)
                .padding(.leading, 8)
            }
            .padding(.top, 28)
        }
    }

    private var templates: [Template] { decodeJSON([Template].self, noteTemplates()) ?? [] }

    /// Text to start from: it replaces the note, with the caret after the
    /// title's blank line (or at the end), as on the web.
    private func use(_ body: String) {
        guard let c = editor.controller, let storage = c.textView.textStorage else { return }
        let r = NSRange(location: 0, length: storage.length)
        if c.textView.shouldChangeText(in: r, replacementString: body) {
            storage.replaceCharacters(in: r, with: body)
            c.textView.didChangeText()
        }
        let text = storage.string as NSString
        let gap = text.range(of: "\n\n")
        c.textView.setSelectedRange(NSRange(location: gap.location == NSNotFound ? text.length : NSMaxRange(gap), length: 0))
        c.textView.scrollRangeToVisible(c.textView.selectedRange())
        c.textView.window?.makeFirstResponder(c.textView)
    }

    /// Markdown files to start from, as on the web: the first becomes this
    /// note and each of the rest a new note in its folder.
    private func importFiles() {
        let panel = NSOpenPanel()
        panel.allowsMultipleSelection = true
        panel.canChooseDirectories = false
        panel.allowedContentTypes = ["md", "markdown"].compactMap { UTType(filenameExtension: $0) } + [.plainText]
        guard panel.runModal() == .OK else { return }
        let texts = panel.urls.compactMap { try? Data(contentsOf: $0) }.map { String(decoding: $0, as: UTF8.self) }
        guard let first = texts.first else { return }
        let folder = node?.parent
        use(first)
        for text in texts.dropFirst() { _ = model.newNote(in: folder, body: text) }
    }
}

// ---------------------------------------------------------------- focus

struct FocusMarks: View {
    @EnvironmentObject var model: AppModel
    @EnvironmentObject var host: BikoHost
    @EnvironmentObject var editor: EditorBridge
    let space: String
    let note: String

    var body: some View {
        let people = host.people(space, note).filter { $0.selection?.count == 2 }
        let len = max(1, (editor.controller?.textView.string as NSString?)?.length ?? 1)
        GeometryReader { geo in
            ZStack(alignment: .topLeading) {
                Rectangle().fill(Color.track).frame(height: 2)
                Rectangle().fill(Color.accent).frame(width: geo.size.width * editor.progress, height: 2)
                ForEach(people, id: \.account) { p in
                    let pos = CGFloat(p.selection?[1] ?? 0) / CGFloat(len)
                    let s = editor.outline.lastIndex { $0.from <= (p.selection?[1] ?? 0) }
                    RoundedRectangle(cornerRadius: 2)
                        .fill(Color.person(p.account, me: model.me))
                        .frame(width: 3, height: 18)
                        .position(x: geo.size.width - 7, y: geo.size.height * (0.08 + 0.84 * pos))
                        .help(s.map { "\(p.name) is in \(editor.outline[$0].title)" } ?? "\(p.name) is here")
                }
                IconButton(symbol: "arrow.down.right.and.arrow.up.left", label: "Exit focus (Esc)", size: 30) { model.focus = false }
                    .position(x: geo.size.width - 43, y: 29)
                HStack(spacing: 16) {
                    Text("FOCUS").tracking(0.9)
                    Text("\(editor.words.formatted()) \(editor.words == 1 ? "word" : "words")")
                }
                .font(.mono(11))
                .foregroundStyle(Color.muted)
                .padding(.horizontal, 12)
                .padding(.vertical, 5)
                .background(Color.page, in: RoundedRectangle(cornerRadius: 6))
                .position(x: geo.size.width / 2, y: geo.size.height - 30)
                .allowsHitTesting(false)
            }
        }
    }
}

// ---------------------------------------------------------------- editors

/// Hosts the TextKit 2 editor; one controller per note. The text view spans
/// its area and centres the column with its inset.
struct EditorView: NSViewRepresentable {
    @EnvironmentObject var host: BikoHost
    @EnvironmentObject var model: AppModel
    @EnvironmentObject var bridge: EditorBridge
    let space: String
    let note: String
    let mode: ViewMode
    let canWrite: Bool
    let top: CGFloat
    let column: CGFloat

    final class Coordinator {
        var controller: EditorController?
        var observers: [NSObjectProtocol] = []
        var layout = (top: CGFloat(0), column: CGFloat(0))
        var blameRev = -1
        deinit {
            for o in observers { NotificationCenter.default.removeObserver(o) }
        }
    }

    func makeCoordinator() -> Coordinator { Coordinator() }

    func makeNSView(context: Context) -> NSScrollView {
        let controller = EditorController(host: host, space: space, note: note, mode: mode, canWrite: canWrite)
        controller.setMe(host.accountId)
        let c = context.coordinator
        c.controller = controller
        c.layout = (top, column)
        let bridge = bridge
        bridge.controller = controller
        bridge.start = model.freshNotes[note]?.text
        controller.onText = { text in bridge.read(text) }
        controller.onTop = { pos in bridge.top(pos) }
        bridge.read(controller.textView.string)
        let scroll = Self.scrollView(for: controller.textView)
        Self.centre(controller.textView, in: scroll, top: top, column: column)
        DispatchQueue.main.async {
            let tv = controller.textView
            tv.window?.makeFirstResponder(tv)
            if let fresh = model.freshNotes[note] {
                let text = tv.string as NSString
                let blank = text.length <= 8 && (text as String).range(of: #"^\s*(#[ \t]*)?\s*$"#, options: .regularExpression) != nil
                if blank {
                    // The caret on the title line.
                    var end = NSMaxRange(text.lineRange(for: NSRange(location: 0, length: 0)))
                    if end > 0, text.character(at: end - 1) == 10 { end -= 1 }
                    tv.setSelectedRange(NSRange(location: end, length: 0))
                } else if tv.string == fresh.text {
                    // Where its template puts it.
                    tv.setSelectedRange(NSRange(location: min(fresh.cursor, text.length), length: 0))
                    tv.scrollRangeToVisible(tv.selectedRange())
                }
            }
            controller.settle()
            controller.updateCurrentHeading()
        }
        c.observers.append(NotificationCenter.default.addObserver(forName: NSView.frameDidChangeNotification, object: scroll, queue: .main) { [weak c] _ in
            MainActor.assumeIsolated {
                guard let c, let tv = c.controller?.textView else { return }
                Self.centre(tv, in: scroll, top: c.layout.top, column: c.layout.column)
            }
        })
        c.observers.append(NotificationCenter.default.addObserver(forName: NSView.boundsDidChangeNotification, object: scroll.contentView, queue: .main) { _ in
            MainActor.assumeIsolated {
                controller.updateCurrentHeading()
                if let raw = bridge.raw, raw.textView.window != nil, !RawPane.leading {
                    RawPane.leading = true
                    raw.alignTop(to: controller.topLocation())
                    DispatchQueue.main.async { RawPane.leading = false }
                }
            }
        })
        return scroll
    }

    static func scrollView(for tv: NSTextView) -> NSScrollView {
        let scroll = NSScrollView(frame: NSRect(x: 0, y: 0, width: 800, height: 600))
        scroll.hasVerticalScroller = true
        scroll.drawsBackground = false
        scroll.autohidesScrollers = true
        scroll.scrollerStyle = .overlay
        tv.frame = NSRect(origin: .zero, size: scroll.contentSize)
        tv.minSize = NSSize(width: 0, height: scroll.contentSize.height)
        tv.maxSize = NSSize(width: CGFloat.greatestFiniteMagnitude, height: CGFloat.greatestFiniteMagnitude)
        tv.isVerticallyResizable = true
        tv.isHorizontallyResizable = false
        tv.autoresizingMask = [.width]
        tv.textContainer?.containerSize = NSSize(width: scroll.contentSize.width, height: CGFloat.greatestFiniteMagnitude)
        tv.textContainer?.widthTracksTextView = true
        scroll.documentView = tv
        // These insets, not AppKit's: it would replace them, dropping the room
        // past the end, and in Focus (under the title bar) push the text down.
        scroll.automaticallyAdjustsContentInsets = false
        scroll.contentInsets = NSEdgeInsets(top: 0, left: 0, bottom: 240, right: 0)
        scroll.postsFrameChangedNotifications = true
        scroll.contentView.postsBoundsChangedNotifications = true
        return scroll
    }

    /// The text column, centred in the editor's area.
    static func centre(_ tv: NSTextView, in scroll: NSScrollView, top: CGFloat, column: CGFloat) {
        let w = scroll.contentSize.width
        let side = max(24, (w - column) / 2)
        // The container reaches `Console.hang` past the column on both sides.
        tv.textContainerInset = NSSize(width: max(0, side - Console.hang), height: top)
    }

    func updateNSView(_ view: NSScrollView, context: Context) {
        let c = context.coordinator
        guard let controller = c.controller else { return }
        controller.setMode(mode)
        controller.canWrite = canWrite
        if c.layout.top != top || c.layout.column != column {
            c.layout = (top, column)
            Self.centre(controller.textView, in: view, top: top, column: column)
        }
        // Authors in the raw view, refreshed as the note changes.
        let wantBlame = model.authorsOn && mode == .raw
        if wantBlame, c.blameRev != host.treeRev {
            c.blameRev = host.treeRev
            controller.showAuthors(host.blame(space, note))
        } else if !wantBlame, c.blameRev != -1 {
            c.blameRev = -1
            controller.showAuthors(nil)
        }
    }

    static func dismantleNSView(_ view: NSScrollView, coordinator: Coordinator) {
        coordinator.controller?.close()
        MainActor.assumeIsolated {
            // The next note's editor may already be in place.
            let bridge = AppModel.shared.editor
            if bridge.controller === coordinator.controller { bridge.clear() }
        }
    }
}

/// The raw pane of split view: a second editor on the note that mirrors the
/// main one, scrolling with it line for line.
struct RawPane: NSViewRepresentable {
    @EnvironmentObject var host: BikoHost
    @EnvironmentObject var model: AppModel
    @EnvironmentObject var bridge: EditorBridge
    let space: String
    let note: String
    let canWrite: Bool
    /// Which pane is leading a scroll, so the other doesn't answer back.
    static var leading = false

    final class Coordinator {
        var controller: EditorController?
        var observers: [NSObjectProtocol] = []
        var blameRev = -1
        deinit {
            for o in observers { NotificationCenter.default.removeObserver(o) }
        }
    }

    func makeCoordinator() -> Coordinator { Coordinator() }

    func makeNSView(context: Context) -> NSScrollView {
        let controller = EditorController(host: host, space: space, note: note, mode: .raw, canWrite: canWrite, ownsNote: false)
        controller.setMe(host.accountId)
        controller.textView.focusWhenShown = false
        context.coordinator.controller = controller
        bridge.raw = controller
        if let main = bridge.controller {
            main.peer = controller
            controller.peer = main
        }
        let scroll = EditorView.scrollView(for: controller.textView)
        controller.textView.textContainerInset = NSSize(width: 4, height: 76)
        context.coordinator.observers.append(NotificationCenter.default.addObserver(forName: NSView.boundsDidChangeNotification, object: scroll.contentView, queue: .main) { _ in
            MainActor.assumeIsolated {
                guard let main = bridge.controller, !RawPane.leading else { return }
                RawPane.leading = true
                main.alignTop(to: controller.topLocation())
                DispatchQueue.main.async { RawPane.leading = false }
            }
        })
        let host = NSHostingView(rootView: HStack {
            Text("MARKDOWN").font(.mono(11)).tracking(0.9).foregroundStyle(Color.muted)
            Spacer()
            Text("authors \(model.authorsOn ? "on" : "off")").font(.mono(11)).foregroundStyle(Color.muted)
        }.padding(.leading, 44).padding(.trailing, 24))
        host.frame = NSRect(x: 0, y: 0, width: 400, height: 20)
        host.translatesAutoresizingMaskIntoConstraints = false
        scroll.addSubview(host)
        NSLayoutConstraint.activate([
            host.leadingAnchor.constraint(equalTo: scroll.leadingAnchor),
            host.trailingAnchor.constraint(equalTo: scroll.trailingAnchor),
            host.topAnchor.constraint(equalTo: scroll.topAnchor, constant: 36),
        ])
        return scroll
    }

    func updateNSView(_ view: NSScrollView, context: Context) {
        let c = context.coordinator
        guard let controller = c.controller else { return }
        controller.canWrite = canWrite
        if bridge.controller?.peer !== controller, let main = bridge.controller {
            main.peer = controller
            controller.peer = main
        }
        if model.authorsOn, c.blameRev != host.treeRev {
            c.blameRev = host.treeRev
            controller.showAuthors(host.blame(space, note))
        } else if !model.authorsOn, c.blameRev != -1 {
            c.blameRev = -1
            controller.showAuthors(nil)
        }
    }

    static func dismantleNSView(_ view: NSScrollView, coordinator: Coordinator) {
        coordinator.controller?.close()
    }
}
