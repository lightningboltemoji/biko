// Tabs: this Mac's working set (.agents/docs/decisions/biko.md §2.2), the same
// model as the web app's. Each workspace has its own tabs and active tab; each
// tab its own back and forward. A pinned note acts as a tab that never closes.

import Foundation

enum Place: Codable, Equatable, Hashable {
    case note(note: String, history: Bool = false)
    case folder(String)
    case trash
    case settings
    case home

    var note: String? {
        if case let .note(n, _) = self { return n }
        return nil
    }
}

struct Tab: Codable, Identifiable, Equatable {
    var id: String
    var place: Place
    var back: [Place] = []
    var forward: [Place] = []
}

struct SpaceTabs: Codable, Equatable {
    var tabs: [Tab] = []
    /// A tab's ID, or "pin:<note>" while a pinned note is showing.
    var active: String?
}

@MainActor
final class TabsModel: ObservableObject {
    @Published private(set) var bySpace: [String: SpaceTabs] = [:]
    private var account: String?

    private func key(_ account: String) -> String { "tabs.\(account)" }

    func load(account: String) {
        self.account = account
        if let data = UserDefaults.standard.data(forKey: key(account)),
           let v = try? JSONDecoder().decode([String: SpaceTabs].self, from: data) {
            bySpace = v
        } else {
            bySpace = [:]
        }
    }

    func forget() {
        account = nil
        bySpace = [:]
    }

    private func save() {
        guard let account, let data = try? JSONEncoder().encode(bySpace) else { return }
        UserDefaults.standard.set(data, forKey: key(account))
    }

    private func update(_ space: String, _ f: (inout SpaceTabs) -> Void) {
        var t = bySpace[space] ?? SpaceTabs()
        f(&t)
        bySpace[space] = t
        save()
    }

    func tabs(_ space: String) -> SpaceTabs { bySpace[space] ?? SpaceTabs() }

    func activePlace(_ space: String) -> Place? {
        let t = tabs(space)
        if let a = t.active, a.hasPrefix("pin:") { return .note(note: String(a.dropFirst(4))) }
        return t.tabs.first { $0.id == t.active }?.place
    }

    /// Goes to a place: in the active tab by default, keeping where it was for
    /// Back; in a new tab with `newTab`. A place already open in a tab is
    /// shown there instead; Home isn't a document, so it opens wherever it's
    /// asked for, as many times as asked.
    func open(_ space: String, _ place: Place, newTab: Bool = false, pinned: Bool = false) {
        update(space) { t in
            if pinned, let n = place.note {
                t.active = "pin:\(n)"
                return
            }
            let current = t.tabs.firstIndex { $0.id == t.active }
            if !newTab, let i = current, t.tabs[i].place == place { return }
            if place != .home, let existing = t.tabs.first(where: { $0.place == place }) {
                t.active = existing.id
                return
            }
            if newTab || current == nil {
                let tab = Tab(id: UUID().uuidString, place: place)
                let at = current.map { $0 + 1 } ?? t.tabs.count
                t.tabs.insert(tab, at: at)
                t.active = tab.id
                return
            }
            if let i = current {
                t.tabs[i].back = Array((t.tabs[i].back + [t.tabs[i].place]).suffix(50))
                t.tabs[i].forward = []
                t.tabs[i].place = place
            }
        }
    }

    /// Changes the active tab's place without a Back step (a note's history).
    func replace(_ space: String, _ place: Place) {
        update(space) { t in
            if let i = t.tabs.firstIndex(where: { $0.id == t.active }) { t.tabs[i].place = place }
        }
    }

    func activate(_ space: String, _ id: String) {
        update(space) { $0.active = id }
    }

    /// Closes a tab; the one to its right takes over, else the one to its
    /// left. Closing the last one leaves a fresh Home, as a browser leaves a
    /// new tab.
    func close(_ space: String, _ id: String) {
        update(space) { t in
            guard let at = t.tabs.firstIndex(where: { $0.id == id }) else { return }
            t.tabs.remove(at: at)
            if t.active == id {
                t.active = (at < t.tabs.count ? t.tabs[at] : t.tabs.last)?.id
            }
            if t.active == nil { Self.home(&t) }
        }
    }

    /// Closes every tab showing something that went away.
    func closeWhere(_ space: String, _ gone: (Place) -> Bool) {
        for tab in tabs(space).tabs where gone(tab.place) { close(space, tab.id) }
        if let a = tabs(space).active, a.hasPrefix("pin:"), gone(.note(note: String(a.dropFirst(4)))) {
            update(space) { t in
                if let first = t.tabs.first { t.active = first.id } else { Self.home(&t) }
            }
        }
    }

    /// A workspace left with nothing on screen gets a fresh Home.
    private static func home(_ t: inout SpaceTabs) {
        let tab = Tab(id: UUID().uuidString, place: .home)
        t.tabs = [tab]
        t.active = tab.id
    }

    func move(_ space: String, _ id: String, to: Int) {
        update(space) { t in
            guard let from = t.tabs.firstIndex(where: { $0.id == id }) else { return }
            let tab = t.tabs.remove(at: from)
            t.tabs.insert(tab, at: max(0, min(to, t.tabs.count)))
        }
    }

    func back(_ space: String) {
        update(space) { t in
            guard let i = t.tabs.firstIndex(where: { $0.id == t.active }), let prev = t.tabs[i].back.last else { return }
            t.tabs[i].forward.insert(t.tabs[i].place, at: 0)
            t.tabs[i].back.removeLast()
            t.tabs[i].place = prev
        }
    }

    func forward(_ space: String) {
        update(space) { t in
            guard let i = t.tabs.firstIndex(where: { $0.id == t.active }), let next = t.tabs[i].forward.first else { return }
            t.tabs[i].back.append(t.tabs[i].place)
            t.tabs[i].forward.removeFirst()
            t.tabs[i].place = next
        }
    }

    /// The next (or previous) tab, pinned notes first.
    func cycle(_ space: String, pins: [String], by step: Int) {
        let t = tabs(space)
        let ids = pins.map { "pin:\($0)" } + t.tabs.map(\.id)
        guard !ids.isEmpty else { return }
        let at = ids.firstIndex(of: t.active ?? "") ?? 0
        activate(space, ids[(at + step + ids.count) % ids.count])
    }

    /// Every note open in a tab or a pin, with its workspace.
    var openNotes: [String: String] {
        var out: [String: String] = [:]
        for (space, t) in bySpace {
            for tab in t.tabs { if let n = tab.place.note { out[n] = space } }
            if let a = t.active, a.hasPrefix("pin:") { out[String(a.dropFirst(4))] = space }
        }
        return out
    }
}
