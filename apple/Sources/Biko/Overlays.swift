// The window's overlays (decisions/biko.md §2.4, §2.6): Go to, a pinned
// folder's launcher, Browse from the path, the Move palette, Share, and small
// dialogs.

import AppKit
import BikoCore
import BikoKit
import SwiftUI

struct OverlayHost: View {
    @EnvironmentObject var model: AppModel

    var body: some View {
        if let o = model.overlay {
            ZStack(alignment: .topLeading) {
                switch o {
                case .goTo:
                    Dimmed { GoToPalette() }
                case .move(let ids):
                    Dimmed { MovePalette(ids: ids) }
                case let .launcher(node, at):
                    Backdrop()
                    Launcher(node: node).offset(x: at.x, y: at.y)
                case .browse(let folder):
                    Backdrop()
                    VStack { Spacer(); Browse(folder: folder).padding(.leading, 40).padding(.bottom, 38) }
                case .share:
                    Backdrop()
                    HStack { Spacer(); SharePopover().padding(.trailing, 136).padding(.top, 38) }
                case .newSpace:
                    Dimmed(center: true) { NameDialog(title: "New workspace", initial: "", placeholder: "Team", action: "Create workspace", hint: "A workspace has its own key, folders and notes, and is shared on its own.") { name in
                        Task {
                            let r = await model.host.op { $0.createSpace(op: $1, name: name.isEmpty ? "Untitled workspace" : name) }
                            if let id = try? r.get(String.self) { model.open(space: id) }
                        }
                    } }
                case .renameSpace:
                    Dimmed(center: true) { NameDialog(title: "Rename workspace", initial: model.currentSpace?.name ?? "", action: "Rename") { name in
                        guard let s = model.space else { return }
                        do { try model.host.call { try $0.renameSpace(spaceId: s, name: name) } } catch { model.say(error.localizedDescription) }
                    } }
                case .rename(let id):
                    let it = model.items.first { $0.id == id }
                    Dimmed(center: true) { NameDialog(title: it?.isFolder == true ? "Rename folder" : "Rename note", initial: it?.title ?? "", action: "Rename",
                                                      hint: it?.isFolder == true ? nil : "A note's name is its title: renaming edits its first heading.") { model.rename(id, to: $0) } }
                case let .nameVersion(note, seq, current):
                    Dimmed(center: true) { NameDialog(title: current.isEmpty ? "Name this version" : "Rename version", initial: current, placeholder: "Before venue change", action: "Save",
                                                      hint: "Everyone in the workspace sees it. Leave it empty to take the name away.", allowEmpty: true) { name in
                        guard let s = model.space else { return }
                        do { try model.host.call { try $0.nameVersion(spaceId: s, note: note, seq: seq, name: name) } } catch { model.say(error.localizedDescription) }
                    } }
                case .confirm(let q):
                    Dimmed(center: true) { ConfirmDialog(question: q) }
                case .folderSettings(let folder):
                    Dimmed(center: true) { FolderSettingsSheet(folder: folder) }
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        }
    }
}

/// A click-catcher behind a popover: a click outside closes it.
private struct Backdrop: View {
    @EnvironmentObject var model: AppModel
    var body: some View {
        Color.black.opacity(0.001).onTapGesture { model.overlay = nil }
    }
}

/// A palette or dialog over a dimmed window.
private struct Dimmed<Content: View>: View {
    @EnvironmentObject var model: AppModel
    var center = false
    @ViewBuilder let content: () -> Content

    var body: some View {
        ZStack(alignment: .top) {
            Color(nsColor: Console.hex(0x050506, 0.45)).onTapGesture { model.overlay = nil }
            content().padding(.top, center ? 140 : 108)
        }
    }
}

// ---------------------------------------------------------------- go to

struct GoToResult: Identifiable {
    var id: String
    var group: String
    var symbol: String
    var title: String
    var sub: String?
    var unread = false
    var accent = false
    var run: (Bool) -> Void
}

enum GoToResults {
    /// Notes by title, folders, the open note's headings, text matches,
    /// commands and workspaces, and last, "Create note “…”".
    @MainActor
    static func compute(_ query: String, model: AppModel) -> [GoToResult] {
        let q = query.trimmingCharacters(in: .whitespaces)
        guard let space = model.space else { return [] }
        let items = model.items
        let path = { (it: TreeItem) in
            let p = ancestors(of: it.id, in: items).map(\.title).joined(separator: " / ")
            return p.isEmpty ? (model.currentSpace?.name ?? "") : p
        }
        let note = { (it: TreeItem, group: String) in
            GoToResult(id: "n:\(it.id):\(group)", group: group, symbol: "doc", title: it.title,
                       sub: "\(path(it)) · \(it.changed_by_me ? "you" : it.changed_by_name ?? "") · \(ago(it.changed_at))", unread: it.unread) { newTab in
                model.open(item: it, newTab: newTab)
            }
        }
        let folder = { (it: TreeItem, group: String) in
            GoToResult(id: "f:\(it.id):\(group)", group: group, symbol: "folder", title: it.title, sub: path(it)) { newTab in
                model.open(.folder(it.id), newTab: newTab)
            }
        }
        var out: [GoToResult] = []
        if q.isEmpty {
            for p in model.pins { out.append(p.isFolder ? folder(p, "Pinned") : note(p, "Pinned")) }
            for r in items.filter({ !$0.isFolder }).sorted(by: { $0.changed_at > $1.changed_at }).prefix(8) { out.append(note(r, "Recent")) }
            return out
        }
        let titled = model.host.quickOpen(space, q).prefix(8)
        for t in titled { out.append(note(items.first { $0.id == t.id } ?? t, "Notes")) }
        let lower = q.lowercased()
        for f in items.filter({ $0.isFolder && $0.title.lowercased().contains(lower) }).prefix(5) { out.append(folder(f, "Folders")) }
        if model.place.note != nil {
            for h in model.editor.outline.filter({ $0.title.lowercased().contains(lower) }).prefix(5) {
                out.append(GoToResult(id: "h:\(h.from)", group: "In this note", symbol: "list.bullet", title: h.title, sub: "\(h.number) · #\(h.slug)") { _ in
                    model.editor.scroll(to: h)
                })
            }
        }
        if q.count >= 2 {
            let listed = Set(titled.map(\.id))
            for h in model.host.search(space, q).filter({ !listed.contains($0.node) }).prefix(6) {
                out.append(GoToResult(id: "s:\(h.node)", group: "In the text", symbol: "magnifyingglass", title: h.title, sub: h.snippet) { newTab in
                    model.open(.note(note: h.note), newTab: newTab)
                })
            }
        }
        let commands: [(String, String, () -> Void)] = [
            ("New folder", "folder.badge.plus", { model.newFolder(in: model.hereFolder) }),
            ("Trash", "trash", { model.open(.trash, newTab: true) }),
            ("Settings", "gearshape", { model.open(.settings, newTab: true) }),
            ("Share workspace", "square.and.arrow.up", { model.overlay = .share }),
            ("New workspace", "square.grid.2x2", { model.overlay = .newSpace }),
        ]
        for (name, symbol, run) in commands where name.lowercased().contains(lower) {
            out.append(GoToResult(id: "c:\(name)", group: "Commands", symbol: symbol, title: name) { _ in run() })
        }
        for s in model.host.spaces where s.id != space && s.name.lowercased().contains(lower) {
            out.append(GoToResult(id: "w:\(s.id)", group: "Workspaces", symbol: "square.grid.2x2", title: s.name, sub: "Switch workspace") { _ in model.open(space: s.id) })
        }
        if model.canWrite {
            let parent = model.hereFolder
            let whereTo = parent.flatMap { p in items.first { $0.id == p }?.title } ?? (model.currentSpace?.name ?? "")
            out.append(GoToResult(id: "create", group: "", symbol: "plus", title: "Create note “\(q)”", sub: "in \(whereTo)", accent: true) { _ in
                model.newNote(titled: q, in: parent)
            })
        }
        return out
    }
}

struct ResultList: View {
    @EnvironmentObject var model: AppModel
    let results: [GoToResult]
    var active = -1
    var onRun: ((GoToResult, Bool) -> Void)?

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            ForEach(Array(results.enumerated()), id: \.element.id) { i, r in
                if !r.group.isEmpty, i == 0 || results[i - 1].group != r.group {
                    MonoLabel(text: r.group).padding(.horizontal, 8).padding(.top, 10).padding(.bottom, 4)
                }
                if r.id == "create" { Rectangle().fill(Color.selectedRow).frame(height: 1).padding(.vertical, 4) }
                HoverRow(active: i == active, height: r.sub == nil ? 34 : 42, action: {
                    let newTab = NSEvent.modifierFlags.contains(.command)
                    if let onRun { onRun(r, newTab) } else { r.run(newTab) }
                }) {
                    Image(systemName: r.symbol).font(.system(size: 12, weight: r.accent ? .bold : .regular))
                        .foregroundStyle(r.accent ? Color.accent : Color.muted).frame(width: 16)
                    VStack(alignment: .leading, spacing: 1) {
                        HStack(spacing: 7) {
                            Text(r.title).foregroundStyle(Color.ink).lineLimit(1)
                            if r.unread { UnreadDot() }
                        }
                        if let sub = r.sub { Text(sub).font(.mono(11)).foregroundStyle(Color.muted).lineLimit(1) }
                    }
                    Spacer()
                    if i == active { Kbd(keys: "↵") }
                }
            }
        }
        .font(.sans(13))
    }
}

