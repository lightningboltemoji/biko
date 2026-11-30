// The pages a tab can show besides a note (decisions/biko.md §2.4–2.5): a
// folder, the Start page, Trash with the workspace's own history, and a
// note's history.

import AppKit
import BikoCore
import BikoKit
import SwiftUI

func children(of parent: String?, in items: [TreeItem]) -> [TreeItem] {
    let kids = items.filter { $0.parent == parent }
    return kids.filter(\.isFolder) + kids.filter { !$0.isFolder }
}

func notes(under folder: String?, in items: [TreeItem]) -> [TreeItem] {
    guard let folder else { return items.filter { !$0.isFolder } }
    guard let at = items.firstIndex(where: { $0.id == folder }) else { return [] }
    let depth = items[at].depth
    var out: [TreeItem] = []
    for o in items[(at + 1)...] {
        if o.depth <= depth { break }
        if !o.isFolder { out.append(o) }
    }
    return out
}

/// Who changed a note and when: "jonas · 2m ago", the name in their colour.
struct ChangedBy: View {
    @EnvironmentObject var model: AppModel
    let item: TreeItem
    var dot = false

    var body: some View {
        HStack(spacing: 0) {
            if dot, let who = item.changed_by {
                Circle().fill(Color.person(who, me: model.me)).frame(width: 6, height: 6).padding(.trailing, 8)
            }
            if let name = item.changed_by_name {
                Text(item.changed_by_me ? "you" : name).foregroundStyle(dot ? Color.ink2 : Color.person(item.changed_by, me: model.me))
                Text(" · ")
            }
            Text(ago(item.changed_at))
        }
        .font(.mono(11.5))
        .foregroundStyle(Color.muted)
        .lineLimit(1)
    }
}

struct UnreadDot: View {
    var body: some View {
        Circle().fill(Color.ink).frame(width: 5, height: 5).accessibilityLabel("Changed since you last looked")
    }
}

// ---------------------------------------------------------------- folder

struct FolderPage: View {
    @EnvironmentObject var model: AppModel
    @EnvironmentObject var host: BikoHost
    let folder: String
    @State private var filter = ""
    @State private var selection: Set<String> = []

    var body: some View {
        let items = model.items
        if let it = items.first(where: { $0.id == folder }) {
            page(it, items)
        } else {
            Text("This folder is gone.").foregroundStyle(Color.muted).frame(maxWidth: .infinity, maxHeight: .infinity)
        }
    }

    /// The folder's contents in its own order, which biko-core sorts the tree by.
    private func rows(_ items: [TreeItem]) -> [TreeItem] {
        let kids = children(of: folder, in: items)
        let q = filter.trimmingCharacters(in: .whitespaces).lowercased()
        return q.isEmpty ? kids : kids.filter { $0.title.lowercased().contains(q) }
    }

