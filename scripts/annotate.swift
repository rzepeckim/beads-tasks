// Turns the raw screenshots into the annotated pictures of the README and site.
// Usage: swift scripts/annotate.swift target/screenshots docs/assets
import AppKit

// Positions are in a picture 2000 points wide and are scaled to the real size.
struct Note {
    let text: String
    let label: CGPoint
    let target: CGPoint
}

let notes: [String: [Note]] = [
    "main": [
        Note(text: "Click a tile or a colour to filter", label: CGPoint(x: 700, y: 246), target: CGPoint(x: 650, y: 200)),
        Note(text: "Path: click to go back", label: CGPoint(x: 1045, y: 246), target: CGPoint(x: 1000, y: 66)),
        Note(text: "New task, bug or sprint", label: CGPoint(x: 1375, y: 246), target: CGPoint(x: 1568, y: 66)),
        Note(text: "Find a task or run an action", label: CGPoint(x: 1770, y: 246), target: CGPoint(x: 1760, y: 66)),
        Note(text: "Running work stays on top", label: CGPoint(x: 1350, y: 489), target: CGPoint(x: 1890, y: 440)),
        Note(text: "Locked until earlier steps are done", label: CGPoint(x: 1340, y: 684), target: CGPoint(x: 1070, y: 642)),
        Note(text: "Sprints and their progress", label: CGPoint(x: 180, y: 640), target: CGPoint(x: 160, y: 545)),
    ],
    "filter": [
        Note(text: "F adds a filter", label: CGPoint(x: 500, y: 612), target: CGPoint(x: 436, y: 260)),
        Note(text: "Click any part to change it", label: CGPoint(x: 900, y: 612), target: CGPoint(x: 642, y: 260)),
        Note(text: "Text, numbers or regular expressions", label: CGPoint(x: 1450, y: 612), target: CGPoint(x: 1010, y: 260)),
    ],
    "detail": [
        Note(text: "Edit any field in place", label: CGPoint(x: 1190, y: 706), target: CGPoint(x: 1500, y: 390)),
        Note(text: "What this task blocks", label: CGPoint(x: 1210, y: 940), target: CGPoint(x: 1500, y: 915)),
        Note(text: "Time between every step", label: CGPoint(x: 1210, y: 1105), target: CGPoint(x: 1505, y: 1105)),
    ],
    "multi": [
        Note(text: "Change all at once", label: CGPoint(x: 1865, y: 161), target: CGPoint(x: 1682, y: 161)),
    ],
    "overview": [
        Note(text: "Running now, in every project", label: CGPoint(x: 1200, y: 222), target: CGPoint(x: 800, y: 246)),
        Note(text: "State and last change of each project", label: CGPoint(x: 880, y: 712), target: CGPoint(x: 1180, y: 630)),
        Note(text: "What was finished and how long it took", label: CGPoint(x: 1370, y: 890), target: CGPoint(x: 1835, y: 800)),
    ],
    "light": [],
    "detail-light": [],
    "sprint": [],
    "activity": [],
]

// The part of each picture worth showing, in the same 2000 point wide space.
let crops: [String: CGRect] = [
    "main": CGRect(x: 0, y: 0, width: 2000, height: 930),
    "light": CGRect(x: 0, y: 0, width: 2000, height: 930),
    "sprint": CGRect(x: 0, y: 0, width: 2000, height: 1125),
    "multi": CGRect(x: 364, y: 0, width: 1636, height: 940),
    "filter": CGRect(x: 364, y: 0, width: 1636, height: 660),
    "detail": CGRect(x: 364, y: 0, width: 1636, height: 1212),
    "detail-light": CGRect(x: 364, y: 0, width: 1636, height: 1212),
    "compose": CGRect(x: 520, y: 40, width: 960, height: 760),
    "new-sprint": CGRect(x: 520, y: 40, width: 960, height: 890),
    "compose-more": CGRect(x: 520, y: 40, width: 960, height: 1170),
    "question": CGRect(x: 600, y: 346, width: 800, height: 520),
]

// Sheets are saved on their own; put them back over their window.
let sheets = ["compose", "compose-more", "new-sprint", "palette", "find", "question"]

// Questions float in the middle of the window. The system draws their glass
// outside the app, so the pictures have none and need a backing.
let questions: Set = ["question"]

// These unfold from the search field of the toolbar. Its top right corner is
// given in window points.
let unfolding: Set = ["palette", "find"]
let corner = CGPoint(x: 1264.5, y: 8)

let arguments = CommandLine.arguments
guard arguments.count == 3 else {
    print("usage: annotate.swift <raw directory> <output directory>")
    exit(2)
}
let source = URL(fileURLWithPath: arguments[1])
let destination = URL(fileURLWithPath: arguments[2])
try FileManager.default.createDirectory(at: destination, withIntermediateDirectories: true)

func load(_ name: String) -> CGImage {
    let url = source.appendingPathComponent(name)
    guard let data = try? Data(contentsOf: url), let rep = NSBitmapImageRep(data: data),
          let image = rep.cgImage
    else {
        print("missing \(url.path)")
        exit(1)
    }
    return image
}

