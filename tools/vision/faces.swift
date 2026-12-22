// Detect faces on every decoded frame.
// Usage: faces <source-video>
// NDJSON, one line per frame in presentation order: {at,faces}; each face is [x0,y0,x1,y1] in
// source-normalised units, y down, largest first, at most 4. stdout is machine-readable;
// diagnostics use stderr.
import AVFoundation
import Foundation
import Vision

struct Line: Encodable {
    let at: Double
    let faces: [[Double]]
}

func fail(_ message: String) -> Never {
    FileHandle.standardError.write(Data((message + "\n").utf8)); exit(1)
}

guard CommandLine.arguments.count == 2 else { fail("usage: faces <source-video>") }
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
guard abs(orientation.b) < 1e-6, abs(orientation.c) < 1e-6, orientation.a > 0, orientation.d > 0 else {
    fail("unsupported preferred video rotation; normalize the source orientation before detecting faces")
}
let reader: AVAssetReader
do { reader = try AVAssetReader(asset: asset) } catch { fail("open video: \(error)") }
let output = AVAssetReaderTrackOutput(track: videoTrack, outputSettings: [kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32BGRA])
reader.add(output)
guard reader.startReading() else { fail("decode video: \(String(describing: reader.error))") }
let request = VNDetectFaceRectanglesRequest()
let encoder = JSONEncoder()
var firstPTS: Double?
let lead = leftover(videoTrack)
while let sample = output.copyNextSampleBuffer() {
    guard let pixels = CMSampleBufferGetImageBuffer(sample) else { continue }
    let pts = CMSampleBufferGetPresentationTimeStamp(sample).seconds
    if pts < lead / 2 { continue }
    if firstPTS == nil { firstPTS = pts }
    var faces: [[Double]] = []
    if (try? VNImageRequestHandler(cvPixelBuffer: pixels).perform([request])) != nil {
        let boxes: [CGRect] = (request.results ?? []).map { $0.boundingBox }
        let largest = boxes.sorted { (a: CGRect, b: CGRect) -> Bool in a.width * a.height > b.width * b.height }.prefix(4)
        faces = largest.map { (r: CGRect) -> [Double] in [Double(r.minX), 1 - Double(r.maxY), Double(r.maxX), 1 - Double(r.minY)] }
    }
    do {
        FileHandle.standardOutput.write(try encoder.encode(Line(at: pts - (firstPTS ?? pts), faces: faces)))
        FileHandle.standardOutput.write(Data([10]))
    } catch { fail("encode result: \(error)") }
}
if reader.status == .failed { fail("decode video: \(String(describing: reader.error))") }