    @ViewBuilder
    private func page(_ it: TreeItem, _ items: [TreeItem]) -> some View {
        let shown = rows(items)
        let stats = model.space.map { host.noteStats($0, shown.compactMap(\.note)) } ?? [:]
        let count = notes(under: folder, in: items).count
        ZStack(alignment: .bottom) {
            ScrollView {
                VStack(alignment: .leading, spacing: 0) {
                    Text(([model.currentSpace?.name ?? ""] + ancestors(of: folder, in: items).map(\.title)).joined(separator: " / ") + " /")
                        .font(.mono(11.5)).foregroundStyle(Color.muted)
                    HStack(alignment: .bottom) {
                        VStack(alignment: .leading, spacing: 8) {
                            HStack(spacing: 10) {
                                Text(it.title).font(.sans(26, weight: 600)).tracking(-0.5).foregroundStyle(Color.head)
                                if model.isPinned(folder) { Image(systemName: "pin.fill").font(.system(size: 12)).foregroundStyle(Color.accent) }
                            }
                            HStack(spacing: 8) {
                                Text("\(count) \(count == 1 ? "note" : "notes") ·")
                                SharedWith()
                            }
                            .font(.mono(11.5)).foregroundStyle(Color.muted)
                        }
                        Spacer()
                        HStack(spacing: 6) {
                            Button { model.newNote(in: folder) } label: {
                                HStack(spacing: 8) {
                                    Image(systemName: "plus").foregroundStyle(Color.accent)
                                    Text("New note")
                                    Kbd(keys: "⌘N")
                                }
                            }
                            .buttonStyle(ConsoleButtonStyle(height: 30)).disabled(!model.canWrite)
                            Button("New folder") { model.newFolder(in: folder) }.buttonStyle(ConsoleButtonStyle(height: 30)).disabled(!model.canWrite)
                            Button("Share") { model.overlay = .share }.buttonStyle(ConsoleButtonStyle(height: 30))
                            Menu {
                                Button("Rename…") { model.overlay = .rename(folder) }.disabled(!model.canWrite)
                                Button(model.isPinned(folder) ? "Unpin" : "Pin") { model.togglePin(folder) }
                                Button("Move to…") { model.overlay = .move([folder]) }.disabled(!model.canWrite)
                                Button("Folder Settings…") { model.overlay = .folderSettings(folder) }
                                Divider()
                                Button("Move Folder to Trash", role: .destructive) { model.trash([folder]) }.disabled(!model.canWrite)
                            } label: { Image(systemName: "ellipsis") }
                            .menuStyle(.borderlessButton).menuIndicator(.hidden).fixedSize()
                            .frame(width: 30, height: 30)
                            .overlay(RoundedRectangle(cornerRadius: 6).strokeBorder(Color.control))
                        }
                    }
                    .padding(.top, 6)
                    HStack(spacing: 8) {
                        HStack(spacing: 8) {
                            Image(systemName: "magnifyingglass").font(.system(size: 11)).foregroundStyle(Color.muted)
                            TextField("Filter \(it.title)", text: $filter).textFieldStyle(.plain).font(.sans(13))
                        }
                        .padding(.horizontal, 10).frame(width: 360, height: 32)
                        .overlay(RoundedRectangle(cornerRadius: 6).strokeBorder(Color.control))
                        Spacer()
                        let settings = model.space.flatMap { host.folderSettings($0, folder) }
                        Menu {
                            Button { model.setSort(folder, nil) } label: {
                                if settings?.own.sort == nil { Label("As the Folder Above", systemImage: "checkmark") } else { Text("As the Folder Above") }
                            }
                            Divider()
                            ForEach(FolderSort.allCases) { s in
                                Button { model.setSort(folder, s) } label: {
                                    if settings?.own.sort == s { Label(s.label, systemImage: "checkmark") } else { Text(s.label) }
                                }
                            }
                            Divider()
                            Button("Folder Settings…") { model.overlay = .folderSettings(folder) }
                        } label: {
                            Text("Sort  \((settings?.sort ?? .manual).short)")
                        }
                        .menuStyle(.borderlessButton).fixedSize().font(.sans(12.5))
                        .disabled(!model.canWrite)
                    }
                    .padding(.top, 28).padding(.bottom, 6)
                    header
                    ForEach(shown) { row($0, stats: stats, items: items) }
                    if shown.isEmpty {
                        Text(filter.isEmpty ? "Nothing here yet." : "Nothing matches.").foregroundStyle(Color.muted).padding(.top, 20).padding(.leading, 10)
                    }
                    Text("drag rows onto a pinned folder or a path segment to move · ⇧-click selects a range")
                        .font(.mono(11)).foregroundStyle(Color.muted).padding(.top, 16).padding(.leading, 10)
                }
                .frame(maxWidth: 1040, alignment: .leading)
                .padding(.horizontal, 40)
                .padding(.top, 36)
                .padding(.bottom, 140)
                .frame(maxWidth: .infinity)
            }
            if !selection.isEmpty { bulkBar }
        }
    }

    private var header: some View {
        HStack(spacing: 0) {
            Color.clear.frame(width: 36)
            MonoLabel(text: "Name").frame(maxWidth: .infinity, alignment: .leading)
            MonoLabel(text: "Last change").frame(width: 190, alignment: .leading)
            MonoLabel(text: "Words").frame(width: 80, alignment: .trailing)
            MonoLabel(text: "Live").frame(width: 60, alignment: .trailing).padding(.trailing, 10)
        }
        .padding(.vertical, 8)
        .hairline(.bottom, .rule)
    }

