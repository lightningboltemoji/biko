// The account's theme (spec/themes.md), as on the web: picked from the account
// menu, where pointing at one shows it, or made in the custom theme dialog.
// The choice syncs in the settings document under the web's keys ("theme",
// "theme.custom"), so both apps wear the same one; this Mac also keeps the
// last colours it showed, for the sign-in screen.

import AppKit
import BikoKit
import SwiftUI

/// A preset's ID, or "custom" with its colours. The custom colours are kept
/// while a preset is chosen, so switching back finds them.
struct ThemeChoice: Equatable {
    var id: String
    var custom: ThemeSeeds?

    static let standard = ThemeChoice(id: Themes.defaultPreset.id, custom: nil)

    var seeds: ThemeSeeds {
        if id == "custom", let custom { return custom }
        return (Themes.preset(id) ?? Themes.defaultPreset).seeds
    }
}

private enum ThemeKeys {
    static let pref = "theme"
    static let custom = "theme.custom"
    /// UserDefaults: the code of the colours this Mac last showed.
    static let cache = "theme"
}

extension AppModel {
    /// At launch, before the engine: the colours this Mac last showed.
    static func showCachedTheme() {
        if let code = UserDefaults.standard.string(forKey: ThemeKeys.cache), let s = Themes.parse(code) {
            Appearance.shared.show(s)
        }
        NSApp.appearance = NSAppearance(named: Console.dark ? .darkAqua : .aqua)
    }

    /// Paints the window in these colours without choosing them, easing into
    /// them when `animated` (SwiftUI by animation, the editor by a crossfade).
    func showTheme(_ s: ThemeSeeds, animated: Bool) {
        if animated, !Console.reduceMotion {
            withAnimation(.easeInOut(duration: 0.3)) { Appearance.shared.show(s, animated: true) }
        } else {
            Appearance.shared.show(s)
        }
        NSApp.appearance = NSAppearance(named: Console.dark ? .darkAqua : .aqua)
    }

    /// Shows a theme as a preview; nil goes back to the chosen one.
    func previewTheme(_ s: ThemeSeeds?) {
        showTheme(s ?? theme.seeds, animated: true)
    }

    /// Reads the synced choice: at unlock (`force`, since the window may still
    /// wear another account's colours), and when settings change, which
    /// leaves a preview alone unless the theme itself changed.
    func loadTheme(force: Bool) {
        let id = host.engine.pref(key: ThemeKeys.pref)
        let custom = host.engine.pref(key: ThemeKeys.custom).flatMap(Themes.parse)
        // A preset this version doesn't know (from a newer one) shows the
        // default, and the setting stays as it is.
        let known = id == "custom" || Themes.preset(id) != nil
        let next = ThemeChoice(id: known ? id ?? Themes.defaultPreset.id : Themes.defaultPreset.id, custom: custom)
        guard force || next != theme else { return }
        show(next, animated: !force)
    }

    /// Chooses a theme for this account, on every device.
    func chooseTheme(_ c: ThemeChoice) {
        show(c, animated: true)
        host.call { e in
            if let custom = c.custom { e.setPref(key: ThemeKeys.custom, value: Themes.code(custom)) }
            e.setPref(key: ThemeKeys.pref, value: c.id)
        }
    }

    private func show(_ c: ThemeChoice, animated: Bool) {
        theme = c
        showTheme(c.seeds, animated: animated)
        UserDefaults.standard.set(Themes.code(c.seeds), forKey: ThemeKeys.cache)
    }
}

extension Color {
    /// A fixed colour, 0xRRGGBB: another theme's, in a swatch.
    init(rgb v: UInt32) {
        self.init(.sRGB, red: Double(v >> 16 & 0xFF) / 255, green: Double(v >> 8 & 0xFF) / 255, blue: Double(v & 0xFF) / 255)
    }
}

/// A theme in small: its ground with a dot of its accent.
struct Bubble: View {
    let seeds: ThemeSeeds
    var size: CGFloat = 20

    var body: some View {
        Circle().fill(Color(rgb: seeds.page))
            .overlay(Circle().fill(Color(rgb: seeds.accent)).frame(width: size * 0.4, height: size * 0.4))
            .overlay(Circle().strokeBorder(Color.ink.opacity(0.18), lineWidth: 1))
            .frame(width: size, height: size)
    }
}

