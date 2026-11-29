// Subject matte for a video range or a normalized still with Apple Vision.
// Usage: matte <input> <from-seconds> <to-seconds> <width> <height>
// Writes one gray8 frame (width x height, 255 = person) per source frame in [from, to) to stdout,
// in display orientation, and "first <seconds> frames <n>" to stderr when done.
import AVFoundation
import CoreImage
import CoreImage.CIFilterBuiltins
import Foundation
import Vision

func fail(_ msg: String) -> Never {
    FileHandle.standardError.write((msg + "\n").data(using: .utf8)!)
    exit(1)
}

let args = CommandLine.arguments
guard args.count == 6, let from = Double(args[2]), let to = Double(args[3]), let outW = Int(args[4]), let outH = Int(args[5]),
      to > from, outW > 0, outH > 0 else { fail("usage: matte <input> <from> <to> <width> <height>") }

let asset = AVURLAsset(url: URL(fileURLWithPath: args[1]))
let sem = DispatchSemaphore(value: 0)
var track: AVAssetTrack?
var transform = CGAffineTransform.identity
Task {
    track = try? await asset.loadTracks(withMediaType: .video).first
    if let t = track { transform = (try? await t.load(.preferredTransform)) ?? .identity }
    sem.signal()
}
sem.wait()
guard let track else { fail("no video track in \(args[1])") }

let reader: AVAssetReader
do { reader = try AVAssetReader(asset: asset) } catch { fail("open: \(error)") }
// Vision's segmentation sequence settles over a few frames: read half a second early to warm it up (those masks are
// discarded), so the first written frame is as solid as the rest.
let warmFrom = max(0, from - 0.5)
reader.timeRange = CMTimeRange(start: CMTime(seconds: warmFrom, preferredTimescale: 600_000), end: CMTime(seconds: to, preferredTimescale: 600_000))
let output = AVAssetReaderTrackOutput(track: track, outputSettings: [kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32BGRA])
output.alwaysCopiesSampleData = false
reader.add(output)
guard reader.startReading() else { fail("read: \(String(describing: reader.error))") }

let env = ProcessInfo.processInfo.environment
let occlusion = env["PLASTIC_MATTE_OCCLUSION"] == "1"
let fast = env["PLASTIC_MATTE_FAST"] == "1"
let still = env["PLASTIC_MATTE_STILL"] == "1" && !occlusion
let reportCuts = env["PLASTIC_MATTE_REPORT_CUTS"] == "1"
let reportReuse = env["PLASTIC_MATTE_REPORT_REUSE"] == "1"
func personRequest() -> VNGeneratePersonSegmentationRequest {
    let request = VNGeneratePersonSegmentationRequest()
    request.qualityLevel = fast ? .fast : (occlusion ? .balanced : .accurate)
    request.outputPixelFormat = kCVPixelFormatType_OneComponent8
    return request
}

@available(macOS 14.0, *)
func foregroundMask(_ pixels: CVPixelBuffer) throws -> CVPixelBuffer? {
    let handler = VNImageRequestHandler(cvPixelBuffer: pixels)
    let request = VNGenerateForegroundInstanceMaskRequest()
    try handler.perform([request])
    guard let result = request.results?.first, !result.allInstances.isEmpty else { return nil }
    let labels = result.instanceMask
    CVPixelBufferLockBaseAddress(labels, .readOnly)
    defer { CVPixelBufferUnlockBaseAddress(labels, .readOnly) }
    guard let base = CVPixelBufferGetBaseAddress(labels)?.assumingMemoryBound(to: UInt8.self)
    else { return nil }
    let stride = CVPixelBufferGetBytesPerRow(labels)
    var counts = [Int](repeating: 0, count: 256)
    for y in 0..<CVPixelBufferGetHeight(labels) {
        for x in 0..<CVPixelBufferGetWidth(labels) { counts[Int(base[y * stride + x])] += 1 }
    }
    guard let main = result.allInstances.max(by: { counts[$0] < counts[$1] }) else { return nil }
    let subject = IndexSet(integer: main)
    if fast { return try result.generateMask(forInstances: subject) }
    return try result.generateScaledMaskForImage(forInstances: subject, from: handler)
}

let colorSamples = CIColorKernel(source: """
    kernel vec4 colorSamples(__sample rgb, __sample mask, float foreground) {
        float weight = smoothstep(0.9, 0.99, mix(1.0 - mask.r, mask.r, foreground));
        return vec4(rgb.rgb * weight, weight);
    }
    """)
let edgeAlpha = CIColorKernel(source: """
    kernel vec4 edgeAlpha(__sample rgb, __sample mask, __sample fg, __sample bg) {
        vec3 background = bg.rgb / max(bg.a, 0.001);
        vec3 difference = fg.rgb / max(fg.a, 0.001) - background;
        float contrast = dot(difference, difference);
        vec3 delta = rgb.rgb - background;
        float alpha = clamp(dot(delta, difference) / max(contrast, 0.001), 0.0, 1.0);
        vec3 residual = delta - alpha * difference;
        float support = smoothstep(0.03, 0.15, min(fg.a, bg.a));
        float evidence = smoothstep(0.025, 0.12, contrast)
            * (1.0 - smoothstep(0.008, 0.032, dot(residual, residual)));
        return vec4(vec3(mix(mask.r, alpha, support * evidence)), 1.0);
    }
    """)