struct GoToPalette: View {
    @EnvironmentObject var model: AppModel
    @State private var query = ""
    @State private var active = 0
    @FocusState private var focused: Bool

    var body: some View {
        let results = GoToResults.compute(query, model: model)
        VStack(spacing: 0) {
            HStack(spacing: 10) {
                Image(systemName: "magnifyingglass").font(.system(size: 14)).foregroundStyle(Color.muted)
                TextField("Go to note, folder or heading", text: $query)
                    .textFieldStyle(.plain).font(.sans(15)).foregroundStyle(Color.ink)
                    .focused($focused)
                    .onSubmit { run(results[safe: active], newTab: NSEvent.modifierFlags.contains(.command)) }
                    .onKeyPress(.downArrow) { active = min(results.count - 1, active + 1); return .handled }
                    .onKeyPress(.upArrow) { active = max(0, active - 1); return .handled }
                    .onChange(of: query) { _, _ in active = 0 }
                Kbd(keys: "esc")
            }
            .padding(.horizontal, 16).frame(height: 48).hairline(.bottom, .selectedRow)
            ScrollView { ResultList(results: results, active: active) { r, newTab in run(r, newTab: newTab) }.padding(6) }
                .frame(maxHeight: 420)
            HStack(spacing: 16) {
                Text("↵ open"); Text("⌘↵ new tab"); Text("↑↓ choose")
                Spacer()
                Text("⌘K anywhere")
            }
            .font(.mono(11)).foregroundStyle(Color.muted)
            .padding(.horizontal, 14).frame(height: 32).hairline(.top, .selectedRow)
        }
        .frame(width: 600)
        .popoverCard()
        .onAppear {
            focused = true
            // Again once it's in the window: a first try can be lost while
            // another control (or nothing) holds the keyboard.
            DispatchQueue.main.async { focused = true }
        }
    }

