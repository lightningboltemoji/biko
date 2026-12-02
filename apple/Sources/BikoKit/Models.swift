// Swift mirrors of the values biko-core's engine exchanges as JSON. They
// match the serde types in biko-core (externally tagged enums).

import Foundation

public struct TextChange: Codable, Equatable, Sendable {
    public var from: Int
    public var to: Int
    public var insert: String
    public init(from: Int, to: Int, insert: String) {
        self.from = from
        self.to = to
        self.insert = insert
    }
}

public struct Edit: Codable, Equatable, Sendable {
    public var changes: [TextChange]
    public var anchor: Int
    public var head: Int
}

public enum Role: String, Codable, Sendable {
    case owner, editor, viewer
}

public struct SpaceSummary: Codable, Identifiable, Equatable, Sendable {
    public var id: String
    public var name: String
    public var role: Role
    public var shared: Bool
    public var rollback: Bool
    public var ready: Bool
}

public struct TreeItem: Codable, Identifiable, Equatable, Sendable {
    public var id: String
    public var parent: String?
    public var depth: Int
    public var kind: String
    public var title: String
    public var name: String
    public var note: String?
    public var has_children: Bool
    public var created_at: Int64
    public var updated_at: Int64
    public var trashed_at: Int64?
    /// A note's last change (its log's newest entry); a folder's update time.
    public var changed_at: Int64 = 0
    public var changed_by: String?
    public var changed_by_name: String?
    public var changed_by_me: Bool = false
    /// Someone else changed it since this account last looked.
    public var unread: Bool = false
    public var isFolder: Bool { kind == "folder" }
}

public struct NoteInfo: Codable, Equatable, Sendable {
    public var space: String
    public var note: String
    public var node: String
    public var title: String
    public var path: [String]
    public var trashed: Bool
    public var can_write: Bool
}

public struct SyncStatus: Codable, Equatable, Sendable {
    public var online = false
    public var pending = 0
    public var syncing = 0
    public init() {}
}

public struct SearchHit: Codable, Identifiable, Equatable, Sendable {
    public var note: String
    public var node: String
    public var title: String
    public var path: [String]
    public var snippet: String
    public var highlights: [[Int]]
    public var score: Int64
    public var id: String { node }
}

public struct HistorySession: Codable, Identifiable, Equatable, Sendable {
    public var seq: UInt64
    public var first_seq: UInt64
    public var start: Int64
    public var end: Int64
    public var author: String
    public var author_name: String
    public var entries: Int
    /// A named version; the name always marks the session's last entry.
    public var name: String?
    /// Lines added and removed, blank lines aside.
    public var added: Int = 0
    public var removed: Int = 0
    /// Every entry carries the author's signature (spec/envelope.md §8.6).
    public var verified: Bool
    public var id: UInt64 { seq }
}

public struct DiffSpan: Codable, Equatable, Sendable {
    public var kind: String
    public var text: String
}

public struct SectionChange: Codable, Equatable, Hashable, Sendable {
    public var kind: String
    public var number: String
    public var title: String
    public var slug: String
    public var added: Int
    public var removed: Int
}

public struct VersionPreview: Codable, Equatable, Sendable {
    public var text: String
    public var spans: [DiffSpan]
    public var sections: [SectionChange] = []
}

/// A heading in a note's outline, numbered by biko-core (1, 2, 2.1…).
public struct OutlineItem: Codable, Equatable, Identifiable, Sendable {
    public var level: Int
    public var number: String
    public var title: String
    public var slug: String
    /// UTF-16 offset of the heading line.
    public var from: Int
    public var line: Int
    public var id: Int { from }
}

public struct NoteStats: Codable, Equatable, Sendable {
    public var note: String
    public var words: Int
    public var preview: String
}

public struct LineAuthor: Codable, Equatable, Sendable {
    public var account: String?
    public var name: String?
    public var me: Bool
    public var at: Int64
}

public struct Template: Codable, Equatable, Identifiable, Sendable {
    public var id: String
    public var name: String
    public var body: String
}

/// How a folder lists what's in it; folders always come first.
public enum FolderSort: String, Codable, CaseIterable, Identifiable, Sendable {
    case manual, name_asc, name_desc, created_desc, created_asc, changed_desc
    public var id: String { rawValue }

    /// As a menu names it.
    public var label: String {
        switch self {
        case .manual: "Manual"
        case .name_asc: "Name, A to Z"
        case .name_desc: "Name, Z to A"
        case .created_desc: "Newest first"
        case .created_asc: "Oldest first"
        case .changed_desc: "Recently changed"
        }
    }