/// A bubble as a button, ringed in the accent when chosen and in a line's
/// colour when pointed at.
struct BubbleButton: View {
    let seeds: ThemeSeeds
    var on = false
    var pointed = false
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            Bubble(seeds: seeds)
                .frame(width: 28, height: 28)
                .overlay {
                    if on || pointed { Circle().strokeBorder(on ? Color.accent : Color.separatorInk, lineWidth: 1.5) }
                }
                .contentShape(Circle())
        }
        .buttonStyle(.plain)
    }
}

// ---------------------------------------------------------------- account menu

/// You, at the end of the tab strip: opens the account menu.
struct AccountButton: View {
    @EnvironmentObject var model: AppModel
    @EnvironmentObject var host: BikoHost

    var body: some View {
        Button {
            // Hover and keys only reach the active app's key window, so make
            // sure bikō is that as its menu opens.
            NSApp.activate()
            model.overlay = model.overlay == .account ? nil : .account
        } label: {
            Avatar(name: host.username ?? "", color: .accent, size: 22)
                .contentShape(Circle())
        }
        .buttonStyle(.plain)
        .focusable(false)
        .padding(.leading, 6)
        .help("Your account")
        .accessibilityLabel("Your account")
        .accessibilityIdentifier("account")
    }
}

/// Your account, from the avatar at the end of the tab strip: Settings, the
/// theme, Lock and Sign out, as on the web.
struct AccountMenu: View {
    @EnvironmentObject var model: AppModel
    @EnvironmentObject var host: BikoHost
    @State private var active: Stop?
    @FocusState private var focused: Bool
    /// Where each row and swatch is, and the grid, in the menu's own space:
    /// the pointer is matched against them (PointerTracker).
    @State private var frames: [Stop: CGRect] = [:]
    @State private var gridFrame: CGRect = .zero

    private static let columns = 5
    private static let space = "account-menu"

    /// Where the pointer or the keyboard can rest.
    enum Stop: Hashable {
        case settings, theme, choice(Int), lock, signOut
    }

