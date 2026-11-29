// Read { path, times } queries from stdin. Return a normalized, y-down
// subject center (or null) for each requested source time, in the same order.
import AVFoundation
import Foundation
import Vision

struct Query: Decodable {
    let path: String
    let times: [Double]
}

struct Center: Encodable {
    let x: Double
    let y: Double
}

func maskCenter(_ pixels: CVPixelBuffer) -> Center? {
    CVPixelBufferLockBaseAddress(pixels, .readOnly)
    defer { CVPixelBufferUnlockBaseAddress(pixels, .readOnly) }
    guard let base = CVPixelBufferGetBaseAddress(pixels)?.assumingMemoryBound(to: UInt8.self)
    else { return nil }
    let width = CVPixelBufferGetWidth(pixels)
    let height = CVPixelBufferGetHeight(pixels)
    let stride = CVPixelBufferGetBytesPerRow(pixels)
    var count = 0, sumX = 0, minY = height, maxY = 0
    for y in 0..<height {
        for x in 0..<width where base[y * stride + x] > 160 {
            count += 1
            sumX += x
            minY = min(minY, y)
            maxY = max(maxY, y)
        }
    }
    guard count > width * height / 100 else { return nil }
    // The face, when available, is the anchor. Use the upper body
    // as the fallback so that a missing face does not pull the view down.
    return Center(x: (Double(sumX) / Double(count) + 0.5) / Double(width),
                  y: (Double(minY) + Double(maxY - minY) * 0.25 + 0.5) / Double(height))
}

func track(_ query: Query) throws -> [Center?] {
    let asset = AVURLAsset(url: URL(fileURLWithPath: query.path))
    let generator = AVAssetImageGenerator(asset: asset)
    generator.appliesPreferredTrackTransform = true
    generator.maximumSize = CGSize(width: 640, height: 640)
    let tolerance = CMTime(seconds: 0.05, preferredTimescale: 600_000)
    generator.requestedTimeToleranceBefore = tolerance
    generator.requestedTimeToleranceAfter = tolerance
    let face = VNDetectFaceRectanglesRequest()
    let person = VNGeneratePersonSegmentationRequest()
    person.qualityLevel = .balanced
    person.outputPixelFormat = kCVPixelFormatType_OneComponent8
    var previous: Center?
    var decoded = false
    var lastError: Error?
    let centers: [Center?] = try query.times.map { seconds in
        let image: CGImage
        do {
            image = try generator.copyCGImage(at: CMTime(seconds: seconds, preferredTimescale: 600_000),
                                              actualTime: nil)
            decoded = true
        } catch {
            lastError = error
            return nil
        }
        let handler = VNImageRequestHandler(cgImage: image)
        try handler.perform([face])
        let rank: (VNFaceObservation) -> Double = { observation in
            let rect = observation.boundingBox
            let area = rect.width * rect.height
            guard let previous else { return area }
            let dx = rect.midX - previous.x
            let dy = (1 - rect.midY) - previous.y
            return area - 0.2 * (dx * dx + dy * dy)
        }
        let center: Center?
        if let rect = face.results?.max(by: { rank($0) < rank($1) })?.boundingBox {
            center = Center(x: rect.midX, y: 1 - rect.midY)
        } else {
            try handler.perform([person])
            center = person.results?.first.flatMap { maskCenter($0.pixelBuffer) }
        }
        if let center { previous = center }
        return center
    }
    if !decoded, let lastError { throw lastError }
    return centers
}

do {
    let queries = try JSONDecoder().decode([Query].self, from: FileHandle.standardInput.readDataToEndOfFile())
    let results = try queries.map(track)
    FileHandle.standardOutput.write(try JSONEncoder().encode(results))
} catch {
    FileHandle.standardError.write(Data("subject detection: \(error)\n".utf8))
    exit(1)
}
