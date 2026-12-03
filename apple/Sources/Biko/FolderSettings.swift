// A folder's settings, or the workspace's (decisions/biko.md §2.4): what a
// new note in it starts as. It applies to the folders inside it too, unless
// they set their own, and lives in the workspace's index, so everyone in it
// shares it. Its sort order is set from the Sort menu beside the columns and
// on the folder's page, not here. The web's FolderSettings.tsx is the same
// dialog.

import AppKit
import BikoCore
import BikoKit
import SwiftUI

private enum TemplateMode { case inherit, blank, custom }

/// The device's clock, for filling in a template: now, and minutes east of UTC.
private func deviceClock() -> (now: Int64, offset: Int32) {
    (Int64(Date().timeIntervalSince1970 * 1000), Int32(TimeZone.current.secondsFromGMT() / 60))
}

/// Where the row with "See all" sits, for the date tokens' card above it.
private struct SeeAllAnchor: PreferenceKey {
    static let defaultValue: Anchor<CGRect>? = nil
    static func reduce(value: inout Anchor<CGRect>?, nextValue: () -> Anchor<CGRect>?) {
        value = value ?? nextValue()
    }
}

struct FolderSettingsSheet: View {
    @EnvironmentObject var model: AppModel
    @EnvironmentObject var host: BikoHost
    let folder: String?
    @State private var mode: TemplateMode = .blank
    @State private var title = ""
    @State private var body_ = ""
    @State private var loaded = false
    /// The date tokens' card is open.
    @State private var tokens = false
    @FocusState private var field: Field?
    @Environment(\.overlayRoom) private var room

    private enum Field { case title, body }

    private var items: [TreeItem] { model.items }
    private var item: TreeItem? { folder.flatMap { f in items.first { $0.id == f } } }
    private var name: String { item?.title ?? model.currentSpace?.name ?? "" }
    /// The folder above, or nil for the workspace (only meaningful with a folder).
    private var parent: String? { item?.parent }
    private var aboveName: String {
        parent.flatMap { p in items.first { $0.id == p }?.title } ?? (model.currentSpace?.name ?? "")
    }

    private var workspace: String { model.currentSpace?.name ?? "" }

