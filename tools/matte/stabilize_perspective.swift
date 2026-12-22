// Emit one tracked homography per decoded video frame.
// Usage: track <source-video> [raw-gray-mask]
// NDJSON: {at,x,y,angle,log_scale,tracked,homography,fallback}. `homography` maps frame-0 to this
// frame in source pixels relative to the source centre (8 values, h33 = 1); x..log_scale is its
// closest similarity. `fallback` marks a frame whose own fit fell back to a similarity.
// stdout is machine-readable; diagnostics use stderr.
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
    let homography: [Double]?
    let fallback: Bool
}

struct Point { var x: Double; var y: Double }
typealias H = [Double] // row-major 3x3

let identity: H = [1, 0, 0, 0, 1, 0, 0, 0, 1]

func mul(_ a: H, _ b: H) -> H {
    var r = H(repeating: 0, count: 9)
    for i in 0..<3 { for j in 0..<3 { r[i * 3 + j] = a[i * 3] * b[j] + a[i * 3 + 1] * b[3 + j] + a[i * 3 + 2] * b[6 + j] } }
    return r
}

func normalized(_ h: H) -> H? {
    guard abs(h[8]) > 1e-12, h.allSatisfy({ $0.isFinite }) else { return nil }
    return h.map { $0 / h[8] }
}

func invert(_ m: H) -> H? {
    let a = m[0], b = m[1], c = m[2], d = m[3], e = m[4], f = m[5], g = m[6], h = m[7], i = m[8]
    let A = e * i - f * h, B = -(d * i - f * g), C = d * h - e * g
    let det = a * A + b * B + c * C
    guard abs(det) > 1e-15 else { return nil }
    return normalized([A / det, -(b * i - c * h) / det, (b * f - c * e) / det,
                       B / det, (a * i - c * g) / det, -(a * f - c * d) / det,
                       C / det, -(a * h - b * g) / det, (a * e - b * d) / det])
}

func project(_ p: Point, _ m: H) -> Point? {
    let d = m[6] * p.x + m[7] * p.y + m[8]
    guard d > 1e-9 else { return nil }
    return Point(x: (m[0] * p.x + m[1] * p.y + m[2]) / d, y: (m[3] * p.x + m[4] * p.y + m[5]) / d)
}

func solve(_ input: [[Double]], _ rhs: [Double]) -> [Double]? {
    let n = rhs.count
    var a = input, b = rhs
    for col in 0..<n {
        var pivot = col
        for row in col..<n where abs(a[row][col]) > abs(a[pivot][col]) { pivot = row }
        guard abs(a[pivot][col]) > 1e-12 else { return nil }
        a.swapAt(col, pivot); b.swapAt(col, pivot)
        for row in (col + 1)..<n {
            let f = a[row][col] / a[col][col]
            if f == 0 { continue }
            for k in col..<n { a[row][k] -= f * a[col][k] }
            b[row] -= f * b[col]
        }
    }
    var x = [Double](repeating: 0, count: n)
    for row in stride(from: n - 1, through: 0, by: -1) {
        var s = b[row]
        for k in (row + 1)..<n { s -= a[row][k] * x[k] }
        x[row] = s / a[row][row]
    }
    return x
}

