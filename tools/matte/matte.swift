// Subject matte for a video range or a normalized still with Apple Vision.
// Usage: matte <input> <from-seconds> <to-seconds> <width> <height>
// Writes one gray8 frame (width x height, 255 = subject) per source frame in [from, to) to stdout,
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
guard args.count == 6, let rangeStart = Double(args[2]), let rangeEnd = Double(args[3]), let outW = Int(args[4]), let outH = Int(args[5]),
      rangeEnd > rangeStart, outW > 0, outH > 0 else { fail("usage: matte <input> <from> <to> <width> <height>") }

/// Seconds of a leftover frame at the start of a clip that was trimmed inside a frame without re-encoding.
/// Same as leftover.swift, which the embedded helpers use. AVFoundation returns that sliver first, at time 0. FFmpeg, and so the renderer, drops it and counts from
/// the first whole frame. Zero when the trim falls on a frame.
func leftover(_ track: AVAssetTrack) -> Double {
    guard let start = track.segments.first(where: { !$0.isEmpty })?.timeMapping.source.start,
          let cursor = track.makeSampleCursor(presentationTimeStamp: start),
          cursor.presentationTimeStamp < start, cursor.stepInPresentationOrder(byCount: 1) == 1 else { return 0 }
    return max(0, (cursor.presentationTimeStamp - start).seconds)
}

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

// The range counts from the renderer's first frame; the reader's clock starts at the leftover one.
let lead = leftover(track)
let from = rangeStart + lead, to = rangeEnd + lead
// The two clocks round differently, so a frame counts as inside the range from a millisecond before it.
let slack = 0.001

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
let subjectEnv = env["PLASTIC_MATTE_SUBJECT"] ?? "person"
guard subjectEnv == "person" || subjectEnv == "object" else {
    fail("invalid PLASTIC_MATTE_SUBJECT: \(subjectEnv) (expected person or object)")
}
let objectMode = subjectEnv == "object"
let still = !objectMode && env["PLASTIC_MATTE_STILL"] == "1" && !occlusion
let reportCuts = env["PLASTIC_MATTE_REPORT_CUTS"] == "1"
let reportReuse = env["PLASTIC_MATTE_REPORT_REUSE"] == "1"
if objectMode {
    guard #available(macOS 14.0, *) else { fail("object mattes need macOS 14 or later") }
}
func personRequest() -> VNGeneratePersonSegmentationRequest {
    let request = VNGeneratePersonSegmentationRequest()
    request.qualityLevel = fast ? .fast : (occlusion ? .balanced : .accurate)
    request.outputPixelFormat = kCVPixelFormatType_OneComponent8
    return request
}

struct ObjectTracker {
    var mask: [UInt8] = []
    var width: Int = 0
    var height: Int = 0
    var area: Int = 0