    private func run(_ r: GoToResult?, newTab: Bool) {
        guard let r else { return }
        model.overlay = nil
        r.run(newTab)
    }
}

// ---------------------------------------------------------------- launcher

struct Launcher: View {
    @EnvironmentObject var model: AppModel
    @EnvironmentObject var host: BikoHost
    @EnvironmentObject var tabs: TabsModel
    let node: String

    var body: some View {
        let items = model.items
        if let folder = items.first(where: { $0.id == node }) {
            let list = notes(under: node, in: items).sorted { $0.changed_at > $1.changed_at }
            let open = tabs.openNotes
            let others = (host.members[model.space ?? ""] ?? []).filter { !$0.is_me }
            VStack(alignment: .leading, spacing: 0) {
                HStack(alignment: .firstTextBaseline, spacing: 10) {
                    Text(folder.title).font(.sans(13, weight: 600)).foregroundStyle(Color.head)
                    Text(([model.currentSpace?.name ?? ""] + ancestors(of: node, in: items).map(\.title) + [folder.title]).joined(separator: " / "))
                        .font(.mono(11)).foregroundStyle(Color.muted).lineLimit(1)
                    Spacer()
                    HStack(spacing: -4) {
                        ForEach(others.prefix(4), id: \.account_id) { m in Avatar(name: m.username, color: Color.person(m.account_id, me: model.me), size: 16) }
                    }
                }
                .padding(.horizontal, 14).padding(.top, 12).padding(.bottom, 8)
                HoverRow(selected: true, action: { model.overlay = nil; model.newNote(in: node) }) {
                    Image(systemName: "plus").font(.system(size: 12, weight: .bold)).foregroundStyle(Color.accent)
                    Text("New note in \(folder.title)").foregroundStyle(Color.ink)
                    Spacer()
                    Kbd(keys: "⌘N")
                }
                .padding(.horizontal, 6).disabled(!model.canWrite)
                MonoLabel(text: "\(list.count) \(list.count == 1 ? "note" : "notes") · last changed").padding(.horizontal, 14).padding(.top, 10).padding(.bottom, 4)
                VStack(spacing: 0) {
                    ForEach(list.prefix(8)) { r in
                        let live = r.note.map { host.people(model.space ?? "", $0) } ?? []
                        HoverRow(height: 42, action: { model.overlay = nil; model.open(item: r, newTab: NSEvent.modifierFlags.contains(.command)) }) {
                            Image(systemName: "doc").font(.system(size: 12)).foregroundStyle(Color.muted)
                            VStack(alignment: .leading, spacing: 1) {
                                HStack(spacing: 7) {
                                    Text(r.title).font(.sans(13, weight: r.unread ? 500 : 400)).foregroundStyle(r.unread ? Color.ink : Color.bodyInk).lineLimit(1)
                                    if r.unread { UnreadDot() }
                                }
                                ChangedBy(item: r)
                            }
                            Spacer()
                            HStack(spacing: 3) { ForEach(live, id: \.account) { p in Circle().fill(Color.person(p.account, me: model.me)).frame(width: 6, height: 6) } }
                            if let n = r.note, open[n] != nil { Text("open").font(.mono(10.5)).foregroundStyle(Color.accent) }
                        }
                    }
                }
                .padding(.horizontal, 6).padding(.bottom, 6)
                HStack(spacing: 4) {
                    Button { model.overlay = nil; model.open(.folder(node), newTab: true) } label: { HStack { Text("Open folder in tab"); Kbd(keys: "⌘↵") } }
                        .buttonStyle(ConsoleButtonStyle(kind: .quiet, height: 30)).fixedSize()
                    Button("Unpin") { model.overlay = nil; model.togglePin(node) }.buttonStyle(ConsoleButtonStyle(kind: .quiet, height: 30)).fixedSize()
                    Spacer()
                    Text("drop a tab here to move it").font(.mono(11)).foregroundStyle(Color.muted).lineLimit(1).padding(.trailing, 8)
                }
                .font(.sans(12.5))
                .padding(6).hairline(.top, .selectedRow)
            }
            .frame(width: 368)
            .popoverCard()
            .dropDestination(for: String.self) { ids, _ in
                model.move(ids.flatMap { $0.split(separator: ",").map(String.init) }, to: node)
                return true
            }
            .task { if let s = model.space { await host.refreshMembers(s) } }
        }
    }
}

