// Settings, in a tab (decisions/biko.md §2.7): account, password, Secret
// Key, devices and storage. Also export and import.

import AppKit
import BikoCore
import BikoKit
import SwiftUI
import UniformTypeIdentifiers

extension Array {
    subscript(safe i: Int) -> Element? { indices.contains(i) ? self[i] : nil }
}

/// A page in a tab: a title, and sections with their label at the left.
struct PageShell<Content: View>: View {
    let title: String
    @ViewBuilder let content: () -> Content

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 0) {
                Text(title).font(.sans(26, weight: 600)).tracking(-0.5).foregroundStyle(Color.head).padding(.bottom, 24)
                content()
            }
            .frame(maxWidth: 760, alignment: .leading)
            .padding(.horizontal, 24)
            .padding(.top, 40)
            .padding(.bottom, 120)
            .frame(maxWidth: .infinity)
        }
    }
}

struct PageSection<Content: View>: View {
    let title: String
    @ViewBuilder let content: () -> Content

    var body: some View {
        HStack(alignment: .top, spacing: 40) {
            MonoLabel(text: title).frame(width: 160, alignment: .leading).padding(.top, 2)
            VStack(alignment: .leading, spacing: 12) { content() }.frame(maxWidth: .infinity, alignment: .leading)
        }
        .padding(.vertical, 24)
        .hairline(.top, .rule)
        .foregroundStyle(Color.ink)
    }
}

// ---------------------------------------------------------------- settings

struct SettingsPage: View {
    @EnvironmentObject var model: AppModel
    @EnvironmentObject var host: BikoHost
    @State private var devices: [Device] = []
    @State private var usage: Usage?
    @State private var current = ""
    @State private var new = ""
    @State private var again = ""
    @State private var message: String?
    // The Secret Key: whether this Mac keeps one, and the add/remove flow.
    @State private var hasKey = false
    @State private var keyMode: KeyMode = .idle
    @State private var keyPassword = ""
    @State private var freshKey = generateSecretKey()
    @State private var shownKey: String?
    @State private var keyMessage: String?

    enum KeyMode { case idle, add, remove }

    private var user: String { host.username ?? "" }

    var body: some View {
        PageShell(title: "Settings") {
            PageSection(title: "Account") {
                Text("Signed in as \(host.username ?? "—")").font(.sans(15))
                Text(host.serverAddress).font(.sans(12.5)).foregroundStyle(Color.muted)
            }
            PageSection(title: "Password") {
                ConsoleField(label: "Current password", text: $current, secure: true)
                ConsoleField(label: "New password", text: $new, secure: true)
                ConsoleField(label: "New password again", text: $again, secure: true)
                HStack {
                    Text(message ?? "Your other devices will be signed out.")
                        .font(.sans(12)).foregroundStyle(Color.muted)
                    Spacer()
                    Button("Change password") { Task { await change() } }
                        .buttonStyle(ConsoleButtonStyle(kind: .primary))
                        .disabled(current.isEmpty || new.isEmpty || new != again)
                }
            }
            PageSection(title: "Secret Key") {
                switch keyMode {
                case .idle:
                    Text(hasKey
                         ? "Your account uses a Secret Key. You type it once on each new device."
                         : "Add a Secret Key so that even someone with the server's database can't guess your password.")
                        .font(.sans(13)).foregroundStyle(Color.muted)
                        .fixedSize(horizontal: false, vertical: true)
                    if let shownKey { SecretKeyBox(key: shownKey) }
                    if let keyMessage { Text(keyMessage).font(.sans(12.5)).foregroundStyle(Color.muted) }
                    HStack(spacing: 10) {
                        Spacer()
                        if hasKey {
                            if shownKey == nil {
                                Button("Show Secret Key") { shownKey = SecretKeys.load(username: user, server: host.serverAddress) }
                                    .buttonStyle(ConsoleButtonStyle())
                            }
                            Button("Remove…") { keyMode = .remove; keyMessage = nil }.buttonStyle(ConsoleButtonStyle())
                        } else {
                            Button("Add a Secret Key…") { keyMode = .add; keyMessage = nil }.buttonStyle(ConsoleButtonStyle())
                        }
                    }
                case .add, .remove:
                    if keyMode == .add {
                        SecretKeyBox(key: freshKey)
                    } else {
                        Text("Without a Secret Key, your password alone signs in.").font(.sans(13)).foregroundStyle(Color.muted)
                    }
                    ConsoleField(label: "Password", text: $keyPassword, secure: true)
                    if let keyMessage { Text(keyMessage).font(.sans(12.5)).foregroundStyle(Color.danger) }
                    HStack(spacing: 10) {
                        Text("Your other devices will be signed out.").font(.sans(12)).foregroundStyle(Color.muted)
                        Spacer()
                        Button("Cancel") { keyMode = .idle; keyPassword = "" }.buttonStyle(ConsoleButtonStyle())
                        Button(keyMode == .add ? "I've saved it, add it" : "Remove Secret Key") { Task { await changeKey() } }
                            .buttonStyle(ConsoleButtonStyle(kind: keyMode == .add ? .primary : .danger))
                            .disabled(keyPassword.isEmpty)
                    }
                }
            }
            PageSection(title: "Devices") {
                VStack(alignment: .leading, spacing: 0) {
                    ForEach(devices) { d in
                        HStack(alignment: .firstTextBaseline) {
                            VStack(alignment: .leading, spacing: 2) {
                                Text(d.label + (d.current ? "  · this Mac" : "")).font(.sans(13.5))
                                Text("Last active \(Date(timeIntervalSince1970: Double(d.last_seen_at) / 1000).formatted(.relative(presentation: .named)))")
                                    .font(.sans(12)).foregroundStyle(Color.muted)
                            }
                            Spacer()
                            if !d.current {
                                Button("Sign out") {
                                    Task {
                                        _ = await host.op { try $0.revokeSession(op: $1, id: d.id) }
                                        await load()
                                    }
                                }
                                .buttonStyle(ConsoleButtonStyle())
                            }
                        }
                        .padding(.vertical, 9)
                        .overlay(alignment: .bottom) { Rectangle().fill(Color.rule).frame(height: 1) }
                    }
                }
            }
            PageSection(title: "Storage") {
                if let usage {
                    let used = ByteCountFormatter.string(fromByteCount: Int64(usage.used_bytes), countStyle: .file)
                    if let q = usage.quota_bytes {
                        GeometryReader { g in
                            ZStack(alignment: .leading) {
                                Rectangle().fill(Color.rule)
                                Rectangle().fill(Color.accent).frame(width: g.size.width * min(1, Double(usage.used_bytes) / Double(max(q, 1))))
                            }
                        }
                        .frame(height: 3)
                        Text("\(used) of \(ByteCountFormatter.string(fromByteCount: Int64(q), countStyle: .file)) used").font(.sans(13))
                    } else {
                        Text("\(used) used").font(.sans(13))
                    }
                    Text("Sizes are of encrypted, padded data.").font(.sans(12)).foregroundStyle(Color.muted)
                } else {
                    Text(host.status.online ? "Loading…" : "Unavailable offline.").font(.sans(13)).foregroundStyle(Color.muted)
                }
            }
            PageSection(title: "This Mac") {
                HStack {
                    Text("Signing out deletes this Mac's copy of your notes.").font(.sans(13)).foregroundStyle(Color.muted)
                    Spacer()
                    Button("Sign out") {
                        SecretKeys.delete(username: user, server: host.serverAddress)
                        Task { _ = await host.op { $0.signOut(op: $1) } }
                    }
                    .buttonStyle(ConsoleButtonStyle(kind: .danger))
                }
            }
        }
        .task { await load() }
        .onAppear { hasKey = SecretKeys.has(username: user, server: host.serverAddress) }
    }

