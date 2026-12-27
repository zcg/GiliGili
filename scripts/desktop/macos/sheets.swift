import AppKit
import ImageIO

struct Part: Decodable {
    let id, page, file, state, label, dimensions, code, page_code: String
    let crop, rect: [Int]
    var anchor: Int { rect[1] - crop[1] + rect[3] / 2 }
}
struct Sheet: Decodable {
    let title, file, code: String
    let parts: [String]
}
struct Batch: Decodable {
    let components: [Part]
    let sheets: [Sheet]
    let theme, viewport: String
    let scale: Double
    let signed_in: Bool?
    let id: String
}

let root = URL(fileURLWithPath: CommandLine.arguments[1], isDirectory: true)
let batch = try JSONDecoder().decode(Batch.self, from: Data(contentsOf: root.appendingPathComponent("manifest.json")))
let parts = Dictionary(uniqueKeysWithValues: batch.components.map { ($0.id, $0) })
let scale = batch.scale
let dark = batch.theme == "深色"
let ink = NSColor(white: dark ? 0.95 : 0.13, alpha: 1)
let muted = NSColor(white: dark ? 0.70 : 0.38, alpha: 1)

func image(_ path: String) throws -> CGImage {
    let file = root.appendingPathComponent(path)
    guard let source = CGImageSourceCreateWithURL(file as CFURL, nil),
          let image = CGImageSourceCreateImageAtIndex(source, 0, nil) else {
        throw CocoaError(.fileReadCorruptFile, userInfo: [NSFilePathErrorKey: path])
    }
    return image
}

func write(_ image: CGImage, _ path: String) throws {
    let url = root.appendingPathComponent(path)
    try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
    guard let dest = CGImageDestinationCreateWithURL(url as CFURL, "public.png" as CFString, 1, nil) else {
        throw CocoaError(.fileWriteUnknown)
    }
    CGImageDestinationAddImage(dest, image, nil)
    guard CGImageDestinationFinalize(dest) else { throw CocoaError(.fileWriteUnknown) }
}

let incremental = CommandLine.arguments.contains("--missing")
func needsRender(_ path: String) -> Bool {
    !incremental || !FileManager.default.fileExists(atPath: root.appendingPathComponent(path).path)
}

for (page, items) in Dictionary(grouping: batch.components.filter { needsRender($0.file) }, by: { $0.page }) {
    try autoreleasepool {
        let source = try image("pages/\(page).png")
        for part in items {
            let c = part.crop
            let rect = CGRect(x: c[0], y: c[1], width: c[2], height: c[3])
            guard let crop = source.cropping(to: rect), crop.width == c[2], crop.height == c[3] else {
                throw CocoaError(.fileReadCorruptFile, userInfo: [NSFilePathErrorKey: part.id])
            }
            try write(crop, part.file)
        }
    }
}

func draw(_ sheet: Sheet) throws {
    let items = sheet.parts.compactMap { parts[$0] }
    let images = try items.map { try image($0.file) }
    let widths = images.map { max(Int(152 * scale), $0.width + Int(32 * scale)) }
    let above = items.map(\.anchor).max()!
    let below = items.map { $0.crop[3] - $0.anchor }.max()!
    let row = max(Int(66 * scale), above + below + Int(20 * scale))
    let baseline = (row - above - below) / 2 + above
    let w = widths.reduce(0, +) + Int(24 * scale)
    let h = row + Int(132 * scale)
    let canvas = CGContext(data: nil, width: w, height: h, bitsPerComponent: 8, bytesPerRow: 0,
                           space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
    NSGraphicsContext.saveGraphicsState()
    defer { NSGraphicsContext.restoreGraphicsState() }
    NSGraphicsContext.current = NSGraphicsContext(cgContext: canvas, flipped: false)
    canvas.interpolationQuality = .none
    canvas.setFillColor(NSColor(white: dark ? 0.085 : 0.96, alpha: 1).cgColor)
    canvas.fill(CGRect(x: 0, y: 0, width: w, height: h))
    func text(_ s: String, _ x: Int, _ top: Double, _ width: Int, _ size: Double, _ bold: Bool) {
        let style = NSMutableParagraphStyle()
        style.lineBreakMode = .byTruncatingTail
        let attributes: [NSAttributedString.Key: Any] = [
            .font: NSFont.systemFont(ofSize: size * scale, weight: bold ? .semibold : .regular),
            .foregroundColor: bold ? ink : muted, .paragraphStyle: style
        ]
        let height = (size + 6) * scale
        (s as NSString).draw(in: CGRect(x: Double(x), y: Double(h) - top * scale - height,
                                         width: Double(width), height: height), withAttributes: attributes)
    }
    let pad = Int(16 * scale)
    text(sheet.code + "    " + sheet.title, pad, 12, w - pad * 2, 14, true)
    let profile = batch.id.contains("-fixed-") ? "固定样本" : (batch.signed_in == true ? "已登录" : "游客")
    text("\(profile)  ·  \(batch.theme)  ·  \(batch.viewport)  ·  @\(scale.formatted())x", pad, 34, w - pad * 2, 11, false)
    var x = Int(12 * scale)
    for (i, part) in items.enumerated() {
        let width = widths[i]
        let im = images[i]
        canvas.setFillColor(NSColor(white: dark ? 0.16 : 1, alpha: 1).cgColor)
        let frame = CGRect(x: x + 4, y: Int(8 * scale), width: width - 8, height: row + Int(66 * scale))
        canvas.addPath(CGPath(roundedRect: frame, cornerWidth: 6 * scale, cornerHeight: 6 * scale, transform: nil))
        canvas.fillPath()
        canvas.draw(im, in: CGRect(x: x + (width - im.width) / 2, y: row - baseline + part.anchor - im.height + Int(72 * scale),
                                   width: im.width, height: im.height))
        let top = Double(row) / scale + 62
        text(part.label + " · " + part.state, x + pad / 2, top, width - pad, 11, true)
        text(part.dimensions + " pt", x + pad / 2, top + 18, width - pad, 11, false)
        text(part.code + "   /   " + part.page_code, x + pad / 2, top + 35, width - pad, 10, false)
        x += width
    }
    try write(canvas.makeImage()!, sheet.file)
}

for sheet in batch.sheets where needsRender(sheet.file) {
    try autoreleasepool { try draw(sheet) }
}
