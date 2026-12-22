// Track one picked point forward and back from its seed frame.
// Usage: track_point <source-video> <seed-seconds> <x> <y> <size>   (x, y, size: source-normalised, y down)
// NDJSON, one line per decoded frame in presentation order: {at,x,y,tracked}; x and y are the
// point in source-normalised units. Vision object tracking finds the region; a Lucas-Kanade
// fit of the seed patch then places the point to a fraction of a pixel. stdout is
// machine-readable; diagnostics use stderr.
import Accelerate
import AVFoundation
import Foundation
import Vision

struct Line: Encodable {
    let at: Double
    let x: Double
    let y: Double
    let tracked: Bool
}

struct Frame {
    let time: CMTime
    var pts: Double { time.seconds }
    let pixels: CVPixelBuffer
    var gray: [Float] { grayscale(pixels) }
}

func fail(_ message: String) -> Never {
    FileHandle.standardError.write(Data((message + "\n").utf8)); exit(1)
}

let args = CommandLine.arguments
guard args.count == 6, let seedTime = Double(args[2]), let seedX = Double(args[3]), let seedY = Double(args[4]),
      let seedSize = Double(args[5]), seedSize > 0 else {
    fail("usage: track_point <source-video> <seed-seconds> <x> <y> <size>")
}
let asset = AVURLAsset(url: URL(fileURLWithPath: args[1]))
let semaphore = DispatchSemaphore(value: 0)
var videoTrack: AVAssetTrack?
var orientation = CGAffineTransform.identity
var frameDuration = 1.0 / 30
Task {
    videoTrack = try? await asset.loadTracks(withMediaType: .video).first
    if let track = videoTrack {
        orientation = (try? await track.load(.preferredTransform)) ?? .identity
        if let rate = try? await track.load(.nominalFrameRate), rate > 0 { frameDuration = 1 / Double(rate) }
    }
    semaphore.signal()
}
semaphore.wait()
guard let videoTrack else { fail("no video track") }
guard abs(orientation.b) < 1e-6, abs(orientation.c) < 1e-6, orientation.a > 0, orientation.d > 0 else {
    fail("unsupported preferred video rotation; normalize the source orientation before tracking")
}

var working = (w: 0, h: 0)

func scaled(_ source: CVPixelBuffer) -> CVPixelBuffer? {
    CVPixelBufferLockBaseAddress(source, .readOnly)
    defer { CVPixelBufferUnlockBaseAddress(source, .readOnly) }
    let sw = CVPixelBufferGetWidth(source), sh = CVPixelBufferGetHeight(source)
    let scale = min(1.0, 960.0 / Double(sw))
    let w = max(1, Int((Double(sw) * scale).rounded())), h = max(1, Int((Double(sh) * scale).rounded()))
    working = (w, h)
    var out: CVPixelBuffer?
    let attributes = [kCVPixelBufferIOSurfacePropertiesKey as String: [:]] as CFDictionary
    guard CVPixelBufferCreate(nil, w, h, kCVPixelFormatType_32BGRA, attributes, &out) == kCVReturnSuccess, let out else { return nil }
    CVPixelBufferLockBaseAddress(out, [])
    defer { CVPixelBufferUnlockBaseAddress(out, []) }
    var src = vImage_Buffer(data: CVPixelBufferGetBaseAddress(source), height: vImagePixelCount(sh), width: vImagePixelCount(sw), rowBytes: CVPixelBufferGetBytesPerRow(source))
    var dst = vImage_Buffer(data: CVPixelBufferGetBaseAddress(out), height: vImagePixelCount(h), width: vImagePixelCount(w), rowBytes: CVPixelBufferGetBytesPerRow(out))
    guard vImageScale_ARGB8888(&src, &dst, nil, vImage_Flags(kvImageHighQualityResampling)) == kvImageNoError else { return nil }
    return out
}

func grayscale(_ pixels: CVPixelBuffer) -> [Float] {
    CVPixelBufferLockBaseAddress(pixels, .readOnly)
    defer { CVPixelBufferUnlockBaseAddress(pixels, .readOnly) }
    let w = CVPixelBufferGetWidth(pixels), h = CVPixelBufferGetHeight(pixels), stride = CVPixelBufferGetBytesPerRow(pixels)
    let base = CVPixelBufferGetBaseAddress(pixels)!.assumingMemoryBound(to: UInt8.self)
    var gray = [Float](repeating: 0, count: w * h)
    for y in 0..<h { for x in 0..<w {
        let p = base + y * stride + x * 4
        gray[y * w + x] = (Float(p[0]) * 0.114 + Float(p[1]) * 0.587 + Float(p[2]) * 0.299) / 255
    }}
    return gray
}

