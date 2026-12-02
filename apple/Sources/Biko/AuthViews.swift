// Sign in, sign up and unlock (decisions/biko.md §2.7): the wordmark and one
// column of fields, in the Console look. Both forms ask where the notes live:
// this Mac, or a server (decisions/embedded.md).

import AppKit
import BikoKit
import SwiftUI

struct RootView: View {
    @EnvironmentObject var model: AppModel
    @EnvironmentObject var host: BikoHost
    @Environment(\.openWindow) private var openWindow
    @State private var signingUp = false

    var body: some View {
        Group {
            switch host.phase {
            case .starting:
                Color.page
            case .unlocked:
                MainView()
            case .signedOut, .unlocking:
                if host.canUnlock && host.phase == .signedOut && !signingUp {
                    UnlockView(signingUp: $signingUp)
                } else if signingUp {
                    SignUpView(signingUp: $signingUp)
                } else {
                    SignInView(signingUp: $signingUp)
                }
            }
        }
        .background(Color.page)
        .tint(.accent)
        .preferredColorScheme(Console.dark ? .dark : .light)
        .task { await host.start() }
        .onAppear { model.openMainWindow = { [openWindow] in openWindow(id: "main") } }
        .onChange(of: host.spaces) { _, _ in model.spacesChanged() }
        // Another device may have chosen a theme.
        .onChange(of: host.settingsRev) { _, _ in if host.phase == .unlocked { model.loadTheme(force: false) } }
        .onChange(of: host.phase) { _, p in
            if p == .unlocked {
                signingUp = false
                if let a = host.accountId { model.signedIn(account: a) }
                model.loadTheme(force: true)
                model.spacesChanged()
            } else if p == .signedOut {
                model.signedOut()
            }
        }
        .onChange(of: host.toast) { _, t in
            // The engine's messages go to the status bar inside the window.
            if let t, host.phase == .unlocked {
                model.say(t)
                host.toast = nil
            }
        }
        .overlay(alignment: .bottom) { if host.phase != .unlocked { ToastView() } }
        .onOpenURL { model.handle(url: $0) }
    }
}

struct ToastView: View {
    @EnvironmentObject var host: BikoHost
    var body: some View {
        if let t = host.toast {
            Text(t)
                .font(.mono(11.5))
                .foregroundStyle(Color.ink2)
                .padding(.horizontal, 14).padding(.vertical, 8)
                .popoverCard(radius: 8)
                .padding(.bottom, 22)
                .onTapGesture { host.toast = nil }
                .task(id: t) {
                    try? await Task.sleep(nanoseconds: 4_000_000_000)
                    if host.toast == t { host.toast = nil }
                }
        }
    }
}

private struct Wordmark: View {
    let title: String
    var body: some View {
        HStack(spacing: 12) {
            Mark().frame(width: 36, height: 36).accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 5) {
                Text("bikō").font(.sans(22, weight: 600)).tracking(-0.4).foregroundStyle(Color.head)
                Text(title).font(.mono(11.5)).foregroundStyle(Color.muted)
            }
        }
    }
}

private struct AuthShell<Content: View>: View {
    let title: String
    @ViewBuilder var content: Content
    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                Wordmark(title: title).padding(.bottom, 32)
                VStack(alignment: .leading, spacing: 18) { content }
            }
            .frame(width: 360)
            .padding(.top, 110)
            .padding(.bottom, 60)
            .frame(maxWidth: .infinity)
        }
        .background(WindowDragArea().frame(height: 28), alignment: .top)
    }
}

