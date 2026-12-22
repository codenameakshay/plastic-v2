// Emit one tracked similarity transform per decoded video frame.
// Usage: track <source-video>
// NDJSON: {at,x,y,angle,log_scale,tracked,band_delta}; translation is in source pixels,
// relative to the source center. stdout is machine-readable; diagnostics use stderr.
import AVFoundation
import Foundation
import Vision

struct Result: Encodable {
    let at: Double
    let x: Double
    let y: Double
    let angle: Double
    let log_scale: Double
    let tracked: Bool
    let band_delta: [Double]?
}

struct Point { var x: Double; var y: Double }
struct Motion { var a: Double; var b: Double; var tx: Double; var ty: Double }

func align(_ point: Point, with m: Motion) -> Point {
    let x = point.x - m.tx, y = point.y - m.ty
    let d = m.a * m.a + m.b * m.b
    return Point(x: (m.a * x + m.b * y) / d, y: (m.a * y - m.b * x) / d)
}

func bandDelta(_ pairs: [(Int, Point, Point)], _ motion: Motion, height: Int,
               previous: inout [Int: Point]) -> Point? {
    var aligned: [Int: Point] = [:]
    var top: [Point] = [], bottom: [Point] = []
    for (index, p, q) in pairs {
        let isTop = p.y < Double(height) / 3
        guard isTop || p.y >= Double(height) * 2 / 3 else { continue }
        let at = align(q, with: motion)
        guard hypot(at.x - p.x, at.y - p.y) < 2.5 else { continue }
        aligned[index] = at
        if let old = previous[index] {
            let delta = Point(x: at.x - old.x, y: at.y - old.y)
            if isTop { top.append(delta) } else { bottom.append(delta) }
        }
    }
    previous = aligned
    guard top.count >= 3, bottom.count >= 3 else { return nil }
    func median(_ points: [Point], _ coordinate: (Point) -> Double) -> Double {
        points.map(coordinate).sorted()[points.count / 2]
    }
    return Point(x: median(top, { $0.x }) - median(bottom, { $0.x }),
                 y: median(top, { $0.y }) - median(bottom, { $0.y }))
}

func fail(_ message: String) -> Never {
    FileHandle.standardError.write(Data((message + "\n").utf8)); exit(1)
}

func bilinear(_ image: [Float], _ w: Int, _ h: Int, _ x: Double, _ y: Double) -> Double? {
    guard x >= 1, y >= 1, x < Double(w - 2), y < Double(h - 2) else { return nil }
    let ix = Int(x), iy = Int(y), fx = x - Double(ix), fy = y - Double(iy)
    let p = iy * w + ix
    let top = Double(image[p]) * (1 - fx) + Double(image[p + 1]) * fx
    let bottom = Double(image[p + w]) * (1 - fx) + Double(image[p + w + 1]) * fx
    return top * (1 - fy) + bottom * fy
}

func corners(_ image: [Float], _ w: Int, _ h: Int, excluding mask: [UInt8]) -> [Point] {
    var candidates: [(Double, Point)] = []
    // Harris response on a coarse grid. Spread points spatially so a foreground
    // object or a blank region cannot dominate the estimated camera transform.
    let step = max(5, min(w, h) / 75)
    for y in stride(from: 5, to: h - 5, by: step) {
        for x in stride(from: 5, to: w - 5, by: step) {
            if mask[y * w + x] > 0 { continue }
            var xx = 0.0, yy = 0.0, xy = 0.0
            for dy in -2...2 { for dx in -2...2 {
                let i = (y + dy) * w + x + dx
                let gx = Double(image[i + 1] - image[i - 1])
                let gy = Double(image[i + w] - image[i - w])
                xx += gx * gx; yy += gy * gy; xy += gx * gy
            }}
            let score = xx * yy - xy * xy - 0.045 * (xx + yy) * (xx + yy)
            if score > 0.000002 { candidates.append((score, Point(x: Double(x), y: Double(y)))) }
        }
    }
    candidates.sort { $0.0 > $1.0 }
    var chosen: [Point] = []
    let separation = max(9.0, Double(min(w, h)) / 55)
    for (_, point) in candidates {
        if chosen.allSatisfy({ hypot($0.x - point.x, $0.y - point.y) > separation }) {
            chosen.append(point)
            if chosen.count >= 240 { break }
        }
    }
    return chosen
}

