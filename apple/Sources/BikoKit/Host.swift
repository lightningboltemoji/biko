// The Mac's host for biko-core's sans-IO engine: it performs every effect the
// engine asks for (requests and a socket through a Transport, SQLite, a
// background task for Argon2, timers) and feeds results back, then publishes
// state for SwiftUI. The transport is a server over the network, or the server
// inside this app when the notes live on this Mac (decisions/embedded.md).

import AppKit
import Foundation
import BikoCore
import Network

public struct Banner: Equatable, Sendable {
    public var kind: String
    public var space: String?
}

@MainActor
public final class BikoHost: ObservableObject {
    public enum Phase: Equatable { case starting, signedOut, unlocking, unlocked }

    @Published public private(set) var phase: Phase = .starting
    @Published public private(set) var username: String?
    @Published public private(set) var accountId: String?
    /// Other members' cursors, by "space/note".
    @Published public private(set) var presence: [String: [PresenceInfo]] = [:]
    /// Each workspace's members, as last fetched.
    @Published public private(set) var members: [String: [Member]] = [:]
    /// Bumped when the settings document changes: pins, seen marks.
    @Published public private(set) var settingsRev = 0
    @Published public private(set) var spaces: [SpaceSummary] = []
    @Published public private(set) var treeRev = 0
    @Published public private(set) var status = SyncStatus()
    @Published public private(set) var banners: [Banner] = []
    @Published public var toast: String?
    /// Whether a Touch ID unlock is possible (a session is in the Keychain).
    @Published public private(set) var canUnlock = false
    @Published public var serverAddress: String {
        didSet { UserDefaults.standard.set(serverAddress, forKey: "server") }
    }
    /// Where the notes live: chosen at sign-in, remembered with the session.
    @Published public var location: NotesLocation {
        didSet { UserDefaults.standard.set(location.rawValue, forKey: "location") }
    }
    public var onThisMac: Bool { location == .thisMac }
    /// What the kept session and the Secret Keys are filed under: the
    /// server's address, or `this-mac`.
    public var place: String { onThisMac ? NotesLocation.thisMac.rawValue : serverAddress }
    /// The data folder of the server inside the app.
    public let localServerURL: URL
    public var lastUsername: String {
        get { UserDefaults.standard.string(forKey: "lastUser") ?? "" }
        set { UserDefaults.standard.set(newValue, forKey: "lastUser") }
    }

    public let engine: BikoEngine
    private let store: Store
    private let writes = DispatchQueue(label: "zip.tanner.biko.store")
    private var network: NetworkTransport!
    /// The server inside the app, once opened.
    private var embedded: EmbeddedTransport?
    private var opening: Task<LocalServer, Error>?
    private var nextOp: UInt32 = 1
    private var waiting: [UInt32: CheckedContinuation<OpResult, Never>] = [:]
    private var listeners: [UUID: (EngineEvent) -> Void] = [:]
    private var socketGen = 0
    private var timer: Task<Void, Never>?
    private var pumping = false
    private let monitor = NWPathMonitor()

    public init(store: Store? = nil, localServerURL: URL? = nil) {
        self.store = store ?? (try! Store(path: Store.defaultURL()))
        self.localServerURL = localServerURL ?? Self.defaultLocalServerURL()
        let server = UserDefaults.standard.string(forKey: "server")
        serverAddress = server ?? "https://"
        // Someone who has used a server before keeps it; anyone new starts on this Mac.
        location = UserDefaults.standard.string(forKey: "location").flatMap(NotesLocation.init(rawValue:))
            ?? (server == nil ? .thisMac : .server)
        engine = BikoEngine(deviceLabel: "bikō for Mac on \(Host.current().localizedName ?? "a Mac")")
        canUnlock = Keychain.hasSession
        network = NetworkTransport { [weak self] in self?.base }
        monitor.pathUpdateHandler = { [weak self] path in
            guard path.status == .satisfied else { return }
            Task { @MainActor in self?.call { $0.reconnect() } }
        }
        monitor.start(queue: .main)
        NotificationCenter.default.addObserver(forName: NSApplication.willResignActiveNotification, object: nil, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated { self?.flush() }
        }
    }

    // ------------------------------------------------------------ lifecycle

    /// Unlocks with Touch ID when a session is kept, else shows sign-in.
    /// Once per launch: the window's view calls it again whenever it reopens.
    public func start() async {
        guard phase == .starting else { return }
        if canUnlock {
            await unlockWithKeychain()
        } else {
            phase = .signedOut
        }
    }