    private func row(_ k: TreeItem, stats: [String: NoteStats], items: [TreeItem]) -> some View {
        let on = selection.contains(k.id)
        let live = k.note.flatMap { n in model.space.map { host.people($0, n) } } ?? []
        return HStack(spacing: 0) {
            Toggle("", isOn: Binding(get: { on }, set: { v in if v { selection.insert(k.id) } else { selection.remove(k.id) } }))
                .toggleStyle(.checkbox).labelsHidden().frame(width: 36)
            VStack(alignment: .leading, spacing: 3) {
                HStack(spacing: 8) {
                    Image(systemName: k.isFolder ? "folder" : "doc").font(.system(size: 12)).foregroundStyle(Color.muted)
                    Text(k.title).font(.sans(13.5, weight: 500)).foregroundStyle(Color.ink).lineLimit(1)
                    if k.unread { UnreadDot() }
                    if model.isPinned(k.id) { Image(systemName: "pin.fill").font(.system(size: 9)).foregroundStyle(Color.accent) }
                }
                Text(k.isFolder ? "\(children(of: k.id, in: items).count) items" : (k.note.flatMap { stats[$0]?.preview }.flatMap { $0.isEmpty ? nil : $0 } ?? "Empty"))
                    .font(.sans(12.5)).foregroundStyle(Color.muted).lineLimit(1).padding(.leading, 22)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            Group {
                if k.isFolder { Text(ago(k.changed_at)).font(.mono(11.5)).foregroundStyle(Color.ink2) } else { ChangedBy(item: k, dot: true) }
            }
            .frame(width: 190, alignment: .leading)
            Text(k.note.flatMap { stats[$0] }.map { $0.words.formatted() } ?? "").font(.mono(11.5)).foregroundStyle(Color.ink2).monospacedDigit()
                .frame(width: 80, alignment: .trailing)
            HStack(spacing: 3) {
                ForEach(live, id: \.account) { p in Circle().fill(Color.person(p.account, me: model.me)).frame(width: 6, height: 6) }
            }
            .frame(width: 60, alignment: .trailing).padding(.trailing, 10)
        }
        .padding(.vertical, 11)
        .background(on ? Color.raise : .clear)
        .hairline(.bottom, .press)
        .contentShape(Rectangle())
        .onTapGesture { model.open(item: k, newTab: NSEvent.modifierFlags.contains(.command)) }
        .draggable(on ? selection.joined(separator: ",") : k.id)
        .dropDestination(for: String.self) { ids, _ in
            guard k.isFolder else { return false }
            model.move(ids.flatMap { $0.split(separator: ",").map(String.init) }.filter { $0 != k.id }, to: k.id)
            return true
        }
        .contextMenu { ItemMenu(item: k) }
    }

    private var bulkBar: some View {
        HStack(spacing: 2) {
            Text("\(selection.count) selected").font(.mono(11.5)).foregroundStyle(Color.ink).padding(.horizontal, 10)
            Rectangle().fill(Color.control).frame(width: 1, height: 18).padding(.horizontal, 4)
            Button { model.overlay = .move(Array(selection)) } label: { HStack { Text("Move"); Kbd(keys: "⇧⌘M") } }
                .buttonStyle(ConsoleButtonStyle(kind: .quiet, height: 30)).disabled(!model.canWrite)
            Button("Pin") { model.pinAll(Array(selection)) }.buttonStyle(ConsoleButtonStyle(kind: .quiet, height: 30))
            Button("Duplicate") { model.duplicate(Array(selection)); selection = [] }.buttonStyle(ConsoleButtonStyle(kind: .quiet, height: 30)).disabled(!model.canWrite)
            Button("Delete") { model.trash(Array(selection)); selection = [] }.buttonStyle(ConsoleButtonStyle(kind: .danger, height: 30)).disabled(!model.canWrite)
            Rectangle().fill(Color.control).frame(width: 1, height: 18).padding(.horizontal, 4)
            IconButton(symbol: "xmark", label: "Clear selection (Esc)", size: 30) { selection = [] }
        }
        .foregroundStyle(Color.ink)
        .padding(4)
        .popoverCard()
        .padding(.bottom, 16)
    }
}

/// Who the workspace is shared with: "shared with (M)(J) maya, jonas · can edit".
struct SharedWith: View {
    @EnvironmentObject var model: AppModel
    @EnvironmentObject var host: BikoHost

    var body: some View {
        let others = model.space.map { host.members[$0] ?? [] }?.filter { !$0.is_me } ?? []
        Group {
            if others.isEmpty {
                Text("only you")
            } else {
                HStack(spacing: 8) {
                    Text("shared with")
                    HStack(spacing: -4) {
                        ForEach(others.prefix(6), id: \.account_id) { m in Avatar(name: m.username, color: Color.person(m.account_id, me: model.me), size: 18) }
                    }
                    Text("\(others.map(\.username).joined(separator: ", ")) · \(others.allSatisfy { $0.role == .viewer } ? "can view" : "can edit")")
                }
            }
        }
        .task(id: model.space) { if let s = model.space { await host.refreshMembers(s) } }
    }
}

/// One menu per item, wherever it's opened from (decisions/biko.md §2.4).
struct ItemMenu: View {
    @EnvironmentObject var model: AppModel
    let item: TreeItem

    var body: some View {
        if item.isFolder {
            Button("New Note Here") { model.newNote(in: item.id) }.disabled(!model.canWrite)
            Button("New Folder Here") { model.newFolder(in: item.id) }.disabled(!model.canWrite)
            Divider()
        }
        Button("Open") { model.open(item: item) }
        Button("Open in New Tab") { model.open(item: item, newTab: true) }
        Divider()
        Button(model.isPinned(item.id) ? "Unpin" : "Pin") { model.togglePin(item.id) }
        Button("Rename…") { model.overlay = .rename(item.id) }.disabled(!model.canWrite)
        if !item.isFolder { Button("Duplicate") { model.duplicate([item.id]) }.disabled(!model.canWrite) }
        Button("Move to…") { model.overlay = .move([item.id]) }.disabled(!model.canWrite)
        if item.isFolder { Button("Folder Settings…") { model.overlay = .folderSettings(item.id) } }
        Divider()
        Button("Share…") { model.overlay = .share }
        if let n = item.note {
            Button("Copy Link") { model.copyLink(note: n) }
            Button("History") { model.history(note: n) }
        }
        Divider()
        Button("Move to Trash", role: .destructive) { model.trash([item.id]) }.disabled(!model.canWrite)
    }
}

// ---------------------------------------------------------------- start

/// The Start page (⌘T): Go to as a page, then the workspace to work in.
/// Recent notes are a quiet strip of cards; most of the page is the workspace
/// two levels at a time, where notes and folders are made, sorted, arranged
/// and moved.
struct StartPage: View {
    @EnvironmentObject var model: AppModel
    @EnvironmentObject var host: BikoHost
    @State private var query = ""
    @State private var at = ColumnsAt()
    @State private var ready = false

