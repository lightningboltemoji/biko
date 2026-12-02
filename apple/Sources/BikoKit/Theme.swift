// Themes (spec/themes.md): six colours, from which every other colour is
// mixed the way web/src/styles.css mixes them, so a theme looks the same in
// both apps. The presets, the codes and the mixes are checked against
// spec/fixtures/themes.json, which the web app's tests check too.

import AppKit
import Foundation
import Observation

/// The six colours a theme is made of, each 0xRRGGBB.
public struct ThemeSeeds: Hashable, Sendable {
    public var page: UInt32
    public var ink: UInt32
    public var muted: UInt32
    public var accent: UInt32
    public var ok: UInt32
    public var danger: UInt32

    public init(page: UInt32, ink: UInt32, muted: UInt32, accent: UInt32, ok: UInt32, danger: UInt32) {
        self.page = page
        self.ink = ink
        self.muted = muted
        self.accent = accent
        self.ok = ok
        self.danger = danger
    }

    /// In order: page, ink, muted, accent, ok, danger.
    public init?(_ list: [UInt32]) {
        guard list.count == 6 else { return nil }
        self.init(page: list[0], ink: list[1], muted: list[2], accent: list[3], ok: list[4], danger: list[5])
    }

    public static let keys: [WritableKeyPath<ThemeSeeds, UInt32>] = [\.page, \.ink, \.muted, \.accent, \.ok, \.danger]
    public static let labels = ["Background", "Text", "Secondary text", "Accent", "Success", "Danger"]

    public var list: [UInt32] { Self.keys.map { self[keyPath: $0] } }
}

public struct ThemePreset: Identifiable, Sendable {
    public let id: String
    public let name: String
    public let seeds: ThemeSeeds
}

public enum Themes {
    /// Named for places in Japan, in the order the theme menu shows them: two
    /// rows of five. The first is the default. The same as the web's
    /// (web/src/ui/theme.ts).
    public static let presets: [ThemePreset] = [
        preset("tokyo", "Tokyo", "#0B0B17,#EEEDFB,#8E8BB0,#FF3EA5,#2EE6C5,#FF6A4D"),
        preset("kurashiki", "Kurashiki", "#141D44,#EEEAE0,#8E97BC,#F5A33F,#6ED7A9,#FF7D88"),
        preset("kagoshima", "Kagoshima", "#171413,#F2ECE8,#A0958F,#FF6B2E,#7FD69A,#FF4D8D"),
        preset("okinawa", "Okinawa", "#04222A,#E2F5F3,#7CA5A6,#FF8466,#59E0B5,#FF5E7E"),
        preset("osaka", "Osaka", "#1A0F21,#F6EDF4,#A291A8,#FF9139,#A7E56E,#FF557F"),
        preset("nara", "Nara", "#EEF0E3,#1E2418,#646F57,#8B5A2B,#2F7A3A,#B33A2D"),
        preset("matsuyama", "Matsuyama", "#FFF7EA,#2C1C10,#7B6553,#D25B05,#3B7D2B,#B4264E"),
        preset("arita", "Arita", "#F5F7FB,#111A35,#5C6886,#2142B5,#1A7D4D,#C0352A"),
        preset("uji", "Uji", "#0E140D,#EEF1E3,#939B83,#B8D85C,#5CD3C0,#FF7C61"),
        preset("kamakura", "Kamakura", "#15132C,#ECEAF8,#9592B8,#A3AEFF,#73DDB0,#FF7FA0"),
    ]

    public static var defaultPreset: ThemePreset { presets[0] }

    public static func preset(_ id: String?) -> ThemePreset? {
        presets.first { $0.id == id }
    }

    private static func preset(_ id: String, _ name: String, _ list: String) -> ThemePreset {
        guard let seeds = parse(list) else { fatalError("bad preset \(id)") }
        return ThemePreset(id: id, name: name, seeds: seeds)
    }

    // ------------------------------------------------------------ text

    /// "#RRGGBB".
    public static func hex(_ v: UInt32) -> String {
        String(format: "#%06X", v & 0xFFFFFF)
    }

    /// A colour from "#RRGGBB", "rrggbb" or "#rgb"; nil if it isn't one.
    public static func parseHex(_ text: String) -> UInt32? {
        var h = text.trimmingCharacters(in: .whitespacesAndNewlines)
        if h.hasPrefix("#") { h.removeFirst() }
        guard h.allSatisfy(\.isHexDigit) else { return nil }
        if h.count == 3 { h = h.map { "\($0)\($0)" }.joined() }
        guard h.count == 6 else { return nil }
        return UInt32(h, radix: 16)
    }

    private static let alphabet = Array("0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz")
    private static let codeLength = 25
    /// Six colours are 144 bits and 25 base-62 letters hold 28.9 times as many
    /// values, so a code carries a check from 0 to 27 (spec/themes.md §3).
    private static let checks = 28

    /// A number as 20 base-256 digits, most significant first: room for a code.
    private struct Wide {
        var digits = [UInt8](repeating: 0, count: 20)

