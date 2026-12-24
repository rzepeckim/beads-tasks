// Draws the application icon: three beads on a string. Usage: swift icon.swift <out.iconset>
import AppKit

let out = CommandLine.arguments[1]
try FileManager.default.createDirectory(atPath: out, withIntermediateDirectories: true)

func render(_ pixels: Int) -> Data {
    let rep = NSBitmapImageRep(
        bitmapDataPlanes: nil, pixelsWide: pixels, pixelsHigh: pixels, bitsPerSample: 8,
        samplesPerPixel: 4, hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB,
        bytesPerRow: 0, bitsPerPixel: 0)!
    NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)
    let s = CGFloat(pixels) / 1024
    let plate = NSBezierPath(
        roundedRect: NSRect(x: 100 * s, y: 100 * s, width: 824 * s, height: 824 * s),
        xRadius: 186 * s, yRadius: 186 * s)
    NSGradient(starting: NSColor(white: 0.16, alpha: 1), ending: NSColor(white: 0.30, alpha: 1))!
        .draw(in: plate, angle: 90)
    let string = NSBezierPath()
    string.move(to: NSPoint(x: 290 * s, y: 290 * s))
    string.line(to: NSPoint(x: 734 * s, y: 734 * s))
    string.lineWidth = 36 * s
    NSColor(white: 1, alpha: 0.45).setStroke()
    string.stroke()
    for (center, color) in [(320, NSColor.systemGreen), (512, NSColor.systemBlue), (704, NSColor.white)] {
        let c = CGFloat(center)
        color.setFill()
        NSBezierPath(ovalIn: NSRect(x: (c - 100) * s, y: (c - 100) * s, width: 200 * s, height: 200 * s)).fill()
    }
    return rep.representation(using: .png, properties: [:])!
}

for size in [16, 32, 128, 256, 512] {
    try render(size).write(to: URL(fileURLWithPath: "\(out)/icon_\(size)x\(size).png"))
    try render(size * 2).write(to: URL(fileURLWithPath: "\(out)/icon_\(size)x\(size)@2x.png"))
}