    var body: some View {
        let items = model.items
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: 10) {
                Image(systemName: "magnifyingglass").font(.system(size: 14)).foregroundStyle(Color.muted)
                TextField("Go to note, folder or heading", text: $query).textFieldStyle(.plain).font(.sans(15))
                    .onSubmit { if let r = GoToResults.compute(query, model: model).first { r.run(false) } }
                Kbd(keys: "⌘K", chip: true)
            }
            .padding(.horizontal, 12).frame(height: 46)
            .background(Color.raise, in: RoundedRectangle(cornerRadius: 12))
            .overlay(RoundedRectangle(cornerRadius: 12).strokeBorder(Color.rule))
            if !query.trimmingCharacters(in: .whitespaces).isEmpty {
                ScrollView { ResultList(results: GoToResults.compute(query, model: model)) }.padding(.top, 12)
            } else {
                recent(items)
                browse(items)
            }
        }
        .foregroundStyle(Color.ink)
        .frame(maxWidth: 1040, alignment: .leading)
        .padding(.horizontal, 40)
        .padding(.top, 40)
        .padding(.bottom, 28)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
        .onAppear {
            guard let space = model.space else { return }
            at = model.startAt[space] ?? .on(model.lastFolder(space), in: items)
            ready = true
        }
        .onChange(of: at) { _, next in
            guard let space = model.space else { return }
            model.startAt[space] = next
            // New note goes here from now on, and the page opens here next time.
            model.rememberFolder(next.sel ?? next.base.last)
        }
    }

    @ViewBuilder
    private func recent(_ items: [TreeItem]) -> some View {
        let pins = model.pins
        let recent = Array(items.filter { !$0.isFolder }.sorted { $0.changed_at > $1.changed_at }.prefix(10))
        if !recent.isEmpty || !pins.isEmpty {
            HStack(spacing: 10) {
                MonoLabel(text: "Recent")
                if !pins.isEmpty {
                    Text("·").foregroundStyle(Color.separatorInk)
                    ForEach(pins) { p in
                        Button {
                            if p.isFolder { model.open(.folder(p.id)) } else if let n = p.note { model.openPinned(note: n) }
                        } label: {
                            HStack(spacing: 5) {
                                Image(systemName: "pin.fill").font(.system(size: 8)).foregroundStyle(Color.accent)
                                Text(p.title).lineLimit(1)
                                if p.unread { UnreadDot() }
                            }
                            .font(.sans(12)).foregroundStyle(Color.ink2)
                            .padding(.horizontal, 8).frame(height: 22)
                            .background(Color.raise, in: Capsule())
                        }
                        .buttonStyle(.plain)
                    }
                }
            }
            .padding(.top, 24).padding(.bottom, 8)
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 8) {
                    ForEach(recent) { r in RecentCard(item: r, items: items) }
                }
            }
            .mask(LinearGradient(stops: [.init(color: .black, location: 0.94), .init(color: .clear, location: 1)], startPoint: .leading, endPoint: .trailing))
        }
    }

    @ViewBuilder
    private func browse(_ items: [TreeItem]) -> some View {
        let here = at.valid(in: items).sel ?? at.valid(in: items).base.last
        let hereTitle = here.flatMap { f in items.first { $0.id == f }?.title } ?? (model.currentSpace?.name ?? "")
        let trash = model.space.map(host.trash) ?? []
        HStack(spacing: 6) {
            MonoLabel(text: "Browse")
            Spacer()
            if model.canWrite {
                Button { model.newNote(in: here) } label: {
                    HStack(spacing: 7) {
                        Image(systemName: "doc.badge.plus").foregroundStyle(Color.accent)
                        Text("New note in ") + Text(hereTitle).bold()
                        Kbd(keys: "⌘N")
                    }
                }
                .buttonStyle(ConsoleButtonStyle(height: 30))
                Button { model.newFolder(in: here) } label: {
                    Label("New folder", systemImage: "folder.badge.plus")
                }
                .buttonStyle(ConsoleButtonStyle(height: 30))
            }
            Button { model.overlay = .folderSettings(here) } label: {
                Label(here == nil ? "Workspace settings" : "Folder settings", systemImage: "gearshape")
            }
            .buttonStyle(ConsoleButtonStyle(height: 30))
            Button { model.open(.trash, newTab: NSEvent.modifierFlags.contains(.command)) } label: {
                HStack(spacing: 6) {
                    Image(systemName: "trash")
                    Text("Trash")
                    Text("\(trash.count)").font(.mono(11)).foregroundStyle(Color.muted)
                }
            }
            .buttonStyle(ConsoleButtonStyle(height: 30))
        }
        .padding(.top, 24).padding(.bottom, 8)
        Group {
            if ready { Columns(at: $at) }
        }
        .frame(maxWidth: .infinity, minHeight: 340, maxHeight: .infinity)
        .background(Color.pop, in: RoundedRectangle(cornerRadius: 10))
        .overlay(RoundedRectangle(cornerRadius: 10).strokeBorder(Color.rule))
        .clipShape(RoundedRectangle(cornerRadius: 10))
    }
}

/// A recent note, as a small card in the Start page's strip.
struct RecentCard: View {
    @EnvironmentObject var model: AppModel
    @EnvironmentObject var host: BikoHost
    let item: TreeItem
    let items: [TreeItem]
    @State private var hover = false