        mutating func multiply(by m: Int, adding a: Int) {
            var carry = a
            for i in stride(from: digits.count - 1, through: 0, by: -1) {
                let v = Int(digits[i]) * m + carry
                digits[i] = UInt8(v & 0xFF)
                carry = v >> 8
            }
        }

        /// Divides in place and returns the remainder.
        mutating func divide(by d: Int) -> Int {
            var rest = 0
            for i in digits.indices {
                let v = rest << 8 | Int(digits[i])
                digits[i] = UInt8(v / d)
                rest = v % d
            }
            return rest
        }
    }

    /// FNV-1a over the colours' 18 bytes, reduced to a check.
    private static func check(_ bytes: ArraySlice<UInt8>) -> Int {
        var h: UInt32 = 0x811C_9DC5
        for b in bytes {
            h ^= UInt32(b)
            h = h &* 0x0100_0193
        }
        return Int(h % UInt32(checks))
    }

    /// The theme as 25 letters and digits, to copy and paste.
    public static func code(_ s: ThemeSeeds) -> String {
        var n = Wide()
        for (i, c) in s.list.enumerated() {
            n.digits[2 + i * 3] = UInt8(c >> 16 & 0xFF)
            n.digits[3 + i * 3] = UInt8(c >> 8 & 0xFF)
            n.digits[4 + i * 3] = UInt8(c & 0xFF)
        }
        n.multiply(by: checks, adding: check(n.digits[2...]))
        var out: [Character] = []
        for _ in 0 ..< codeLength { out.append(alphabet[n.divide(by: 62)]) }
        return String(out.reversed())
    }

    private static func fromCode(_ code: Substring) -> ThemeSeeds? {
        var n = Wide()
        for ch in code {
            guard let d = alphabet.firstIndex(of: ch) else { return nil }
            n.multiply(by: 62, adding: d)
        }
        let c = n.divide(by: checks)
        guard n.digits[0] == 0, n.digits[1] == 0, c == check(n.digits[2...]) else { return nil }
        let list = (0 ..< 6).map { (i: Int) -> UInt32 in
            let at = 2 + i * 3
            let r = UInt32(n.digits[at]) << 16
            let g = UInt32(n.digits[at + 1]) << 8
            return r | g | UInt32(n.digits[at + 2])
        }
        return ThemeSeeds(list)
    }

    private static let codePattern = try! NSRegularExpression(pattern: "(?<![0-9A-Za-z])[0-9A-Za-z]{25}(?![0-9A-Za-z])")
    private static let hexPattern = try! NSRegularExpression(pattern: "(?<![0-9a-fA-F])#?[0-9a-fA-F]{6}(?![0-9a-fA-F])")

    /// A theme code anywhere in the text, or else the first six hex colours in
    /// it, in order, with or without "#" and between anything.
    public static func parse(_ text: String) -> ThemeSeeds? {
        let ns = text as NSString
        let all = NSRange(location: 0, length: ns.length)
        for m in codePattern.matches(in: text, range: all) {
            if let s = fromCode(Substring(ns.substring(with: m.range))) { return s }
        }
        let found = hexPattern.matches(in: text, range: all).compactMap { parseHex(ns.substring(with: $0.range)) }
        return found.count >= 6 ? ThemeSeeds(Array(found.prefix(6))) : nil
    }

    // ------------------------------------------------------------ contrast

    /// WCAG relative luminance.
    public static func luminance(_ v: UInt32) -> Double {
        func channel(_ c: UInt32) -> Double {
            let u = Double(c & 0xFF) / 255
            return u <= 0.04045 ? u / 12.92 : pow((u + 0.055) / 1.055, 2.4)
        }
        return 0.2126 * channel(v >> 16) + 0.7152 * channel(v >> 8) + 0.0722 * channel(v)
    }

    /// WCAG contrast ratio, 1 to 21.
    public static func contrast(_ a: UInt32, _ b: UInt32) -> Double {
        let (x, y) = (luminance(a), luminance(b))
        return (max(x, y) + 0.05) / (min(x, y) + 0.05)
    }

    /// A light page with dark ink, or the other way round.
    public static func isDark(_ s: ThemeSeeds) -> Bool {
        luminance(s.page) < luminance(s.ink)
    }

    public struct Warning: Hashable, Sendable {
        /// Which of the six (ThemeSeeds.keys) is too faint.
        public let seed: Int
        public let text: String
    }

    /// Colours too close to the page to read: text needs 4.5:1 (WCAG AA), the
    /// accent and the status colours 3:1.
    public static func warnings(_ s: ThemeSeeds) -> [Warning] {
        let need: [(Int, Double, String)] = [
            (1, 4.5, "Text is hard to read on the background."),
            (2, 4.5, "Secondary text is hard to read on the background."),
            (3, 3, "The accent is hard to see on the background, and so is button text on it."),
            (4, 3, "Success is hard to see on the background."),
            (5, 3, "Danger is hard to see on the background."),
        ]
        let list = s.list
        return need.filter { contrast(list[$0.0], s.page) < $0.1 }.map { Warning(seed: $0.0, text: $0.2) }
    }
}