    mutating func reset() {
        mask.removeAll(keepingCapacity: true)
        width = 0
        height = 0
        area = 0
    }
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

@available(macOS 14.0, *)
func foregroundObjectMask(_ pixels: CVPixelBuffer, tracker: inout ObjectTracker) throws -> CVPixelBuffer? {
    let handler = VNImageRequestHandler(cvPixelBuffer: pixels)
    let request = VNGenerateForegroundInstanceMaskRequest()
    try handler.perform([request])
    guard let result = request.results?.first, !result.allInstances.isEmpty else { return nil }
    let labels = result.instanceMask
    CVPixelBufferLockBaseAddress(labels, .readOnly)
    defer { CVPixelBufferUnlockBaseAddress(labels, .readOnly) }
    guard let base = CVPixelBufferGetBaseAddress(labels)?.assumingMemoryBound(to: UInt8.self)
    else { return nil }
    let w = CVPixelBufferGetWidth(labels)
    let h = CVPixelBufferGetHeight(labels)
    let stride = CVPixelBufferGetBytesPerRow(labels)
    guard w > 0, h > 0 else { return nil }

    let canMatch = tracker.area > 0 && tracker.width == w && tracker.height == h
    var counts = [Int](repeating: 0, count: 256)
    var sumX = [Double](repeating: 0, count: 256)
    var sumY = [Double](repeating: 0, count: 256)
    var overlap = [Int](repeating: 0, count: 256)

    for y in 0..<h {
        let row = base + y * stride
        let maskRow = y * w
        for x in 0..<w {
            let label = Int(row[x])
            if label == 0 { continue }
            counts[label] += 1
            sumX[label] += Double(x)
            sumY[label] += Double(y)
            if canMatch && tracker.mask[maskRow + x] != 0 {
                overlap[label] += 1
            }
        }
    }

    var chosen: Int?
    if canMatch {
        var bestIoU = 0.0
        var bestArea = 0
        for id in result.allInstances where id > 0 && id < 256 {
            let area = counts[id]
            let inter = overlap[id]
            guard area > 0 && inter > 0 else { continue }
            let union = area + tracker.area - inter
            let iou = Double(inter) / Double(union)
            if iou > bestIoU || (iou == bestIoU && area > bestArea) {
                bestIoU = iou
                bestArea = area
                chosen = id
            }
        }
        if bestIoU < 0.05 {
            chosen = nil
        }
    }

    if chosen == nil {
        let cx = Double(w - 1) * 0.5
        let cy = Double(h - 1) * 0.5
        let halfW = max(1.0, Double(w) * 0.5)
        let halfH = max(1.0, Double(h) * 0.5)
        var bestScore = -1.0
        var bestArea = 0
        for id in result.allInstances where id > 0 && id < 256 {
            let area = counts[id]
            guard area > 0 else { continue }
            let dx = (sumX[id] / Double(area) - cx) / halfW
            let dy = (sumY[id] / Double(area) - cy) / halfH
            let centrality = 1.0 / (1.0 + dx * dx + dy * dy)
            let score = Double(area) * centrality
            if score > bestScore || (score == bestScore && area > bestArea) {
                bestScore = score
                bestArea = area
                chosen = id
            }
        }
    }

    guard let main = chosen else { return nil }
    let pixelCount = w * h
    if tracker.mask.count != pixelCount {
        tracker.mask = [UInt8](repeating: 0, count: pixelCount)
    }
    for y in 0..<h {
        let row = base + y * stride
        let maskRow = y * w
        for x in 0..<w {
            tracker.mask[maskRow + x] = (Int(row[x]) == main) ? 1 : 0
        }
    }
    tracker.width = w
    tracker.height = h
    tracker.area = counts[main]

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
    guard !still && !objectMode && !fast && !occlusion else { return scaled }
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
var objectFrames = 0
var first = -1.0
var sequence = VNSequenceRequestHandler()
var request = personRequest()
var objectTracker = ObjectTracker()
var previous: [UInt8]?
var newShot = true
var lastMattedPicture: CVPixelBuffer?
var lastHadSubject = false
var reusedFrames = 0

while let sample = output.copyNextSampleBuffer() {
    let pts = CMSampleBufferGetPresentationTimeStamp(sample).seconds
    if pts < lead / 2 || pts >= to - slack { continue }
    guard let pixels = CMSampleBufferGetImageBuffer(sample) else { continue }
    if objectMode && pts < from - slack { continue }
    if !still {
        let current = shotSample(pixels)
        if fast, pts >= from - slack, current == previous,
           let lastMattedPicture, samePicture(lastMattedPicture, pixels) {
            // Skip inference, not the frame. Keep the source clock and coverage count.
            out.write(Data(frame))
            frames += 1
            if lastHadSubject {
                if occlusion { subjectFrames += 1 }
                if objectMode { objectFrames += 1 }
            }
            reusedFrames += 1
            continue
        }
        if let previous, isHardCut(previous, current) {
            if reportCuts { FileHandle.standardError.write(Data("shot-cut \(pts - lead)\n".utf8)) }
            if objectMode {
                objectTracker.reset()
            } else {
                // Both the handler and the stateful request belong to the previous shot.
                sequence = VNSequenceRequestHandler()
                request = personRequest()
                newShot = true
            }
        }
        previous = current
    }
    if pts < from - slack {
        if !still {
            autoreleasepool { _ = try? sequence.perform([request], on: pixels) }
            newShot = false
        }
        continue
    }
    if first < 0 { first = pts }
    if !still && !objectMode && newShot {
        for _ in 0..<2 { autoreleasepool { _ = try? sequence.perform([request], on: pixels) } }
        newShot = false
    }
    autoreleasepool {
        let mask: CVPixelBuffer?
        do {
            if objectMode {
                guard #available(macOS 14.0, *) else { fail("object mattes need macOS 14 or later") }
                mask = try foregroundObjectMask(pixels, tracker: &objectTracker)
            } else if still {
                guard #available(macOS 14.0, *) else { fail("still foreground mattes need macOS 14 or later") }
                mask = try foregroundMask(pixels)
            } else {
                try sequence.perform([request], on: pixels)
                guard let person = request.results?.first?.pixelBuffer else { fail("vision returned no mask") }
                mask = person
            }
        } catch { fail("vision: \(error)") }
        guard let mask else {
            for i in frame.indices { frame[i] = 0 }
            lastHadSubject = false
            out.write(Data(frame))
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
        if objectMode {
            if occlusion {
                if lastHadSubject { objectFrames += 1 }
            } else if frame.contains(where: { $0 > 0 }) {
                objectFrames += 1
                lastHadSubject = true
            } else {
                lastHadSubject = false
            }
        }
        out.write(Data(frame))
        frames += 1
    }
    if fast && !still { lastMattedPicture = pixels }
}
if reader.status == .failed { fail("read: \(String(describing: reader.error))") }
if objectMode && objectFrames == 0 { fail("no foreground object found") }
if reportReuse { FileHandle.standardError.write(Data("reused \(reusedFrames)\n".utf8)) }
let subjects = occlusion ? " subjects \(subjectFrames)" : ""
FileHandle.standardError.write("first \(max(0, first - lead)) frames \(frames)\(subjects)\n".data(using: .utf8)!)
