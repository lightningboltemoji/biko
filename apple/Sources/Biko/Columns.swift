// Two levels of the workspace at a time (decisions/biko.md §2.4): a folder on
// the left and the one picked in it on the right, like Finder's columns but
// never more than two, so names have room. ← and the path go back up; a
// folder on the right goes one level down. The path ends with the folder it's
// on, and beside it, that folder's count, sort and settings (and in Browse,
// New note and New folder in it). Each column takes drops: onto a folder to
// move into it, between rows to arrange a folder sorted by hand. Browse (from
// the path in the status bar) and Home both show it. The web's Columns.tsx is
// the same design.

import AppKit
import BikoCore
import BikoKit
import SwiftUI
import UniformTypeIdentifiers

/// Where the columns are: the folders down to the left one, and the one
/// picked in it.
struct ColumnsAt: Equatable {
    /// Root first; the left column shows the last (the top level when empty).
    var base: [String] = []
    /// The folder picked in the left column, shown on the right.
    var sel: String?

    /// Columns opened on a folder: its parent on the left, it on the right.
    static func on(_ folder: String?, in items: [TreeItem]) -> ColumnsAt {
        guard let folder else { return ColumnsAt() }
        return ColumnsAt(base: ancestors(of: folder, in: items).map(\.id), sel: folder)
    }

    /// Only the part that still exists.
    func valid(in items: [TreeItem]) -> ColumnsAt {
        var out: [String] = []
        var parent: String?
        for id in base {
            guard let f = items.first(where: { $0.id == id }), f.isFolder, f.parent == parent else { break }
            out.append(id)
            parent = id
        }
        let s = sel.flatMap { id in items.first { $0.id == id } }
        let keep = out.count == base.count && s?.isFolder == true && s?.parent == parent
        return ColumnsAt(base: out, sel: keep ? sel : nil)
    }
}

private enum Zone { case before, after, into }

private struct DropTarget: Equatable {
    var col: Int
    /// A row, or nil for the column's folder itself.
    var id: String?
    var zone: Zone
}

private struct Active: Equatable {
    var col: Int
    var id: String
}

/// What a drag from the columns carries, read while it hovers (a drag's
/// payload can only be read once it's dropped).
@MainActor private var dragKind: String?

struct Columns: View {
    @EnvironmentObject var model: AppModel
    @EnvironmentObject var host: BikoHost
    @Binding var at: ColumnsAt
    /// Browse's popover: notes' last change only on the right.
    var compact = false
    /// New note and New folder beside the path (Home has its own, above).
    var makes = true
    /// After a note or folder opens (Browse closes then).
    var onOpened: () -> Void = {}
    @State private var active: Active?
    @State private var target: DropTarget?
    @FocusState private var focused: Bool

    private var rowHeight: CGFloat { compact ? 32 : 34 }

    var body: some View {
        let items = model.items
        let at = self.at.valid(in: items)
        let left = at.base.last
        let right = at.sel
        let leftKids = children(of: left, in: items)
        let rightKids = right.map { children(of: $0, in: items) } ?? []
        VStack(spacing: 0) {
            pathBar(at, items)
            GeometryReader { geo in
                let lw = compact ? min(260, geo.size.width * 0.4) : geo.size.width * 0.4
                HStack(spacing: 0) {
                    column(0, folder: left, list: leftKids, picked: right, items: items).frame(width: lw)
                    Rectangle().fill(Color.selectedRow).frame(width: 1)
                    if let right {
                        column(1, folder: right, list: rightKids, picked: nil, items: items)
                    } else {
                        emptyRight(items)
                    }
                }
            }
        }
        .focusable()
        .focused($focused)
        .focusEffectDisabled()
        .onKeyPress(keys: [.upArrow, .downArrow, .leftArrow, .rightArrow, .return]) { press in
            key(press, leftKids: leftKids, rightKids: rightKids, items: items) ? .handled : .ignored
        }
        .onChange(of: active) { _, a in model.picked = focused ? a.flatMap { a in items.first { $0.id == a.id } } : nil }
        .onChange(of: focused) { _, f in if !f { model.picked = nil } }
        .onDisappear { model.picked = nil }
        .onAppear { if compact { focused = true } }
    }

    // ------------------------------------------------------------ moving about

    private func set(_ next: ColumnsAt) {
        at = next
    }

    /// Up a level: the folder on the left is picked in its own folder, or at
    /// the top, nothing is.
    private func up(_ items: [TreeItem]) {
        let at = self.at.valid(in: items)
        if let left = at.base.last {
            set(ColumnsAt(base: Array(at.base.dropLast()), sel: left))
            active = Active(col: 0, id: left)
        } else if let right = at.sel {
            set(ColumnsAt())
            active = Active(col: 0, id: right)
        }
    }

