import AppKit
import BikoCore
import CoreText

public enum Console {
    // ------------------------------------------------------------ ink

    public static func hex(_ v: UInt32, _ alpha: CGFloat = 1) -> NSColor {
        NSColor(srgbRed: CGFloat((v >> 16) & 0xff) / 255, green: CGFloat((v >> 8) & 0xff) / 255, blue: CGFloat(v & 0xff) / 255, alpha: alpha)
    }

    /// A theme colour by its token name, the same names as styles.css.
    public static func token(_ name: String, alpha: Double = 1) -> NSColor {
        Appearance.shared.tokens[name].nsColor(alpha: alpha)
    }

    public static var page: NSColor { token("page") }
    public static var well: NSColor { token("well") }
    public static var wash: NSColor { token("wash") }
    public static var pop: NSColor { token("pop") }
    public static var raise: NSColor { token("raise") }
    public static var track: NSColor { token("track") }
    public static var press: NSColor { token("press") }
    public static var menu: NSColor { token("menu") }
    public static var hover: NSColor { token("hover") }
    public static var selected: NSColor { token("sel") }
    public static var chrome: NSColor { token("chrome") }
    public static var rule: NSColor { token("rule") }
    public static var control: NSColor { token("ctl") }
    public static var menuLine: NSColor { token("menu-line") }
    public static var controlHover: NSColor { token("ctl-hover") }

    public static var head: NSColor { token("head") }
    public static var ink: NSColor { token("ink") }
    public static var bodyInk: NSColor { token("body") }
    public static var ink2: NSColor { token("ink2") }
    public static var muted: NSColor { token("muted") }
    /// Markdown markers and line numbers: only ever on the page or a popover,
    /// where it keeps its contrast.
    public static var faint: NSColor { token("faint") }
    public static var separator: NSColor { token("sep") }

    public static var accent: NSColor { token("accent") }
    public static var accentTint: NSColor { token("accent", alpha: 0.12) }
    public static var accentHover: NSColor { token("accent-hover") }
    public static var ok: NSColor { token("ok") }
    public static var danger: NSColor { token("danger") }

    /// Behind code: `press`, as the `muted` it mixes into the page, laid over
    /// what's there. TextKit draws the selection under a fragment, so an
    /// opaque fill would hide it.
    static var codeFill: NSColor { token("muted", alpha: ThemeTokens.amount("press")) }

    public static var dark: Bool { Appearance.shared.tokens.dark }
    public static var scrim: NSColor { hex(0x050506, dark ? 0.45 : 0.2) }

    /// In the order biko-core's `personColor` indexes them.
    public static var people: [NSColor] { Appearance.shared.tokens.people.map { $0.nsColor() } }

    public static func color(for account: String, me: String? = nil) -> NSColor {
        if let me, account == me { return accent }
        let people = Appearance.shared.tokens.people
        return people[Int(personColor(accountId: account)) % people.count].nsColor()
    }

    // ------------------------------------------------------------ fonts

    private static let files = [
        "InterVariable.ttf", "InterVariable-Italic.ttf",
        "IBMPlexMono-Regular.ttf", "IBMPlexMono-Medium.ttf", "IBMPlexMono-SemiBold.ttf",
    ]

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

    public static func mono(_ size: CGFloat, weight: CGFloat = 400) -> NSFont {
        let name = weight >= 550 ? "IBMPlexMono-SmBld" : weight >= 450 ? "IBMPlexMono-Medm" : "IBMPlexMono"
        return NSFont(name: name, size: size)
            ?? .monospacedSystemFont(ofSize: size, weight: weight >= 550 ? .semibold : weight >= 450 ? .medium : .regular)
    }

    // ------------------------------------------------------------ the note

    public static let body: CGFloat = 15
    public static let line: CGFloat = 25.5
    /// Indexed by heading level; tracking is in em.
    public static let headingSizes: [CGFloat] = [0, 30, 18, 15, 15, 15, 15]
    public static let headingWeights: [CGFloat] = [0, 600, 600, 600, 600, 600, 600]
    public static let headingLines: [CGFloat] = [0, 36, 24.5, 22, 22, 22, 22]
    public static let headingTracking: [CGFloat] = [0, -0.025, -0.012, 0, 0, 0, 0]
    public static let headingBefore: [CGFloat] = [0, 0, 22, 10, 6, 6, 6]
    public static let rawSize: CGFloat = 13
    public static let rawLine: CGFloat = 23
    public static let codeSize: CGFloat = 13
    public static let codeLine: CGFloat = 21
    /// How far a code block's text sits inside its box.
    static let codeInset: CGFloat = 14
    /// How far a code block's box reaches above its first line of code and
    /// below its last: a code line, as its fence lines are, shown or not.
    static let codePadding: CGFloat = codeLine
    /// How far inline code's background reaches past it, either side.
    static let codePad: CGFloat = 4
    /// How far an image that isn't loaded has its box reach past its alt text.
    static let labelPad: CGFloat = 8
    public static let column: CGFloat = 680
    public static let outline: CGFloat = 270
    /// Room either side of the column inside the text container, where a
    /// heading's markers hang while they show, so the title never moves:
    /// enough for "###### " at a heading's 15 points.
    public static let hang: CGFloat = 64
    /// A list marker's column in the rendered view (a bullet, a number or a
    /// checkbox), and how far each level of nesting steps in: the web's
    /// --md-mark.
    public static let listMark: CGFloat = 22

    public static var reduceMotion: Bool { NSWorkspace.shared.accessibilityDisplayShouldReduceMotion }
}
