import AppKit
import ImageIO

let app = NSApplication.shared
app.setActivationPolicy(.accessory)
app.appearance = NSAppearance(named: CommandLine.arguments[3] == "浅色" ? .aqua : .darkAqua)
let directory = URL(fileURLWithPath: CommandLine.arguments[1], isDirectory: true)
let output = URL(fileURLWithPath: CommandLine.arguments[2])
let panel = NSOpenPanel()
panel.directoryURL = directory
panel.canChooseDirectories = true
panel.canChooseFiles = false
panel.allowsMultipleSelection = false
panel.prompt = "选择缓存目录"
panel.begin { _ in exit(1) }
DispatchQueue.main.asyncAfter(deadline: .now() + 1.2) {
    guard panel.isVisible, panel.windowNumber > 0,
          panel.directoryURL?.resolvingSymlinksInPath() == directory.resolvingSymlinksInPath()
    else { exit(2) }
    let file = directory.deletingLastPathComponent().appendingPathComponent("panel.png")
    let capture = Process()
    capture.executableURL = URL(fileURLWithPath: "/usr/sbin/screencapture")
    capture.arguments = ["-x", "-o", "-l", String(panel.windowNumber), file.path]
    do {
        try capture.run()
        capture.waitUntilExit()
    } catch { exit(3) }
    guard capture.terminationStatus == 0,
          let source = CGImageSourceCreateWithURL(file as CFURL, nil),
          let raw = CGImageSourceCreateImageAtIndex(source, 0, nil)
    else { exit(4) }
    let scale = CGFloat(raw.width) / panel.frame.width
    let left = ceil(max(270, panel.frame.width * 0.35) * scale)
    guard let image = raw.cropping(to: CGRect(x: left, y: 0, width: CGFloat(raw.width) - left, height: CGFloat(raw.height))),
          let dest = CGImageDestinationCreateWithURL(output as CFURL, "public.png" as CFString, 1, nil)
    else { exit(5) }
    CGImageDestinationAddImage(dest, image, nil)
    guard CGImageDestinationFinalize(dest) else { exit(6) }
    print(scale)
    exit(0)
}
app.run()
