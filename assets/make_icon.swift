// Draws the app icon. Run from the repository root: ./scripts/make_icon.sh
import AppKit

let size = 1024
let space = CGColorSpace(name: CGColorSpace.sRGB)!
let ctx = CGContext(data: nil, width: size, height: size, bitsPerComponent: 8, bytesPerRow: 0,
                    space: space, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!

func color(_ hex: UInt32, _ alpha: CGFloat = 1) -> CGColor {
    CGColor(colorSpace: space, components: [
        CGFloat((hex >> 16) & 0xff) / 255, CGFloat((hex >> 8) & 0xff) / 255,
        CGFloat(hex & 0xff) / 255, alpha])!
}
func rounded(_ rect: CGRect, _ radius: CGFloat) -> CGPath {
    CGPath(roundedRect: rect, cornerWidth: radius, cornerHeight: radius, transform: nil)
}

// The standard macOS icon plate: 824pt inside a 1024pt canvas.
let plate = CGRect(x: 100, y: 100, width: 824, height: 824)
ctx.saveGState()
ctx.setShadow(offset: CGSize(width: 0, height: -12), blur: 28, color: color(0x000000, 0.35))
ctx.addPath(rounded(plate, 186))
ctx.setFillColor(color(0x312e81))
ctx.fillPath()
ctx.restoreGState()

ctx.saveGState()
ctx.addPath(rounded(plate, 186))
ctx.clip()
let gradient = CGGradient(colorsSpace: space, colors: [color(0x5b54e8), color(0x2a2670)] as CFArray,
                          locations: [0, 1])!
ctx.drawLinearGradient(gradient, start: CGPoint(x: 512, y: 924), end: CGPoint(x: 512, y: 100), options: [])
ctx.restoreGState()

// Three columns, each a header cap over its cells. The middle one is selected:
// lifted out of the row and colored.
let width: CGFloat = 164, gap: CGFloat = 34
let left = 512 - (3 * width + 2 * gap) / 2
for col in 0..<3 {
    let selected = col == 1
    let x = left + CGFloat(col) * (width + gap)
    let body = CGRect(x: x, y: selected ? 230 : 272, width: width, height: selected ? 564 : 480)
    ctx.saveGState()
    if selected {
        ctx.setShadow(offset: CGSize(width: 0, height: -14), blur: 36, color: color(0x0b0930, 0.55))
    }
    ctx.addPath(rounded(body, 44))
    ctx.setFillColor(selected ? color(0xffb938) : color(0xffffff, 0.22))
    ctx.fillPath()
    ctx.restoreGState()

    // Header cap
    let cap = CGRect(x: body.minX + 26, y: body.maxY - 26 - 74, width: width - 52, height: 74)
    ctx.addPath(rounded(cap, 22))
    ctx.setFillColor(selected ? color(0x2a2670) : color(0xffffff, 0.92))
    ctx.fillPath()
    // Cells
    let rows = 3
    let space = (cap.minY - body.minY - 26) / CGFloat(rows)
    for row in 0..<rows {
        let line = CGRect(x: cap.minX, y: cap.minY - CGFloat(row + 1) * space + (space - 30) / 2,
                          width: cap.width, height: 30)
        ctx.addPath(rounded(line, 15))
        ctx.setFillColor(selected ? color(0x2a2670, 0.45) : color(0xffffff, 0.45))
        ctx.fillPath()
    }
}

let image = NSBitmapImageRep(cgImage: ctx.makeImage()!)
try! image.representation(using: .png, properties: [:])!
    .write(to: URL(fileURLWithPath: CommandLine.arguments[1]))