    private func pickLeft(_ it: TreeItem) {
        set(ColumnsAt(base: at.base, sel: it.isFolder ? it.id : nil))
        active = Active(col: 0, id: it.id)
    }

    private func enter(_ it: TreeItem, items: [TreeItem]) {
        guard let right = at.sel else { return }
        set(ColumnsAt(base: at.base + [right], sel: it.id))
        if let first = children(of: it.id, in: items).first { active = Active(col: 1, id: first.id) } else { active = Active(col: 0, id: it.id) }
    }

    private func open(_ it: TreeItem, newTab: Bool) {
        onOpened()
        model.open(item: it, newTab: newTab)
    }

    private func key(_ press: KeyPress, leftKids: [TreeItem], rightKids: [TreeItem], items: [TreeItem]) -> Bool {
        let list = { (c: Int) in c == 0 ? leftKids : rightKids }
        let cur = active.flatMap { a in list(a.col).contains { $0.id == a.id } ? a : nil }
        let it = cur.flatMap { c in items.first { $0.id == c.id } }
        switch press.key {
        case .upArrow, .downArrow:
            let col = cur?.col ?? (at.sel != nil && !rightKids.isEmpty ? 1 : 0)
            let l = list(col)
            guard !l.isEmpty else { return true }
            let down = press.key == .downArrow
            let i = cur.flatMap { c in l.firstIndex { $0.id == c.id } }
            let next = i.map { l[max(0, min(l.count - 1, $0 + (down ? 1 : -1)))] } ?? (down ? l[0] : l[l.count - 1])
            if col == 0 { pickLeft(next) } else { active = Active(col: 1, id: next.id) }
        case .rightArrow:
            if cur?.col == 0, it?.isFolder == true, let first = rightKids.first {
                active = Active(col: 1, id: first.id)
            } else if cur?.col == 1, let it, it.isFolder {
                enter(it, items: items)
            }
        case .leftArrow:
            if cur?.col == 1, let right = at.sel { active = Active(col: 0, id: right) } else { up(items) }
        case .return:
            guard let it else { return false }
            open(it, newTab: press.modifiers.contains(.command))
        default:
            return false
        }
        return true
    }

    // ------------------------------------------------------------ the path

    private func pathBar(_ at: ColumnsAt, _ items: [TreeItem]) -> some View {
        let crumbs = at.base + (at.sel.map { [$0] } ?? [])
        let title = { (id: String) in items.first { $0.id == id }?.title ?? "" }
        return HStack(spacing: 4) {
            IconButton(symbol: "chevron.left", label: "Up a level  ←", size: 24) { up(items) }
                .disabled(crumbs.isEmpty)
                .opacity(crumbs.isEmpty ? 0.4 : 1)
            crumb(model.currentSpace?.name ?? "", here: crumbs.isEmpty) { set(ColumnsAt()) }
            ForEach(Array(crumbs.enumerated()), id: \.element) { i, id in
                Text("/").foregroundStyle(Color.separatorInk)
                crumb(title(id), here: i == crumbs.count - 1) { set(ColumnsAt(base: Array(crumbs.prefix(i)), sel: id)) }
            }
            Spacer(minLength: 12)
            here(crumbs.last, items: items)
        }
        .font(.sans(13))
        .padding(.horizontal, 8)
        .frame(height: 40)
        .hairline(.bottom, .selectedRow)
    }

    /// The folder the columns are on, after the path: how many things are in
    /// it, its sort, its settings, and, where nothing else does, New note and
    /// New folder in it.
    private func here(_ folder: String?, items: [TreeItem]) -> some View {
        let settings = model.space.flatMap { host.folderSettings($0, folder) }
        let count = children(of: folder, in: items).count
        let title = folder.flatMap { f in items.first { $0.id == f }?.title } ?? (model.currentSpace?.name ?? "")
        return HStack(spacing: 6) {
            Text("\(count) \(count == 1 ? "item" : "items")").foregroundStyle(Color.faint).monospacedDigit()
            sortMenu(folder: folder, settings: settings)
            settingsButton(folder: folder, title: title)
            if model.canWrite && makes {
                IconButton(symbol: "doc.badge.plus", label: "New note in \(title)", size: 24) { model.newNote(in: folder) }
                IconButton(symbol: "folder.badge.plus", label: "New folder in \(title)", size: 24) { model.newFolder(in: folder) }
            }
        }
        .font(.mono(11)).foregroundStyle(Color.muted)
        .fixedSize()
    }