// ---------------------------------------------------------------- browse

/// Browse, from a folder in the path: the workspace two levels at a time, at
/// a size that leaves names room and doesn't change as you go up and down.
struct Browse: View {
    @EnvironmentObject var model: AppModel
    @EnvironmentObject var host: BikoHost
    let folder: String?
    @State private var at = ColumnsAt()
    @State private var ready = false

    var body: some View {
        VStack(spacing: 0) {
            if ready { Columns(at: $at, compact: true) { model.overlay = nil } }
            HStack(spacing: 16) {
                Text("↑↓←→ move · ↵ open · ⌘↵ new tab · drag to move or arrange")
                Spacer()
                let trash = model.space.map(host.trash) ?? []
                Button { model.overlay = nil; model.open(.trash, newTab: true) } label: {
                    Label("Trash · \(trash.count)", systemImage: "trash")
                }
                .buttonStyle(.plain)
            }
            .font(.mono(11)).foregroundStyle(Color.muted)
            .padding(.horizontal, 14).frame(height: 32).hairline(.top, .selectedRow)
        }
        .frame(width: 740, height: 440)
        .popoverCard()
        .onAppear {
            // The workspace itself opens on the top-level folder the current note is in.
            let items = model.items
            at = .on(folder ?? ancestors(of: model.currentNode?.id, in: items).first?.id, in: items)
            ready = true
        }
    }
}

// ---------------------------------------------------------------- move