    public func unlockWithKeychain() async {
        guard let kept = await Keychain.load(reason: "unlock your notes") else {
            phase = .signedOut
            return
        }
        if kept.server == NotesLocation.thisMac.rawValue {
            location = .thisMac
        } else {
            location = .server
            serverAddress = kept.server
        }
        phase = .unlocking
        do {
            try await prepare()
        } catch {
            toast = error.localizedDescription
            phase = .signedOut
            return
        }
        call { try? $0.resume(accountId: kept.accountId, username: kept.username, token: kept.token, accountKey: kept.accountKey) }
    }

    /// Before quitting or going to the background: edits out, records down.
    public func flush() {
        call { $0.flushNow() }
        writes.sync {}
    }

    /// Before quitting: flushes, then stops the server inside the app cleanly,
    /// waiting a few seconds at most. An edit that doesn't make it is still in
    /// the outbox and goes out again at the next launch.
    public func shutdown() {
        flush()
        guard let server = embedded?.server else { return }
        embedded = nil
        opening = nil
        let done = DispatchSemaphore(value: 0)
        Task.detached {
            await server.shutdown()
            done.signal()
        }
        _ = done.wait(timeout: .now() + 4)
    }

    // ------------------------------------------------------------ this Mac

    /// ~/Library/Application Support/Biko/server: an ordinary biko-server data folder.
    public static func defaultLocalServerURL() -> URL {
        Store.defaultURL().deletingLastPathComponent().appendingPathComponent("server", isDirectory: true)
    }

    /// Opens the server inside the app, when the notes live on this Mac, so
    /// it's ready before the engine's first request. Call it before signing
    /// in or up; it does nothing for a server or once open.
    public func prepare() async throws {
        guard onThisMac, embedded == nil else { return }
        let dir = localServerURL.path
        // One open at a time: a second caller waits for the first.
        let task = opening ?? Task { try await LocalServer.open(dataDir: dir) }
        opening = task
        do {
            let server = try await task.value
            if embedded == nil { embedded = EmbeddedTransport(server: server) }
        } catch {
            opening = nil
            throw CoreError(error)
        }
    }

    /// Stops the server inside the app, if it's running.
    public func closeLocalServer() async {
        let server = embedded?.server
        embedded = nil
        opening = nil
        await server?.shutdown()
    }

    /// A copy of this Mac's notes folder at `dest` (a new folder), which any
    /// biko-server can serve.
    public func backUpLocalNotes(to dest: URL) async throws {
        guard let server = embedded?.server else { throw CoreError(FfiError.Failed(message: "bikō's folder on this Mac isn't open.")) }
        do { try await server.backup(dest: dest.path) } catch { throw CoreError(error) }
    }

    /// Deletes the notes kept on this Mac: signs out, stops the server and
    /// moves its folder to the Trash.
    public func deleteLocalNotes() async throws {
        if phase == .unlocked { _ = await op { $0.signOut(op: $1) } }
        await closeLocalServer()
        if FileManager.default.fileExists(atPath: localServerURL.path) {
            try FileManager.default.trashItem(at: localServerURL, resultingItemURL: nil)
        }
    }

    /// Wipes keys from memory; Touch ID unlocks again.
    public func lock() {
        call { $0.lockKeepingSession() }
        canUnlock = Keychain.hasSession
    }

    // ------------------------------------------------------------ calling the engine

    @discardableResult
    public func call<T>(_ f: (BikoEngine) throws -> T) rethrows -> T {
        let r = try f(engine)
        pump()
        return r
    }

    /// Starts an operation that answers with `OpDone`.
    public func op(_ f: (BikoEngine, UInt32) throws -> Void) async -> OpResult {
        let id = nextOp
        nextOp += 1
        return await withCheckedContinuation { c in
            waiting[id] = c
            do {
                try f(engine, id)
            } catch {
                waiting[id] = nil
                c.resume(returning: .error(code: "failed", message: error.localizedDescription))
                return
            }
            pump()
        }
    }

    public func listen(_ f: @escaping (EngineEvent) -> Void) -> UUID {
        let id = UUID()
        listeners[id] = f
        return id
    }

    public func unlisten(_ id: UUID) {
        listeners[id] = nil
    }

    // ------------------------------------------------------------ queries

    public func tree(_ space: String) -> [TreeItem] {
        (try? engine.tree(spaceId: space)).flatMap { decodeJSON([TreeItem].self, $0) } ?? []
    }

    /// The pinned node IDs of a workspace, in order.
    public func pins(_ space: String) -> [String] {
        decodeJSON([String].self, (try? engine.pins(spaceId: space)) ?? "[]") ?? []
    }