func render(_ name: String, width: Int, height: Int, draw: (CGContext) -> Void) {
    let context = CGContext(
        data: nil, width: width, height: height, bitsPerComponent: 8, bytesPerRow: 0,
        space: CGColorSpace(name: CGColorSpace.sRGB)!,
        bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
    NSGraphicsContext.current = NSGraphicsContext(cgContext: context, flipped: false)
    draw(context)
    var image = context.makeImage()!
    if let crop = crops[name] {
        let scale = CGFloat(width) / 2000
        image = image.cropping(to: crop.applying(CGAffineTransform(scaleX: scale, y: scale)).integral)!
    }
    let rep = NSBitmapImageRep(cgImage: rounded(image))
    try! rep.representation(using: .png, properties: [:])!
        .write(to: destination.appendingPathComponent("\(name).png"))
}

func rounded(_ image: CGImage) -> CGImage {
    let frame = CGRect(x: 0, y: 0, width: image.width, height: image.height)
    let context = CGContext(
        data: nil, width: image.width, height: image.height, bitsPerComponent: 8, bytesPerRow: 0,
        space: CGColorSpace(name: CGColorSpace.sRGB)!,
        bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
    let radius = 13 * pixelsPerPoint
    context.addPath(CGPath(roundedRect: frame, cornerWidth: radius, cornerHeight: radius, transform: nil))
    context.clip()
    context.draw(image, in: frame)
    return context.makeImage()!
}

func annotate(_ note: Note, in context: CGContext, scale: CGFloat, height: CGFloat) {
    func point(_ p: CGPoint) -> CGPoint { CGPoint(x: p.x * scale, y: height - p.y * scale) }
    let accent = NSColor(srgbRed: 1, green: 0.62, blue: 0.04, alpha: 1)
    let attributes: [NSAttributedString.Key: Any] = [
        .font: NSFont.systemFont(ofSize: 22 * scale, weight: .semibold),
        .foregroundColor: NSColor.black,
    ]
    let text = note.text as NSString
    let size = text.size(withAttributes: attributes)
    let centre = point(note.label)
    let pill = CGRect(
        x: centre.x - size.width / 2 - 18 * scale, y: centre.y - size.height / 2 - 10 * scale,
        width: size.width + 36 * scale, height: size.height + 20 * scale)
    let end = point(note.target)

    // A gentle curve from the edge of the label that faces the target.
    let beside = end.x < pill.minX || end.x > pill.maxX
    let start = beside
        ? CGPoint(x: end.x < centre.x ? pill.minX : pill.maxX, y: centre.y)
        : CGPoint(x: centre.x, y: end.y > centre.y ? pill.maxY : pill.minY)
    let control = beside
        ? CGPoint(x: (start.x + end.x) / 2, y: start.y)
        : CGPoint(x: start.x, y: (start.y + end.y) / 2)
    context.setStrokeColor(accent.cgColor)
    context.setLineWidth(3.5 * scale)
    context.setLineCap(.round)
    context.move(to: start)
    context.addQuadCurve(to: end, control: control)
    context.strokePath()

    let angle = atan2(end.y - control.y, end.x - control.x)
    context.setFillColor(accent.cgColor)
    context.move(to: end)
    for side in [-0.45, 0.45] {
        context.addLine(to: CGPoint(
            x: end.x - 18 * scale * cos(angle + side), y: end.y - 18 * scale * sin(angle + side)))
    }
    context.fillPath()

    context.addPath(CGPath(
        roundedRect: pill, cornerWidth: pill.height / 2, cornerHeight: pill.height / 2, transform: nil))
    context.fillPath()
    text.draw(at: CGPoint(x: pill.minX + 18 * scale, y: pill.minY + 10 * scale), withAttributes: attributes)
}

// Sizes below are given in window points.
let pixelsPerPoint: CGFloat = 3

for (name, list) in notes {
    let image = load("\(name).png")
    render(name, width: image.width, height: image.height) { context in
        context.draw(image, in: CGRect(x: 0, y: 0, width: image.width, height: image.height))
        for note in list {
            annotate(note, in: context, scale: CGFloat(image.width) / 2000, height: CGFloat(image.height))
        }
    }
}

for name in sheets {
    let window = load("\(name).png")
    let sheet = load("\(name).sheet.png")
    render(name, width: window.width, height: window.height) { context in
        context.draw(window, in: CGRect(x: 0, y: 0, width: window.width, height: window.height))
        let unfolds = unfolding.contains(name)
        let top = (unfolds ? corner.y : 52) * pixelsPerPoint
        let fit = min(1, (CGFloat(window.height) - top - 10 * pixelsPerPoint) / CGFloat(sheet.height))
        let width = CGFloat(sheet.width) * fit
        let height = CGFloat(sheet.height) * fit
        let asks = questions.contains(name)
        let frame = CGRect(
            x: unfolds ? corner.x * pixelsPerPoint - width : (CGFloat(window.width) - width) / 2,
            y: asks ? (CGFloat(window.height) - height) / 2 : CGFloat(window.height) - top - height,
            width: width, height: height)
        let radius = (asks ? 26 : 12) * pixelsPerPoint
        let shape = CGPath(roundedRect: frame, cornerWidth: radius, cornerHeight: radius, transform: nil)
        context.saveGState()
        context.setShadow(offset: CGSize(width: 0, height: -12 * pixelsPerPoint), blur: 30 * pixelsPerPoint, color: NSColor.black.cgColor)
        context.addPath(shape)
        let backing = asks ? NSColor(srgbRed: 0.2, green: 0.2, blue: 0.2, alpha: 1) : NSColor.black
        context.setFillColor(backing.cgColor)
        context.fillPath()
        context.restoreGState()
        context.addPath(shape)
        context.clip()
        context.draw(sheet, in: frame)
    }
}