    private var stops: [Stop] {
        [.settings, .theme] + Themes.presets.indices.map { .choice($0) } + [.lock, .signOut]
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            row(nil) { Text(host.username ?? "").foregroundStyle(Color.ink).opacity(0.4) }
            separator
            row(.settings) { Text("Settings") }
            separator
            row(.theme) {
                Text("Theme")
                Spacer(minLength: 8)
                Text(themeLabel).foregroundStyle(Color.muted).lineLimit(1)
            }
            grid
            separator
            row(.lock) { Text("Lock") }
            row(.signOut) { Text("Sign out…") }
        }
        .font(.sans(13))
        .foregroundStyle(Color.ink)
        .padding(5)
        .frame(width: 220)
        .coordinateSpace(.named(Self.space))
        .background(PointerTracker(moved: pointer).allowsHitTesting(false))
        .background(Color.menuGround, in: RoundedRectangle(cornerRadius: 8))
        .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(Color.menuLine, lineWidth: 1))
        .shadow(color: .black.opacity(Console.dark ? 0.5 : 0.14), radius: 24, y: 16)
        .focusable()
        .focusEffectDisabled()
        .focused($focused)
        .onAppear { focused = true }
        .onKeyPress(keys: [.upArrow, .downArrow, .leftArrow, .rightArrow, .return]) { press in
            if press.key == .return {
                if let active { run(active) }
            } else {
                point(step(press.key))
            }
            return .handled
        }
        // However the menu goes, the window wears the chosen theme after it.
        .onDisappear { model.previewTheme(nil) }
        .accessibilityElement(children: .contain)
        .accessibilityLabel("Your account")
    }

    /// The name at the Theme row's right: the one pointed at, what the row
    /// does while it's pointed at, or the one chosen.
    private var themeLabel: String {
        switch active {
        case .choice(let i): return Themes.presets[i].name
        case .theme: return "Customize…"
        default: return model.theme.id == "custom" ? "Custom" : Themes.preset(model.theme.id)?.name ?? ""
        }
    }

    private var grid: some View {
        let presets = Themes.presets
        return VStack(spacing: 4) {
            ForEach(Array(stride(from: 0, to: presets.count, by: Self.columns)), id: \.self) { start in
                HStack(spacing: 0) {
                    ForEach(start ..< min(start + Self.columns, presets.count), id: \.self) { i in
                        if i > start { Spacer(minLength: 4) }
                        BubbleButton(seeds: presets[i].seeds, on: model.theme.id == presets[i].id, pointed: active == .choice(i)) { run(.choice(i)) }
                            .onGeometryChange(for: CGRect.self) { $0.frame(in: .named(Self.space)) } action: { frames[.choice(i)] = $0 }
                            .accessibilityLabel(presets[i].name)
                            .accessibilityAddTraits(model.theme.id == presets[i].id ? .isSelected : [])
                    }
                }
            }
        }
        .padding(.horizontal, 6)
        .padding(.top, 2)
        .padding(.bottom, 6)
        .onGeometryChange(for: CGRect.self) { $0.frame(in: .named(Self.space)) } action: { gridFrame = $0 }
    }

    private var separator: some View {
        Rectangle().fill(Color.menuLine).frame(height: 1).padding(.vertical, 4)
    }

    private func row<Content: View>(_ stop: Stop?, @ViewBuilder _ content: () -> Content) -> some View {
        HStack(spacing: 8) { content() }
            .padding(.horizontal, 10)
            .frame(maxWidth: .infinity, minHeight: 28, alignment: .leading)
            .background(stop != nil && active == stop ? Color.control : .clear, in: RoundedRectangle(cornerRadius: 5))
            .contentShape(Rectangle())
            .onGeometryChange(for: CGRect.self) { $0.frame(in: .named(Self.space)) } action: { r in
                if let stop { frames[stop] = r }
            }
            .onTapGesture { if let stop { run(stop) } }
    }

    /// The pointer moved over the menu (nil: it left). Between swatches the
    /// preview stays; anywhere else that isn't a row or a swatch, nothing is
    /// pointed at.
    private func pointer(_ p: CGPoint?) {
        guard let p else {
            if active != nil { point(nil) }
            return
        }
        if let hit = frames.first(where: { $0.value.contains(p) })?.key {
            if hit != active { point(hit) }
        } else if case .choice = active, gridFrame.contains(p) {
            return
        } else if active != nil {
            point(nil)
        }
    }

    /// Points at a stop; pointing at a theme shows it, and pointing away from
    /// the grid goes back.
    private func point(_ s: Stop?) {
        let was = active
        active = s
        if case .choice(let i) = s {
            model.previewTheme(Themes.presets[i].seeds)
        } else if case .choice = was {
            model.previewTheme(nil)
        }
    }

    /// The stop an arrow key goes to: down the list, or around the grid.
    private func step(_ key: KeyEquivalent) -> Stop? {
        let list = stops
        guard let current = active, let at = list.firstIndex(of: current) else {
            return key == .upArrow ? list.last : list.first
        }
        if case .choice(let i) = current {
            let count = Themes.presets.count, cols = Self.columns
            let first = list.firstIndex(of: .choice(0)) ?? 0
            switch key {
            case .leftArrow: return .choice(max(0, i - 1))
            case .rightArrow: return .choice(min(count - 1, i + 1))
            case .upArrow: return i >= cols ? .choice(i - cols) : list[first - 1]
            case .downArrow:
                if i / cols < (count - 1) / cols { return .choice(min(count - 1, i + cols)) }
                return list[(first + count) % list.count]
            default: return current
            }
        }
        switch key {
        case .downArrow: return list[(at + 1) % list.count]
        case .upArrow: return list[(at - 1 + list.count) % list.count]
        default: return current
        }
    }

    private func run(_ s: Stop) {
        switch s {
        case .settings:
            model.overlay = nil
            model.open(.settings, newTab: true)
        case .theme:
            model.overlay = .theme
        case .choice(let i):
            let p = Themes.presets[i]
            model.chooseTheme(ThemeChoice(id: p.id, custom: model.theme.custom))
            model.overlay = nil
        case .lock:
            model.overlay = nil
            host.lock()
        case .signOut:
            let onMac = host.onThisMac
            let pending = host.status.pending > 0
            model.overlay = .confirm(Question(
                title: "Sign out?",
                body: onMac
                    ? "Your notes stay in bikō's folder on this Mac. Sign in again to open them."
                    : "This Mac's copy of your notes is deleted\(pending ? ", and edits not yet sent are lost" : "").",
                action: "Sign out", danger: !onMac
            ) {
                if let user = host.username { SecretKeys.delete(username: user, server: host.place) }
                Task { _ = await host.op { $0.signOut(op: $1) } }
            })
        }
    }
}