    /// A folder's settings, or the workspace's top level's for nil.
    public func folderSettings(_ space: String, _ folder: String?) -> FolderSettings? {
        (try? engine.folderSettings(spaceId: space, folder: folder)).flatMap { decodeJSON(FolderSettings.self, $0) }
    }

    /// The text a new note in `parent` starts with, from its folder's template,
    /// or nil when none applies. `title` replaces the template's.
    public func newNoteText(_ space: String, _ parent: String?, title: String? = nil) -> NewNoteText? {
        let now = Int64(Date().timeIntervalSince1970 * 1000)
        let offset = Int32(TimeZone.current.secondsFromGMT() / 60)
        return (try? engine.newNoteText(spaceId: space, parent: parent, title: title, nowMs: now, offsetMinutes: offset))
            .flatMap { $0 }
            .flatMap { decodeJSON(NewNoteText.self, $0) }
    }

    public func noteStats(_ space: String, _ notes: [String]) -> [String: NoteStats] {
        let list = decodeJSON([NoteStats].self, (try? engine.noteStats(spaceId: space, notes: notes)) ?? "[]") ?? []
        return Dictionary(list.map { ($0.note, $0) }, uniquingKeysWith: { a, _ in a })
    }

    public func blame(_ space: String, _ note: String) -> [LineAuthor] {
        decodeJSON([LineAuthor].self, (try? engine.blame(spaceId: space, note: note)) ?? "[]") ?? []
    }

    public func people(_ space: String, _ note: String) -> [PresenceInfo] {
        presence["\(space)/\(note)"] ?? []
    }

    /// Fetches a workspace's members.
    public func refreshMembers(_ space: String) async {
        let r = await op { try $0.members(op: $1, spaceId: space) }
        if let list = try? r.get([Member].self) { members[space] = list }
    }

    public func setMembers(_ space: String, _ list: [Member]) {
        members[space] = list
    }

    public func trash(_ space: String) -> [TreeItem] {
        (try? engine.trash(spaceId: space)).flatMap { decodeJSON([TreeItem].self, $0) } ?? []
    }

    public func noteInfo(_ space: String, _ note: String) -> NoteInfo? {
        (try? engine.noteInfo(spaceId: space, note: note)).flatMap { decodeJSON(NoteInfo.self, $0) }
    }

    public func search(_ space: String, _ q: String) -> [SearchHit] {
        (try? engine.search(spaceId: space, query: q)).flatMap { decodeJSON([SearchHit].self, $0) } ?? []
    }

    public func quickOpen(_ space: String, _ q: String) -> [TreeItem] {
        (try? engine.quickOpen(spaceId: space, query: q)).flatMap { decodeJSON([TreeItem].self, $0) } ?? []
    }

    public func attachmentInfo(_ space: String, _ id: String) -> AttachmentInfo? {
        (try? engine.attachmentInfo(spaceId: space, id: id)).flatMap { decodeJSON(AttachmentInfo.self, $0) }
    }

    /// An attachment's bytes, decrypted.
    public func attachment(_ space: String, _ id: String) async -> Data? {
        let r = await op { try $0.getAttachment(op: $1, spaceId: space, id: id) }
        if case .bytes(let d) = r { return d }
        return nil
    }

    // ------------------------------------------------------------ effects

    /// Where requests go now; nil while this Mac's server isn't open, which
    /// the engine sees as an unreachable server.
    private var transport: Transport? {
        onThisMac ? embedded : network
    }

    /// The server's address as typed, made a URL: http for this computer and
    /// bare IP addresses, https for everything else.
    public var base: URL? {
        var s = serverAddress.trimmingCharacters(in: .whitespacesAndNewlines)
        if !s.contains("://") {
            let local = s.hasPrefix("localhost") || s.hasPrefix("127.") || s.first?.isNumber == true
            s = (local ? "http://" : "https://") + s
        }
        while s.hasSuffix("/") { s.removeLast() }
        return URL(string: s)
    }

    private func pump() {
        if pumping { return }
        pumping = true
        defer {
            pumping = false
            schedule()
        }
        while true {
            let fx = engine.takeEffects()
            if fx.isEmpty { break }
            var batch: [Store.Write] = []
            for e in fx {
                switch e {
                case .store(let key, let value): batch.append(.put(key, value))
                case .remove(let key): batch.append(.remove(key))
                case .removePrefix(let prefix): batch.append(.removePrefix(prefix))
                default:
                    write(batch)
                    batch = []
                    perform(e)
                }
            }
            write(batch)
        }
    }

    private func write(_ batch: [Store.Write]) {
        guard !batch.isEmpty else { return }
        let store = self.store
        writes.async { try? store.apply(batch) }
    }