/// A colour as sRGB channels from 0 to 255, unrounded, as the browser keeps a
/// color-mix() until it draws.
public struct ThemeRGB: Equatable, Sendable {
    public var r: Double
    public var g: Double
    public var b: Double

    public init(_ v: UInt32) {
        r = Double(v >> 16 & 0xFF)
        g = Double(v >> 8 & 0xFF)
        b = Double(v & 0xFF)
    }

    init(r: Double, g: Double, b: Double) {
        self.r = r
        self.g = g
        self.b = b
    }

    /// color-mix(in srgb, self, other t).
    func mixed(_ other: ThemeRGB, _ t: Double) -> ThemeRGB {
        ThemeRGB(r: r * (1 - t) + other.r * t, g: g * (1 - t) + other.g * t, b: b * (1 - t) + other.b * t)
    }

    public var rounded: UInt32 {
        UInt32(r.rounded()) << 16 | UInt32(g.rounded()) << 8 | UInt32(b.rounded())
    }

    public func nsColor(alpha: Double = 1) -> NSColor {
        NSColor(srgbRed: r / 255, green: g / 255, blue: b / 255, alpha: alpha)
    }
}

/// Every colour the interface uses, mixed from a theme's six.
public struct ThemeTokens: Equatable, Sendable {
    public let seeds: ThemeSeeds
    public let dark: Bool
    /// By the names styles.css gives them: the six, and the mixes below.
    public let colors: [String: ThemeRGB]
    /// People, in the order biko-core indexes them.
    public let people: [ThemeRGB]

    /// Each mix: its name, the two it's mixed from, and how far toward the
    /// second (web/src/styles.css, :root). "hi" is white on a dark page and
    /// black on a light one. Fitted to the original Console palette, which
    /// they reproduce to within 1/255.
    static let mixes: [(String, String, String, Double)] = [
        ("well", "page", "muted", 0.0232),
        ("wash", "page", "muted", 0.04),
        ("pop", "page", "muted", 0.0542),
        ("raise", "page", "muted", 0.0724),
        ("track", "page", "muted", 0.0879),
        ("press", "page", "muted", 0.1034),
        ("menu", "page", "muted", 0.1188),
        ("hover", "page", "muted", 0.1241),
        ("chrome", "page", "muted", 0.1266),
        ("sel", "page", "muted", 0.1578),
        ("rule", "page", "muted", 0.1887),
        ("ctl", "page", "muted", 0.2197),
        ("menu-line", "page", "muted", 0.2507),
        ("ctl-hover", "page", "muted", 0.3463),
        ("sep", "page", "muted", 0.4781),
        ("faint", "page", "muted", 0.8916),
        ("ink2", "muted", "ink", 0.4218),
        ("body", "muted", "ink", 0.6067),
        ("head", "ink", "hi", 0.33),
        ("accent-hover", "accent", "hi", 0.15),
    ]

    /// People for each kind of page: on a light one, the same hues darker
    /// (web/src/ui/theme.ts, SPECTRUM).
    static let darkPeople: [UInt32] = [0x7C9CFF, 0xFF7A9A, 0x4FD1B5, 0xC792EA, 0xF78C6C, 0xC3E88D, 0x89DDFF]
    static let lightPeople: [UInt32] = [0x4661BE, 0xB13359, 0x017B67, 0x824FA1, 0xA94627, 0x567516, 0x137392]

    public init(_ s: ThemeSeeds) {
        seeds = s
        dark = Themes.isDark(s)
        var c: [String: ThemeRGB] = [
            "page": ThemeRGB(s.page), "ink": ThemeRGB(s.ink), "muted": ThemeRGB(s.muted),
            "accent": ThemeRGB(s.accent), "ok": ThemeRGB(s.ok), "danger": ThemeRGB(s.danger),
            "hi": ThemeRGB(dark ? 0xFFFFFF : 0x000000),
        ]
        for (name, a, b, t) in Self.mixes {
            if let x = c[a], let y = c[b] { c[name] = x.mixed(y, t) }
        }
        colors = c
        people = (dark ? Self.darkPeople : Self.lightPeople).map(ThemeRGB.init)
    }

    public subscript(_ name: String) -> ThemeRGB {
        guard let c = colors[name] else { fatalError("no colour \(name)") }
        return c
    }
}

/// The theme on screen. Views that read a colour from it redraw when it
/// changes: SwiftUI by observation, AppKit views by `didChange`.
@Observable
public final class Appearance: @unchecked Sendable {
    public static let shared = Appearance()

    public private(set) var tokens = ThemeTokens(Themes.defaultPreset.seeds)

    /// Posted after the colours change; userInfo["animated"] says whether to
    /// ease into them.
    public static let didChange = Notification.Name("BikoAppearanceDidChange")

    /// Paints everything in these colours, without choosing them.
    public func show(_ seeds: ThemeSeeds, animated: Bool = false) {
        guard seeds != tokens.seeds else { return }
        tokens = ThemeTokens(seeds)
        NotificationCenter.default.post(name: Self.didChange, object: self, userInfo: ["animated": animated])
    }
}