    /// Adds or removes the Secret Key: a password change to the same password.
    private func changeKey() async {
        keyMessage = nil
        let server = host.serverAddress
        let current = hasKey ? SecretKeys.load(username: user, server: server) : nil
        let next = keyMode == .add ? freshKey : nil
        let pw = keyPassword
        let r = await host.op {
            $0.changePassword(op: $1, current: pw, currentSecret: current, new: pw, newSecret: next)
        }
        do {
            try r.check()
            if let next {
                SecretKeys.save(next, username: user, server: server)
                shownKey = next
                keyMessage = "Secret Key added. Your other devices were signed out."
            } else {
                SecretKeys.delete(username: user, server: server)
                shownKey = nil
                keyMessage = "Secret Key removed. Your other devices were signed out."
            }
            hasKey = next != nil
            keyPassword = ""
            keyMode = .idle
        } catch { keyMessage = error.localizedDescription }
    }

    private func load() async {
        guard host.phase == .unlocked else { return }
        devices = (try? await host.op { $0.sessions(op: $1) }.get()) ?? []
        usage = try? await host.op { $0.refreshUsage(op: $1) }.get()
    }

    private func change() async {
        message = nil
        // The Secret Key, if any, stays as it is.
        let key = hasKey ? SecretKeys.load(username: user, server: host.serverAddress) : nil
        let (cur, nxt) = (current, new)
        let r = await host.op { $0.changePassword(op: $1, current: cur, currentSecret: key, new: nxt, newSecret: key) }
        do {
            try r.check()
            message = "Password changed."
            current = ""; new = ""; again = ""
        } catch { message = error.localizedDescription }
    }
}

// ---------------------------------------------------------------- export and import

@MainActor
func exportSpace(_ model: AppModel) {
    guard let space = model.currentSpace else { return }
    let panel = NSSavePanel()
    panel.nameFieldStringValue = "\(space.name.isEmpty ? "bikō" : space.name).zip"
    panel.allowedContentTypes = [.zip]
    guard panel.runModal() == .OK, let url = panel.url else { return }
    Task {
        let r = await model.host.op { try $0.exportSpace(op: $1, spaceId: space.id) }
        if case .bytes(let data) = r {
            do { try data.write(to: url); model.say("Exported.") } catch { model.say(error.localizedDescription) }
        } else {
            model.say("Export failed.")
        }
    }
}

@MainActor
func importFolder(_ model: AppModel) {
    guard let space = model.space else { return }
    let panel = NSOpenPanel()
    panel.canChooseDirectories = true
    panel.canChooseFiles = false
    panel.prompt = "Import"
    guard panel.runModal() == .OK, let root = panel.url else { return }
    var files: [FfiRecord] = []
    let base = root.deletingLastPathComponent().path
    if let e = FileManager.default.enumerator(at: root, includingPropertiesForKeys: [.isRegularFileKey]) {
        for case let u as URL in e where (try? u.resourceValues(forKeys: [.isRegularFileKey]).isRegularFile) == true {
            if let d = try? Data(contentsOf: u) {
                let rel = String(u.path.dropFirst(base.count)).trimmingCharacters(in: CharacterSet(charactersIn: "/"))
                files.append(FfiRecord(key: rel, value: d))
            }
        }
    }
    Task {
        let r = await model.host.op { try $0.importFiles(op: $1, spaceId: space, parent: nil, files: files) }
        if case .value(_, let json) = r, let v = try? JSONSerialization.jsonObject(with: json) as? [String: Int] {
            model.say("Imported \(v["notes"] ?? 0) notes and \(v["attachments"] ?? 0) attachments.")
        } else if case .error(_, let m) = r {
            model.say(m)
        }
    }
}