    private func schedule() {
        timer?.cancel()
        guard let t = engine.nextWakeup() else { return }
        let now = Int64(Date().timeIntervalSince1970 * 1000)
        let delay = UInt64(max(0, t - now)) * 1_000_000
        timer = Task { [weak self] in
            try? await Task.sleep(nanoseconds: delay)
            guard !Task.isCancelled else { return }
            self?.call { $0.tick() }
        }
    }

    private func perform(_ e: FfiEffect) {
        switch e {
        case let .http(id, method, path, token, json, bytes):
            guard let transport else {
                engine.httpFailed(id: id)
                return
            }
            Task { [weak self] in
                let answer = await transport.request(method: method, path: path, token: token, json: json, bytes: bytes)
                if let answer {
                    self?.call { $0.httpResponse(id: id, status: answer.status, body: answer.body) }
                } else {
                    self?.call { $0.httpFailed(id: id) }
                }
            }
        case .wsOpen:
            openSocket()
        case .wsSend(let frame):
            transport?.send(frame)
        case .wsClose:
            socketGen += 1
            network.closeSocket()
            embedded?.closeSocket()
        case let .compute(id, job):
            Task.detached { [weak self] in
                let result = runCompute(job: job)
                await self?.call { try? $0.computed(id: id, result: result) }
            }
        case .loadAll(let prefix):
            let store = self.store
            writes.async { [weak self] in
                let recs = ((try? store.all(prefix: prefix)) ?? []).map { FfiRecord(key: $0.0, value: $0.1) }
                Task { @MainActor in self?.call { $0.recordsLoaded(records: recs) } }
            }
        case let .load(id, key):
            let store = self.store
            writes.async { [weak self] in
                let v = try? store.get(key)
                Task { @MainActor in self?.call { $0.loaded(id: id, value: v ?? nil) } }
            }
        case .event(let json):
            if let ev = EngineEvent.parse(json) { handle(ev) }
        case let .opBytes(op, bytes):
            waiting.removeValue(forKey: op)?.resume(returning: .bytes(bytes))
        case .store, .remove, .removePrefix:
            break
        }
    }

    private func openSocket() {
        socketGen += 1
        let gen = socketGen
        let opened = transport?.openSocket { [weak self] event in
            // A socket the engine has since closed or replaced says nothing.
            guard let self, gen == self.socketGen else { return }
            switch event {
            case .frame(let d): self.call { $0.wsMessage(frame: d) }
            case .closed(let code): self.call { $0.wsClosed(code: code) }
            }
        } ?? false
        if opened {
            engine.wsOpened()
        } else {
            engine.wsClosed(code: nil)
        }
    }

    // ------------------------------------------------------------ events

    private func refreshSpaces() {
        spaces = decodeJSON([SpaceSummary].self, engine.spaces()) ?? []
    }

    private func handle(_ ev: EngineEvent) {
        switch ev {
        case .auth(let a):
            switch a {
            case .unlocking:
                if phase != .unlocked { phase = .unlocking }
            case .unlocked(let account, let name):
                username = name
                accountId = account
                lastUsername = name
                phase = .unlocked
                refreshSpaces()
            case .signedOut(let name):
                if let name { lastUsername = name }
                username = nil
                accountId = nil
                spaces = []
                presence = [:]
                members = [:]
                phase = .signedOut
                canUnlock = Keychain.hasSession
            }
        case let .persistSession(accountId, username, token, accountKey):
            Keychain.save(KeptSession(accountId: accountId, username: username, token: token, accountKey: accountKey, server: place))
            canUnlock = true
        case .forgetSession:
            Keychain.delete()
            canUnlock = false
        case let .opDone(op, result):
            waiting.removeValue(forKey: op)?.resume(returning: result)
        case .spacesChanged:
            refreshSpaces()
            settingsRev += 1
            treeRev += 1
        case .treeChanged:
            treeRev += 1
        case .status(let s):
            status = s
        case let .banner(kind, space, active):
            banners.removeAll { $0.kind == kind && $0.space == space }
            if active { banners.append(Banner(kind: kind, space: space)) }
        case let .uploadState(_, _, _, error):
            if let error { toast = "Upload failed: \(error)" }
            treeRev += 1
        case .presence(let p):
            let key = "\(p.space)/\(p.note)"
            var list = (presence[key] ?? []).filter { $0.account != p.account }
            if p.selection != nil { list.append(p) }
            presence[key] = list
        case .noteChanged:
            break
        }
        for l in listeners.values { l(ev) }
    }
}