/// A checkbox, amber when on.
struct ConsoleCheckbox: ToggleStyle {
    func makeBody(configuration: Configuration) -> some View {
        Button { configuration.isOn.toggle() } label: {
            HStack(alignment: .firstTextBaseline, spacing: 9) {
                ZStack {
                    RoundedRectangle(cornerRadius: 3).fill(configuration.isOn ? Color.accent : .clear)
                    RoundedRectangle(cornerRadius: 3).strokeBorder(configuration.isOn ? Color.accent : Color.separatorInk, lineWidth: 1.5)
                    if configuration.isOn {
                        Path { p in
                            p.move(to: CGPoint(x: 3.8, y: 7.6))
                            p.addLine(to: CGPoint(x: 6.4, y: 10))
                            p.addLine(to: CGPoint(x: 11.2, y: 4.8))
                        }
                        .stroke(Color.page, style: StrokeStyle(lineWidth: 1.8, lineCap: .round, lineJoin: .round))
                    }
                }
                .frame(width: 15, height: 15)
                .alignmentGuide(.firstTextBaseline) { $0[.bottom] - 2 }
                configuration.label.font(.sans(13)).foregroundStyle(Color.ink)
            }
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityValue(configuration.isOn ? "on" : "off")
    }
}

/// Where the notes live: this Mac (the server inside the app) or a server.
struct LocationPicker: View {
    @Binding var location: NotesLocation

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            MonoLabel(text: "Keep notes on")
            HStack(spacing: 3) {
                option("This Mac", .thisMac)
                option("A server", .server)
            }
            .padding(3)
            .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(Color.control, lineWidth: 1))
            Text(location == .thisMac
                 ? "Nothing to set up. Other devices and sharing need a server."
                 : "Your notes sync across devices and can be shared.")
                .font(.sans(12)).foregroundStyle(Color.muted)
                .fixedSize(horizontal: false, vertical: true)
        }
    }

    private func option(_ title: String, _ value: NotesLocation) -> some View {
        let on = location == value
        return Button { location = value } label: {
            Text(title)
                .font(.sans(13, weight: on ? 600 : 400))
                .frame(maxWidth: .infinity, minHeight: 28)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .foregroundStyle(on ? Color.accent : Color.muted)
        .background(on ? Color.accentTint : .clear, in: RoundedRectangle(cornerRadius: 6))
        .accessibilityAddTraits(on ? .isSelected : [])
    }
}

struct LabeledField: View {
    let label: String
    @Binding var text: String
    var secure = false
    var prompt = ""
    var body: some View {
        ConsoleField(label: label, text: $text, placeholder: prompt, secure: secure)
    }
}

/// A Secret Key to save, with a Copy button (spec/envelope.md §4.1).
struct SecretKeyBox: View {
    let key: String
    @State private var copied = false
    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack {
                MonoLabel(text: "Your Secret Key")
                Spacer()
                Button(copied ? "Copied" : "Copy") {
                    NSPasteboard.general.clearContents()
                    NSPasteboard.general.setString(key, forType: .string)
                    copied = true
                }
                .buttonStyle(ConsoleButtonStyle(height: 24))
            }
            Text(key)
                .font(.mono(13.5))
                .foregroundStyle(Color.head)
                .textSelection(.enabled)
                .lineLimit(1)
                .fixedSize()
                .accessibilityIdentifier("secret-key")
            Text("Save it in a password manager or print it.")
                .font(.sans(12.5)).foregroundStyle(Color.muted)
                .fixedSize(horizontal: false, vertical: true)
        }
        .padding(14)
        .background(Color.page, in: RoundedRectangle(cornerRadius: 8))
        .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(Color.control, lineWidth: 1))
    }
}

struct SignInView: View {
    @EnvironmentObject var host: BikoHost
    @Binding var signingUp: Bool
    @State private var username = ""
    @State private var password = ""
    @State private var busy = false
    @State private var error: String?
    @State private var keySaved = false
    @State private var typingKey = false
    @State private var typedKey = ""

