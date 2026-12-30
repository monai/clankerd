import AppKit

// Placeholder walkie-talkie icon: writes the PNGs of an .iconset folder.
func draw(size: Int) -> Data {
    let rep = NSBitmapImageRep(
        bitmapDataPlanes: nil, pixelsWide: size, pixelsHigh: size, bitsPerSample: 8,
        samplesPerPixel: 4, hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB,
        bytesPerRow: 0, bitsPerPixel: 0)!
    NSGraphicsContext.saveGraphicsState()
    NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)
    let s = CGFloat(size) / 100
    func fill(_ color: NSColor, _ rect: NSRect, radius: CGFloat) {
        color.setFill()
        NSBezierPath(roundedRect: rect, xRadius: radius * s, yRadius: radius * s).fill()
    }
    fill(NSColor(calibratedWhite: 0.2, alpha: 1), NSRect(x: 62 * s, y: 70 * s, width: 8 * s, height: 24 * s), radius: 3)
    fill(.systemOrange, NSRect(x: 26 * s, y: 6 * s, width: 48 * s, height: 70 * s), radius: 10)
    for i in 0..<4 {
        fill(NSColor(calibratedWhite: 0.15, alpha: 1), NSRect(x: 34 * s, y: (52 + CGFloat(i) * 4.5) * s, width: 32 * s, height: 2.5 * s), radius: 1)
    }
    fill(NSColor(calibratedWhite: 0.15, alpha: 1), NSRect(x: 36 * s, y: 18 * s, width: 28 * s, height: 22 * s), radius: 4)
    fill(.systemGreen, NSRect(x: 42 * s, y: 24 * s, width: 16 * s, height: 10 * s), radius: 2)
    NSGraphicsContext.restoreGraphicsState()
    return rep.representation(using: .png, properties: [:])!
}

let folder = URL(fileURLWithPath: CommandLine.arguments[1])
for (name, size) in [
    ("icon_16x16", 16), ("icon_16x16@2x", 32), ("icon_32x32", 32), ("icon_32x32@2x", 64),
    ("icon_128x128", 128), ("icon_128x128@2x", 256), ("icon_256x256", 256), ("icon_256x256@2x", 512),
    ("icon_512x512", 512), ("icon_512x512@2x", 1024),
] {
    try draw(size: size).write(to: folder.appendingPathComponent("\(name).png"))
}