// Least squares with h33 = 1 in Hartley-normalised coordinates: exact for 4 pairs.
func fitHomography(_ pairs: [(Point, Point)]) -> H? {
    guard pairs.count >= 4 else { return nil }
    func frame(_ points: [Point]) -> H {
        let n = Double(points.count)
        let mx = points.reduce(0) { $0 + $1.x } / n, my = points.reduce(0) { $0 + $1.y } / n
        let mean = points.reduce(0) { $0 + hypot($1.x - mx, $1.y - my) } / n
        let s = sqrt(2) / max(mean, 1e-9)
        return [s, 0, -s * mx, 0, s, -s * my, 0, 0, 1]
    }
    let tp = frame(pairs.map { $0.0 }), tq = frame(pairs.map { $0.1 })
    var ata = [[Double]](repeating: [Double](repeating: 0, count: 8), count: 8)
    var atb = [Double](repeating: 0, count: 8)
    for (p0, q0) in pairs {
        let x = tp[0] * p0.x + tp[2], y = tp[4] * p0.y + tp[5]
        let X = tq[0] * q0.x + tq[2], Y = tq[4] * q0.y + tq[5]
        for (row, r) in [([x, y, 1, 0, 0, 0, -X * x, -X * y], X), ([0, 0, 0, x, y, 1, -Y * x, -Y * y], Y)] {
            for i in 0..<8 {
                atb[i] += row[i] * r
                for j in 0..<8 { ata[i][j] += row[i] * row[j] }
            }
        }
    }
    guard let v = solve(ata, atb), let tqi = invert(tq) else { return nil }
    return normalized(mul(mul(tqi, v + [1]), tp))
}

func residual(_ p: Point, _ q: Point, _ h: H) -> Double {
    guard let r = project(p, h) else { return .infinity }
    return hypot(r.x - q.x, r.y - q.y)
}

// Gauss-Newton on the transfer error of the inliers.
func refine(_ start: H, _ pairs: [(Point, Point)]) -> H {
    var h = start
    for _ in 0..<5 {
        var ata = [[Double]](repeating: [Double](repeating: 0, count: 8), count: 8)
        var atb = [Double](repeating: 0, count: 8)
        for (p, q) in pairs {
            let d = h[6] * p.x + h[7] * p.y + 1
            guard d > 1e-9 else { return start }
            let u = (h[0] * p.x + h[1] * p.y + h[2]) / d, v = (h[3] * p.x + h[4] * p.y + h[5]) / d
            let ju = [p.x / d, p.y / d, 1 / d, 0, 0, 0, -u * p.x / d, -u * p.y / d]
            let jv = [0, 0, 0, p.x / d, p.y / d, 1 / d, -v * p.x / d, -v * p.y / d]
            for (j, r) in [(ju, q.x - u), (jv, q.y - v)] {
                for a in 0..<8 {
                    atb[a] += j[a] * r
                    for b in 0..<8 { ata[a][b] += j[a] * j[b] }
                }
            }
        }
        for a in 0..<8 { ata[a][a] *= 1 + 1e-9 }
        guard let step = solve(ata, atb) else { return h }
        for a in 0..<8 { h[a] += step[a] }
        if step.map({ abs($0) }).max() ?? 0 < 1e-10 { break }
    }
    return h.allSatisfy({ $0.isFinite }) ? h : start
}

var rngState: UInt64 = 0x9e3779b97f4a7c15
func random(_ limit: Int) -> Int {
    rngState = rngState &* 6364136223846793005 &+ 1442695040888963407
    return Int((rngState >> 33) % UInt64(limit))
}

func ransac(_ pairs: [(Point, Point)], threshold: Double) -> (H, [(Point, Point)])? {
    guard pairs.count >= 12 else { return nil }
    var best: [Int] = []
    for _ in 0..<400 {
        var ids: [Int] = []
        while ids.count < 4 { let i = random(pairs.count); if !ids.contains(i) { ids.append(i) } }
        guard let h = fitHomography(ids.map { pairs[$0] }) else { continue }
        let inliers = pairs.indices.filter { residual(pairs[$0].0, pairs[$0].1, h) < threshold }
        if inliers.count > best.count { best = inliers }
    }
    var inliers = best.map { pairs[$0] }
    guard inliers.count >= 12, var h = fitHomography(inliers) else { return nil }
    for limit in [threshold, threshold * 0.75] {
        inliers = pairs.filter { residual($0.0, $0.1, h) < limit }
        guard inliers.count >= 12, let next = fitHomography(inliers) else { return nil }
        h = next
    }
    h = refine(h, inliers)
    inliers = pairs.filter { residual($0.0, $0.1, h) < threshold * 0.75 }
    return (h, inliers)
}