    var body: some View {
        let path = ancestors(of: item.id, in: items).map(\.title).joined(separator: " / ")
        let live = item.note.flatMap { n in model.space.map { host.people($0, n) } } ?? []
        Button { model.open(item: item, newTab: NSEvent.modifierFlags.contains(.command)) } label: {
            VStack(alignment: .leading, spacing: 3) {
                HStack(spacing: 6) {
                    Text(item.title).font(.sans(13, weight: item.unread ? 500 : 400)).foregroundStyle(hover ? Color.ink : Color.ink2).lineLimit(1)
                    if item.unread { UnreadDot() }
                }
                Text(path.isEmpty ? "top level" : path).font(.mono(10.5)).foregroundStyle(Color.faint).lineLimit(1)
                HStack(spacing: 5) {
                    ChangedBy(item: item).font(.mono(10.5))
                    ForEach(live, id: \.account) { p in Circle().fill(Color.person(p.account, me: model.me)).frame(width: 6, height: 6) }
                }
            }
            .padding(.horizontal, 11).padding(.vertical, 9)
            .frame(width: 200, alignment: .leading)
            .background(hover ? Color.raise : .clear, in: RoundedRectangle(cornerRadius: 8))
            .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(hover ? Color.rule : Color.chrome))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .onHover { hover = $0 }
        .help(path.isEmpty ? item.title : "\(path) / \(item.title)")
    }
}

// ---------------------------------------------------------------- trash

struct TrashPage: View {
    @EnvironmentObject var model: AppModel
    @EnvironmentObject var host: BikoHost
    @State private var showHistory = false

    var body: some View {
        let items: [TreeItem] = { _ = host.treeRev; return model.space.map(host.trash) ?? [] }()
        PageShell(title: "Trash") {
            Text("\(items.count) \(items.count == 1 ? "item" : "items") · each is deleted for good 30 days after it went")
                .font(.mono(11.5)).foregroundStyle(Color.muted).padding(.bottom, 20)
            ForEach(items) { it in
                HStack(spacing: 12) {
                    Image(systemName: it.isFolder ? "folder" : "doc").font(.system(size: 12)).foregroundStyle(Color.muted)
                    Text(it.title).font(.sans(13.5, weight: 500)).foregroundStyle(Color.ink)
                    Spacer()
                    if let t = it.trashed_at {
                        let days = max(0, 30 - Int((Date().timeIntervalSince1970 * 1000 - Double(t)) / 86_400_000))
                        Text("\(ago(t)) · \(days)d left").font(.mono(11.5)).foregroundStyle(Color.muted)
                    }
                    Button("Restore") { act { try $0.restoreNode(spaceId: model.space ?? "", node: it.id) } }.buttonStyle(ConsoleButtonStyle())
                    Button("Delete now") { act { try $0.deleteNode(spaceId: model.space ?? "", node: it.id) } }.buttonStyle(ConsoleButtonStyle(kind: .danger))
                }
                .padding(.vertical, 10)
                .hairline(.bottom, .press)
                .disabled(!model.canWrite)
            }
            if items.isEmpty { Text("The Trash is empty.").foregroundStyle(Color.muted) }
            Button { showHistory.toggle() } label: {
                HStack(spacing: 8) {
                    Image(systemName: "chevron.right").font(.system(size: 9, weight: .bold)).rotationEffect(.degrees(showHistory ? 90 : 0))
                    MonoLabel(text: "Workspace history")
                    Text("deleted for good, renamed or moved? find it as it was").font(.mono(11.5)).foregroundStyle(Color.muted)
                }
            }
            .buttonStyle(.plain)
            .padding(.top, 48)
            if showHistory, let space = model.space { WorkspaceHistory(space: space).padding(.top, 16) }
        }
    }

    private func act(_ f: (BikoEngine) throws -> Void) {
        do { try host.call(f) } catch { model.say(error.localizedDescription) }
    }
}

/// The workspace as it was at a moment, with what's since gone restorable.
struct WorkspaceHistory: View {
    @EnvironmentObject var model: AppModel
    @EnvironmentObject var host: BikoHost
    let space: String
    @State private var sessions: [HistorySession]?
    @State private var picked: HistorySession?

    var body: some View {
        let past: [TreeItem] = picked.flatMap { p in decodeJSON([TreeItem].self, (try? host.engine.indexPreview(spaceId: space, seq: p.seq)) ?? "[]") } ?? []
        let now = Set(host.tree(space).map { "\($0.id)|\($0.title)|\($0.parent ?? "")" })
        HStack(alignment: .top, spacing: 0) {
            ScrollView {
                VStack(alignment: .leading, spacing: 2) {
                    if sessions == nil { Text("Loading…").foregroundStyle(Color.muted).padding(12) }
                    ForEach(sessions ?? []) { s in
                        HoverRow(selected: picked?.seq == s.seq, height: 40, action: { picked = s }) {
                            VStack(alignment: .leading, spacing: 2) {
                                Text(when(s.end)).font(.sans(12.5)).foregroundStyle(Color.ink)
                                Text(s.author == model.me ? "you" : s.author_name).font(.mono(11)).foregroundStyle(Color.person(s.author, me: model.me))
                            }
                        }
                    }
                }
                .padding(6)
            }
            .frame(width: 210)
            .background(Color.pop)
            Rectangle().fill(Color.selectedRow).frame(width: 1)
            ScrollView {
                VStack(alignment: .leading, spacing: 0) {
                    if picked == nil { Text("Pick a moment to see the workspace as it was.").foregroundStyle(Color.muted).padding(24) }
                    ForEach(past) { it in
                        let changed = !now.contains("\(it.id)|\(it.title)|\(it.parent ?? "")") || it.trashed_at != nil
                        HStack(spacing: 8) {
                            Image(systemName: it.isFolder ? "folder" : "doc").font(.system(size: 11)).foregroundStyle(Color.muted)
                            Text(it.title).foregroundStyle(changed ? Color.ink : Color.muted)
                            Spacer()
                            if changed, model.canWrite, let p = picked {
                                Button("Restore") {
                                    do {
                                        try host.call { try $0.restoreNodeVersion(spaceId: space, seq: p.seq, node: it.id) }
                                        model.say("Restored “\(it.title)”")
                                    } catch { model.say(error.localizedDescription) }
                                }
                                .buttonStyle(ConsoleButtonStyle(height: 24))
                            }
                        }
                        .padding(.leading, 10 + CGFloat(it.depth) * 16)
                        .padding(.trailing, 8)
                        .frame(height: 32)
                    }
                }
                .padding(8)
            }
        }
        .frame(height: 420)
        .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(Color.control))
        .clipShape(RoundedRectangle(cornerRadius: 8))
        .task {
            sessions = (try? await host.op { try $0.history(op: $1, spaceId: space, note: nil) }.get([HistorySession].self)) ?? []
        }
    }
}