// Small-window iterative Lucas-Kanade translation. Images are downsampled to
// at most 720px wide before this point; a robust similarity fit handles outliers.
func lk(_ old: [Float], _ new: [Float], _ w: Int, _ h: Int, _ point: Point, seed: Point,
       excluding mask: [UInt8]) -> Point? {
    var x = seed.x, y = seed.y
    for _ in 0..<4 {
        var gxx = 0.0, gyy = 0.0, gxy = 0.0, bx = 0.0, by = 0.0
        for dy in -3...3 { for dx in -3...3 {
            let px = point.x + Double(dx), py = point.y + Double(dy)
            guard let c = bilinear(old, w, h, px, py),
                  let n = bilinear(new, w, h, x + Double(dx), y + Double(dy)),
                  let xp = bilinear(old, w, h, px + 1, py), let xm = bilinear(old, w, h, px - 1, py),
                  let yp = bilinear(old, w, h, px, py + 1), let ym = bilinear(old, w, h, px, py - 1) else { return nil }
            let gx = (xp - xm) * 0.5, gy = (yp - ym) * 0.5, error = n - c
            gxx += gx * gx; gyy += gy * gy; gxy += gx * gy
            bx += gx * error; by += gy * error
        }}
        let det = gxx * gyy - gxy * gxy
        guard det > 1e-7 else { return nil }
        let dx = (gyy * bx - gxy * by) / det, dy = (gxx * by - gxy * bx) / det
        guard abs(dx) < 8, abs(dy) < 8 else { return nil }
        x -= dx; y -= dy
        if dx * dx + dy * dy < 0.002 { break }
    }
    guard hypot(x - point.x, y - point.y) < 30 else { return nil }
    let ix = Int(x.rounded()), iy = Int(y.rounded())
    guard ix >= 4, iy >= 4, ix < w - 4, iy < h - 4 else { return nil }
    for dy in -4...4 { for dx in -4...4 where mask[(iy + dy) * w + ix + dx] > 0 { return nil } }
    return Point(x: x, y: y)
}

func fit(_ pairs: [(Point, Point)]) -> Motion? {
    guard pairs.count >= 6 else { return nil }
    // Least-squares orientation-preserving similarity: q = (a+ib)p + t.
    func solve(_ selected: [(Point, Point)]) -> Motion? {
        guard selected.count >= 2 else { return nil }
        let n = Double(selected.count)
        let mx = selected.reduce(0.0) { $0 + $1.0.x } / n
        let my = selected.reduce(0.0) { $0 + $1.0.y } / n
        let ux = selected.reduce(0.0) { $0 + $1.1.x } / n
        let uy = selected.reduce(0.0) { $0 + $1.1.y } / n
        var denom = 0.0, ar = 0.0, br = 0.0
        for (p, q) in selected {
            let x = p.x - mx, y = p.y - my, X = q.x - ux, Y = q.y - uy
            denom += x * x + y * y; ar += x * X + y * Y; br += x * Y - y * X
        }
        guard denom > 1e-5 else { return nil }
        let a = ar / denom, b = br / denom
        return Motion(a: a, b: b, tx: ux - a * mx + b * my, ty: uy - b * mx - a * my)
    }
    guard let initial = solve(pairs) else { return nil }
    let inliers = pairs.filter { p, q in
        hypot(initial.a * p.x - initial.b * p.y + initial.tx - q.x,
              initial.b * p.x + initial.a * p.y + initial.ty - q.y) < 2.5
    }
    guard inliers.count >= 8, Double(inliers.count) / Double(pairs.count) >= 0.35 else { return nil }
    let minX = inliers.map { $0.0.x }.min() ?? 0, maxX = inliers.map { $0.0.x }.max() ?? 0
    let minY = inliers.map { $0.0.y }.min() ?? 0, maxY = inliers.map { $0.0.y }.max() ?? 0
    guard maxX - minX >= 0.2 * Double(anchorW), maxY - minY >= 0.12 * Double(anchorH) else { return nil }
    return solve(inliers)
}

guard (2...3).contains(CommandLine.arguments.count) else { fail("usage: track <source-video> [raw-gray-mask] (one width*height mask frame per source frame)") }
let externalMask: FileHandle? = CommandLine.arguments.count == 3
    ? try? FileHandle(forReadingFrom: URL(fileURLWithPath: CommandLine.arguments[2])) : nil
if CommandLine.arguments.count == 3 && externalMask == nil { fail("cannot open mask input") }
let asset = AVURLAsset(url: URL(fileURLWithPath: CommandLine.arguments[1]))
let semaphore = DispatchSemaphore(value: 0)
var videoTrack: AVAssetTrack?
var orientation = CGAffineTransform.identity
Task {
    videoTrack = try? await asset.loadTracks(withMediaType: .video).first
    if let track = videoTrack { orientation = (try? await track.load(.preferredTransform)) ?? .identity }
    semaphore.signal()
}
semaphore.wait()
guard let videoTrack else { fail("no video track") }
guard abs(orientation.b) < 1e-6, abs(orientation.c) < 1e-6,
      abs(abs(orientation.a) - 1) < 1e-6, abs(abs(orientation.d) - 1) < 1e-6,
      orientation.a > 0, orientation.d > 0 else {
    fail("unsupported preferred video rotation; normalize the source orientation before tracking")
}
let reader: AVAssetReader
do { reader = try AVAssetReader(asset: asset) } catch { fail("open video: \(error)") }
let output = AVAssetReaderTrackOutput(track: videoTrack,
    outputSettings: [kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32BGRA])