    /// The placeholders and date tokens, each with what it makes now. They
    /// come from biko-core, which fills templates in, so the web's dialog
    /// says the same.
    private var guide: TemplateGuide? {
        let c = deviceClock()
        return decodeJSON(TemplateGuide.self, templateGuide(folder: name, workspace: workspace, nowMs: c.now, offsetMinutes: c.offset))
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
            ScrollViewReader { proxy in
                ScrollView {
                    VStack(alignment: .leading, spacing: 22) {
                        templateSection
                        if !model.canWrite {
                            Text("View only").font(.sans(12.5)).foregroundStyle(Color.muted)
                        }
                    }
                    .padding(.horizontal, 16).padding(.top, 8).padding(.bottom, 16)
                }
                // A template's fields, the placeholders and the preview, in
                // view once chosen; the title stays in view too, as it's focused.
                .onChange(of: mode) { _, m in
                    guard m == .custom else { return }
                    DispatchQueue.main.async {
                        withAnimation(.easeOut(duration: 0.2)) { proxy.scrollTo(Self.templateEnd, anchor: .bottom) }
                        field = .title
                    }
                }
            }
            HStack {
                Spacer()
                Button("Cancel", action: dismiss)
                    .buttonStyle(ConsoleButtonStyle()).keyboardShortcut(.cancelAction)
                Button("Save", action: save).buttonStyle(ConsoleButtonStyle(kind: .primary)).disabled(!model.canWrite)
            }
            .padding(.horizontal, 16).padding(.vertical, 12)
            .hairline(.top, .selectedRow)
        }
        .frame(width: 600)
        .frame(maxHeight: room)
        .fixedSize(horizontal: false, vertical: true)
        .popoverCard()
        .overlayPreferenceValue(SeeAllAnchor.self) { link in
            if tokens, let link, let guide { tokensCard(guide, above: link) }
        }
        // Esc closes the date tokens' card first, from a field too (where it
        // never reaches Cancel's shortcut).
        .onExitCommand(perform: dismiss)
        .onAppear(perform: load)
    }

    /// Closes the date tokens' card if it's open, else the dialog.
    private func dismiss() {
        if tokens { tokens = false } else { model.overlay = nil }
    }

    private static let templateEnd = "template-end"

    /// The date tokens' card, its foot just above the row with "See all", as
    /// tall as the window allows above it. A click anywhere else in the
    /// dialog closes it.
    private func tokensCard(_ guide: TemplateGuide, above link: Anchor<CGRect>) -> some View {
        GeometryReader { geo in
            let at = geo[link]
            let room = max(200, geo.frame(in: .global).minY + at.minY - 20)
            ZStack(alignment: .topLeading) {
                Color.clear.contentShape(Rectangle()).onTapGesture { tokens = false }
                ViewThatFits(in: .vertical) {
                    DateTokens(guide: guide)
                    ScrollView { DateTokens(guide: guide) }
                }
                .frame(width: 420)
                .popoverCard()
                .frame(height: room, alignment: .bottom)
                .frame(width: geo.size.width, height: max(0, at.minY - 6), alignment: .bottomLeading)
                .offset(x: at.minX)
            }
        }
    }

    private func load() {
        guard !loaded else { return }
        loaded = true
        let own = settings?.own
        if let t = own?.template {
            mode = t.isBlank ? .blank : .custom
        } else {
            mode = folder == nil ? .blank : .inherit
        }
        let start = own?.template ?? above?.template
        title = start?.title ?? ""
        body_ = start?.body ?? ""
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
                choice(mode == .blank, "A blank note", nil) { mode = .blank }
                choice(mode == .custom, "A template", nil) { mode = .custom }
            }
            .fixedSize(horizontal: false, vertical: true)
            if mode == .custom {
                VStack(alignment: .leading, spacing: 10) {
                    VStack(alignment: .leading, spacing: 6) {
                        MonoLabel(text: "Title")
                        HStack(spacing: 8) {
                            Text("#").font(.mono(13)).foregroundStyle(Color.faint)
                            TextField("Optional", text: $title)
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
                            // An example, as the web's shows; the editor's text sits 5 points in.
                            .overlay(alignment: .topLeading) {
                                if body_.isEmpty {
                                    Text("## Morning\n\n## Evening\n\n- [ ] {cursor}")
                                        .font(.mono(13)).foregroundStyle(Color.faint)
                                        .padding(.leading, 5)
                                        .allowsHitTesting(false)
                                        .accessibilityHidden(true)
                                }
                            }
                            .padding(6)
                            .frame(height: 110)
                            .background(Color.page, in: RoundedRectangle(cornerRadius: 6))
                            .overlay(RoundedRectangle(cornerRadius: 6).strokeBorder(Color.control))
                            .accessibilityLabel("Body")
                    }
                    FlowLayout(spacing: 4, lineSpacing: 4) {
                        ForEach(guide?.placeholders ?? []) { e in
                            Button(e.text) { insert(e.text) }
                                .buttonStyle(TokenChipStyle())
                                .disabled(!model.canWrite)
                            .help(e.example.isEmpty ? e.meaning : "\(e.meaning): \(e.example)")
                        }
                        Button("See all") { tokens = true }
                            .buttonStyle(.plain)
                            .font(.sans(12)).foregroundStyle(Color.ink2)
                            .underline(color: Color.separatorInk)
                            .frame(height: 22)
                            .padding(.leading, 6)
                            .accessibilityHint("Lists every date token")
                    }
                    .anchorPreference(key: SeeAllAnchor.self, value: .bounds) { $0 }
                    preview.id(Self.templateEnd)
                }
                .padding(.top, 4)
            }
        }
    }

    @ViewBuilder
    private var preview: some View {
        let c = deviceClock()
        let json = previewTemplate(title: title, body: body_, folder: name, workspace: workspace, nowMs: c.now, offsetMinutes: c.offset)
        if let p = decodeJSON(NewNoteText.self, json) {
            VStack(alignment: .leading, spacing: 6) {
                MonoLabel(text: "Preview")
                // The note as it will open, smaller: the rendered view itself,
                // on the page's ground, so it reads as a note, not a field.
                RenderedNote(text: p.text, caret: min(max(0, p.cursor), (p.text as NSString).length), scale: 0.8)
                    .padding(.horizontal, 16).padding(.top, 12).padding(.bottom, 14)
                    .background(Color.page, in: RoundedRectangle(cornerRadius: 6))
                    .overlay(RoundedRectangle(cornerRadius: 6).strokeBorder(Color.rule))
                    .accessibilityElement(children: .ignore)
                    .accessibilityLabel("Preview")
                    .accessibilityValue(p.text)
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
                radio(on).padding(.top, 2)
                VStack(alignment: .leading, spacing: 2) {
                    Text(label).font(.sans(13)).foregroundStyle(on ? Color.head : Color.ink2).lineLimit(2)
                    if let sub { Text(sub).font(.mono(10.5)).foregroundStyle(Color.muted).lineLimit(1) }
                }
                Spacer(minLength: 0)
            }
            .padding(.horizontal, 10).padding(.vertical, 8)
            // As tall as the tallest beside it (the row is fixed to that).
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
            .background(on ? Color.accentTint : .clear, in: RoundedRectangle(cornerRadius: 7))
            .overlay(RoundedRectangle(cornerRadius: 7).strokeBorder(on ? Color.accent.opacity(0.55) : Color.control))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .disabled(!model.canWrite)
        .accessibilityAddTraits(on ? .isSelected : [])
    }

    private func radio(_ on: Bool) -> some View {
        Circle()
            .strokeBorder(on ? Color.accent : Color.separatorInk, lineWidth: on ? 4 : 1.5)
            .frame(width: 13, height: 13)
    }

    private func save() {
        guard let space = model.space else { return }
        let own = settings?.own
        do {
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
            model.say("Saved")
        } catch {
            model.say(error.localizedDescription)
        }
    }
}

