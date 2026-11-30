// Sign in, sign up and unlock (decisions/biko.md §2.7): the wordmark and one
// column of fields, in the Console look.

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
        .task { await host.start() }
        .onAppear { model.openMainWindow = { [openWindow] in openWindow(id: "main") } }
        .onChange(of: host.spaces) { _, _ in model.spacesChanged() }
        .onChange(of: host.phase) { _, p in
            if p == .unlocked {
                signingUp = false
                if let a = host.accountId { model.signedIn(account: a) }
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
            Text("ō").font(.sans(22, weight: 600)).foregroundStyle(Color.accent)
                .frame(width: 36, height: 36).background(Color.press, in: RoundedRectangle(cornerRadius: 9))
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
            Text("Save it in a password manager or print it. bikō keeps a copy on each device you sign in on, but can't show it to you anywhere else.")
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
            LabeledField(label: "Server", text: $host.serverAddress, prompt: "https://biko.example.com")
            LabeledField(label: "Username", text: $username)
            LabeledField(label: "Password", text: $password, secure: true)
            if keySaved {
                Text("This Mac has your Secret Key.").font(.sans(12)).foregroundStyle(Color.muted)
            } else if typingKey {
                ConsoleField(label: "Secret Key", text: $typedKey, placeholder: "M1-XXXXXX-XXXXXX-XXXXX-XXXXX-XXXXX", mono: true)
            } else {
                Button("I use a Secret Key") { typingKey = true }.buttonStyle(ConsoleButtonStyle(kind: .quiet))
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
            Text("Your password never leaves this device. After signing in, Touch ID unlocks bikō on this Mac.")
                .font(.sans(12.5)).foregroundStyle(Color.muted).multilineTextAlignment(.center)
                .frame(maxWidth: .infinity).padding(.top, 18)
        }
        .onAppear { if username.isEmpty { username = host.lastUsername } }
        .onChange(of: username, initial: true) { _, u in
            keySaved = SecretKeys.has(username: u, server: host.serverAddress)
        }
    }

    private func signIn() async {
        busy = true
        error = nil
        let server = host.serverAddress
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
            LabeledField(label: "Server", text: $host.serverAddress, prompt: "https://biko.example.com")
            LabeledField(label: "Username", text: $username)
            LabeledField(label: "Password", text: $password, secure: true)
            LabeledField(label: "Password again", text: $repeatPassword, secure: true)
            if openSignup == false {
                LabeledField(label: "Invite code", text: $invite, prompt: "XXXX-XXXX-XXXX-XXXX")
            }
            Toggle(isOn: $withKey) {
                VStack(alignment: .leading, spacing: 3) {
                    Text("Add a Secret Key")
                    Text("Random characters you keep with your password. Even someone with the server's database can't guess your password without it. You type it once on each new device.")
                        .font(.sans(12)).foregroundStyle(Color.muted)
                        .fixedSize(horizontal: false, vertical: true)
                }
            }
            .toggleStyle(ConsoleCheckbox())
            if withKey {
                SecretKeyBox(key: secretKey)
                Toggle("I've saved my Secret Key somewhere safe", isOn: $keySaved).toggleStyle(ConsoleCheckbox())
            }
            Text("† bikō can't reset passwords. There's no email and no recovery key, so if you forget this password\(withKey ? " or lose your Secret Key" : ""), your notes are gone.")
                .font(.sans(12.5))
                .lineSpacing(2)
                .fixedSize(horizontal: false, vertical: true)
            Toggle("I understand", isOn: $understood).toggleStyle(ConsoleCheckbox())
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
        .task(id: host.serverAddress) { await checkServer() }
    }

    private func checkServer() async {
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
        let key = withKey ? secretKey : nil
        let server = host.serverAddress
        let r = await host.op {
            $0.signUp(op: $1, username: username, password: password, secretKey: key,
                      invite: openSignup == true ? nil : invite, stay: true)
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
