import Foundation
import Vision

private struct FrameLabels: Encodable {
    let labels: [String]
    let text: [String]
}

private func label(_ frame: URL) throws -> FrameLabels {
    let classification = VNClassifyImageRequest()
    let recognition = VNRecognizeTextRequest()
    classification.preferBackgroundProcessing = true
    recognition.preferBackgroundProcessing = true
    recognition.recognitionLevel = .accurate

    try VNImageRequestHandler(url: frame).perform([classification, recognition])
    let labels = (classification.results ?? [])
        .filter { $0.confidence >= 0.35 }
        .prefix(6)
        .map { $0.identifier.replacingOccurrences(of: "_", with: " ") }
    let text = (recognition.results ?? [])
        .compactMap { $0.topCandidates(1).first }
        .filter { $0.confidence >= 0.35 }
        .prefix(16)
        .map(\.string)
    return FrameLabels(labels: labels, text: text)
}

do {
    guard CommandLine.arguments.count == 2 else {
        throw CocoaError(.fileReadInvalidFileName)
    }
    let manifest = URL(fileURLWithPath: CommandLine.arguments[1])
    let names = try JSONDecoder().decode([String].self, from: Data(contentsOf: manifest))
    let directory = manifest.deletingLastPathComponent()
    let results = try names.map { name in
        try autoreleasepool { try label(directory.appendingPathComponent(name)) }
    }
    FileHandle.standardOutput.write(try JSONEncoder().encode(results))
} catch {
    FileHandle.standardError.write(Data("Vision labels: \(error.localizedDescription)\n".utf8))
    exit(1)
}