/// Presentation times of every frame. Compressed samples skip the edit list, so this decodes in
/// the native format without converting or scaling.
// ponytail: one extra decode pass; read the edit list instead if long clips make it slow.
func frameTimes() -> [CMTime] {
    let reader: AVAssetReader
    do { reader = try AVAssetReader(asset: asset) } catch { fail("open video: \(error)") }
    let output = AVAssetReaderTrackOutput(track: videoTrack, outputSettings: [kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange])
    reader.add(output)
    guard reader.startReading() else { fail("read video: \(String(describing: reader.error))") }
    var times: [CMTime] = []
    let lead = leftover(videoTrack)
    while let sample = output.copyNextSampleBuffer() {
        let time = CMSampleBufferGetPresentationTimeStamp(sample)
        if CMSampleBufferGetNumSamples(sample) > 0, time.seconds >= lead / 2 { times.append(time) }
    }
    if reader.status == .failed { fail("read video: \(String(describing: reader.error))") }
    return times
}

/// Decodes the frames in [from, to) and hands each over; returning false stops early. Both ends
/// must be frame times: a range that starts inside a frame relabels that frame with the start.
func read(from: CMTime, to: CMTime?, _ body: (Frame) -> Bool) {
    let reader: AVAssetReader
    do { reader = try AVAssetReader(asset: asset) } catch { fail("open video: \(error)") }
    reader.timeRange = CMTimeRange(start: from, end: to ?? .positiveInfinity)
    let output = AVAssetReaderTrackOutput(track: videoTrack, outputSettings: [kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32BGRA])
    output.alwaysCopiesSampleData = false
    reader.add(output)
    guard reader.startReading() else { fail("decode video: \(String(describing: reader.error))") }
    while let sample = output.copyNextSampleBuffer() {
        guard let pixels = CMSampleBufferGetImageBuffer(sample) else { continue }
        let time = CMSampleBufferGetPresentationTimeStamp(sample)
        if time < from || to.map({ time >= $0 }) == true { continue }
        guard let small = scaled(pixels) else { fail("scale frame failed") }
        if !body(Frame(time: time, pixels: small)) { reader.cancelReading(); return }
    }
    if reader.status == .failed { fail("decode video: \(String(describing: reader.error))") }
}

let times = frameTimes()
guard let firstTime = times.first else { fail("no video frames") }
let firstPTS = firstTime.seconds

func bilinear(_ image: [Float], _ x: Double, _ y: Double) -> Double? {
    let (w, h) = working
    guard x >= 0, y >= 0, x < Double(w - 1), y < Double(h - 1) else { return nil }
    let ix = Int(x), iy = Int(y), fx = x - Double(ix), fy = y - Double(iy), p = iy * w + ix
    let top = Double(image[p]) * (1 - fx) + Double(image[p + 1]) * fx
    let bottom = Double(image[p + w]) * (1 - fx) + Double(image[p + w + 1]) * fx
    return top * (1 - fy) + bottom * fy
}

struct Template {
    var samples: [(Double, Double, Double, Double, Double)] = []
    var gxx = 0.0, gyy = 0.0, gxy = 0.0, energy = 0.0
}

func template(_ image: [Float], _ cx: Double, _ cy: Double, _ radius: Int) -> Template? {
    var t = Template()
    var mean = 0.0
    for dy in -radius...radius { for dx in -radius...radius {
        let x = cx + Double(dx), y = cy + Double(dy)
        guard let c = bilinear(image, x, y), let xp = bilinear(image, x + 1, y), let xm = bilinear(image, x - 1, y),
              let yp = bilinear(image, x, y + 1), let ym = bilinear(image, x, y - 1) else { return nil }
        let gx = (xp - xm) / 2, gy = (yp - ym) / 2
        t.gxx += gx * gx; t.gyy += gy * gy; t.gxy += gx * gy
        t.samples.append((Double(dx), Double(dy), c, gx, gy))
        mean += c
    }}
    mean /= Double(t.samples.count)
    t.energy = t.samples.reduce(0) { $0 + ($1.2 - mean) * ($1.2 - mean) }
    return t.gxx * t.gyy - t.gxy * t.gxy > 1e-10 ? t : nil
}

/// Translation of the seed patch into `image` from a starting guess; nil when it does not fit.
func refine(_ t: Template, _ image: [Float], _ start: (Double, Double)) -> (Double, Double)? {
    var (x, y) = start
    let det = t.gxx * t.gyy - t.gxy * t.gxy
    for _ in 0..<30 {
        var bx = 0.0, by = 0.0
        for (dx, dy, c, gx, gy) in t.samples {
            guard let n = bilinear(image, x + dx, y + dy) else { return nil }
            bx += gx * (n - c); by += gy * (n - c)
        }
        let sx = (t.gyy * bx - t.gxy * by) / det, sy = (t.gxx * by - t.gxy * bx) / det
        guard abs(sx) < 6, abs(sy) < 6 else { return nil }
        x -= sx; y -= sy
        if sx * sx + sy * sy < 1e-8 { break }
    }
    var error = 0.0
    for (dx, dy, c, _, _) in t.samples {
        guard let n = bilinear(image, x + dx, y + dy) else { return nil }
        error += (n - c) * (n - c)
    }
    return error <= 0.25 * max(t.energy, 1e-6) ? (x, y) : nil
}

