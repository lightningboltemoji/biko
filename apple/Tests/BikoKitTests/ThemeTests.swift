import Foundation
import XCTest
@testable import BikoKit

/// Themes must match the web's (spec/themes.md): the same presets, the same
/// codes, and the same colours mixed from them.
final class ThemeTests: XCTestCase {
    struct Fixture: Decodable {
        struct Preset: Decodable {
            let id: String
            let name: String
            let colors: [String]
            let code: String
            let dark: Bool
            let tokens: [String: String]
            let people: [String]
        }

        struct Code: Decodable {
            let colors: [String]
            let code: String
        }

        let presets: [Preset]
        let codes: [Code]
    }

    private func fixture() throws -> Fixture {
        let url = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
            .appendingPathComponent("spec/fixtures/themes.json")
        return try JSONDecoder().decode(Fixture.self, from: Data(contentsOf: url))
    }

    private func seeds(_ list: [String]) -> ThemeSeeds {
        ThemeSeeds(list.compactMap(Themes.parseHex))!
    }

    func testPresetsMatchTheWeb() throws {
        let f = try fixture()
        XCTAssertEqual(Themes.presets.map(\.id), f.presets.map(\.id))
        XCTAssertEqual(Themes.presets.map(\.name), f.presets.map(\.name))
        for (p, want) in zip(Themes.presets, f.presets) {
            XCTAssertEqual(p.seeds, seeds(want.colors), p.id)
            XCTAssertEqual(Themes.code(p.seeds), want.code, p.id)
            XCTAssertEqual(Themes.isDark(p.seeds), want.dark, p.id)
            XCTAssertEqual(Themes.warnings(p.seeds), [], p.id)
        }
    }

    func testMixesMatchTheWeb() throws {
        for want in try fixture().presets {
            let t = ThemeTokens(seeds(want.colors))
            for (name, hex) in want.tokens {
                XCTAssertEqual(Themes.hex(t[name].rounded), hex, "\(want.id) \(name)")
            }
            XCTAssertEqual(t.people.map { Themes.hex($0.rounded) }, want.people, want.id)
        }
    }

    /// The original palette, which the mixes were fitted to, comes back from
    /// its six colours.
    func testMixesGiveTheOriginalPalette() {
        let t = ThemeTokens(ThemeSeeds(page: 0x0F1012, ink: 0xECEDEE, muted: 0x8B9099, accent: 0xF5B544, ok: 0x3DD68C, danger: 0xFF7B72))
        let original: [String: UInt32] = [
            "pop": 0x161719, "raise": 0x18191C, "press": 0x1C1D20, "menu": 0x1E1F22, "sel": 0x222428,
            "chrome": 0x1F2023, "rule": 0x26282C, "ctl": 0x2A2C30, "head": 0xF2F3F4, "body": 0xC5C8CE,
            "ink2": 0xB4B7BD, "faint": 0x7D828B, "sep": 0x4A4D53, "hover": 0x1E2023, "ctl-hover": 0x3A3C41,
        ]
        for (name, want) in original {
            let got = t[name].rounded
            for shift in [16, 8, 0] as [UInt32] {
                let a = Int(got >> shift & 0xFF), b = Int(want >> shift & 0xFF)
                XCTAssertLessThanOrEqual(abs(a - b), 1, name)
            }
        }
    }

    func testCodesMatchTheWeb() throws {
        for v in try fixture().codes {
            let s = seeds(v.colors)
            XCTAssertEqual(Themes.code(s), v.code)
            XCTAssertEqual(Themes.parse(v.code), s)
            XCTAssertEqual(Themes.parse("  here: \(v.code).\n"), s)
        }
    }

    func testCodesReadBack() {
        var x: UInt32 = 7
        for _ in 0 ..< 200 {
            let list = (0 ..< 6).map { _ in
                x = x &* 1_103_515_245 &+ 12345
                return x >> 8
            }
            let s = ThemeSeeds(list)!
            let code = Themes.code(s)
            XCTAssertEqual(code.count, 25)
            XCTAssertTrue(code.allSatisfy { $0.isLetter || $0.isNumber })
            XCTAssertEqual(Themes.parse(code), s)
        }
    }

    func testCodesRefuseATypo() {
        let code = Array(Themes.code(Themes.defaultPreset.seeds))
        var tried = 0, caught = 0
        for i in code.indices {
            for c in "0aZ" where code[i] != c {
                var typo = code
                typo[i] = c
                tried += 1
                if Themes.parse(String(typo)) == nil { caught += 1 }
            }
        }
        XCTAssertGreaterThan(Double(caught) / Double(tried), 0.9)
    }

    func testHexLists() {
        let want = ThemeSeeds(page: 0x0F1012, ink: 0xECEDEE, muted: 0x8B9099, accent: 0xF5B544, ok: 0x3DD68C, danger: 0xFF7B72)
        XCTAssertEqual(Themes.parse("#0F1012,#ECEDEE,#8B9099,#F5B544,#3DD68C,#FF7B72"), want)
        XCTAssertEqual(Themes.parse("0f1012 ecedee\n8b9099, f5b544; 3dd68c ff7b72 #123456"), want)
        XCTAssertNil(Themes.parse("#0F1012,#ECEDEE,#8B9099,#F5B544,#3DD68C"))
        XCTAssertEqual(Themes.parseHex("#abc"), 0xAABBCC)
        XCTAssertNil(Themes.parseHex("orange"))
    }

    func testWarnings() {
        // Console's colours, a dark page, as the web's test uses.
        var s = ThemeSeeds(page: 0x0F1012, ink: 0xECEDEE, muted: 0x8B9099, accent: 0xF5B544, ok: 0x3DD68C, danger: 0xFF7B72)
        s.muted = 0x3A3C41
        s.accent = 0x202020
        XCTAssertEqual(Themes.warnings(s).map(\.seed), [2, 3])
    }
}