    private func crumb(_ text: String, here: Bool, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Text(text).lineLimit(1).truncationMode(.tail)
                .font(.sans(13, weight: here ? 500 : 400))
                .foregroundStyle(here ? Color.head : Color.muted)
                .padding(.horizontal, 5).padding(.vertical, 2)
        }
        .buttonStyle(.plain)
    }

    // ------------------------------------------------------------ a column

    private func column(_ col: Int, folder: String?, list: [TreeItem], picked: String?, items: [TreeItem]) -> some View {
        let settings = model.space.flatMap { host.folderSettings($0, folder) }
        let sort = settings?.sort ?? .manual
        return VStack(spacing: 0) {
            ScrollViewReader { proxy in
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: 0) {
                        ForEach(list) { k in
                            row(k, col: col, folder: folder, list: list, picked: picked, manual: sort == .manual, items: items).id(k.id)
                        }
                        if list.isEmpty { emptyColumn(folder) }
                    }
                    .padding(.horizontal, 6).padding(.top, 6).padding(.bottom, 8)
                }
                .onChange(of: active) { _, a in if let a, a.col == col { proxy.scrollTo(a.id) } }
            }
        }
        .background(target == DropTarget(col: col, id: nil, zone: .into) ? Color.accentTint.opacity(0.5) : .clear)
        .overlay {
            if target == DropTarget(col: col, id: nil, zone: .into) {
                RoundedRectangle(cornerRadius: 4).strokeBorder(Color.accent, lineWidth: 1).allowsHitTesting(false)
            }
        }
        .contentShape(Rectangle())
        .onDrop(of: [.text], delegate: ColumnDrop(col: col, folder: folder, target: $target) { ids in model.move(ids, to: folder) })
    }

    private func sortMenu(folder: String?, settings: FolderSettings?) -> some View {
        let sort = settings?.sort ?? .manual
        let own = settings?.own.sort
        return Menu {
            if folder != nil {
                Button { model.setSort(folder, nil) } label: {
                    if own == nil { Label("As the Folder Above", systemImage: "checkmark") } else { Text("As the Folder Above") }
                }
                Divider()
            }
            ForEach(FolderSort.allCases) { s in
                Button { model.setSort(folder, s) } label: {
                    if (folder == nil ? sort : own) == s { Label(s.label, systemImage: "checkmark") } else { Text(s.label) }
                }
            }
        } label: {
            HStack(spacing: 4) {
                Image(systemName: "arrow.up.arrow.down").font(.system(size: 9, weight: .semibold))
                if !compact { Text(sort.short).font(.mono(11)) }
            }
        }
        .menuStyle(.borderlessButton).menuIndicator(.hidden).fixedSize()
        .tint(Color.muted)
        .foregroundStyle(Color.muted)
        .disabled(!model.canWrite)
        .help("Sort: \(sort.short)")
        .accessibilityLabel("Sort: \(sort.short)")
    }

    /// Opens the folder's settings (the workspace's at the top), styled as the
    /// Sort menu beside it.
    private func settingsButton(folder: String?, title: String) -> some View {
        let what = folder == nil ? "Workspace Settings" : "Folder Settings"
        return Button { model.overlay = .folderSettings(folder) } label: {
            HStack(spacing: 4) {
                Image(systemName: "gearshape").font(.system(size: 10, weight: .semibold))
                if !compact { Text("Settings").font(.mono(11)) }
            }
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .foregroundStyle(Color.muted)
        .help(what)
        .accessibilityLabel(folder == nil ? what : "\(title) Settings")
    }

    private func row(_ k: TreeItem, col: Int, folder: String?, list: [TreeItem], picked: String?, manual: Bool, items: [TreeItem]) -> some View {
        let isActive = active == Active(col: col, id: k.id)
        let isPicked = picked == k.id
        let t = target?.col == col && target?.id == k.id ? target?.zone : nil
        let live = k.note.flatMap { n in model.space.map { host.people($0, n) } } ?? []
        return HStack(spacing: 9) {
            Image(systemName: k.isFolder ? "folder" : "doc").font(.system(size: 12)).foregroundStyle(Color.muted).frame(width: 16)
            Text(k.title).font(.sans(compact ? 13 : 13.5, weight: k.unread ? 500 : 400))
                .foregroundStyle(isPicked || isActive ? Color.ink : Color.bodyInk).lineLimit(1).truncationMode(.tail)
            if k.id == model.currentNode?.id { Circle().fill(Color.accent).frame(width: 6, height: 6).accessibilityLabel("Open now") }
            if k.unread { UnreadDot() }
            if model.isPinned(k.id) { Image(systemName: "pin.fill").font(.system(size: 9)).foregroundStyle(Color.accent) }
            Spacer(minLength: 8)
            HStack(spacing: 3) {
                ForEach(live, id: \.account) { p in Circle().fill(Color.person(p.account, me: model.me)).frame(width: 6, height: 6) }
            }
            if k.isFolder {
                Text("\(notes(under: k.id, in: items).count)").font(.mono(11)).foregroundStyle(Color.muted).monospacedDigit()
                Image(systemName: "chevron.right").font(.system(size: 8, weight: .bold)).foregroundStyle(Color.faint)
            } else if !compact || col == 1 {
                ChangedBy(item: k).font(.mono(11)).fixedSize()
            }
        }
        .padding(.horizontal, 9)
        .frame(height: rowHeight)
        .background(
            t == .into ? Color.accentTint : isPicked ? Color.selectedRow : isActive ? Color.hover : .clear,
            in: RoundedRectangle(cornerRadius: 6)
        )
        .overlay {
            if t == .into { RoundedRectangle(cornerRadius: 6).strokeBorder(Color.accent, lineWidth: 1) }
            if isActive && focused && t == nil { RoundedRectangle(cornerRadius: 6).strokeBorder(Color.controlHover, lineWidth: 1) }
        }
        .overlay(alignment: t == .after ? .bottom : .top) {
            if t == .before || t == .after { Rectangle().fill(Color.accent).frame(height: 2).padding(.horizontal, 2).offset(y: t == .before ? -1 : 1) }
        }
        .contentShape(Rectangle())
        .onTapGesture {
            focused = true
            let cmd = NSEvent.modifierFlags.contains(.command)
            if !k.isFolder || cmd { open(k, newTab: cmd) } else if col == 0 { pickLeft(k) } else { enter(k, items: items) }
        }
        .onDrag {
            dragKind = k.kind
            return NSItemProvider(object: k.id as NSString)
        }
        .onDrop(of: [.text], delegate: RowDrop(
            row: k, col: col, height: rowHeight, manual: manual, target: $target
        ) { zone, ids in
            drop(ids, on: k, zone: zone, folder: folder, list: list, items: items)
        })
        .contextMenu { ItemMenu(item: k) }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(k.title)
        .accessibilityValue(k.isFolder ? { let n = notes(under: k.id, in: items).count; return "folder, \(n) \(n == 1 ? "note" : "notes")" }() : "note")
        .accessibilityAddTraits(isPicked || isActive ? [.isButton, .isSelected] : .isButton)
        .accessibilityAction {
            if !k.isFolder { open(k, newTab: false) } else if col == 0 { pickLeft(k) } else { enter(k, items: items) }
        }
    }

    /// Lands a drop: into a folder, or before or after a row to arrange.
    private func drop(_ ids: [String], on row: TreeItem, zone: Zone, folder: String?, list: [TreeItem], items: [TreeItem]) {
        let into = zone == .into ? row.id : folder
        // Nothing goes inside itself.
        let ids = ids.filter { id in into.map { !subtreeIDs(id, in: items).contains($0) } ?? true }
        guard !ids.isEmpty else { return }
        // Only a row of the same kind arranges; anything else lands in the folder.
        let kinds = Set(ids.compactMap { id in items.first { $0.id == id }?.kind })
        if zone == .into || kinds != [row.kind] {
            model.move(ids, to: zone == .into && row.isFolder ? row.id : folder)
        } else if zone == .before {
            model.arrange(ids, in: folder, before: row.id)
        } else {
            let same = list.filter { $0.kind == row.kind && !ids.contains($0.id) }
            let next = same.firstIndex { $0.id == row.id }.flatMap { $0 + 1 < same.count ? same[$0 + 1].id : nil }
            model.arrange(ids, in: folder, before: next)
        }
    }

    private func emptyColumn(_ folder: String?) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            Text(folder == nil ? "Nothing here yet." : "Nothing in here yet.").font(.sans(12.5)).foregroundStyle(Color.muted)
            if model.canWrite && makes {
                HStack(spacing: 6) {
                    Button { model.newNote(in: folder) } label: { Label("New note", systemImage: "doc.badge.plus") }
                        .buttonStyle(ConsoleButtonStyle())
                    Button { model.newFolder(in: folder) } label: { Label("New folder", systemImage: "folder.badge.plus") }
                        .buttonStyle(ConsoleButtonStyle())
                }
            }
        }
        .padding(8)
    }

    @ViewBuilder
    private func emptyRight(_ items: [TreeItem]) -> some View {
        let note = active.flatMap { a in a.col == 0 ? items.first { $0.id == a.id && !$0.isFolder } : nil }
        Group {
            if let note, let space = model.space {
                let st = note.note.flatMap { host.noteStats(space, [$0])[$0] }
                VStack(alignment: .leading, spacing: 8) {
                    Text(note.title).font(.sans(15, weight: 600)).foregroundStyle(Color.head).lineLimit(1)
                    HStack(spacing: 0) {
                        ChangedBy(item: note).font(.mono(11))
                        if let st { Text(" · \(st.words.formatted()) words").font(.mono(11)).foregroundStyle(Color.muted) }
                    }
                    if let p = st?.preview, !p.isEmpty { Text(p).font(.sans(13)).foregroundStyle(Color.ink2).lineSpacing(3) }
                    Spacer()
                }
                .padding(16)
                .frame(maxWidth: .infinity, alignment: .leading)
            } else {
                // Nothing has to be picked: the mark, greyed, holds the space.
                Mark(mono: true).foregroundStyle(Color.control)
                    .frame(width: 40, height: 40)
                    .accessibilityHidden(true)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
    }
}

/// A node and everything under it.
func subtreeIDs(_ id: String, in items: [TreeItem]) -> Set<String> {
    var out: Set<String> = [id]
    guard let at = items.firstIndex(where: { $0.id == id }) else { return out }
    let depth = items[at].depth
    for o in items[(at + 1)...] {
        if o.depth <= depth { break }
        out.insert(o.id)
    }
    return out
}

/// Reads the node IDs a drop carries ("a,b,c").
@MainActor private func readIDs(_ info: DropInfo, _ done: @escaping @MainActor ([String]) -> Void) {
    guard let p = info.itemProviders(for: [.text]).first else { return }
    _ = p.loadObject(ofClass: String.self) { s, _ in
        let ids = (s ?? "").split(separator: ",").map(String.init).filter { !$0.isEmpty }
        DispatchQueue.main.async { MainActor.assumeIsolated { done(ids) } }
    }
}

/// A drop on a row: its top or bottom edge arranges (in a folder sorted by
/// hand, among rows of the dragged kind); its middle, on a folder, moves in.
private struct RowDrop: DropDelegate {
    let row: TreeItem
    let col: Int
    let height: CGFloat
    let manual: Bool
    @Binding var target: DropTarget?
    let perform: @MainActor (Zone, [String]) -> Void

    @MainActor private func zone(_ info: DropInfo) -> Zone? {
        let y = info.location.y / max(1, height)
        let reorder = manual && dragKind == row.kind
        if row.isFolder { return reorder ? (y < 0.25 ? .before : y > 0.75 ? .after : .into) : .into }
        return reorder ? (y < 0.5 ? .before : .after) : nil
    }

    func dropUpdated(info: DropInfo) -> DropProposal? {
        MainActor.assumeIsolated {
            guard let z = zone(info) else {
                if target?.id == row.id { target = nil }
                return nil
            }
            let t = DropTarget(col: col, id: row.id, zone: z)
            if target != t { target = t }
            return DropProposal(operation: .move)
        }
    }

    func validateDrop(info: DropInfo) -> Bool { info.hasItemsConforming(to: [.text]) }

    func dropExited(info: DropInfo) {
        MainActor.assumeIsolated { if target?.id == row.id { target = nil } }
    }

    func performDrop(info: DropInfo) -> Bool {
        MainActor.assumeIsolated {
            let z = zone(info)
            target = nil
            dragKind = nil
            guard let z else { return false }
            readIDs(info) { perform(z, $0) }
            return true
        }
    }
}

/// A drop on a column's empty space: into its folder.
private struct ColumnDrop: DropDelegate {
    let col: Int
    let folder: String?
    @Binding var target: DropTarget?
    let perform: @MainActor ([String]) -> Void

    func dropUpdated(info: DropInfo) -> DropProposal? {
        MainActor.assumeIsolated {
            let t = DropTarget(col: col, id: nil, zone: .into)
            if target != t { target = t }
            return DropProposal(operation: .move)
        }
    }

    func validateDrop(info: DropInfo) -> Bool { info.hasItemsConforming(to: [.text]) }

    func dropExited(info: DropInfo) {
        MainActor.assumeIsolated { if target?.id == nil { target = nil } }
    }

    func performDrop(info: DropInfo) -> Bool {
        MainActor.assumeIsolated {
            target = nil
            dragKind = nil
            readIDs(info) { perform($0) }
            return true
        }
    }
}