// ---------------------------------------------------------------- history

struct HistoryPage: View {
    @EnvironmentObject var model: AppModel
    @EnvironmentObject var host: BikoHost
    let note: String
    @State private var sessions: [HistorySession]?
    @State private var pickSeq: UInt64?
    @State private var compare = true
    @State private var authors = true
    @State private var confirm = false

    private var list: [HistorySession] { sessions ?? [] }
    private var at: Int? { list.firstIndex { $0.seq == pickSeq } }
    private var pick: HistorySession? { at.map { list[$0] } }

    var body: some View {
        let space = model.space ?? ""
        let before = at.flatMap { list[safe: $0 + 1] }
        let preview: VersionPreview? = pick.flatMap { p in
            decodeJSON(VersionPreview.self, (try? host.engine.historyPreview(spaceId: space, note: note, seq: p.seq, baseSeq: p.first_seq > 0 ? p.first_seq - 1 : 0)) ?? "")
        }
        let color: Color = pick.map { authors ? Color.person($0.author, me: model.me) : .accent } ?? .accent
        VStack(spacing: 0) {
            HStack(alignment: .top, spacing: 0) {
                changes(preview, before: before, color: color).frame(width: Console.outline)
                ScrollView {
                    if let preview {
                        VersionText(preview: preview, marks: compare && before != nil, color: color)
                            .frame(maxWidth: 600, alignment: .leading)
                            .padding(.top, 48).padding(.bottom, 160)
                            .frame(maxWidth: .infinity)
                    }
                }
            }
            if confirm, let p = pick {
                HStack(spacing: 14) {
                    Image(systemName: "arrow.uturn.backward").foregroundStyle(Color.accent)
                    (Text("Restore this version? ").bold().foregroundStyle(Color.head)
                        + Text("The current version stays in history\(list.first.map { " as \(when($0.end))" } ?? "").").foregroundStyle(Color.ink2))
                        .font(.sans(13))
                    Spacer()
                    Button { restore(p) } label: { HStack { Text("Restore"); Text("↵").font(.mono(11)) } }
                        .buttonStyle(ConsoleButtonStyle(kind: .primary)).keyboardShortcut(.return, modifiers: [])
                    Button("Copy text") {
                        NSPasteboard.general.clearContents()
                        NSPasteboard.general.setString(preview?.text ?? "", forType: .string)
                        model.say("Copied the version's text")
                    }
                    .buttonStyle(ConsoleButtonStyle())
                    Button { confirm = false } label: { HStack { Text("Cancel"); Kbd(keys: "esc") } }.buttonStyle(ConsoleButtonStyle(kind: .quiet))
                }
                .padding(.vertical, 10).padding(.leading, 24).padding(.trailing, 14)
                .background(Color.accent.opacity(0.07))
                .hairline(.top, Color.accent.opacity(0.35))
            }
            timeline
            statusBar
        }
        .task { await load() }
        .onChange(of: host.treeRev) { _, _ in Task { await load() } }
        .onExitCommand { if confirm { confirm = false } else { leave() } }
    }

    private func load() async {
        let space = model.space ?? ""
        let r = await host.op { try $0.history(op: $1, spaceId: space, note: note) }
        let l = (try? r.get([HistorySession].self)) ?? []
        sessions = l
        if pickSeq == nil || !l.contains(where: { $0.seq == pickSeq }) { pickSeq = l.first?.seq }
    }

    private func leave() { if let s = model.space { model.tabs.replace(s, .note(note: note)); model.placeChanged() } }

    private func restore(_ p: HistorySession) {
        let space = model.space ?? ""
        do {
            try host.call { try $0.restoreVersion(spaceId: space, note: note, seq: p.seq) }
            leave()
            model.say("Restored the version from \(when(p.end))")
        } catch { model.say(error.localizedDescription) }
    }