output.alwaysCopiesSampleData = false
reader.add(output)
guard reader.startReading() else { fail("decode video: \(String(describing: reader.error))") }
let personRequest = VNGeneratePersonSegmentationRequest()
personRequest.qualityLevel = .fast
personRequest.outputPixelFormat = kCVPixelFormatType_OneComponent8
var firstPTS: Double?
let lead = leftover(videoTrack)
var anchor: [Float] = []
var anchorW = 0, anchorH = 0
var anchorPose = Motion(a: 1, b: 0, tx: 0, ty: 0)
var cumulative = Motion(a: 1, b: 0, tx: 0, ty: 0)
var features: [Point] = []
var previousBands: [Int: Point] = [:]
var misses = 0
var frameIndex = 0
var personMask: [UInt8] = []
let out = FileHandle.standardOutput
while let sample = output.copyNextSampleBuffer() {
    guard let pixels = CMSampleBufferGetImageBuffer(sample) else { continue }
    let pts = CMSampleBufferGetPresentationTimeStamp(sample).seconds
    if pts < lead / 2 { continue }
    if firstPTS == nil { firstPTS = pts }
    CVPixelBufferLockBaseAddress(pixels, .readOnly)
    guard let base = CVPixelBufferGetBaseAddress(pixels)?.assumingMemoryBound(to: UInt8.self) else { fail("frame conversion failed") }
    let sourceW = CVPixelBufferGetWidth(pixels), sourceH = CVPixelBufferGetHeight(pixels)
    let scale = min(1.0, 720.0 / Double(sourceW))
    let w = max(1, Int((Double(sourceW) * scale).rounded()))
    let h = max(1, Int((Double(sourceH) * scale).rounded()))
    let sourceStride = CVPixelBufferGetBytesPerRow(pixels)
    var gray = [UInt8](repeating: 0, count: w * h)
    for y in 0..<h { for x in 0..<w {
        let sx = min(sourceW - 1, x * sourceW / w), sy = min(sourceH - 1, y * sourceH / h)
        let p = base + sy * sourceStride + sx * 4
        gray[y * w + x] = UInt8((UInt16(p[0]) * 29 + UInt16(p[1]) * 150 + UInt16(p[2]) * 77) >> 8)
    }}
    CVPixelBufferUnlockBaseAddress(pixels, .readOnly)
    let current = gray.map { Float($0) / 255 }
    if personMask.count != w * h { personMask = [UInt8](repeating: 0, count: w * h) }
    // Person inference is deliberately sparse: it is only a conservative
    // foreground veto for corner selection, never a source of camera motion.
    if frameIndex % 12 == 0 {
        do {
            let handler = VNImageRequestHandler(cvPixelBuffer: pixels)
            try handler.perform([personRequest])
            if let mask = personRequest.results?.first?.pixelBuffer {
                CVPixelBufferLockBaseAddress(mask, .readOnly)
                if let base = CVPixelBufferGetBaseAddress(mask)?.assumingMemoryBound(to: UInt8.self) {
                    let mw = CVPixelBufferGetWidth(mask), mh = CVPixelBufferGetHeight(mask)
                    let stride = CVPixelBufferGetBytesPerRow(mask)
                    for y in 0..<h { for x in 0..<w {
                        let mx = min(mw - 1, x * mw / w), my = min(mh - 1, y * mh / h)
                        personMask[y * w + x] = base[my * stride + mx] > 96 ? 1 : 0
                    }}
                    // Dilate 9px to keep uncertain hair/clothing edges out of LK.
                    // Separable box dilation with rolling counts is linear in pixels.
                    let sourceMask = personMask
                    for y in 0..<h {
                        var prefix = [Int](repeating: 0, count: w + 1)
                        for x in 0..<w {
                            prefix[x + 1] = prefix[x] + Int(sourceMask[y * w + x])
                        }
                        for x in 0..<w {
                            let lo = max(0, x - 9), hi = min(w - 1, x + 9)
                            personMask[y * w + x] = prefix[hi + 1] > prefix[lo] ? 1 : 0
                        }
                    }
                    let horizontal = personMask
                    for x in 0..<w {
                        var prefix = [Int](repeating: 0, count: h + 1)
                        for y in 0..<h {
                            prefix[y + 1] = prefix[y] + Int(horizontal[y * w + x])
                        }
                        for y in 0..<h {
                            let lo = max(0, y - 9), hi = min(h - 1, y + 9)
                            personMask[y * w + x] = prefix[hi + 1] > prefix[lo] ? 1 : 0
                        }
                    }
                }
                CVPixelBufferUnlockBaseAddress(mask, .readOnly)
            }
        } catch { /* camera motion remains available when segmentation is unavailable */ }
    }
    var activeMask = personMask
    if let externalMask {
        guard let maskBytes = try? externalMask.read(upToCount: sourceW * sourceH),
              maskBytes.count == sourceW * sourceH else { fail("external mask ended before source frames") }
        maskBytes.withUnsafeBytes { raw in
            guard let maskBase = raw.baseAddress?.assumingMemoryBound(to: UInt8.self) else { return }
            for y in 0..<h { for x in 0..<w {
                let sx = min(sourceW - 1, x * sourceW / w), sy = min(sourceH - 1, y * sourceH / h)
                if maskBase[sy * sourceW + sx] > 0 { activeMask[y * w + x] = 1 }
            }}
        }
    }
    var tracked = false
    var bands: Point?
    if !anchor.isEmpty, w == anchorW, h == anchorH {
        // Seed reference-to-current LK with the last measured camera transform.
        // The fitted pose is absolute to this anchor, not accumulated frame by
        // frame; periodic anchor refresh bounds drift while the seed handles motion.
        let det = anchorPose.a * anchorPose.a + anchorPose.b * anchorPose.b
        let ia = anchorPose.a / det, ib = -anchorPose.b / det
        let itx = -(ia * anchorPose.tx - ib * anchorPose.ty)
        let ity = -(ib * anchorPose.tx + ia * anchorPose.ty)
        let rel = Motion(a: cumulative.a * ia - cumulative.b * ib,
                         b: cumulative.b * ia + cumulative.a * ib,
                         tx: cumulative.a * itx - cumulative.b * ity + cumulative.tx,
                         ty: cumulative.b * itx + cumulative.a * ity + cumulative.ty)
        var pairs: [(Point, Point)] = []
        var bandTracks: [(Int, Point, Point)] = []
        for (index, p) in features.enumerated() {
            let seed = Point(x: rel.a * p.x - rel.b * p.y + rel.tx,
                             y: rel.b * p.x + rel.a * p.y + rel.ty)
            if let q = lk(anchor, current, w, h, p, seed: seed, excluding: activeMask) {
                pairs.append((p, q))
                bandTracks.append((index, p, q))
            }
        }
        if let m = fit(pairs) {
            cumulative = Motion(a: m.a * anchorPose.a - m.b * anchorPose.b,
                                b: m.b * anchorPose.a + m.a * anchorPose.b,
                                tx: m.a * anchorPose.tx - m.b * anchorPose.ty + m.tx,
                                ty: m.b * anchorPose.tx + m.a * anchorPose.ty + m.ty)
            bands = bandDelta(bandTracks, m, height: h, previous: &previousBands)
            tracked = true; misses = 0
        } else {
            misses += 1
            previousBands.removeAll(keepingCapacity: true)
        }
        if (tracked && frameIndex % 120 == 0) || features.count < 24 || misses >= 3 {
            anchor = current; anchorPose = cumulative
            anchorW = w; anchorH = h
            features = corners(current, w, h, excluding: activeMask)
            previousBands.removeAll(keepingCapacity: true)
            misses = 0
        }
    } else {
        anchor = current; anchorW = w; anchorH = h
        anchorPose = cumulative
        features = corners(current, w, h, excluding: activeMask)
        previousBands.removeAll(keepingCapacity: true)
    }
    let sourceWD = Double(sourceW), sourceHD = Double(sourceH)
    // Display-oriented source pixel scale uses the long-axis downsample ratio.
    let pixelScale = max(sourceWD / Double(w), sourceHD / Double(h))
    let centerX = Double(w) / 2, centerY = Double(h) / 2
    let x = cumulative.a * centerX - cumulative.b * centerY + cumulative.tx - centerX
    let y = cumulative.b * centerX + cumulative.a * centerY + cumulative.ty - centerY
    let result = Result(at: pts - (firstPTS ?? pts), x: x * pixelScale, y: y * pixelScale,
                        angle: atan2(cumulative.b, cumulative.a),
                        log_scale: log(max(1e-8, hypot(cumulative.a, cumulative.b))), tracked: tracked,
                        band_delta: bands.map { [$0.x * pixelScale, $0.y * pixelScale] })
    do { let data = try JSONEncoder().encode(result); out.write(data); out.write(Data([10])) }
    catch { fail("encode result: \(error)") }
    frameIndex += 1
}
if reader.status == .failed { fail("decode video: \(String(describing: reader.error))") }