/// Reports where the pointer is over a view, in the view's own top-left
/// coordinates, or nil when it leaves. Unlike SwiftUI's hover, which only
/// reports in the active app's key window, it reports whatever the app's
/// state, so a menu that has just opened never misses the pointer.
struct PointerTracker: NSViewRepresentable {
    let moved: (CGPoint?) -> Void

    final class TrackingView: NSView {
        var moved: ((CGPoint?) -> Void)?

        override var isFlipped: Bool { true }
        // Clicks go to what's beneath; only the pointer's place is wanted.
        override func hitTest(_ point: NSPoint) -> NSView? { nil }

        override func updateTrackingAreas() {
            super.updateTrackingAreas()
            for a in trackingAreas { removeTrackingArea(a) }
            addTrackingArea(NSTrackingArea(rect: .zero, options: [.mouseEnteredAndExited, .mouseMoved, .activeAlways, .inVisibleRect], owner: self))
        }

        override func mouseEntered(with event: NSEvent) { report(event) }
        override func mouseMoved(with event: NSEvent) { report(event) }
        override func mouseExited(with event: NSEvent) { moved?(nil) }

        private func report(_ event: NSEvent) {
            moved?(convert(event.locationInWindow, from: nil))
        }
    }

    func makeNSView(context: Context) -> TrackingView {
        let v = TrackingView()
        v.moved = moved
        return v
    }

    func updateNSView(_ view: TrackingView, context: Context) {
        view.moved = moved
    }
}

// ---------------------------------------------------------------- custom theme

/// A custom theme: six colours, each picked or typed, or all six pasted as a
/// code. The window wears them while the dialog is open.
struct ThemeDialog: View {
    @EnvironmentObject var model: AppModel
    @State private var seeds: ThemeSeeds
    /// Whole themes (opening, a preset, a paste) ease in; a colour being
    /// picked or typed changes at once, so the window keeps up.
    @State private var fadeNext = true
    @State private var pointed: String?
    @State private var share: String

    init(start: ThemeSeeds) {
        _seeds = State(initialValue: start)
        _share = State(initialValue: Themes.code(start))
    }

    var body: some View {
        let warnings = Themes.warnings(seeds)
        VStack(alignment: .leading, spacing: 16) {
            HStack {
                Text("Custom theme").font(.sans(13, weight: 600)).foregroundStyle(Color.head)
                Spacer()
                IconButton(symbol: "xmark", label: "Close") { model.overlay = nil }
            }
            startFrom
            Grid(alignment: .leading, horizontalSpacing: 16, verticalSpacing: 12) {
                ForEach(0 ..< 3, id: \.self) { r in
                    GridRow {
                        ForEach(0 ..< 2, id: \.self) { c in
                            let k = r * 2 + c
                            ColorField(label: ThemeSeeds.labels[k], value: seeds.list[k], warn: warnings.contains { $0.seed == k }) { v in
                                seeds[keyPath: ThemeSeeds.keys[k]] = v
                            }
                        }
                    }
                }
            }
            if !warnings.isEmpty {
                VStack(alignment: .leading, spacing: 4) {
                    ForEach(warnings, id: \.self) { w in
                        HStack(alignment: .firstTextBaseline, spacing: 8) {
                            Image(systemName: "exclamationmark.circle").font(.system(size: 11, weight: .semibold)).foregroundStyle(Color.accent)
                            Text(w.text).font(.sans(12)).foregroundStyle(Color.ink2).fixedSize(horizontal: false, vertical: true)
                        }
                    }
                }
            }
            shareField
            HStack {
                Spacer()
                Button("Cancel") { model.overlay = nil }.buttonStyle(ConsoleButtonStyle()).keyboardShortcut(.cancelAction)
                Button("Use theme") {
                    model.chooseTheme(ThemeChoice(id: "custom", custom: seeds))
                    model.overlay = nil
                }
                .buttonStyle(ConsoleButtonStyle(kind: .primary))
                .keyboardShortcut(.defaultAction)
            }
        }
        .padding(16)
        .frame(width: 460)
        .popoverCard()
        .onAppear { show() }
        .onChange(of: seeds) { _, s in
            show()
            if Themes.parse(share) != s { share = Themes.code(s) }
        }
        // However the dialog goes, the window wears the chosen theme after it,
        // and the system colour panel its pickers opened goes too.
        .onDisappear {
            model.previewTheme(nil)
            if NSColorPanel.sharedColorPanelExists { NSColorPanel.shared.orderOut(nil) }
        }
    }

