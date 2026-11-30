// Console's type and ink (docs/decisions/biko.md §2.1): dark, one amber
// accent, Inter for the interface and the note, IBM Plex Mono for labels, the
// raw view and code. Both families ship in the app bundle
// (Contents/Resources/Fonts) and are registered for the process at launch.

import AppKit
import BikoCore
import CoreText

public enum Console {
    // ------------------------------------------------------------ ink

    public static func hex(_ v: UInt32, _ alpha: CGFloat = 1) -> NSColor {
        NSColor(srgbRed: CGFloat((v >> 16) & 0xff) / 255, green: CGFloat((v >> 8) & 0xff) / 255, blue: CGFloat(v & 0xff) / 255, alpha: alpha)
    }

    /// Grounds, back to front.
    public static let page = hex(0x0F1012)
    public static let pop = hex(0x161719)
    public static let raise = hex(0x18191C)
    public static let press = hex(0x1C1D20)
    public static let menu = hex(0x1E1F22)
    public static let selected = hex(0x222428)
    /// Lines: the chrome's hairlines, rules, control borders.
    public static let chrome = hex(0x1F2023)
    public static let rule = hex(0x26282C)
    public static let control = hex(0x2A2C30)

    /// Ink, brightest first.
    public static let head = hex(0xF2F3F4)
    public static let ink = hex(0xECEDEE)
    public static let bodyInk = hex(0xC5C8CE)
    public static let ink2 = hex(0xB4B7BD)
    public static let muted = hex(0x8B9099)
    /// Markdown markers and line numbers: only ever on the page or a popover.
    public static let faint = hex(0x7D828B)
    public static let separator = hex(0x4A4D53)

    /// The one accent: the caret, focus, the active view, checked tasks,
    /// heading markers in the raw view, pins, primary buttons.
    public static let accent = hex(0xF5B544)
    public static let accentTint = hex(0xF5B544, 0.12)
    public static let ok = hex(0x3DD68C)
    public static let danger = hex(0xFF7B72)

    /// People, in the order biko-core indexes them (`personColor`). You are
    /// always the accent.
    public static let people: [NSColor] = [0x7C9CFF, 0xFF7A9A, 0x4FD1B5, 0xC792EA, 0xF78C6C, 0xC3E88D, 0x89DDFF].map { hex($0) }

    /// The colour an account wears, the same on every device.
    public static func color(for account: String, me: String? = nil) -> NSColor {
        if let me, account == me { return accent }
        return people[Int(personColor(accountId: account)) % people.count]
    }

    // ------------------------------------------------------------ fonts

    private static let files = [
        "InterVariable.ttf", "InterVariable-Italic.ttf",
        "IBMPlexMono-Regular.ttf", "IBMPlexMono-Medium.ttf", "IBMPlexMono-SemiBold.ttf",
    ]

    /// Registers the bundled fonts for this process. Safe to call more than once.
    public static func registerFonts(in folder: URL? = nil) {
        guard NSFont(name: "InterVariable", size: 12) == nil else { return }
        let dir = folder ?? Bundle.main.resourceURL?.appendingPathComponent("Fonts", isDirectory: true)
        guard let dir else { return }
        for name in files {
            CTFontManagerRegisterFontsForURL(dir.appendingPathComponent(name) as CFURL, .process, nil)
        }
    }

    public static var hasInter: Bool { NSFont(name: "InterVariable", size: 12) != nil }

    private static let wght = 0x7767_6874
    private static let opsz = 0x6F70_737A
    private static let variation = NSFontDescriptor.AttributeName(rawValue: kCTFontVariationAttribute as String)

    /// Inter at a weight from 100 to 900, its optical size following the point
    /// size. Falls back to the system font when Inter isn't registered.
    public static func sans(_ size: CGFloat, weight: CGFloat = 400, italic: Bool = false) -> NSFont {
        let name = italic ? "InterVariableItalic" : "InterVariable"
        if NSFont(name: name, size: size) != nil {
            let d = NSFontDescriptor(fontAttributes: [
                .name: name,
                variation: [wght: weight, opsz: min(max(size, 14), 32)],
            ])
            if let f = NSFont(descriptor: d, size: size) { return f }
        }
        let w: NSFont.Weight = weight >= 650 ? .bold : weight >= 550 ? .semibold : weight >= 450 ? .medium : .regular
        var d = NSFont.systemFont(ofSize: size, weight: w).fontDescriptor
        if italic { d = d.withSymbolicTraits(.italic) }
        return NSFont(descriptor: d, size: size) ?? .systemFont(ofSize: size)
    }

    /// IBM Plex Mono at 400, 500 or 600; SF Mono when it isn't registered.
    public static func mono(_ size: CGFloat, weight: CGFloat = 400) -> NSFont {
        let name = weight >= 550 ? "IBMPlexMono-SmBld" : weight >= 450 ? "IBMPlexMono-Medm" : "IBMPlexMono"
        return NSFont(name: name, size: size)
            ?? .monospacedSystemFont(ofSize: size, weight: weight >= 550 ? .semibold : weight >= 450 ? .medium : .regular)
    }

    // ------------------------------------------------------------ the note

    /// Body 15 on 25.5 (decisions/biko.md §2.1).
    public static let body: CGFloat = 15
    public static let line: CGFloat = 25.5
    /// H1–H6: size, weight, line and tracking (em).
    public static let headingSizes: [CGFloat] = [0, 30, 18, 15, 15, 15, 15]
    public static let headingWeights: [CGFloat] = [0, 600, 600, 600, 600, 600, 600]
    public static let headingLines: [CGFloat] = [0, 36, 24.5, 22, 22, 22, 22]
    public static let headingTracking: [CGFloat] = [0, -0.025, -0.012, 0, 0, 0, 0]
    /// Space above a heading, as the design sets it.
    public static let headingBefore: [CGFloat] = [0, 0, 22, 10, 6, 6, 6]
    /// The raw view: one mono size on a fixed line.
    public static let rawSize: CGFloat = 13
    public static let rawLine: CGFloat = 23
    /// Code blocks in the rendered view.
    public static let codeSize: CGFloat = 13
    public static let codeLine: CGFloat = 21
    /// The note's column, and the outline beside it.
    public static let column: CGFloat = 680
    public static let outline: CGFloat = 270
    /// Room either side of the column inside the text container, where a
    /// heading's markers hang while they show, so the title never moves:
    /// enough for "###### " at a heading's 15 points.
    public static let hang: CGFloat = 64
    /// A blank line between blocks in the rendered view.
    public static let blankLine: CGFloat = 14

    public static var reduceMotion: Bool { NSWorkspace.shared.accessibilityDisplayShouldReduceMotion }
}