    private func changes(_ preview: VersionPreview?, before: HistorySession?, color: Color) -> some View {
        VStack(alignment: .leading, spacing: 0) {
            MonoLabel(text: pick.map { "Changed in \(when($0.end).replacingOccurrences(of: "Today ", with: "").replacingOccurrences(of: "Yesterday ", with: ""))" } ?? "History")
                .padding(.bottom, 12)
            if sessions == nil { Text("Loading…").foregroundStyle(Color.muted) }
            if sessions?.isEmpty == true { Text("No history yet.").foregroundStyle(Color.muted) }
            ForEach(preview?.sections ?? [], id: \.self) { c in
                HStack(spacing: 10) {
                    Text(c.kind == "added" ? "+" : c.kind == "removed" ? "−" : "~").foregroundStyle(color).frame(width: 12)
                    Text(c.number).foregroundStyle(Color.faint).frame(width: 26, alignment: .leading)
                    Text(c.title).foregroundStyle(Color.bodyInk).lineLimit(1)
                    Spacer()
                    if c.kind != "removed" { Text("+\(c.added)\(c.removed > 0 ? " −\(c.removed)" : "")").font(.mono(11)).foregroundStyle(Color.muted) }
                }
                .frame(height: 28)
            }
            Toggle(isOn: $compare) { Text(before.map { "Compare with \(when($0.end))" } ?? "Show changes") }
                .toggleStyle(.switch).controlSize(.mini).tint(.accent)
                .padding(.top, 20).hairline(.top).padding(.top, 4)
            Toggle("Show authors", isOn: $authors).toggleStyle(.switch).controlSize(.mini).tint(.accent).padding(.top, 8)
            if let p = pick, !p.verified {
                Text("Unverified author: this version isn't signed by \(p.author_name).").font(.mono(11)).foregroundStyle(Color.danger).padding(.top, 16)
            }
            Spacer()
        }
        .font(.mono(12))
        .foregroundStyle(Color.ink2)
        .padding(.top, 40).padding(.leading, 24).padding(.trailing, 16)
    }

    private var timeline: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: 14) {
                Text("HISTORY").tracking(0.9).foregroundStyle(Color.muted)
                if let p = pick {
                    HStack(spacing: 8) {
                        RoundedRectangle(cornerRadius: 2).fill(Color.person(p.author, me: model.me)).frame(width: 8, height: 8)
                        Text("\(when(p.end)) · ") + Text(p.author == model.me ? "you" : p.author_name).foregroundColor(Color.person(p.author, me: model.me))
                            + Text(" · +\(p.added)\(p.removed > 0 ? " −\(p.removed)" : "")")
                        if at == 0 { Text("· current").foregroundStyle(Color.muted) }
                    }
                    .foregroundStyle(Color.ink)
                    if let name = p.name {
                        Label(name, systemImage: "tag").font(.mono(11)).padding(.horizontal, 6).frame(height: 20)
                            .background(Color.press, in: RoundedRectangle(cornerRadius: 4))
                            .overlay(RoundedRectangle(cornerRadius: 4).strokeBorder(Color.control))
                    }
                }
                IconButton(symbol: "chevron.left", label: "Previous version", size: 26) { step(1) }.disabled((at ?? list.count) >= list.count - 1)
                IconButton(symbol: "chevron.right", label: "Next version", size: 26) { step(-1) }.disabled((at ?? 0) <= 0)
                Spacer()
                Button(pick?.name == nil ? "Name version" : "Rename version") {
                    if let p = pick { model.overlay = .nameVersion(note: note, seq: p.seq, current: p.name ?? "") }
                }
                .buttonStyle(ConsoleButtonStyle()).disabled(pick == nil || !model.canWrite)
                Button("Restore…") { confirm.toggle() }
                    .buttonStyle(ConsoleButtonStyle(kind: confirm ? .quiet : .primary)).disabled(pick == nil || at == 0 || !model.canWrite)
                IconButton(symbol: "xmark", label: "Close history (Esc)", size: 28) { leave() }
            }
            .font(.mono(11.5))
            .padding(.leading, 24).padding(.trailing, 14).padding(.top, 10).padding(.bottom, 6)
            Timeline(sessions: list, pick: pickSeq, me: model.me) { pickSeq = $0; confirm = false }
                .frame(height: 108)
        }
        .background(Color(nsColor: Console.hex(0x121315)))
        .hairline(.top)
    }

    private var statusBar: some View {
        HStack(spacing: 10) {
            if let p = pick, at != 0 {
                Text("VIEWING \(when(p.end).uppercased())").tracking(0.6).foregroundStyle(Color.accent)
                Text("· esc to return to now")
            } else {
                PathBar()
            }
            Spacer()
            SyncState()
        }
        .font(.mono(11.5))
        .foregroundStyle(Color.muted)
        .padding(.horizontal, 8)
        .frame(height: 32)
        .hairline(.top)
    }

    private func step(_ d: Int) {
        guard let i = at, list.indices.contains(i + d) else { return }
        pickSeq = list[i + d].seq
        confirm = false
    }
}

/// A version of a note with what changed marked: insertions tinted,
/// deletions struck through where they were.
struct VersionText: View {
    let preview: VersionPreview
    let marks: Bool
    let color: Color