    private func show() {
        model.showTheme(seeds, animated: fadeNext)
        fadeNext = false
    }

    private func setWhole(_ s: ThemeSeeds) {
        fadeNext = true
        seeds = s
    }

    private var startFrom: some View {
        let match = Themes.presets.first { $0.seeds == seeds }
        return VStack(alignment: .leading, spacing: 4) {
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                MonoLabel(text: "Start from")
                Text(pointed ?? match?.name ?? "").font(.sans(12)).foregroundStyle(Color.muted)
            }
            HStack(spacing: 4) {
                ForEach(Themes.presets) { p in
                    BubbleButton(seeds: p.seeds, on: match?.id == p.id, pointed: pointed == p.name) { setWhole(p.seeds) }
                        .onHover { inside in
                            if inside { pointed = p.name } else if pointed == p.name { pointed = nil }
                        }
                        .accessibilityLabel("Start from \(p.name)")
                }
            }
            .padding(.leading, -4)
        }
    }

    private var shareField: some View {
        VStack(alignment: .leading, spacing: 6) {
            MonoLabel(text: "Share")
            HStack(spacing: 8) {
                TextField("", text: $share)
                    .textFieldStyle(.plain).font(.mono(12)).foregroundStyle(Color.ink)
                    .padding(.horizontal, 10).frame(height: 32)
                    .background(Color.page, in: RoundedRectangle(cornerRadius: 6))
                    .overlay(RoundedRectangle(cornerRadius: 6).strokeBorder(Color.control))
                    .accessibilityLabel("Share")
                    .onChange(of: share) { _, text in
                        if let s = Themes.parse(text), s != seeds { setWhole(s) }
                    }
                    .onSubmit { share = Themes.code(seeds) }
                Button("Copy") {
                    NSPasteboard.general.clearContents()
                    NSPasteboard.general.setString(Themes.code(seeds), forType: .string)
                    model.say("Theme copied")
                }
                .buttonStyle(ConsoleButtonStyle(height: 32))
            }
            Text("Or paste a theme here.").font(.sans(12)).foregroundStyle(Color.muted)
        }
    }
}

/// One colour: the system picker, and the hex to type or paste into.
private struct ColorField: View {
    let label: String
    let value: UInt32
    let warn: Bool
    let change: (UInt32) -> Void
    /// What's typed, which may be half a colour; it follows `value` when that
    /// changes from elsewhere (the picker, a paste, a preset).
    @State private var text = ""

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 6) {
                MonoLabel(text: label)
                if warn { Image(systemName: "exclamationmark.circle").font(.system(size: 10, weight: .semibold)).foregroundStyle(Color.accent) }
            }
            HStack(spacing: 8) {
                ColorPicker("", selection: picked, supportsOpacity: false)
                    .labelsHidden()
                    .accessibilityLabel("\(label), picker")
                TextField("", text: $text)
                    .textFieldStyle(.plain).font(.mono(13)).foregroundStyle(Color.ink)
                    .padding(.horizontal, 10).frame(height: 32)
                    .background(Color.page, in: RoundedRectangle(cornerRadius: 6))
                    .overlay(RoundedRectangle(cornerRadius: 6).strokeBorder(Color.control))
                    .accessibilityLabel(label)
                    .onChange(of: text) { _, t in
                        if let v = Themes.parseHex(t), v != value { change(v) }
                    }
                    .onSubmit { text = Themes.hex(value) }
            }
        }
        .onAppear { text = Themes.hex(value) }
        .onChange(of: value) { _, v in
            if Themes.parseHex(text) != v { text = Themes.hex(v) }
        }
    }

    private var picked: Binding<Color> {
        Binding {
            Color(rgb: value)
        } set: { c in
            guard let ns = NSColor(c).usingColorSpace(.sRGB) else { return }
            let v = UInt32((ns.redComponent * 255).rounded()) << 16
                | UInt32((ns.greenComponent * 255).rounded()) << 8
                | UInt32((ns.blueComponent * 255).rounded())
            if v != value { change(v) }
        }
    }
}