func refineEdge(_ mask: CIImage, source: CIImage) -> CIImage {
    let extent = source.extent
    let radius = max(8, min(32, extent.height / 18))
    func localColors(_ foreground: Float) -> CIImage? {
        colorSamples?.apply(extent: extent, arguments: [source, mask, foreground])?
            .clampedToExtent()
            .applyingFilter("CIBoxBlur", parameters: [kCIInputRadiusKey: radius])
            .cropped(to: extent)
    }
    // The blurred samples contain color and support only from confident pixels, not
    // from the transition itself. Fit color mixtures where both sides of the edge agree.
    guard let fg = localColors(1), let bg = localColors(0) else { return mask }
    return edgeAlpha?.apply(extent: extent, arguments: [source, mask, fg, bg]) ?? mask
}

func videoMask(_ mask: CIImage, guidedBy source: CIImage) -> CIImage {
    let size = source.extent.size
    let scaled = mask.transformed(by: CGAffineTransform(scaleX: size.width / mask.extent.width,
                                                        y: size.height / mask.extent.height))
    guard !still && !fast && !occlusion else { return scaled }
    var seed = scaled
    if mask.extent.size != size {
        let upsample = CIFilter.edgePreserveUpsample()
        upsample.inputImage = source
        upsample.smallImage = mask
        if let refined = upsample.outputImage {
            seed = refined.cropped(to: source.extent)
        }
    }
    return refineEdge(seed, source: source)
}

func shotSample(_ pixels: CVPixelBuffer) -> [UInt8] {
    CVPixelBufferLockBaseAddress(pixels, .readOnly)
    defer { CVPixelBufferUnlockBaseAddress(pixels, .readOnly) }
    guard let base = CVPixelBufferGetBaseAddress(pixels)?.assumingMemoryBound(to: UInt8.self)
    else { fail("cannot sample frame for shot changes") }
    let width = CVPixelBufferGetWidth(pixels), height = CVPixelBufferGetHeight(pixels)
    let stride = CVPixelBufferGetBytesPerRow(pixels)
    var sample = [UInt8]()
    sample.reserveCapacity(32 * 18 * 3)
    for y in 0..<18 {
        for x in 0..<32 {
            let p = base + ((2 * y + 1) * height / 36) * stride + ((2 * x + 1) * width / 64) * 4
            sample.append(contentsOf: [p[0], p[1], p[2]])
        }
    }
    return sample
}

func isHardCut(_ previous: [UInt8], _ current: [UInt8]) -> Bool {
    // Use RGB rather than luma so that cuts between similarly lit shots still reset Vision.
    var changed = 0
    var total = 0
    var shiftSum = 0
    let count = current.count / 3
    for i in stride(from: 0, to: current.count, by: 3) {
        var delta = 0
        for c in 0..<3 {
            let shift = Int(current[i + c]) - Int(previous[i + c])
            shiftSum += shift
            delta += abs(shift)
        }
        total += delta
        if delta >= 96 { changed += 1 }
    }
    guard total >= current.count * 36 && changed * 2 >= count else { return false }

    // A light or exposure step can change nearly every pixel while preserving the shot.
    // Compare after applying a global brightness offset, including sensor clipping.
    let offset = shiftSum / current.count
    // Clipping loses detail, so fit in both directions before ruling out an exposure change.
    func exposureResidual(_ source: [UInt8], _ target: [UInt8], offset: Int) -> Int {
        target.indices.reduce(0) { sum, i in
            let predicted = min(255, max(0, Int(source[i]) + offset))
            return sum + abs(Int(target[i]) - predicted)
        }
    }
    let forward = exposureResidual(previous, current, offset: offset)
    let backward = exposureResidual(current, previous, offset: -offset)
    return min(forward, backward) >= current.count * 18
}

func samePicture(_ a: CVPixelBuffer, _ b: CVPixelBuffer) -> Bool {
    if a === b { return true }
    let width = CVPixelBufferGetWidth(a), height = CVPixelBufferGetHeight(a)
    guard width == CVPixelBufferGetWidth(b), height == CVPixelBufferGetHeight(b),
          CVPixelBufferLockBaseAddress(a, .readOnly) == kCVReturnSuccess else { return false }
    defer { CVPixelBufferUnlockBaseAddress(a, .readOnly) }
    guard CVPixelBufferLockBaseAddress(b, .readOnly) == kCVReturnSuccess else { return false }
    defer { CVPixelBufferUnlockBaseAddress(b, .readOnly) }
    guard let aBase = CVPixelBufferGetBaseAddress(a), let bBase = CVPixelBufferGetBaseAddress(b) else { return false }
    let aStride = CVPixelBufferGetBytesPerRow(a), bStride = CVPixelBufferGetBytesPerRow(b)
    // Decoder row padding is not part of the picture.
    for y in 0..<height where memcmp(aBase + y * aStride, bBase + y * bStride, width * 4) != 0 { return false }
    return true
}