    var body: some View {
        if marks {
            preview.spans.reduce(Text("")) { t, s in
                switch s.kind {
                case "added": t + Text(s.text).foregroundColor(Color.head).underline(color: color.opacity(0.7))
                case "removed": t + Text(s.text).foregroundColor(Color.muted).strikethrough(color: .danger)
                default: t + Text(s.text)
                }
            }
            .font(.sans(15)).foregroundStyle(Color.bodyInk).lineSpacing(10).textSelection(.enabled)
        } else {
            Text(preview.text).font(.sans(15)).foregroundStyle(Color.bodyInk).lineSpacing(10).textSelection(.enabled)
        }
    }
}

/// Sessions by day: one column per day with edits, longer gaps collapsed,
/// one bar per session in its author's colour and as tall as its change.
struct Timeline: View {
    let sessions: [HistorySession]
    let pick: UInt64?
    let me: String?
    let choose: (UInt64) -> Void

    private struct Day: Identifiable {
        var id: Int
        var label: String
        var gap: Bool
        var sessions: [HistorySession]
    }

    private var days: [Day] {
        let cal = Calendar.current
        var out: [Day] = []
        var prev: Date?
        let ordered = sessions.reversed()
        var groups: [(Date, [HistorySession])] = []
        for s in ordered {
            let d = cal.startOfDay(for: Date(timeIntervalSince1970: Double(s.end) / 1000))
            if let last = groups.last, last.0 == d { groups[groups.count - 1].1.append(s) } else { groups.append((d, [s])) }
        }
        for (d, list) in groups {
            if let prev, let gap = cal.dateComponents([.day], from: prev, to: d).day, gap > 1 {
                out.append(Day(id: out.count, label: "\(gap - 1) \(gap - 1 == 1 ? "DAY" : "DAYS")", gap: true, sessions: []))
            }
            let label = cal.isDateInToday(d) ? "TODAY" : cal.isDateInYesterday(d) ? "YESTERDAY" : d.formatted(.dateTime.month(.abbreviated).day()).uppercased()
            out.append(Day(id: out.count, label: label, gap: false, sessions: list))
            prev = d
        }
        return out
    }

    var body: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 0) {
                ForEach(days) { day in
                    if day.gap {
                        Text(day.label).font(.mono(10.5)).tracking(0.6).foregroundStyle(Color.muted)
                            .padding(.leading, 8).padding(.top, 6)
                            .frame(width: 72, height: 96, alignment: .topLeading)
                            .background(Color(nsColor: Console.hex(0x141517)))
                            .hairline(.leading, .selectedRow)
                    } else {
                        column(day).frame(width: max(220, CGFloat(day.sessions.count) * 60), height: 96).hairline(.leading, .selectedRow)
                    }
                }
            }
            .padding(.horizontal, 24)
        }
    }

    private func column(_ day: Day) -> some View {
        let hours = day.sessions.map { s -> Double in
            let c = Calendar.current.dateComponents([.hour, .minute], from: Date(timeIntervalSince1970: Double(s.end) / 1000))
            return Double(c.hour ?? 0) + Double(c.minute ?? 0) / 60
        }
        let from = min(6, floor(hours.min() ?? 6))
        let to = max(22, ceil(hours.max() ?? 22))
        // Spread ticks too close to tell apart.
        var lefts: [Double] = []
        for h in hours {
            let p = 0.02 + (h - from) / (to - from) * 0.96
            lefts.append(max(p, (lefts.last ?? -1) + 0.022))
        }
        return GeometryReader { geo in
            ZStack(alignment: .topLeading) {
                Text(day.label).font(.mono(10.5)).tracking(0.6).foregroundStyle(Color.muted).padding(.leading, 8).padding(.top, 6)
                Rectangle().fill(Color.rule).frame(height: 1).offset(y: geo.size.height - 20)
                ForEach(Array(day.sessions.enumerated()), id: \.element.seq) { i, s in
                    let x = geo.size.width * min(0.98, lefts[i])
                    let h = min(56, 12 + Double(s.added + s.removed) * 0.5)
                    let on = s.seq == pick
                    Button { choose(s.seq) } label: {
                        UnevenRoundedRectangle(topLeadingRadius: 2, topTrailingRadius: 2)
                            .fill(Color.person(s.author, me: me))
                            .frame(width: 4, height: h)
                    }
                    .buttonStyle(.plain)
                    .position(x: x, y: geo.size.height - 21 - h / 2)
                    .help("\(when(s.end)) · \(s.author == me ? "you" : s.author_name) · +\(s.added)\(s.removed > 0 ? " −\(s.removed)" : "")\(s.name.map { " · \($0)" } ?? "")")
                    if on {
                        Rectangle().fill(Color.accent).frame(width: 1, height: geo.size.height - 43).position(x: x, y: 22 + (geo.size.height - 43) / 2)
                        Circle().fill(Color.accent).frame(width: 9, height: 9).position(x: x, y: 22)
                    }
                    if let name = s.name {
                        Label(name, systemImage: "tag").font(.mono(10.5)).foregroundStyle(Color.ink).padding(.horizontal, 5).frame(height: 18)
                            .background(Color.press, in: RoundedRectangle(cornerRadius: 4))
                            .fixedSize()
                            .position(x: x + 60, y: geo.size.height - 21 - h - 14)
                    }
                }
            }
        }
    }
}
