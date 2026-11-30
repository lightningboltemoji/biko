// The engine's on-device records, in SQLite through GRDB (PLAN §4.2). Every
// value is already sealed by biko-core; this is a plain key-value table.

import Foundation
import GRDB

public final class Store: @unchecked Sendable {
    private let db: DatabaseQueue

    public init(path: URL) throws {
        try FileManager.default.createDirectory(at: path.deletingLastPathComponent(), withIntermediateDirectories: true)
        var config = Configuration()
        config.journalMode = .wal
        db = try DatabaseQueue(path: path.path, configuration: config)
        try db.write { d in
            try d.execute(sql: "create table if not exists kv (key text primary key, value blob not null) without rowid")
        }
    }

    /// The default location: ~/Library/Application Support/Biko/cache.sqlite
    public static func defaultURL() -> URL {
        let base = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
        return base.appendingPathComponent("Biko", isDirectory: true).appendingPathComponent("cache.sqlite")
    }

    public enum Write: Sendable {
        case put(String, Data)
        case remove(String)
        case removePrefix(String)
    }

    /// Applies writes in order, in one transaction.
    public func apply(_ writes: [Write]) throws {
        guard !writes.isEmpty else { return }
        try db.write { d in
            for w in writes {
                switch w {
                case .put(let k, let v):
                    try d.execute(sql: "insert or replace into kv (key, value) values (?, ?)", arguments: [k, v])
                case .remove(let k):
                    try d.execute(sql: "delete from kv where key = ?", arguments: [k])
                case .removePrefix(let p):
                    try d.execute(sql: "delete from kv where key >= ? and key < ?", arguments: [p, p + "\u{FFFF}"])
                }
            }
        }
    }

    public func get(_ key: String) throws -> Data? {
        try db.read { d in try Data.fetchOne(d, sql: "select value from kv where key = ?", arguments: [key]) }
    }

    public func all(prefix: String) throws -> [(String, Data)] {
        try db.read { d in
            try Row.fetchAll(d, sql: "select key, value from kv where key >= ? and key < ?", arguments: [prefix, prefix + "\u{FFFF}"])
                .map { ($0["key"], $0["value"]) }
        }
    }
}