struct MovePalette: View {
    @EnvironmentObject var model: AppModel
    let ids: [String]
    @State private var query = ""
    @State private var active = 0
    @FocusState private var focused: Bool

    private struct Row: Identifiable {
        var id: String
        var folder: String?
        var title: String
        var sub: String?
        var depth = 0
        var group: String
        var create = false
    }

    private var rows: [Row] {
        let items = model.items
        var blocked: Set<String> = []
        for id in ids {
            blocked.insert(id)
            if let at = items.firstIndex(where: { $0.id == id }) {
                for o in items[(at + 1)...] {
                    if o.depth <= items[at].depth { break }
                    blocked.insert(o.id)
                }
            }
        }
        let here: String?? = ids.count == 1 ? .some(items.first { $0.id == ids[0] }?.parent) : .none
        let isHere = { (f: String?) in if case let .some(h) = here { return h == f }; return false }
        let ok = { (f: String?) in f == nil || !blocked.contains(f!) }
        let pathOf = { (f: TreeItem) in
            let p = ancestors(of: f.id, in: items).map(\.title).joined(separator: " / ")
            return p.isEmpty ? (model.currentSpace?.name ?? "") : p
        }
        var out: [Row] = []
        let q = query.trimmingCharacters(in: .whitespaces).lowercased()
        if q.isEmpty {
            for f in model.recentDestinations where ok(f) && !isHere(f) {
                if let f, let it = items.first(where: { $0.id == f && $0.isFolder }) {
                    out.append(Row(id: "r:\(f)", folder: f, title: it.title, sub: pathOf(it), group: "Recent"))
                } else if f == nil {
                    out.append(Row(id: "r:root", folder: nil, title: model.currentSpace?.name ?? "", sub: "top level", group: "Recent"))
                }
            }
            if !isHere(nil) { out.append(Row(id: "a:root", folder: nil, title: model.currentSpace?.name ?? "", sub: "top level", group: "All folders")) }
            for f in items where f.isFolder && ok(f.id) && !isHere(f.id) {
                out.append(Row(id: "a:\(f.id)", folder: f.id, title: f.title, depth: f.depth + 1, group: "All folders"))
            }
        } else {
            for f in items where f.isFolder && ok(f.id) && !isHere(f.id) && f.title.lowercased().contains(q) {
                out.append(Row(id: "f:\(f.id)", folder: f.id, title: f.title, sub: pathOf(f), group: "Folders"))
            }
        }
        out.append(Row(id: "create", folder: nil, title: q.isEmpty ? "New folder…" : "New folder “\(query.trimmingCharacters(in: .whitespaces))”", sub: "here, then move", group: "", create: true))
        return out
    }

    var body: some View {
        let list = rows
        let items = model.items
        let what = ids.count == 1 ? "“\(items.first { $0.id == ids[0] }?.title ?? "")”" : "\(ids.count) items"
        VStack(spacing: 0) {
            HStack(spacing: 10) {
                Image(systemName: "folder").font(.system(size: 14)).foregroundStyle(Color.muted)
                TextField("Move \(what) to…", text: $query).textFieldStyle(.plain).font(.sans(15)).focused($focused)
                    .onSubmit { choose(list[safe: active]) }
                    .onKeyPress(.downArrow) { active = min(list.count - 1, active + 1); return .handled }
                    .onKeyPress(.upArrow) { active = max(0, active - 1); return .handled }
                    .onChange(of: query) { _, _ in active = 0 }
                Kbd(keys: "esc")
            }
            .padding(.horizontal, 16).frame(height: 48).hairline(.bottom, .selectedRow)
            ScrollView {
                VStack(alignment: .leading, spacing: 0) {
                    ForEach(Array(list.enumerated()), id: \.element.id) { i, r in
                        if !r.group.isEmpty, i == 0 || list[i - 1].group != r.group {
                            MonoLabel(text: r.group).padding(.horizontal, 8).padding(.top, 10).padding(.bottom, 4)
                        }
                        if r.create { Rectangle().fill(Color.selectedRow).frame(height: 1).padding(.vertical, 4) }
                        HoverRow(active: i == active, height: r.sub == nil ? 32 : 40, action: { choose(r) }) {
                            Image(systemName: r.create ? "plus" : "folder").font(.system(size: 12)).foregroundStyle(r.create ? Color.accent : Color.muted)
                            VStack(alignment: .leading, spacing: 1) {
                                Text(r.title).foregroundStyle(Color.ink).lineLimit(1)
                                if let sub = r.sub { Text(sub).font(.mono(11)).foregroundStyle(Color.muted).lineLimit(1) }
                            }
                            Spacer()
                            if i == active { Kbd(keys: "↵") }
                        }
                        .padding(.leading, CGFloat(r.depth) * 14)
                    }
                }
                .font(.sans(13))
                .padding(6)
            }
            .frame(maxHeight: 400)
        }
        .frame(width: 520)
        .popoverCard()
        .onAppear { focused = true }
    }