// A fit is usable when the frame stays a convex, unflipped quad of similar area.
func folds(_ h: H, _ w: Int, _ h0: Int) -> Bool {
    let quad = [Point(x: 0, y: 0), Point(x: Double(w), y: 0), Point(x: Double(w), y: Double(h0)), Point(x: 0, y: Double(h0))]
    let mapped = quad.compactMap { project($0, h) }
    guard mapped.count == 4 else { return true }
    var area = 0.0
    for i in 0..<4 {
        let a = mapped[i], b = mapped[(i + 1) % 4], c = mapped[(i + 2) % 4]
        if (b.x - a.x) * (c.y - b.y) - (b.y - a.y) * (c.x - b.x) <= 0 { return true }
        area += a.x * b.y - b.x * a.y
    }
    let ratio = area / 2 / Double(w * h0)
    let diagonal = hypot(Double(w), Double(h0))
    return !(0.6...1.6).contains(ratio) || zip(quad, mapped).contains { hypot($0.x - $1.x, $0.y - $1.y) > 0.25 * diagonal }
}

// Orientation-preserving similarity q = (a+ib)p + t, refit on its inliers.
func fitSimilarity(_ pairs: [(Point, Point)], _ w: Int, _ h: Int) -> H? {
    guard pairs.count >= 6 else { return nil }
    func solveSimilarity(_ selected: [(Point, Point)]) -> H? {
        guard selected.count >= 2 else { return nil }
        let n = Double(selected.count)
        let mx = selected.reduce(0.0) { $0 + $1.0.x } / n, my = selected.reduce(0.0) { $0 + $1.0.y } / n
        let ux = selected.reduce(0.0) { $0 + $1.1.x } / n, uy = selected.reduce(0.0) { $0 + $1.1.y } / n
        var denom = 0.0, ar = 0.0, br = 0.0
        for (p, q) in selected {
            let x = p.x - mx, y = p.y - my, X = q.x - ux, Y = q.y - uy
            denom += x * x + y * y; ar += x * X + y * Y; br += x * Y - y * X
        }
        guard denom > 1e-5 else { return nil }
        let a = ar / denom, b = br / denom
        return [a, -b, ux - a * mx + b * my, b, a, uy - b * mx - a * my, 0, 0, 1]
    }
    guard let initial = solveSimilarity(pairs) else { return nil }
    let inliers = pairs.filter { residual($0.0, $0.1, initial) < 2.5 }
    guard inliers.count >= 8, Double(inliers.count) / Double(pairs.count) >= 0.35 else { return nil }
    let xs = inliers.map { $0.0.x }, ys = inliers.map { $0.0.y }
    guard (xs.max() ?? 0) - (xs.min() ?? 0) >= 0.2 * Double(w), (ys.max() ?? 0) - (ys.min() ?? 0) >= 0.12 * Double(h) else { return nil }
    return solveSimilarity(inliers)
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

func smooth(_ image: [Float], _ w: Int, _ h: Int) -> [Float] {
    let k: [Float] = [1 / 16, 4 / 16, 6 / 16, 4 / 16, 1 / 16]
    var tmp = [Float](repeating: 0, count: w * h), out = tmp
    for y in 0..<h { for x in 0..<w {
        var s: Float = 0
        for d in -2...2 { s += k[d + 2] * image[y * w + min(w - 1, max(0, x + d))] }
        tmp[y * w + x] = s
    }}
    for y in 0..<h { for x in 0..<w {
        var s: Float = 0
        for d in -2...2 { s += k[d + 2] * tmp[min(h - 1, max(0, y + d)) * w + x] }
        out[y * w + x] = s
    }}
    return out
}

// Harris corners kept per cell of an 8x6 grid, so every region, corners included, contributes.
func corners(_ image: [Float], _ w: Int, _ h: Int, excluding mask: [UInt8]) -> [Point] {
    let cols = 8, rows = 6, perCell = 8
    var cells = [[(Double, Point)]](repeating: [], count: cols * rows)
    let margin = 8
    for y in stride(from: margin, to: h - margin, by: 2) {
        for x in stride(from: margin, to: w - margin, by: 2) {
            if mask[y * w + x] > 0 { continue }
            var xx = 0.0, yy = 0.0, xy = 0.0
            for dy in -2...2 { for dx in -2...2 {
                let i = (y + dy) * w + x + dx
                let gx = Double(image[i + 1] - image[i - 1]), gy = Double(image[i + w] - image[i - w])
                xx += gx * gx; yy += gy * gy; xy += gx * gy
            }}
            let score = xx * yy - xy * xy - 0.04 * (xx + yy) * (xx + yy)
            if score > 1e-7 { cells[min(rows - 1, y * rows / h) * cols + min(cols - 1, x * cols / w)].append((score, Point(x: Double(x), y: Double(y)))) }
        }
    }
    let separation = max(6.0, Double(min(w, h)) / 40)
    var chosen: [Point] = []
    for var cell in cells {
        cell.sort { $0.0 > $1.0 }
        var kept: [Point] = []
        for (_, point) in cell where kept.allSatisfy({ hypot($0.x - point.x, $0.y - point.y) > separation }) {
            kept.append(point)
            if kept.count >= perCell { break }
        }
        chosen += kept
    }
    return chosen
}

struct Level { let image: [Float]; let w: Int; let h: Int }

// Levels halve the size down to a third level, so coarse levels catch fast motion.
func pyramid(_ base: [Float], _ w: Int, _ h: Int) -> [Level] {
    var out = [Level(image: base, w: w, h: h)]
    while out.count < 3, let p = out.last, p.w / 2 >= 48, p.h / 2 >= 48 {
        let nw = p.w / 2, nh = p.h / 2
        var image = [Float](repeating: 0, count: nw * nh)
        for y in 0..<nh { for x in 0..<nw {
            let i = 2 * y * p.w + 2 * x
            image[y * nw + x] = (p.image[i] + p.image[i + 1] + p.image[i + p.w] + p.image[i + p.w + 1]) / 4
        }}
        out.append(Level(image: image, w: nw, h: nh))
    }
    return out
}

// Iterative Lucas-Kanade translation on a 9x9 window with sub-pixel bilinear sampling.
func lkLevel(_ old: Level, _ new: Level, _ point: Point, _ start: Point) -> Point? {
    var x = start.x, y = start.y
    var gxx = 0.0, gyy = 0.0, gxy = 0.0
    var patch: [(Double, Double, Double, Double, Double)] = []
    for dy in -4...4 { for dx in -4...4 {
        let px = point.x + Double(dx), py = point.y + Double(dy)
        guard let c = bilinear(old.image, old.w, old.h, px, py),
              let xp = bilinear(old.image, old.w, old.h, px + 1, py), let xm = bilinear(old.image, old.w, old.h, px - 1, py),
              let yp = bilinear(old.image, old.w, old.h, px, py + 1), let ym = bilinear(old.image, old.w, old.h, px, py - 1) else { return nil }
        let gx = (xp - xm) * 0.5, gy = (yp - ym) * 0.5
        gxx += gx * gx; gyy += gy * gy; gxy += gx * gy
        patch.append((Double(dx), Double(dy), c, gx, gy))
    }}
    let det = gxx * gyy - gxy * gxy
    guard det > 1e-9 else { return nil }
    for _ in 0..<12 {
        var bx = 0.0, by = 0.0
        for (dx, dy, c, gx, gy) in patch {
            guard let n = bilinear(new.image, new.w, new.h, x + dx, y + dy) else { return nil }
            bx += gx * (n - c); by += gy * (n - c)
        }
        let sx = (gyy * bx - gxy * by) / det, sy = (gxx * by - gxy * bx) / det
        guard abs(sx) < 8, abs(sy) < 8 else { return nil }
        x -= sx; y -= sy
        if sx * sx + sy * sy < 1e-6 { break }
    }
    return Point(x: x, y: y)
}

// Coarse to fine: a level that cannot fit hands its guess down unchanged.
func lk(_ old: [Level], _ new: [Level], _ point: Point, seed: Point, excluding mask: [UInt8]) -> Point? {
    let w = old[0].w, h = old[0].h
    var guess = seed
    for level in stride(from: old.count - 1, through: 0, by: -1) {
        let s = Double(1 << level)
        let down = { (p: Point) in Point(x: (p.x + 0.5) / s - 0.5, y: (p.y + 0.5) / s - 0.5) }
        guard let found = lkLevel(old[level], new[level], down(point), down(guess)) else {
            if level == 0 { return nil }
            continue
        }
        guess = Point(x: (found.x + 0.5) * s - 0.5, y: (found.y + 0.5) * s - 0.5)
    }
    guard hypot(guess.x - seed.x, guess.y - seed.y) < 60 else { return nil }
    let ix = Int(guess.x.rounded()), iy = Int(guess.y.rounded())
    guard ix >= 5, iy >= 5, ix < w - 5, iy < h - 5 else { return nil }
    for dy in -4...4 { for dx in -4...4 where mask[(iy + dy) * w + ix + dx] > 0 { return nil } }
    return guess
}

func dilate(_ mask: inout [UInt8], _ w: Int, _ h: Int, _ r: Int) {
    let source = mask
    for y in 0..<h {
        var prefix = [Int](repeating: 0, count: w + 1)
        for x in 0..<w { prefix[x + 1] = prefix[x] + Int(source[y * w + x]) }
        for x in 0..<w { mask[y * w + x] = prefix[min(w - 1, x + r) + 1] > prefix[max(0, x - r)] ? 1 : 0 }
    }
    let horizontal = mask
    for x in 0..<w {
        var prefix = [Int](repeating: 0, count: h + 1)
        for y in 0..<h { prefix[y + 1] = prefix[y] + Int(horizontal[y * w + x]) }
        for y in 0..<h { mask[y * w + x] = prefix[min(h - 1, y + r) + 1] > prefix[max(0, y - r)] ? 1 : 0 }
    }
}

// Closest similarity to `h` on the frame corners and centre, as {x, y, angle, log_scale}.
func pose(_ h: H, _ halfW: Double, _ halfH: Double) -> (Double, Double, Double, Double) {
    let points = [Point(x: 0, y: 0), Point(x: -halfW, y: -halfH), Point(x: halfW, y: -halfH), Point(x: halfW, y: halfH), Point(x: -halfW, y: halfH)]
    let pairs = points.compactMap { p in project(p, h).map { (p, $0) } }
    guard pairs.count == 5 else { return (h[2], h[5], 0, 0) }
    let n = 5.0
    let ux = pairs.reduce(0.0) { $0 + $1.1.x } / n, uy = pairs.reduce(0.0) { $0 + $1.1.y } / n
    var denom = 0.0, ar = 0.0, br = 0.0
    for (p, q) in pairs {
        let X = q.x - ux, Y = q.y - uy
        denom += p.x * p.x + p.y * p.y; ar += p.x * X + p.y * Y; br += p.x * Y - p.y * X
    }
    let a = ar / denom, b = br / denom
    return (ux, uy, atan2(b, a), log(max(1e-8, hypot(a, b))))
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
var anchor: [Level] = []
var velocity: H?
var anchorW = 0, anchorH = 0
var anchorPose = identity
var cumulative = identity
var features: [Point] = []
var misses = 0
var sinceAnchor = 0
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
    let scale = min(1.0, 1280.0 / Double(sourceW))
    let w = max(1, Int((Double(sourceW) * scale).rounded()))
    let h = max(1, Int((Double(sourceH) * scale).rounded()))
    let sourceStride = CVPixelBufferGetBytesPerRow(pixels)
    // Area average, so a downscaled frame does not alias.
    var gray = [Float](repeating: 0, count: w * h)
    for y in 0..<h {
        let y0 = y * sourceH / h, y1 = max(y0 + 1, (y + 1) * sourceH / h)
        for x in 0..<w {
            let x0 = x * sourceW / w, x1 = max(x0 + 1, (x + 1) * sourceW / w)
            var sum = 0
            for sy in y0..<y1 { for sx in x0..<x1 {
                let p = base + sy * sourceStride + sx * 4
                sum += Int(p[0]) * 29 + Int(p[1]) * 150 + Int(p[2]) * 77
            }}
            gray[y * w + x] = Float(sum) / Float((y1 - y0) * (x1 - x0) * 256 * 255)
        }
    }
    CVPixelBufferUnlockBaseAddress(pixels, .readOnly)
    let currentImage = smooth(gray, w, h)
    let current = pyramid(currentImage, w, h)
    if personMask.count != w * h { personMask = [UInt8](repeating: 0, count: w * h) }
    // Sparse person inference only vetoes foreground features; it never drives camera motion.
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
                    dilate(&personMask, w, h, max(9, w / 80))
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
    var fallback = false
    if !anchor.isEmpty, w == anchorW, h == anchorH, let anchorInverse = invert(anchorPose) {
        // Seed anchor-to-current LK with the last camera transform; the fit is absolute to the
        // anchor, so error only accumulates at anchor refreshes.
        let predicted = mul(mul(velocity ?? identity, cumulative), anchorInverse)
        var pairs: [(Point, Point)] = []
        for p in features {
            guard let seed = project(p, predicted) else { continue }
            if let q = lk(anchor, current, p, seed: seed, excluding: activeMask) { pairs.append((p, q)) }
        }
        var relative: H?
        if let (fit, inliers) = ransac(pairs, threshold: 1.5),
           Double(inliers.count) >= max(12, 0.3 * Double(pairs.count)), !folds(fit, w, h) {
            let xs = inliers.map { $0.0.x }, ys = inliers.map { $0.0.y }
            if (xs.max() ?? 0) - (xs.min() ?? 0) >= 0.5 * Double(w), (ys.max() ?? 0) - (ys.min() ?? 0) >= 0.5 * Double(h) {
                relative = fit
            }
        }
        if relative == nil, let similarity = fitSimilarity(pairs, w, h) {
            relative = similarity
            fallback = true
        }
        if let relative {
            let next = mul(relative, anchorPose)
            velocity = invert(cumulative).flatMap { normalized(mul(next, $0)) }
            cumulative = next
            tracked = true; misses = 0
        } else {
            velocity = nil
            misses += 1
        }
        sinceAnchor += 1
        let thinning = Double(pairs.count) < 0.6 * Double(features.count)
        if (tracked && (sinceAnchor >= 30 || thinning)) || fallback || features.count < 24 || misses >= 3 {
            anchor = current; anchorPose = cumulative
            features = corners(currentImage, w, h, excluding: activeMask)
            misses = 0; sinceAnchor = 0
        }
    } else {
        anchor = current; anchorW = w; anchorH = h
        anchorPose = cumulative
        features = corners(currentImage, w, h, excluding: activeMask)
        sinceAnchor = 0
        tracked = frameIndex == 0
    }
    // Working pixel centres to source pixels relative to the source centre.
    let ps = max(Double(sourceW) / Double(w), Double(sourceH) / Double(h))
    let cx = Double(w) / 2 - 0.5, cy = Double(h) / 2 - 0.5
    let toSource: H = [ps, 0, -ps * cx, 0, ps, -ps * cy, 0, 0, 1]
    let fromSource: H = [1 / ps, 0, cx, 0, 1 / ps, cy, 0, 0, 1]
    let centred = normalized(mul(mul(toSource, cumulative), fromSource)) ?? identity
    let (x, y, angle, logScale) = pose(centred, Double(sourceW) / 2, Double(sourceH) / 2)
    let result = Result(at: pts - (firstPTS ?? pts), x: x, y: y, angle: angle, log_scale: logScale, tracked: tracked,
                        homography: Array(centred[0..<8]), fallback: fallback)
    do { let data = try JSONEncoder().encode(result); out.write(data); out.write(Data([10])) }
    catch { fail("encode result: \(error)") }
    frameIndex += 1
}
if reader.status == .failed { fail("decode video: \(String(describing: reader.error))") }
