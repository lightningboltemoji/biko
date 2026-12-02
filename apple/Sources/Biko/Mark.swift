// bikō's mark: ※ (kome-jirushi, the mark Japanese text puts before a note) on
// a vermilion seal. scripts/make-icon.py draws the app icon and the web favicon
// from the same geometry, there on a 1024 grid, here as fractions of the disc.

import BikoKit
import SwiftUI

struct Mark: View {
    /// One colour: the ※ cut out of the disc, in the foreground style.
    var mono = false

    var body: some View {
        if mono {
            MarkShape(part: .cutout)
        } else {
            ZStack {
                MarkShape(part: .disc).fill(Color(nsColor: Console.hex(0xD43D27)))
                MarkShape(part: .cross).fill(Color(nsColor: Console.hex(0xF4EEE3)))
                MarkShape(part: .dots).fill(Color.accent)
            }
        }
    }
}

private struct MarkShape: Shape {
    enum Part { case disc, cross, dots, cutout }
    let part: Part

    // Fractions of the disc's diameter (make-icon.py: 145, 46, 37 and 116 of 600).
    private static let arm = 145.0 / 600     // half the cross's span
    private static let line = 46.0 / 600     // the cross's stroke
    private static let dotR = 37.0 / 600     // a dot's radius
    private static let dotD = 116.0 / 600    // dot centres from the middle

    func path(in rect: CGRect) -> Path {
        let d = min(rect.width, rect.height)
        let c = CGPoint(x: rect.midX, y: rect.midY)
        let disc = Path(ellipseIn: CGRect(x: c.x - d / 2, y: c.y - d / 2, width: d, height: d))
        let a = d * Self.arm
        let stroke = StrokeStyle(lineWidth: d * Self.line, lineCap: .round)
        let falling = Path { p in
            p.move(to: CGPoint(x: c.x - a, y: c.y - a))
            p.addLine(to: CGPoint(x: c.x + a, y: c.y + a))
        }
        let rising = Path { p in
            p.move(to: CGPoint(x: c.x + a, y: c.y - a))
            p.addLine(to: CGPoint(x: c.x - a, y: c.y + a))
        }
        let cross = falling.strokedPath(stroke).union(rising.strokedPath(stroke))
        let r = d * Self.dotR, o = d * Self.dotD
        let dots = Path { p in
            for (dx, dy) in [(0.0, -o), (o, 0.0), (0.0, o), (-o, 0.0)] {
                p.addEllipse(in: CGRect(x: c.x + dx - r, y: c.y + dy - r, width: 2 * r, height: 2 * r))
            }
        }
        switch part {
        case .disc: return disc
        case .cross: return cross
        case .dots: return dots
        case .cutout: return disc.subtracting(cross).subtracting(dots)
        }
    }
}