    var body: some View {
        AuthShell(title: "Sign in to bikō") {
            LocationPicker(location: $host.location)
            if !host.onThisMac {
                LabeledField(label: "Server", text: $host.serverAddress, prompt: "https://biko.example.com")
            }
            LabeledField(label: "Username", text: $username)
            LabeledField(label: "Password", text: $password, secure: true)
            if !keySaved {
                if typingKey {
                    ConsoleField(label: "Secret Key", text: $typedKey, placeholder: "M1-XXXXXX-XXXXXX-XXXXX-XXXXX-XXXXX", mono: true)
                } else {
                    Button("I use a Secret Key") { typingKey = true }.buttonStyle(ConsoleButtonStyle(kind: .quiet))
                }
            }
            if let error { Text(error).font(.sans(13)).foregroundStyle(Color.danger) }
            Button {
                Task { await signIn() }
            } label: {
                Text(busy ? "Signing in…" : "Sign in")
            }
            .buttonStyle(ConsoleButtonStyle(kind: .primary, height: 34)).frame(maxWidth: .infinity)
            .keyboardShortcut(.defaultAction)
            .disabled(busy || username.isEmpty || password.isEmpty)
            .padding(.top, 4)
            HStack {
                Spacer()
                Button("Create an account") { signingUp = true }.buttonStyle(ConsoleButtonStyle(kind: .quiet)).underline()
                Spacer()
            }
            Text("Your password never leaves this device.")
                .font(.sans(12.5)).foregroundStyle(Color.muted).multilineTextAlignment(.center)
                .frame(maxWidth: .infinity).padding(.top, 18)
        }
        .onAppear { if username.isEmpty { username = host.lastUsername } }
        .onChange(of: [username, host.place], initial: true) { _, _ in
            keySaved = SecretKeys.has(username: username, server: host.place)
        }
    }

    private func signIn() async {
        busy = true
        error = nil
        do {
            try await host.prepare()
        } catch {
            self.error = error.localizedDescription
            busy = false
            return
        }
        let server = host.place
        let saved = keySaved ? SecretKeys.load(username: username, server: server) : nil
        let typed = typingKey && !typedKey.trimmingCharacters(in: .whitespaces).isEmpty ? typedKey : nil
        let key = saved ?? typed
        let r = await host.op { $0.signIn(op: $1, username: username, password: password, secretKey: key, stay: true) }
        do {
            try r.check()
            if saved == nil, let typed, let canonical = checkSecretKey(key: typed) {
                SecretKeys.save(canonical, username: username, server: server)
            }
        } catch { self.error = error.localizedDescription }
        busy = false
    }
}

struct SignUpView: View {
    @EnvironmentObject var host: BikoHost
    @Binding var signingUp: Bool
    @State private var username = ""
    @State private var password = ""
    @State private var repeatPassword = ""
    @State private var invite = ""
    @State private var openSignup: Bool?
    @State private var understood = false
    @State private var busy = false
    @State private var error: String?
    @State private var withKey = false
    @State private var secretKey = generateSecretKey()
    @State private var keySaved = false