    private func choose(_ r: Row?) {
        guard let r, let space = model.space else { return }
        model.overlay = nil
        if r.create {
            let name = query.trimmingCharacters(in: .whitespaces)
            let here = ids.count == 1 ? model.items.first { $0.id == ids[0] }?.parent : nil
            do {
                let id = try model.host.call { try $0.createFolder(spaceId: space, parent: here, before: nil, name: name.isEmpty ? "New folder" : name) }
                model.move(ids, to: id)
            } catch { model.say(error.localizedDescription) }
            return
        }
        model.move(ids, to: r.folder)
    }
}

// ---------------------------------------------------------------- share

struct SharePopover: View {
    @EnvironmentObject var model: AppModel
    @EnvironmentObject var host: BikoHost
    @EnvironmentObject var editor: EditorBridge
    @State private var username = ""
    @State private var role: Role = .editor
    @State private var check: SafetyCheck?
    @State private var error: String?
    @State private var busy = false

    var body: some View {
        let space = model.currentSpace
        let members = host.members[model.space ?? ""] ?? []
        let owner = space?.role == .owner
        VStack(alignment: .leading, spacing: 0) {
            HStack(alignment: .firstTextBaseline, spacing: 10) {
                Text("Share").font(.sans(13, weight: 600)).foregroundStyle(Color.head)
                Text(space?.name ?? "").font(.mono(11)).foregroundStyle(Color.muted)
            }
            .padding(.horizontal, 16).padding(.top, 14).padding(.bottom, 4)
            Text("Everyone in \(space?.name ?? "") can see every note in it, and its history.")
                .font(.sans(12.5)).foregroundStyle(Color.muted).padding(.horizontal, 16)
            if owner { invite.padding(.horizontal, 16).padding(.top, 14) }
            MonoLabel(text: "People with access · \(members.count)").padding(.horizontal, 16).padding(.top, 12).padding(.bottom, 2)
            ForEach(members) { m in member(m, owner: owner) }
            if !owner, let mine = members.first(where: \.is_me) {
                Button("Leave \(space?.name ?? "")") { Task { await run { try $0.removeMember(op: $1, spaceId: model.space ?? "", accountId: mine.account_id) } } }
                    .buttonStyle(ConsoleButtonStyle(kind: .danger)).padding(.horizontal, 16).padding(.vertical, 6)
            }
            VStack(alignment: .leading, spacing: 8) {
                MonoLabel(text: "General access")
                HStack(spacing: 10) {
                    Image(systemName: "lock").frame(width: 26, height: 26).background(Color.press, in: RoundedRectangle(cornerRadius: 6)).foregroundStyle(Color.ink2)
                    VStack(alignment: .leading, spacing: 1) {
                        Text("Only people with access").font(.sans(13)).foregroundStyle(Color.ink)
                        Text("notes are sealed for these people alone").font(.mono(11)).foregroundStyle(Color.muted)
                    }
                }
            }
            .padding(16).hairline(.top, .selectedRow).padding(.top, 8)
            if let note = model.place.note {
                HStack(spacing: 12) {
                    Button { model.copyLink(note: note, slug: editor.currentSlug); model.overlay = nil } label: {
                        HStack { Image(systemName: "link"); Text("Copy link"); Kbd(keys: "⇧⌘C") }
                    }
                    .buttonStyle(ConsoleButtonStyle(height: 30)).fixedSize()
                    Text("links open at the heading you're on" + (editor.currentSlug.map { " · #\($0)" } ?? ""))
                        .font(.mono(11)).foregroundStyle(Color.muted)
                }
                .padding(.horizontal, 16).padding(.vertical, 12).hairline(.top, .selectedRow)
            }
        }
        .frame(width: 400)
        .popoverCard()
        .task { if let s = model.space { await host.refreshMembers(s) } }
    }

