// Draws the application icon: a task list reduced to three beads on a thread
// (done, in progress, to do). Usage: swift icon.swift <out.iconset>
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
    NSGradient(
        starting: NSColor(srgbRed: 0.05, green: 0.05, blue: 0.07, alpha: 1),
        ending: NSColor(srgbRed: 0.13, green: 0.14, blue: 0.17, alpha: 1))!
        .draw(in: plate, angle: 90)

    let thread = NSBezierPath()
    thread.move(to: NSPoint(x: 512 * s, y: 292 * s))
    thread.line(to: NSPoint(x: 512 * s, y: 732 * s))
    thread.lineWidth = 22 * s
    NSColor(white: 1, alpha: 0.22).setStroke()
    thread.stroke()

    func circle(_ y: CGFloat, _ radius: CGFloat) -> NSBezierPath {
        NSBezierPath(ovalIn: NSRect(
            x: (512 - radius) * s, y: (y - radius) * s,
            width: 2 * radius * s, height: 2 * radius * s))
    }
    let plateColor = NSColor(srgbRed: 0.09, green: 0.10, blue: 0.12, alpha: 1)

    // Done: solid.
    NSColor(srgbRed: 0.20, green: 0.84, blue: 0.47, alpha: 1).setFill()
    circle(732, 92).fill()

    // In progress: half filled.
    let blue = NSColor(srgbRed: 0.25, green: 0.58, blue: 1.0, alpha: 1)
    plateColor.setFill()
    circle(512, 92).fill()
    let half = NSBezierPath()
    half.appendArc(
        withCenter: NSPoint(x: 512 * s, y: 512 * s), radius: 92 * s,
        startAngle: 90, endAngle: 270)
    half.close()
    blue.setFill()
    half.fill()
    let outline = circle(512, 78)
    outline.lineWidth = 28 * s
    blue.setStroke()
    outline.stroke()

    // To do: a ring.
    plateColor.setFill()
    circle(292, 92).fill()
    let ring = circle(292, 78)
    ring.lineWidth = 28 * s
    NSColor(white: 1, alpha: 0.9).setStroke()
    ring.stroke()

    return rep.representation(using: .png, properties: [:])!
}

for size in [16, 32, 128, 256, 512] {
    try render(size).write(to: URL(fileURLWithPath: "\(out)/icon_\(size)x\(size).png"))
    try render(size * 2).write(to: URL(fileURLWithPath: "\(out)/icon_\(size)x\(size)@2x.png"))
}
