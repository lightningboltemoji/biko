// The Mac keeps the session and the account key in the Keychain after the
// first password sign-in, behind Touch ID (PLAN §6.8).
//
// With an app identifier (a provisioned, team-signed build) the item lives in
// the data protection keychain with a `.userPresence` access control, so the
// system itself asks for Touch ID. Without one (ad-hoc and development builds)
// it falls back to the login keychain and asks LocalAuthentication first.

import Foundation
import LocalAuthentication
import Security

public struct KeptSession: Codable, Sendable {
    public var accountId: String
    public var username: String
    public var token: String
    public var accountKey: Data
    public var server: String
}

public enum Keychain {
    static let service = "bikō session"
    static let account = "default"

    public static func save(_ s: KeptSession) {
        guard let data = try? JSONEncoder().encode(s) else { return }
        delete()
        var query: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: account,
            kSecValueData as String: data,
            kSecUseDataProtectionKeychain as String: true,
        ]
        if let ac = SecAccessControlCreateWithFlags(nil, kSecAttrAccessibleWhenUnlockedThisDeviceOnly, .userPresence, nil) {
            query[kSecAttrAccessControl as String] = ac
        }
        if SecItemAdd(query as CFDictionary, nil) == errSecSuccess { return }
        // No app identifier: the login keychain, gated in `load`.
        query.removeValue(forKey: kSecAttrAccessControl as String)
        query.removeValue(forKey: kSecUseDataProtectionKeychain as String)
        query[kSecAttrAccessible as String] = kSecAttrAccessibleWhenUnlocked
        SecItemAdd(query as CFDictionary, nil)
    }

    public static var hasSession: Bool {
        for dp in [true, false] {
            let query: [String: Any] = [
                kSecClass as String: kSecClassGenericPassword,
                kSecAttrService as String: service,
                kSecAttrAccount as String: account,
                kSecUseDataProtectionKeychain as String: dp,
                kSecUseAuthenticationUI as String: kSecUseAuthenticationUISkip,
            ]
            let s = SecItemCopyMatching(query as CFDictionary, nil)
            if s == errSecSuccess || s == errSecInteractionNotAllowed { return true }
        }
        return false
    }

    /// Reads the kept session, asking for Touch ID (or the Mac's password).
    public static func load(reason: String) async -> KeptSession? {
        if let s = read(dataProtection: true, context: nil) { return s }
        // Login-keychain fallback: authenticate the person first.
        let ctx = LAContext()
        #if DEBUG
        if ProcessInfo.processInfo.environment["BIKO_SKIP_USER_PRESENCE"] == "1" {
            return read(dataProtection: false, context: nil)
        }
        #endif
        guard (try? await ctx.evaluatePolicy(.deviceOwnerAuthentication, localizedReason: reason)) == true else {
            return nil
        }
        return read(dataProtection: false, context: ctx)
    }

    private static func read(dataProtection: Bool, context: LAContext?) -> KeptSession? {
        var query: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: account,
            kSecReturnData as String: true,
            kSecUseDataProtectionKeychain as String: dataProtection,
        ]
        if let context { query[kSecUseAuthenticationContext as String] = context }
        var out: CFTypeRef?
        guard SecItemCopyMatching(query as CFDictionary, &out) == errSecSuccess, let data = out as? Data else { return nil }
        return try? JSONDecoder().decode(KeptSession.self, from: data)
    }

    public static func delete() {
        for dp in [true, false] {
            let query: [String: Any] = [
                kSecClass as String: kSecClassGenericPassword,
                kSecAttrService as String: service,
                kSecAttrAccount as String: account,
                kSecUseDataProtectionKeychain as String: dp,
            ]
            SecItemDelete(query as CFDictionary)
        }
    }
}

/// The Secret Key of each account that signs in on this Mac (spec/envelope.md
/// §4.1), so it's typed once per Mac. Kept apart from the session: it stays
/// across locks and goes when the account signs out of this Mac. Showing
/// whether one is kept reads no secret, so it never prompts.
public enum SecretKeys {
    static let service = "bikō Secret Key"

    static func account(_ username: String, _ server: String) -> String {
        "\(username.trimmingCharacters(in: .whitespaces).lowercased())@\(server.trimmingCharacters(in: .whitespaces).lowercased())"
    }

    private static func base(_ username: String, _ server: String, dataProtection: Bool) -> [String: Any] {
        [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: account(username, server),
            kSecUseDataProtectionKeychain as String: dataProtection,
        ]
    }

    public static func save(_ key: String, username: String, server: String) {
        delete(username: username, server: server)
        for dp in [true, false] {
            var q = base(username, server, dataProtection: dp)
            q[kSecValueData as String] = Data(key.utf8)
            q[kSecAttrAccessible as String] = kSecAttrAccessibleWhenUnlocked
            if SecItemAdd(q as CFDictionary, nil) == errSecSuccess { return }
        }
    }

    public static func has(username: String, server: String) -> Bool {
        guard !username.isEmpty else { return false }
        for dp in [true, false] {
            var q = base(username, server, dataProtection: dp)
            q[kSecUseAuthenticationUI as String] = kSecUseAuthenticationUISkip
            let s = SecItemCopyMatching(q as CFDictionary, nil)
            if s == errSecSuccess || s == errSecInteractionNotAllowed { return true }
        }
        return false
    }

    public static func load(username: String, server: String) -> String? {
        for dp in [true, false] {
            var q = base(username, server, dataProtection: dp)
            q[kSecReturnData as String] = true
            var out: CFTypeRef?
            if SecItemCopyMatching(q as CFDictionary, &out) == errSecSuccess, let d = out as? Data {
                return String(data: d, encoding: .utf8)
            }
        }
        return nil
    }

    public static func delete(username: String, server: String) {
        for dp in [true, false] {
            SecItemDelete(base(username, server, dataProtection: dp) as CFDictionary)
        }
    }
}