    private var invite: some View {
        VStack(alignment: .leading, spacing: 6) {
            MonoLabel(text: "Add people")
            HStack(spacing: 6) {
                HStack {
                    TextField("Username", text: $username).textFieldStyle(.plain).font(.sans(13))
                        .onChange(of: username) { _, _ in check = nil }
                        .onSubmit { Task { await lookUp() } }
                    Picker("", selection: $role) {
                        Text("Can edit").tag(Role.editor)
                        Text("Can view").tag(Role.viewer)
                    }
                    .labelsHidden().fixedSize()
                }
                .padding(.leading, 10).frame(height: 32)
                .overlay(RoundedRectangle(cornerRadius: 6).strokeBorder(Color.control))
                Button("Invite") { Task { await lookUp() } }.buttonStyle(ConsoleButtonStyle(kind: .primary, height: 32))
                    .disabled(busy || username.trimmingCharacters(in: .whitespaces).isEmpty)
            }
            if let error { Text(error).font(.sans(12.5)).foregroundStyle(Color.danger) }
            if let check {
                VStack(alignment: .leading, spacing: 8) {
                    Text("Your safety code with \(check.username):").font(.sans(12.5)).foregroundStyle(Color.ink2)
                    Text(check.safety_code).font(.mono(15)).tracking(1.6).foregroundStyle(Color.head).textSelection(.enabled)
                    Text("Ask \(check.username) to read theirs to you. If the codes match, nobody is standing between you.")
                        .font(.sans(12)).foregroundStyle(Color.muted).fixedSize(horizontal: false, vertical: true)
                    if check.key_changed { Text("These keys differ from the ones you saw for \(check.username) before.").font(.sans(12)).foregroundStyle(Color.danger) }
                    HStack {
                        Spacer()
                        Button("Cancel") { self.check = nil }.buttonStyle(ConsoleButtonStyle())
                        Button("Share with \(check.username)") { Task { await add() } }.buttonStyle(ConsoleButtonStyle(kind: .primary)).disabled(busy)
                    }
                }
                .padding(12)
                .background(Color.page, in: RoundedRectangle(cornerRadius: 8))
                .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(Color.control))
            }
        }
    }

    private func member(_ m: Member, owner: Bool) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack(spacing: 10) {
                Avatar(name: m.is_me ? "You" : m.username, color: Color.person(m.account_id, me: model.me), size: 26)
                VStack(alignment: .leading, spacing: 1) {
                    HStack(spacing: 6) {
                        Text(m.is_me ? "You" : m.username).font(.sans(13)).foregroundStyle(Color.ink)
                        if !m.is_me && m.verified && !m.key_changed { Label("verified", systemImage: "checkmark").font(.mono(10.5)).foregroundStyle(Color.ok) }
                    }
                    Text(m.is_me ? roleName(m.role) : m.safety_code).font(.mono(11)).foregroundStyle(Color.muted).textSelection(.enabled)
                }
                Spacer()
                if !m.is_me {
                    if owner && m.role != .owner {
                        Menu(roleName(m.role)) {
                            Button("Can edit") { Task { await run { try $0.setRole(op: $1, spaceId: model.space ?? "", accountId: m.account_id, roleName: "editor") } } }
                            Button("Can view") { Task { await run { try $0.setRole(op: $1, spaceId: model.space ?? "", accountId: m.account_id, roleName: "viewer") } } }
                            Divider()
                            Button("Remove", role: .destructive) { Task { await run { try $0.removeMember(op: $1, spaceId: model.space ?? "", accountId: m.account_id) } } }
                        }
                        .menuStyle(.borderlessButton).fixedSize().font(.sans(12))
                    } else {
                        Text(roleName(m.role)).font(.sans(12)).foregroundStyle(Color.muted)
                    }
                }
            }
            if !m.is_me && !m.verified {
                Button("Codes match: mark verified") {
                    let same = (try? host.call { try $0.verifyMember(spaceId: model.space ?? "", accountId: m.account_id, safetyCode: m.safety_code) }) ?? false
                    if !same { model.say("Their keys changed while you were comparing. Compare the new code.") }
                    Task { if let s = model.space { await host.refreshMembers(s) } }
                }
                .buttonStyle(.plain).font(.sans(12)).foregroundStyle(Color.ink2).underline().padding(.leading, 36)
            }
            if m.key_changed {
                Text("\(m.username)'s keys changed since you first saw them. Compare the code before sharing anything new.")
                    .font(.sans(12)).foregroundStyle(Color.danger).padding(.leading, 36).fixedSize(horizontal: false, vertical: true)
            }
        }
        .padding(.horizontal, 16).padding(.vertical, 6)
    }

    private func roleName(_ r: Role) -> String { r == .owner ? "owner" : r == .editor ? "can edit" : "can view" }

    private func lookUp() async {
        error = nil
        busy = true
        defer { busy = false }
        let name = username.trimmingCharacters(in: .whitespaces)
        do { check = try await host.op { $0.checkUser(op: $1, username: name) }.get(SafetyCheck.self) } catch { self.error = error.localizedDescription }
    }

    private func add() async {
        busy = true
        defer { busy = false }
        let name = username.trimmingCharacters(in: .whitespaces)
        let r = role.rawValue
        do {
            let list = try await host.op { try $0.addMember(op: $1, spaceId: model.space ?? "", username: name, roleName: r) }.get([Member].self)
            if let s = model.space { host.setMembers(s, list) }
            check = nil
            username = ""
        } catch { self.error = error.localizedDescription }
    }

    private func run(_ f: @escaping (BikoEngine, UInt32) throws -> Void) async {
        let r = await host.op(f)
        if let list = try? r.get([Member].self), let s = model.space { host.setMembers(s, list) } else {
            if case let .error(_, m) = r { model.say(m) }
            if let s = model.space { await host.refreshMembers(s) }
        }
    }
}

