import CoreGraphics
import CoreText
import Foundation
import ImageIO

guard CommandLine.arguments.count == 2 else { exit(1) }
let target = URL(fileURLWithPath: CommandLine.arguments[1])
guard let canvas = CGContext(data: nil, width: 960, height: 540, bitsPerComponent: 8,
                             bytesPerRow: 0, space: CGColorSpaceCreateDeviceRGB(),
                             bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue),
      let output = CGImageDestinationCreateWithURL(target as CFURL, "public.png" as CFString, 1, nil)
else { exit(1) }

canvas.setFillColor(CGColor(gray: 1, alpha: 1))
canvas.fill(CGRect(x: 0, y: 0, width: 960, height: 540))
let text = NSAttributedString(string: "PLASTIC", attributes: [
    NSAttributedString.Key(kCTFontAttributeName as String): CTFontCreateWithName("Helvetica-Bold" as CFString, 160, nil),
    NSAttributedString.Key(kCTForegroundColorAttributeName as String): CGColor(gray: 0, alpha: 1)
])
canvas.textPosition = CGPoint(x: 130, y: 210)
CTLineDraw(CTLineCreateWithAttributedString(text), canvas)

guard let image = canvas.makeImage() else { exit(1) }
CGImageDestinationAddImage(output, image, nil)
exit(CGImageDestinationFinalize(output) ? 0 : 1)
