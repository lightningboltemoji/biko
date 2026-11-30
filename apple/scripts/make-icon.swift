// Draws bikō's app icon (the web favicon's mark on the macOS icon grid) and
// writes an .iconset for iconutil:
//
//   swift scripts/make-icon.swift build/AppIcon.iconset
//   iconutil -c icns build/AppIcon.iconset -o Resources/AppIcon.icns
//   cp build/AppIcon.iconset/*.png Resources/Assets.xcassets/AppIcon.appiconset/

import AppKit

let out = URL(fileURLWithPath: CommandLine.arguments.dropFirst().first ?? "build/AppIcon.iconset")
try FileManager.default.createDirectory(at: out, withIntermediateDirectories: true)

func draw(_ px: Int) -> Data {
    let rep = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: px, pixelsHigh: px, bitsPerSample: 8,
                               samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
                               colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
    NSGraphicsContext.saveGraphicsState()
    NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)
    let ctx = NSGraphicsContext.current!.cgContext
    let s = CGFloat(px) / 1024
    ctx.scaleBy(x: s, y: s)
    // Flip so the mark's coordinates read top-down, as in the SVG.
    ctx.translateBy(x: 0, y: 1024)
    ctx.scaleBy(x: 1, y: -1)

    // The body: 824 points on the 1024 grid, with the standard drop shadow.
    let body = CGRect(x: 100, y: 100, width: 824, height: 824)
    let shape = NSBezierPath(roundedRect: body, xRadius: 185, yRadius: 185)
    NSGraphicsContext.saveGraphicsState()
    let shadow = NSShadow()
    shadow.shadowColor = NSColor(white: 0, alpha: 0.3)
    shadow.shadowBlurRadius = 20
    shadow.shadowOffset = NSSize(width: 0, height: -10)
    shadow.set()
    NSColor(white: 0.067, alpha: 1).setFill()
    shape.fill()
    NSGraphicsContext.restoreGraphicsState()
    NSGraphicsContext.saveGraphicsState()
    shape.addClip()
    NSGradient(starting: NSColor(white: 0.2, alpha: 1), ending: NSColor(white: 0.05, alpha: 1))!
        .draw(in: body, angle: 90)
    NSGraphicsContext.restoreGraphicsState()

    // The mark: the favicon's M, from its 32-unit box onto the body.
    let u = 824.0 / 32
    let p = { (x: CGFloat, y: CGFloat) in CGPoint(x: 100 + x * u, y: 100 + y * u) }
    let m = NSBezierPath()
    m.move(to: p(8, 23))
    m.line(to: p(8, 9.5))
    m.line(to: p(16, 17))
    m.line(to: p(24, 9.5))
    m.line(to: p(24, 23))
    m.lineWidth = 2.6 * u
    m.lineCapStyle = .round
    m.lineJoinStyle = .round
    NSColor.white.setStroke()
    m.stroke()

    NSGraphicsContext.restoreGraphicsState()
    return rep.representation(using: .png, properties: [:])!
}

for size in [16, 32, 128, 256, 512] {
    try draw(size).write(to: out.appendingPathComponent("icon_\(size)x\(size).png"))
    try draw(size * 2).write(to: out.appendingPathComponent("icon_\(size)x\(size)@2x.png"))
}
print("wrote \(out.path)")