// ---------------------------------------------------------------- dialogs

struct NameDialog: View {
    @EnvironmentObject var model: AppModel
    let title: String
    let initial: String
    var placeholder = ""
    let action: String
    var hint: String?
    var allowEmpty = false
    let done: (String) -> Void
    @State private var name = ""
    @FocusState private var focused: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text(title).font(.sans(13, weight: 600)).foregroundStyle(Color.head)
            VStack(alignment: .leading, spacing: 6) {
                MonoLabel(text: "Name")
                TextField(placeholder, text: $name)
                    .textFieldStyle(.plain).font(.sans(13)).foregroundStyle(Color.ink)
                    .padding(.horizontal, 10).frame(height: 32)
                    .background(Color.page, in: RoundedRectangle(cornerRadius: 6))
                    .overlay(RoundedRectangle(cornerRadius: 6).strokeBorder(Color.control))
                    .focused($focused)
                    .onSubmit(submit)
                    .accessibilityLabel("Name")
                if let hint { Text(hint).font(.sans(12)).foregroundStyle(Color.muted).fixedSize(horizontal: false, vertical: true) }
            }
            HStack {
                Spacer()
                Button("Cancel") { model.overlay = nil }.buttonStyle(ConsoleButtonStyle()).keyboardShortcut(.cancelAction)
                Button(action, action: submit).buttonStyle(ConsoleButtonStyle(kind: .primary))
                    .disabled(!allowEmpty && name.trimmingCharacters(in: .whitespaces).isEmpty)
            }
        }
        .padding(16)
        .frame(width: 380)
        .popoverCard()
        .onAppear {
            name = initial
            focused = true
        }
    }

    private func submit() {
        let v = name.trimmingCharacters(in: .whitespaces)
        guard allowEmpty || !v.isEmpty else { return }
        model.overlay = nil
        done(v)
    }
}

struct ConfirmDialog: View {
    @EnvironmentObject var model: AppModel
    let question: Question

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(question.title).font(.sans(14, weight: 600)).foregroundStyle(Color.head)
            Text(question.body).font(.sans(13)).foregroundStyle(Color.ink2).fixedSize(horizontal: false, vertical: true)
            HStack {
                Spacer()
                Button("Cancel") { model.overlay = nil }.buttonStyle(ConsoleButtonStyle()).keyboardShortcut(.cancelAction)
                Button(question.action) {
                    model.overlay = nil
                    question.run()
                }
                .buttonStyle(ConsoleButtonStyle(kind: question.danger ? .danger : .primary))
                .keyboardShortcut(.defaultAction)
            }
            .padding(.top, 6)
        }
        .padding(20)
        .frame(width: 400)
        .popoverCard()
    }
}
