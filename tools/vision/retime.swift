// Optical-flow frames between two NV12 pictures, through VideoToolbox frame-rate conversion.
// stdin: "WIDTH HEIGHT\n", then per pair "N phase1 .. phaseN\n" and two packed NV12 frames.
// stdout: N packed NV12 frames per pair, in phase order.
import CoreMedia
import CoreVideo
import Foundation
import VideoToolbox

func die(_ message: String) -> Never {
    FileHandle.standardError.write(("retime: " + message + "\n").data(using: .utf8)!)
    exit(1)
}

func readExact(_ buffer: UnsafeMutableRawPointer, _ count: Int) -> Bool {
    var done = 0
    while done < count {
        let n = read(0, buffer + done, count - done)
        if n == 0 && done == 0 { return false }
        if n <= 0 { die("stdin ended inside a frame") }
        done += n
    }
    return true
}

func readLine0() -> String? {
    var bytes: [UInt8] = []
    var byte: UInt8 = 0
    while true {
        let n = read(0, &byte, 1)
        if n == 0 { return bytes.isEmpty ? nil : String(decoding: bytes, as: UTF8.self) }
        if n < 0 { die("read stdin failed") }
        if byte == 10 { return String(decoding: bytes, as: UTF8.self) }
        bytes.append(byte)
    }
}

func writeAll(_ buffer: UnsafeRawPointer, _ count: Int) {
    var done = 0
    while done < count {
        let n = write(1, buffer + done, count - done)
        if n <= 0 { die("write stdout failed") }
        done += n
    }
}

guard let header = readLine0() else { exit(0) }
let size = header.split(separator: " ").compactMap { Int($0) }
guard size.count == 2, size[0] > 0, size[1] > 0, size[0] % 2 == 0, size[1] % 2 == 0 else { die("bad header \(header)") }
let (width, height) = (size[0], size[1])
let lumaLen = width * height
let frameLen = lumaLen * 3 / 2
guard VTFrameRateConversionConfiguration.isSupported else { die("VideoToolbox frame-rate conversion is not supported on this Mac") }
guard let config = VTFrameRateConversionConfiguration(frameWidth: width, frameHeight: height, usePrecomputedFlow: false,
                                                      qualityPrioritization: .normal,
                                                      revision: VTFrameRateConversionConfiguration.defaultRevision) else {
    die("no frame-rate conversion for \(width)x\(height)")
}
let processor = VTFrameProcessor()
do { try processor.startSession(configuration: config) } catch { die("start session: \(error)") }

func pixelBuffer() -> CVPixelBuffer {
    var created: CVPixelBuffer?
    let status = CVPixelBufferCreate(kCFAllocatorDefault, width, height, kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange,
                                     [kCVPixelBufferIOSurfacePropertiesKey: [:]] as CFDictionary, &created)
    guard status == kCVReturnSuccess, let buffer = created else { die("CVPixelBufferCreate: \(status)") }
    return buffer
}

func copy(_ packed: UnsafeRawPointer, into buffer: CVPixelBuffer) {
    CVPixelBufferLockBaseAddress(buffer, [])
    defer { CVPixelBufferUnlockBaseAddress(buffer, []) }
    for (plane, offset, rows) in [(0, 0, height), (1, lumaLen, height / 2)] {
        let base = CVPixelBufferGetBaseAddressOfPlane(buffer, plane)!
        let stride = CVPixelBufferGetBytesPerRowOfPlane(buffer, plane)
        for row in 0..<rows { memcpy(base + row * stride, packed + offset + row * width, width) }
    }
}

func emit(_ buffer: CVPixelBuffer, scratch: UnsafeMutableRawPointer) {
    CVPixelBufferLockBaseAddress(buffer, .readOnly)
    defer { CVPixelBufferUnlockBaseAddress(buffer, .readOnly) }
    for (plane, offset, rows) in [(0, 0, height), (1, lumaLen, height / 2)] {
        let base = CVPixelBufferGetBaseAddressOfPlane(buffer, plane)!
        let stride = CVPixelBufferGetBytesPerRowOfPlane(buffer, plane)
        for row in 0..<rows { memcpy(scratch + offset + row * width, base + row * stride, width) }
    }
    writeAll(scratch, frameLen)
}

let pair = UnsafeMutableRawPointer.allocate(byteCount: frameLen * 2, alignment: 16)
let out = UnsafeMutableRawPointer.allocate(byteCount: frameLen, alignment: 16)
let first = pixelBuffer(), second = pixelBuffer()
while let line = readLine0() {
    let fields = line.split(separator: " ")
    guard let count = fields.first.flatMap({ Int($0) }), count > 0, fields.count == count + 1 else { die("bad request \(line)") }
    let phases = fields.dropFirst().compactMap { Float($0) }
    guard phases.count == count, phases.allSatisfy({ $0 > 0 && $0 < 1 }) else { die("phases must be inside (0, 1): \(line)") }
    guard readExact(pair, frameLen * 2) else { die("stdin ended before a frame pair") }
    copy(pair, into: first)
    copy(pair + frameLen, into: second)
    guard let source = VTFrameProcessorFrame(buffer: first, presentationTimeStamp: CMTime(value: 0, timescale: 30)),
          let next = VTFrameProcessorFrame(buffer: second, presentationTimeStamp: CMTime(value: 1, timescale: 30)) else {
        die("frame wrap failed")
    }
    let destinations = phases.map { phase -> VTFrameProcessorFrame in
        guard let frame = VTFrameProcessorFrame(buffer: pixelBuffer(),
                                                presentationTimeStamp: CMTime(seconds: Double(phase) / 30, preferredTimescale: 6000)) else {
            die("destination wrap failed")
        }
        return frame
    }
    guard let parameters = VTFrameRateConversionParameters(sourceFrame: source, nextFrame: next, opticalFlow: nil,
                                                            interpolationPhase: phases, submissionMode: .random,
                                                            destinationFrames: destinations) else {
        die("parameters init failed")
    }
    let finished = DispatchSemaphore(value: 0)
    var failure: Error?
    processor.process(parameters: parameters) { _, error in
        failure = error
        finished.signal()
    }
    finished.wait()
    if let failure { die("interpolate: \(failure)") }
    for frame in destinations { emit(frame.buffer, scratch: out) }
}
processor.endSession()