let seedIndex = times.indices.min { abs(times[$0].seconds - firstPTS - seedTime) < abs(times[$1].seconds - firstPTS - seedTime) }!
var seedFrame: Frame?
read(from: times[seedIndex], to: nil) { frame in seedFrame = frame; return false }
guard let seedFrame else { fail("no frame at the seed time") }
let (w, h) = working
let radius = max(3, min(24, Int((seedSize * Double(w) / 2).rounded())))
let seedPoint = (seedX * Double(w) - 0.5, seedY * Double(h) - 0.5)
guard let patch = template(seedFrame.gray, seedPoint.0, seedPoint.1, radius) else {
    fail("the picked point has no detail to track; pick a corner or a mark")
}

/// Vision finds the region frame to frame; the seed patch then places the point. Through lost
/// frames the estimate coasts at the last velocity for a short while, so the point is found again.
func tracker() -> (Frame) -> Line {
    let box = { (p: (Double, Double)) in VNDetectedObjectObservation(boundingBox: CGRect(
        x: (p.0 + 0.5) / Double(w) - seedSize / 2, y: 1 - (p.1 + 0.5) / Double(h) - seedSize / 2, width: seedSize, height: seedSize)) }
    let request = VNTrackObjectRequest(detectedObjectObservation: box(seedPoint))
    request.trackingLevel = .accurate
    let handler = VNSequenceRequestHandler()
    var estimate = seedPoint, good = seedPoint
    var velocity = (0.0, 0.0)
    var missed = 0
    func step(_ frame: Frame) -> Line {
        var guess: (Double, Double)?
        if (try? handler.perform([request], on: frame.pixels)) != nil,
           let found = request.results?.first as? VNDetectedObjectObservation {
            request.inputObservation = found
            if found.confidence >= 0.3 {
                guess = (Double(found.boundingBox.midX) * Double(w) - 0.5, (1 - Double(found.boundingBox.midY)) * Double(h) - 0.5)
            }
        }
        let gray = frame.gray
        let predicted = (estimate.0 + velocity.0, estimate.1 + velocity.1)
        let refined = [guess, predicted].compactMap { $0 }.lazy.compactMap { refine(patch, gray, $0) }.first
        guard let point = refined ?? guess else {
            missed += 1
            estimate = predicted
            if missed > 15 { velocity = (0, 0) }
            return Line(at: frame.pts - firstPTS, x: (good.0 + 0.5) / Double(w), y: (good.1 + 0.5) / Double(h), tracked: false)
        }
        if let refined, guess.map({ hypot($0.0 - refined.0, $0.1 - refined.1) > Double(radius) }) ?? true {
            request.inputObservation = box(refined)
        }
        velocity = (point.0 - estimate.0, point.1 - estimate.1)
        estimate = point; good = point; missed = 0
        return Line(at: frame.pts - firstPTS, x: (point.0 + 0.5) / Double(w), y: (point.1 + 0.5) / Double(h), tracked: true)
    }
    _ = step(seedFrame)
    (estimate, good, velocity, missed) = (seedPoint, seedPoint, (0, 0), 0)
    return step
}

var results: [Line] = []
let seedLine = refine(patch, seedFrame.gray, seedPoint).map { Line(at: seedFrame.pts - firstPTS, x: ($0.0 + 0.5) / Double(w), y: ($0.1 + 0.5) / Double(h), tracked: true) }
results.append(seedLine ?? Line(at: seedFrame.pts - firstPTS, x: seedX, y: seedY, tracked: true))

let forward = tracker()
if seedIndex + 1 < times.count {
    read(from: times[seedIndex + 1], to: nil) { frame in results.append(forward(frame)); return true }
}

// Backward one window at a time, so memory holds about a second of frames rather than the clip.
let backward = tracker()
let window = max(1, Int((1 / frameDuration).rounded()))
var end = seedIndex
while end > 0 {
    let start = max(0, end - window)
    var frames: [Frame] = []
    read(from: times[start], to: times[end]) { frame in frames.append(frame); return true }
    for frame in frames.reversed() { results.append(backward(frame)) }
    end = start
}

let encoder = JSONEncoder()
for line in results.sorted(by: { $0.at < $1.at }) {
    do { FileHandle.standardOutput.write(try encoder.encode(line)); FileHandle.standardOutput.write(Data([10])) }
    catch { fail("encode result: \(error)") }
}
