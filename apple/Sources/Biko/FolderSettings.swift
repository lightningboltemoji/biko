// A folder's settings, or the workspace's (decisions/biko.md §2.4): how it
// sorts what's in it, and what a new note in it starts as. Both apply to the
// folders inside it too, unless they set their own; both live in the
// workspace's index, so everyone in it shares them. The web's
// FolderSettings.tsx is the same dialog.

import AppKit
import BikoCore
import BikoKit
import SwiftUI

private enum TemplateMode { case inherit, blank, custom }

/// Placeholders offered as buttons; the rest are in the help line.
private let inserts: [(String, String)] = [
    ("{date}", "2026-11-26"), ("{time}", "14:05"), ("{weekday}", "Thursday"),
    ("{YYYY}", "year"), ("{MM}", "month, 01–12"), ("{DD}", "day, 01–31"),
    ("{MMMM}", "November"), ("{Do}", "26th"), ("{WW}", "ISO week"),
    ("{folder}", "this folder's name"), ("{cursor}", "where the caret starts"),
]

struct FolderSettingsSheet: View {
    @EnvironmentObject var model: AppModel
    @EnvironmentObject var host: BikoHost
    let folder: String?
    @State private var sort: FolderSort?
    @State private var mode: TemplateMode = .blank
    @State private var title = ""
    @State private var body_ = ""
    @State private var loaded = false
    @FocusState private var field: Field?

    private enum Field { case title, body }

    private var items: [TreeItem] { model.items }
    private var item: TreeItem? { folder.flatMap { f in items.first { $0.id == f } } }
    private var name: String { item?.title ?? model.currentSpace?.name ?? "" }
    /// The folder above, or nil for the workspace (only meaningful with a folder).
    private var parent: String? { item?.parent }
    private var aboveName: String {
        parent.flatMap { p in items.first { $0.id == p }?.title } ?? (model.currentSpace?.name ?? "")
    }

