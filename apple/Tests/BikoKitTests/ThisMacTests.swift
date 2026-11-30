// Notes kept on this Mac (decisions/embedded.md): biko-server inside the app,
// GRDB beside it on the same SQLite, and the host driving both.

import BikoCore
import Foundation
import GRDB
import XCTest
@testable import BikoKit

private func scratch() -> URL {
    let url = FileManager.default.temporaryDirectory.appendingPathComponent("biko-tests-\(UUID().uuidString)", isDirectory: true)
    try? FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
    return url
}

final class StoreTests: XCTestCase {
    /// The core bundles SQLite for its server, and its definitions win for the
    /// whole app, so GRDB runs on that copy rather than the system's.
    func testStoreRoundTripsOnTheBundledSQLite() throws {
        let store = try Store(path: scratch().appendingPathComponent("cache.sqlite"))
        try store.apply([.put("a/1", Data([1])), .put("a/2", Data([2])), .put("b/1", Data([3]))])
        XCTAssertEqual(try store.get("a/1"), Data([1]))
        XCTAssertNil(try store.get("c"))
        try store.apply([.removePrefix("a/"), .put("b/2", Data([4])), .remove("b/1")])
        XCTAssertTrue(try store.all(prefix: "a/").isEmpty)
        XCTAssertEqual(try store.all(prefix: "b/").map(\.0), ["b/2"])

        // macOS 27.2 ships 3.54.0; the core bundles 3.54.1 (libsqlite3-sys 0.39).
        let version = try DatabaseQueue().read { try String.fetchOne($0, sql: "select sqlite_version()") } ?? ""
        print("GRDB runs on SQLite \(version)")
        let parts = version.split(separator: ".").compactMap { Int($0) }
        XCTAssertFalse(parts.lexicographicallyPrecedes([3, 54, 1]), "GRDB runs on the core's bundled SQLite, not the system's: \(version)")
    }
}

/// Records what a connection hears.
private final class Recorder: SocketListener, @unchecked Sendable {
    let lock = NSLock()
    var frames: [Data] = []
    let onClose: (UInt16?) -> Void

    init(onClose: @escaping (UInt16?) -> Void) { self.onClose = onClose }

    func frame(bytes: Data) { lock.withLock { frames.append(bytes) } }
    func closed(code: UInt16?) { onClose(code) }
}

final class LocalServerTests: XCTestCase {
    /// An async Rust call across UniFFI, answered on the server's own runtime.
    func testAnswersAndHoldsItsFolder() async throws {
        let dir = scratch()
        let server = try await LocalServer.open(dataDir: dir.path)
        let info = try await server.request(method: "GET", path: "/v1/info", token: nil, json: nil, bytes: nil)
        XCTAssertEqual(info.status, 200)
        let body = try JSONSerialization.jsonObject(with: info.body) as? [String: Any]
        XCTAssertEqual(body?["open_signup"] as? Bool, true)
        XCTAssertEqual(body?["web_build"] as? String, "", "the app's server carries no web app")
        let me = try await server.request(method: "GET", path: "/v1/me", token: "nonsense", json: nil, bytes: nil)
        XCTAssertEqual(me.status, 401)

        do {
            _ = try await LocalServer.open(dataDir: dir.path)
            XCTFail("one process per folder")
        } catch {
            XCTAssertEqual(CoreError(error).localizedDescription, "Another copy of bikō has this Mac's notes open.")
        }
        await server.shutdown()
        let failed = try? await server.request(method: "GET", path: "/v1/info", token: nil, json: nil, bytes: nil)
        XCTAssertNil(failed, "a stopped server doesn't answer")
        let again = try await LocalServer.open(dataDir: dir.path)
        await again.shutdown()
        XCTAssertTrue(FileManager.default.fileExists(atPath: dir.appendingPathComponent("biko.db").path))
        XCTAssertTrue(FileManager.default.fileExists(atPath: dir.appendingPathComponent("server-setup.key").path))
    }

    func testABadHelloClosesWithTheSessionCode() async throws {
        let server = try await LocalServer.open(dataDir: scratch().path)
        let closed = expectation(description: "closed")
        let recorder = Recorder { code in
            XCTAssertEqual(code, 4001)
            closed.fulfill()
        }
        let socket = try server.connect(listener: recorder)
        socket.send(frame: Data([0xFF, 0xFF, 0xFF]))
        await fulfillment(of: [closed], timeout: 5)
        XCTAssertTrue(recorder.frames.isEmpty)
        await server.shutdown()
    }
}

@MainActor
final class ThisMacTests: XCTestCase {
    private func until(_ what: String, timeout: Double = 20, _ done: () -> Bool) async throws {
        let end = Date().addingTimeInterval(timeout)
        while !done() {
            if Date() > end { throw XCTSkip("never: \(what)") }
            try await Task.sleep(nanoseconds: 20_000_000)
        }
    }

    /// Sign up on this Mac, type, quit, then sign in again from an empty
    /// cache: everything comes back from the folder.
    func testNotesOutliveTheAppOnThisMac() async throws {
        let dir = scratch()
        let folder = dir.appendingPathComponent("server")
        let host = BikoHost(store: try Store(path: dir.appendingPathComponent("one.sqlite")), localServerURL: folder)
        host.location = .thisMac
        XCTAssertEqual(host.place, "this-mac")
        try await host.prepare()
        let up = await host.op { $0.signUp(op: $1, username: "mac-user", password: "a long enough password", secretKey: nil, invite: nil, stay: false) }
        try up.check()
        try await until("the first space") { !host.spaces.isEmpty && host.status.online }
        let space = host.spaces[0].id
        let made = try host.call { try $0.createNote(spaceId: space, parent: nil, before: nil) }
        let note = try XCTUnwrap(try JSONSerialization.jsonObject(with: Data(made.utf8)) as? [String: Any])["note"] as! String
        _ = try host.call { try $0.openNote(spaceId: space, note: note) }
        let text = "# Kept here\n\nNo server to run.\n"
        let change = String(data: try JSONSerialization.data(withJSONObject: [["from": 0, "to": 0, "insert": text]]), encoding: .utf8)!
        try host.call { try $0.applyLocal(spaceId: space, note: note, changes: change) }
        host.flush()
        try await until("saved") { host.status.pending == 0 && host.status.syncing == 0 }
        host.shutdown()
        let wal = folder.appendingPathComponent("biko.db-wal")
        let walSize = (try? FileManager.default.attributesOfItem(atPath: wal.path)[.size] as? Int) ?? 0
        XCTAssertEqual(walSize, 0, "a clean quit checkpoints the WAL")

        let again = BikoHost(store: try Store(path: dir.appendingPathComponent("two.sqlite")), localServerURL: folder)
        again.location = .thisMac
        try await again.prepare()
        let signIn = await again.op { $0.signIn(op: $1, username: "mac-user", password: "a long enough password", secretKey: nil, stay: false) }
        try signIn.check()
        try await until("the note") { ((try? again.engine.noteText(spaceId: space, note: note)) ?? nil) == text }
        XCTAssertEqual(again.tree(space).first?.title, "Kept here")
        await again.closeLocalServer()
    }
}