    /// As a column's header shows it.
    public var short: String {
        switch self {
        case .manual: "Manual"
        case .name_asc: "Name A–Z"
        case .name_desc: "Name Z–A"
        case .created_desc: "Newest"
        case .created_asc: "Oldest"
        case .changed_desc: "Changed"
        }
    }
}

/// A folder's (or workspace's) new-note template, placeholders unexpanded.
public struct NoteTemplate: Codable, Equatable, Sendable {
    public var title: String
    public var body: String
    public init(title: String, body: String) {
        self.title = title
        self.body = body
    }

    public var isBlank: Bool {
        title.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty && body.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
    }
}

/// What a folder sets itself; nil is "as the folder above".
public struct OwnFolderSettings: Codable, Equatable, Sendable {
    public var sort: FolderSort?
    public var template: NoteTemplate?
}

/// A folder's (or the workspace's top level's) settings, as biko-core reads
/// them: its own, and what applies and from where ("own", "folder",
/// "workspace" or "default").
public struct FolderSettings: Codable, Equatable, Sendable {
    public var own: OwnFolderSettings
    public var sort: FolderSort
    public var sort_source: String
    public var sort_from: String?
    public var template: NoteTemplate?
    public var template_source: String
    public var template_from: String?
}

/// Something to type in a template, and what it makes right now.
public struct TemplateSample: Codable, Equatable, Identifiable, Sendable {
    public var text: String
    public var example: String
    public var id: String { text }
}

/// A placeholder, as its button explains it; `{cursor}` makes nothing.
public struct TemplatePlaceholder: Codable, Equatable, Identifiable, Sendable {
    public var text: String
    public var meaning: String
    public var example: String
    public var id: String { text }
}

/// The date tokens for one thing: the month's, say.
public struct TokenGroup: Codable, Equatable, Identifiable, Sendable {
    public var meaning: String
    public var tokens: [TemplateSample]
    public var id: String { meaning }
}

/// What a template editor explains, from biko-core so both apps say the same:
/// the placeholders offered as buttons, tokens together as examples, and every
/// date token by what it stands for.
public struct TemplateGuide: Codable, Equatable, Sendable {
    public var placeholders: [TemplatePlaceholder]
    public var formats: [TemplateSample]
    public var tokens: [TokenGroup]
}

/// A new note's text from a template, and where its caret starts (UTF-16).
public struct NewNoteText: Codable, Equatable, Sendable {
    public var text: String
    public var cursor: Int
    public init(text: String, cursor: Int) {
        self.text = text
        self.cursor = cursor
    }
}

public struct Device: Codable, Identifiable, Equatable, Sendable {
    public var id: String
    public var label: String
    public var created_at: Int64
    public var last_seen_at: Int64
    public var current: Bool
}

public struct Usage: Codable, Equatable, Sendable {
    public var used_bytes: UInt64
    public var quota_bytes: UInt64?
}

public struct Member: Codable, Identifiable, Equatable, Sendable {
    public var account_id: String
    public var username: String
    public var role: Role
    public var is_me: Bool
    public var safety_code: String
    public var verified: Bool
    public var key_changed: Bool
    public var id: String { account_id }
}

public struct SafetyCheck: Codable, Equatable, Sendable {
    public var account_id: String
    public var username: String
    public var safety_code: String
    public var known: Bool
    public var key_changed: Bool
}

public struct AttachmentInfo: Codable, Equatable, Sendable {
    public var id: String
    public var name: String
    public var mime: String
    public var size: UInt64
    public var image: [UInt32]?
    public var uploading: Bool
}

public struct PresenceInfo: Codable, Equatable, Sendable {
    public var space: String
    public var note: String
    public var account: String
    public var name: String
    public var selection: [Int]?
}

/// A construct in a note (spec/markdown.md §5). Offsets are UTF-16.
public struct Span: Codable, Equatable, Sendable {
    public var kind: String
    public var from: Int
    public var to: Int
    public var marks: [[Int]]
    public var level: Int?
    public var url: String?
    public var checked: Bool?
    public var lang: String?
}

// ---------------------------------------------------------------- results and events

private func reencode(_ v: Any) -> Data {
    (try? JSONSerialization.data(withJSONObject: v, options: [.fragmentsAllowed])) ?? Data()
}

/// The result of an operation: OK, an error, or a tagged JSON value.
public enum OpResult: Sendable {
    case ok
    case error(code: String, message: String)
    case value(tag: String, json: Data)
    case bytes(Data)