let context = CIContext(options: [.workingColorSpace: NSNull(), .outputColorSpace: NSNull()])
let out = FileHandle.standardOutput
var frame = [UInt8](repeating: 0, count: outW * outH)
var frames = 0
var subjectFrames = 0
var first = -1.0
var sequence = VNSequenceRequestHandler()
var request = personRequest()
var previous: [UInt8]?
var newShot = true
var lastMattedPicture: CVPixelBuffer?
var lastHadSubject = false
var reusedFrames = 0

while let sample = output.copyNextSampleBuffer() {
    let pts = CMSampleBufferGetPresentationTimeStamp(sample).seconds
    if pts >= to - 1e-6 { continue }
    guard let pixels = CMSampleBufferGetImageBuffer(sample) else { continue }
    if !still {
        let current = shotSample(pixels)
        if fast, pts >= from - 1e-6, current == previous,
           let lastMattedPicture, samePicture(lastMattedPicture, pixels) {
            // Skip inference, not the frame. Keep the source clock and coverage count.
            out.write(Data(frame))
            frames += 1
            if lastHadSubject { subjectFrames += 1 }
            reusedFrames += 1
            continue
        }
        if let previous, isHardCut(previous, current) {
            if reportCuts { FileHandle.standardError.write(Data("shot-cut \(pts)\n".utf8)) }
            // Both the handler and the stateful request belong to the previous shot.
            sequence = VNSequenceRequestHandler()
            request = personRequest()
            newShot = true
        }
        previous = current
    }
    if pts < from - 1e-6 {
        if !still {
            autoreleasepool { _ = try? sequence.perform([request], on: pixels) }
            newShot = false
        }
        continue
    }
    if first < 0 { first = pts }
    if !still && newShot {
        for _ in 0..<2 { autoreleasepool { _ = try? sequence.perform([request], on: pixels) } }
        newShot = false
    }
    autoreleasepool {
        let mask: CVPixelBuffer?
        do {
            if still {
                guard #available(macOS 14.0, *) else { fail("still foreground mattes need macOS 14 or later") }
                mask = try foregroundMask(pixels)
            } else {
                try sequence.perform([request], on: pixels)
                guard let person = request.results?.first?.pixelBuffer else { fail("vision returned no mask") }
                mask = person
            }
        } catch { fail("vision: \(error)") }
        guard let mask else {
            out.write(Data(count: outW * outH))
            frames += 1
            return
        }
        // The mask is in the encoded orientation; rotate it like the player does, then stretch to the output size.
        var image = videoMask(CIImage(cvPixelBuffer: mask), guidedBy: CIImage(cvPixelBuffer: pixels))
        let srcH = CGFloat(CVPixelBufferGetHeight(pixels))
        // CoreImage is y-up; preferredTransform is y-down. Flip, rotate, flip back.
        let flip = CGAffineTransform(a: 1, b: 0, c: 0, d: -1, tx: 0, ty: srcH)
        image = image.transformed(by: flip.concatenating(transform))
        let ext = image.extent
        image = image.transformed(by: CGAffineTransform(translationX: -ext.minX, y: -ext.minY))
        let dispH = image.extent.height
        image = image.transformed(by: CGAffineTransform(a: 1, b: 0, c: 0, d: -1, tx: 0, ty: dispH))
        image = image.transformed(by: CGAffineTransform(scaleX: CGFloat(outW) / image.extent.width, y: CGFloat(outH) / image.extent.height))
        frame.withUnsafeMutableBytes { buf in
            context.render(image, toBitmap: buf.baseAddress!, rowBytes: outW, bounds: CGRect(x: 0, y: 0, width: outW, height: outH), format: .L8, colorSpace: nil)
        }
        if occlusion {
            var confidentPixels = 0
            for i in frame.indices {
                if frame[i] >= 192 {
                    frame[i] = 255
                    confidentPixels += 1
                } else {
                    frame[i] = 0
                }
            }
            if confidentPixels > 0 && confidentPixels * 200 >= frame.count {
                subjectFrames += 1
                lastHadSubject = true
            } else {
                frame = [UInt8](repeating: 0, count: frame.count)
                lastHadSubject = false
            }
        }
        out.write(Data(frame))
        frames += 1
    }
    if fast && !still { lastMattedPicture = pixels }
}
if reader.status == .failed { fail("read: \(String(describing: reader.error))") }
if reportReuse { FileHandle.standardError.write(Data("reused \(reusedFrames)\n".utf8)) }
let subjects = occlusion ? " subjects \(subjectFrames)" : ""
FileHandle.standardError.write("first \(first) frames \(frames)\(subjects)\n".data(using: .utf8)!)