    var body: some View {
        AuthShell(title: "Create an account") {
            LocationPicker(location: $host.location)
            if !host.onThisMac {
                LabeledField(label: "Server", text: $host.serverAddress, prompt: "https://biko.example.com")
            }
            LabeledField(label: "Username", text: $username)
            LabeledField(label: "Password", text: $password, secure: true)
            LabeledField(label: "Password again", text: $repeatPassword, secure: true)
            if !host.onThisMac && openSignup == false {
                LabeledField(label: "Invite code", text: $invite, prompt: "XXXX-XXXX-XXXX-XXXX")
            }
            Toggle(isOn: $withKey) {
                VStack(alignment: .leading, spacing: 3) {
                    Text("Add a Secret Key")
                    Text(host.onThisMac
                         ? "Protects your password if someone copies this Mac's disk."
                         : "Protects your password if the server is breached.")
                        .font(.sans(12)).foregroundStyle(Color.muted)
                        .fixedSize(horizontal: false, vertical: true)
                }
            }
            .toggleStyle(ConsoleCheckbox())
            if withKey {
                SecretKeyBox(key: secretKey)
                Toggle("I've saved it", isOn: $keySaved).toggleStyle(ConsoleCheckbox())
            }
            VStack(alignment: .leading, spacing: 10) {
                Text("There's no password reset. Forget it\(withKey ? " or lose your Secret Key" : "") and your notes are gone.")
                    .font(.sans(12.5))
                    .foregroundStyle(Color.ink2)
                    .lineSpacing(2)
                    .fixedSize(horizontal: false, vertical: true)
                Toggle("I understand", isOn: $understood).toggleStyle(ConsoleCheckbox())
            }
            .padding(12)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(Color.accent.opacity(0.07), in: RoundedRectangle(cornerRadius: 8))
            .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(Color.accent.opacity(0.35), lineWidth: 1))
            if !repeatPassword.isEmpty && repeatPassword != password {
                Text("The passwords don't match.").font(.sans(13)).foregroundStyle(Color.danger)
            }
            if let error { Text(error).font(.sans(13)).foregroundStyle(Color.danger) }
            Button {
                Task { await signUp() }
            } label: {
                Text(busy ? "Creating account…" : "Create account")
            }
            .buttonStyle(ConsoleButtonStyle(kind: .primary, height: 34)).frame(maxWidth: .infinity)
            .disabled(busy || !understood || (withKey && !keySaved) || username.isEmpty || password.isEmpty || password != repeatPassword)
            HStack {
                Spacer()
                Button("Sign in instead") { signingUp = false }.buttonStyle(ConsoleButtonStyle(kind: .quiet)).underline()
                Spacer()
            }
        }
        .task(id: host.place) { await checkServer() }
        .onChange(of: host.location, initial: true) { _, l in
            if l == .thisMac && username.isEmpty { username = Self.macUsername() }
        }
    }

    /// The Mac's short user name, as a bikō username would have it. It matters
    /// once the notes move to a server, where usernames are unique and sharing
    /// goes by them, so it stays editable.
    static func macUsername() -> String {
        let allowed = Set("abcdefghijklmnopqrstuvwxyz0123456789-_")
        return String(NSUserName().lowercased().filter { allowed.contains($0) }.prefix(32))
    }

    /// Whether the server wants an invite. This Mac's server never does, and
    /// isn't asked: this would go over the network, not through the host.
    private func checkServer() async {
        if host.onThisMac {
            openSignup = true
            return
        }
        var s = host.serverAddress.trimmingCharacters(in: .whitespaces)
        if !s.contains("://") { s = "https://" + s }
        guard let url = URL(string: s + "/v1/info") else { return }
        if let (data, _) = try? await URLSession.shared.data(from: url),
           let info = try? JSONSerialization.jsonObject(with: data) as? [String: Any] {
            openSignup = info["open_signup"] as? Bool ?? false
        } else {
            openSignup = false
        }
    }

    private func signUp() async {
        busy = true
        error = nil
        do {
            try await host.prepare()
        } catch {
            self.error = error.localizedDescription
            busy = false
            return
        }
        let key = withKey ? secretKey : nil
        let server = host.place
        let invite = host.onThisMac || openSignup == true ? nil : invite
        let r = await host.op {
            $0.signUp(op: $1, username: username, password: password, secretKey: key, invite: invite, stay: true)
        }
        do {
            try r.check()
            if let key { SecretKeys.save(key, username: username, server: server) }
        } catch { self.error = error.localizedDescription }
        busy = false
    }
}

struct UnlockView: View {
    @EnvironmentObject var host: BikoHost
    @Binding var signingUp: Bool
    @State private var usePassword = false

    var body: some View {
        if usePassword {
            SignInView(signingUp: $signingUp)
        } else {
            AuthShell(title: "bikō is locked") {
                Button {
                    Task { await host.unlockWithKeychain() }
                } label: {
                    Label("Unlock with Touch ID", systemImage: "touchid")
                }
                .buttonStyle(ConsoleButtonStyle(kind: .primary, height: 34)).frame(maxWidth: .infinity)
                .keyboardShortcut(.defaultAction)
                HStack {
                    Spacer()
                    Button("Use password instead") { usePassword = true }.buttonStyle(ConsoleButtonStyle(kind: .quiet)).underline()
                    Spacer()
                }
                if !host.lastUsername.isEmpty {
                    Text("Signed in as \(host.lastUsername)")
                        .font(.sans(12.5)).foregroundStyle(Color.muted)
                        .frame(maxWidth: .infinity).padding(.top, 8)
                }
            }
        }
    }
}