/// A placeholder to insert, as a pill outlined like the bordered controls:
/// a filled one is lost on the dialog's own ground.
private struct TokenChipStyle: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View { Chip(configuration: configuration) }

    struct Chip: View {
        let configuration: Configuration
        @Environment(\.isEnabled) private var enabled
        @State private var hover = false

        var body: some View {
            configuration.label
                .font(.mono(11))
                .foregroundStyle(hover ? Color.ink : Color.ink2)
                .padding(.horizontal, 8).frame(height: 22)
                .background(configuration.isPressed ? Color.press : .clear, in: Capsule())
                .overlay(Capsule().strokeBorder(hover ? Color.controlHover : Color.control))
                .opacity(enabled ? 1 : 0.4)
                .contentShape(Capsule())
                .onHover { hover = $0 }
        }
    }
}

/// A note's text as the rendered view sets it, read-only, at `scale` of its
/// own size, with a caret in the accent at `caret` (BikoKit's
/// RenderedNoteView).
struct RenderedNote: NSViewRepresentable {
    let text: String
    var caret: Int?
    var scale: CGFloat = 1

    func makeNSView(context: Context) -> RenderedNoteView { RenderedNoteView(scale: scale) }

    func updateNSView(_ view: RenderedNoteView, context: Context) {
        view.text = text
        view.caret = caret
    }

    func sizeThatFits(_ proposal: ProposedViewSize, nsView: RenderedNoteView, context: Context) -> CGSize? {
        let width = proposal.width ?? 400
        return CGSize(width: width, height: nsView.height(forWidth: width))
    }
}

/// Every date token, with what it makes now: what "See all" opens. The web's
/// FolderSettings.tsx shows the same table.
private struct DateTokens: View {
    let guide: TemplateGuide

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            MonoLabel(text: "Date tokens")
            Text("In braces, alone or together. Text in [brackets] stays as written.")
                .font(.sans(12)).foregroundStyle(Color.muted)
                .fixedSize(horizontal: false, vertical: true)
                .padding(.top, 6)
            Grid(alignment: .leadingFirstTextBaseline, horizontalSpacing: 14, verticalSpacing: 0) {
                ForEach(Array(guide.formats.enumerated()), id: \.element.id) { i, f in
                    if i > 0 { rule }
                    GridRow {
                        Text(f.text).font(.mono(12)).foregroundStyle(Color.ink)
                        Text(f.example).font(.mono(12)).foregroundStyle(Color.muted)
                            .frame(maxWidth: .infinity, alignment: .trailing)
                    }
                    .padding(.vertical, 3)
                }
            }
            .padding(.top, 8)
            Grid(alignment: .leadingFirstTextBaseline, horizontalSpacing: 14, verticalSpacing: 0) {
                ForEach(Array(guide.tokens.enumerated()), id: \.element.id) { i, g in
                    if i > 0 { rule }
                    GridRow {
                        Text(g.meaning).font(.sans(12)).foregroundStyle(Color.ink2).fixedSize()
                        FlowLayout(spacing: 12, lineSpacing: 2) {
                            ForEach(g.tokens) { t in
                                (Text(t.text).foregroundColor(Color.ink) + Text(" ") + Text(t.example).foregroundColor(Color.muted))
                                    .font(.mono(12)).fixedSize()
                            }
                        }
                        .frame(maxWidth: .infinity, alignment: .leading)
                    }
                    .padding(.vertical, 3)
                }
            }
            .padding(.top, 12)
        }
        .padding(.horizontal, 16).padding(.top, 12).padding(.bottom, 14)
        .textSelection(.enabled)
        .accessibilityElement(children: .contain)
        .accessibilityLabel("Date tokens")
    }

    private var rule: some View { Rectangle().fill(Color.rule).frame(height: 1) }
}