    private var settings: FolderSettings? { model.space.flatMap { host.folderSettings($0, folder) } }
    private var above: FolderSettings? { folder == nil ? nil : model.space.flatMap { host.folderSettings($0, parent) } }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack {
                Text(folder == nil ? "\(name) · workspace settings" : "\(name) · settings").font(.sans(13, weight: 600)).foregroundStyle(Color.head)
                Spacer()
                IconButton(symbol: "xmark", label: "Close", size: 22) { model.overlay = nil }
            }
            .padding(.horizontal, 16).padding(.top, 14).padding(.bottom, 4)
            ScrollView {
                VStack(alignment: .leading, spacing: 22) {
                    Text(folder == nil
                        ? "These apply everywhere in \(name), unless a folder sets its own. Everyone in the workspace shares them."
                        : "These apply in \(name) and the folders inside it, unless they set their own. Everyone in \(model.currentSpace?.name ?? "") shares them.")
                        .font(.sans(12.5)).foregroundStyle(Color.muted).fixedSize(horizontal: false, vertical: true)
                    sortSection
                    templateSection
                    if !model.canWrite {
                        Text("Only people who can edit \(model.currentSpace?.name ?? "the workspace") can change these.")
                            .font(.sans(12.5)).foregroundStyle(Color.muted)
                    }
                }
                .padding(.horizontal, 16).padding(.top, 8).padding(.bottom, 16)
            }
            HStack {
                Spacer()
                Button("Cancel") { model.overlay = nil }.buttonStyle(ConsoleButtonStyle()).keyboardShortcut(.cancelAction)
                Button("Save", action: save).buttonStyle(ConsoleButtonStyle(kind: .primary)).disabled(!model.canWrite)
            }
            .padding(.horizontal, 16).padding(.vertical, 12)
            .hairline(.top, .selectedRow)
        }
        .frame(width: 600)
        .frame(maxHeight: 620)
        .fixedSize(horizontal: false, vertical: true)
        .popoverCard()
        .onAppear(perform: load)
    }

    private func load() {
        guard !loaded else { return }
        loaded = true
        let own = settings?.own
        sort = own?.sort ?? (folder == nil ? (settings?.sort ?? .manual) : nil)
        if let t = own?.template {
            mode = t.isBlank ? .blank : .custom
        } else {
            mode = folder == nil ? .blank : .inherit
        }
        let start = own?.template ?? above?.template
        title = start?.title ?? ""
        body_ = start?.body ?? ""
    }

    // ------------------------------------------------------------ sort

    private var sortSection: some View {
        VStack(alignment: .leading, spacing: 8) {
            MonoLabel(text: "Sort")
            LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 6), count: 4), alignment: .leading, spacing: 6) {
                if folder != nil {
                    choice(sort == nil, "As \(aboveName)", above.map { $0.sort.short } ?? "Manual") { sort = nil }
                }
                ForEach(FolderSort.allCases) { s in
                    choice(sort == s, s == .manual ? "Manual" : s.label, s == .manual ? "drag to arrange" : nil) { sort = s }
                }
            }
            Text("Folders always come before notes.").font(.sans(12)).foregroundStyle(Color.muted)
        }
    }

    // ------------------------------------------------------------ template

    private var templateSection: some View {
        VStack(alignment: .leading, spacing: 8) {
            MonoLabel(text: "New notes start as")
            HStack(spacing: 6) {
                if folder != nil {
                    let from = above?.template == nil ? "a blank note" : "its template"
                    choice(mode == .inherit, "As \(aboveName)", from) { mode = .inherit }
                }
                choice(mode == .blank, "A blank note", "an empty title") { mode = .blank }
                choice(mode == .custom, "A template", "title and body") {
                    mode = .custom
                    field = .title
                }
            }
            if mode == .custom {
                VStack(alignment: .leading, spacing: 10) {
                    VStack(alignment: .leading, spacing: 6) {
                        MonoLabel(text: "Title")
                        HStack(spacing: 8) {
                            Text("#").font(.mono(13)).foregroundStyle(Color.faint)
                            TextField("{YYYY}-{MM}-{DD}, or empty to type one each time", text: $title)
                                .textFieldStyle(.plain).font(.sans(14)).foregroundStyle(Color.ink)
                                .focused($field, equals: .title)
                                .accessibilityLabel("Title")
                        }
                        .padding(.horizontal, 10).frame(height: 32)
                        .background(Color.page, in: RoundedRectangle(cornerRadius: 6))
                        .overlay(RoundedRectangle(cornerRadius: 6).strokeBorder(Color.control))
                    }
                    VStack(alignment: .leading, spacing: 6) {
                        MonoLabel(text: "Body")
                        TextEditor(text: $body_)
                            .font(.mono(13)).foregroundStyle(Color.ink)
                            .scrollContentBackground(.hidden)
                            .focused($field, equals: .body)
                            .padding(6)
                            .frame(height: 110)
                            .background(Color.page, in: RoundedRectangle(cornerRadius: 6))
                            .overlay(RoundedRectangle(cornerRadius: 6).strokeBorder(Color.control))
                            .accessibilityLabel("Body")
                    }
                    FlowLayout(spacing: 4, lineSpacing: 4) {
                        ForEach(inserts, id: \.0) { token, hint in
                            Button { insert(token) } label: {
                                Text(token).font(.mono(11)).foregroundStyle(Color.ink2)
                                    .padding(.horizontal, 8).frame(height: 22)
                                    .background(Color.raise, in: Capsule())
                            }
                            .buttonStyle(.plain)
                            .help(hint)
                        }
                    }
                    Text("Dates take Moment's tokens, alone or together: {YYYY-MM-DD}, {dddd, MMMM Do}, {[Week] W}. mm is minutes; MM is the month. Anything else in braces stays as written.")
                        .font(.sans(12)).foregroundStyle(Color.muted).fixedSize(horizontal: false, vertical: true)
                    preview
                }
                .padding(.top, 4)
            }
        }
    }

    @ViewBuilder
    private var preview: some View {
        let now = Int64(Date().timeIntervalSince1970 * 1000)
        let offset = Int32(TimeZone.current.secondsFromGMT() / 60)
        let json = previewTemplate(title: title, body: body_, folder: name, workspace: model.currentSpace?.name ?? "", nowMs: now, offsetMinutes: offset)
        if let p = decodeJSON(NewNoteText.self, json) {
            let ns = p.text as NSString
            let at = min(max(0, p.cursor), ns.length)
            VStack(alignment: .leading, spacing: 6) {
                MonoLabel(text: "A note made now")
                (Text(ns.substring(to: at)) + Text("▏").foregroundColor(Color.accent) + Text(ns.substring(from: at)))
                    .font(.mono(12.5)).foregroundStyle(Color.bodyInk).lineSpacing(3)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.horizontal, 12).padding(.vertical, 10)
                    .background(Color.raise, in: RoundedRectangle(cornerRadius: 6))
                    .textSelection(.enabled)
            }
        }
    }

    private func insert(_ token: String) {
        if field == .body { body_ += token } else {
            title += token
            field = .title
        }
    }

    private func choice(_ on: Bool, _ label: String, _ sub: String?, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            HStack(alignment: .top, spacing: 9) {
                Circle()
                    .strokeBorder(on ? Color.accent : Color.separatorInk, lineWidth: on ? 4 : 1.5)
                    .frame(width: 13, height: 13).padding(.top, 2)
                VStack(alignment: .leading, spacing: 2) {
                    Text(label).font(.sans(13)).foregroundStyle(on ? Color.head : Color.ink2).lineLimit(2)
                    if let sub { Text(sub).font(.mono(10.5)).foregroundStyle(Color.muted).lineLimit(1) }
                }
                Spacer(minLength: 0)
            }
            .padding(.horizontal, 10).padding(.vertical, 8)
            .frame(maxWidth: .infinity, minHeight: 48, alignment: .topLeading)
            .background(on ? Color.accentTint : .clear, in: RoundedRectangle(cornerRadius: 7))
            .overlay(RoundedRectangle(cornerRadius: 7).strokeBorder(on ? Color.accent.opacity(0.55) : Color.control))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .disabled(!model.canWrite)
        .accessibilityAddTraits(on ? .isSelected : [])
    }

    private func save() {
        guard let space = model.space else { return }
        let own = settings?.own
        do {
            // A folder's "as above" is no setting of its own; the workspace's default is manual.
            let before = own?.sort ?? (folder == nil ? .manual : nil)
            if sort != before {
                try host.call { try $0.setFolderSort(spaceId: space, folder: folder, sort: sort?.rawValue) }
            }
            // The workspace's blank note is its default: nothing set.
            let t: NoteTemplate? = switch mode {
            case .custom: NoteTemplate(title: title, body: body_)
            case .blank: folder == nil ? nil : NoteTemplate(title: "", body: "")
            case .inherit: nil
            }
            if t != own?.template {
                try host.call { try $0.setFolderTemplate(spaceId: space, folder: folder, title: t?.title, body: t?.body) }
            }
            model.overlay = nil
            model.say("Saved \(folder == nil ? (model.currentSpace?.name ?? "the workspace") : name)'s settings")
        } catch {
            model.say(error.localizedDescription)
        }
    }
}
