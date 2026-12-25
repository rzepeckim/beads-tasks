// Draws the pictures shown when a page of the site is shared.
// Usage: swift scripts/share-cards.swift docs/assets, after scripts/screenshots.sh
import AppKit

// The size link previews expect. Text stays readable when shown at a third.
let size = CGSize(width: 1200, height: 630)

struct Card {
    let name: String
    let title: String
    let text: String
    /// A raw screenshot, and how wide it is drawn.
    let picture: String
    let width: CGFloat
    /// Its top left corner on the card; the rest runs off the edge.
    let at: CGPoint
}

let cards = [
    Card(name: "share", title: "Your bd tasks,\nin a Mac window.", text: "Native, fast and free",
         picture: "main.png", width: 1000, at: CGPoint(x: 560, y: 120)),
    Card(name: "share-guide", title: "Documentation", text: "The window, search,\nfilters and shortcuts",
         picture: "palette.sheet.png", width: 760, at: CGPoint(x: 600, y: 120)),
    Card(name: "share-releases", title: "Release notes", text: "What changed\nin each version",
         picture: "overview.png", width: 1000, at: CGPoint(x: 560, y: 120)),
]

guard CommandLine.arguments.count == 2 else {
    print("usage: share-cards.swift <assets directory>")
    exit(2)
}
let assets = URL(fileURLWithPath: CommandLine.arguments[1])
let raw = assets.deletingLastPathComponent().deletingLastPathComponent()
    .appendingPathComponent("target/screenshots")

func image(_ url: URL) -> CGImage {
    guard let data = try? Data(contentsOf: url), let image = NSBitmapImageRep(data: data)?.cgImage else {
        print("missing \(url.path)")
        exit(1)
    }
    return image
}

func color(_ hex: Int, _ alpha: CGFloat = 1) -> NSColor {
    NSColor(srgbRed: CGFloat(hex >> 16 & 255) / 255, green: CGFloat(hex >> 8 & 255) / 255,
            blue: CGFloat(hex & 255) / 255, alpha: alpha)
}

func write(_ text: String, size: CGFloat, weight: NSFont.Weight, color: NSColor, x: CGFloat, top: CGFloat) -> CGFloat {
    let style = NSMutableParagraphStyle()
    style.lineHeightMultiple = 0.98
    let string = NSAttributedString(string: text, attributes: [
        .font: NSFont.systemFont(ofSize: size, weight: weight), .foregroundColor: color,
        .kern: size > 40 ? -size * 0.03 : 0, .paragraphStyle: style,
    ])
    let height = string.size().height
    string.draw(at: CGPoint(x: x, y: 630 - top - height))
    return top + height
}

for card in cards {
    let context = CGContext(
        data: nil, width: Int(size.width), height: Int(size.height), bitsPerComponent: 8, bytesPerRow: 0,
        space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue)!
    context.interpolationQuality = .high
    NSGraphicsContext.current = NSGraphicsContext(cgContext: context, flipped: false)
    context.setFillColor(color(0x0b0e14).cgColor)
    context.fill(CGRect(origin: .zero, size: size))

    let picture = image(raw.appendingPathComponent(card.picture))
    let height = card.width * CGFloat(picture.height) / CGFloat(picture.width)
    let frame = CGRect(x: card.at.x, y: size.height - card.at.y - height, width: card.width, height: height)
    let shape = CGPath(roundedRect: frame, cornerWidth: 14, cornerHeight: 14, transform: nil)
    context.saveGState()
    context.addPath(shape)
    context.clip()
    context.draw(picture, in: frame)
    context.restoreGState()
    context.addPath(shape)
    context.setStrokeColor(color(0x3a4356).cgColor)
    context.setLineWidth(1.5)
    context.strokePath()

    context.draw(image(assets.appendingPathComponent("icon.png")), in: CGRect(x: 64, y: 630 - 64 - 64, width: 64, height: 64))
    _ = write("Beads Tasks", size: 30, weight: .bold, color: color(0xf4f6fa), x: 144, top: 77)
    let lines = card.title.split(separator: "\n").count
    let end = write(card.title, size: 62, weight: .heavy, color: color(0xf4f6fa), x: 64, top: lines > 1 ? 226 : 250)
    _ = write(card.text, size: 30, weight: .regular, color: color(0x9aa4b5), x: 64, top: end + 22)

    let data = NSBitmapImageRep(cgImage: context.makeImage()!)
        .representation(using: .jpeg, properties: [.compressionFactor: 0.9])!
    try! data.write(to: assets.appendingPathComponent("\(card.name).jpg"))
}