    init(any: Any) {
        if let s = any as? String, s == "Ok" {
            self = .ok
        } else if let d = any as? [String: Any], let (tag, payload) = d.first {
            if tag == "Error", let e = payload as? [String: Any] {
                self = .error(code: e["code"] as? String ?? "error", message: e["message"] as? String ?? "Something went wrong.")
            } else {
                self = .value(tag: tag, json: reencode(payload))
            }
        } else {
            self = .error(code: "decode", message: "Unexpected result.")
        }
    }

    /// The payload, decoded; throws the operation's error if it failed.
    public func get<T: Decodable>(_ type: T.Type = T.self) throws -> T {
        switch self {
        case .value(_, let json): return try JSONDecoder().decode(T.self, from: json)
        case .error(let code, let message): throw BikoError(code: code, message: message)
        case .bytes(let d):
            if let v = d as? T { return v }
            throw BikoError(code: "decode", message: "Unexpected bytes.")
        case .ok: throw BikoError(code: "decode", message: "No value.")
        }
    }

    public func check() throws {
        if case .error(let code, let message) = self { throw BikoError(code: code, message: message) }
    }
}

public struct BikoError: Error, LocalizedError, Sendable {
    public var code: String
    public var message: String
    public init(code: String, message: String) {
        self.code = code
        self.message = message
    }
    public var errorDescription: String? { message }
}

public enum AuthState: Equatable, Sendable {
    case signedOut(username: String?)
    case unlocking
    case unlocked(accountId: String, username: String)
}

public enum EngineEvent: Sendable {
    case auth(AuthState)
    case persistSession(accountId: String, username: String, token: String, accountKey: Data)
    case forgetSession
    case opDone(op: UInt32, result: OpResult)
    case spacesChanged
    case treeChanged(space: String)
    case noteChanged(space: String, note: String, batches: [[TextChange]])
    case status(SyncStatus)
    case banner(kind: String, space: String?, active: Bool)
    case presence(PresenceInfo)
    case uploadState(space: String, attachment: String, done: Bool, error: String?)

    public static func parse(_ json: String) -> EngineEvent? {
        guard let obj = try? JSONSerialization.jsonObject(with: Data(json.utf8), options: [.fragmentsAllowed]) else { return nil }
        if let s = obj as? String {
            switch s {
            case "SpacesChanged": return .spacesChanged
            case "ForgetSession": return .forgetSession
            default: return nil
            }
        }
        guard let d = obj as? [String: Any], let (tag, payload) = d.first else { return nil }
        let p = payload as? [String: Any] ?? [:]
        let dec = JSONDecoder()
        switch tag {
        case "Auth":
            if let s = payload as? String, s == "Unlocking" { return .auth(.unlocking) }
            if let u = p["Unlocked"] as? [String: Any] {
                return .auth(.unlocked(accountId: u["account_id"] as? String ?? "", username: u["username"] as? String ?? ""))
            }
            if let o = p["SignedOut"] as? [String: Any] { return .auth(.signedOut(username: o["username"] as? String)) }
            return nil
        case "PersistSession":
            let key = (p["account_key"] as? [NSNumber])?.map { $0.uint8Value } ?? []
            return .persistSession(
                accountId: p["account_id"] as? String ?? "",
                username: p["username"] as? String ?? "",
                token: p["token"] as? String ?? "",
                accountKey: Data(key)
            )
        case "OpDone":
            guard let op = (p["op"] as? NSNumber)?.uint32Value else { return nil }
            return .opDone(op: op, result: OpResult(any: p["result"] as Any))
        case "TreeChanged":
            return .treeChanged(space: p["space"] as? String ?? "")
        case "NoteChanged":
            let batches = (try? dec.decode([[TextChange]].self, from: reencode(p["batches"] ?? []))) ?? []
            return .noteChanged(space: p["space"] as? String ?? "", note: p["note"] as? String ?? "", batches: batches)
        case "Status":
            return (try? dec.decode(SyncStatus.self, from: reencode(payload))).map { .status($0) }
        case "Banner":
            return .banner(kind: p["kind"] as? String ?? "", space: p["space"] as? String, active: p["active"] as? Bool ?? false)
        case "Presence":
            return (try? dec.decode(PresenceInfo.self, from: reencode(payload))).map { .presence($0) }
        case "UploadState":
            return .uploadState(
                space: p["space"] as? String ?? "",
                attachment: p["attachment"] as? String ?? "",
                done: p["done"] as? Bool ?? false,
                error: p["error"] as? String
            )
        default:
            return nil
        }
    }
}

public func decodeJSON<T: Decodable>(_ type: T.Type, _ json: String) -> T? {
    try? JSONDecoder().decode(T.self, from: Data(json.utf8))
}
