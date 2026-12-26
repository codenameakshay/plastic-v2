import Foundation
import Observation
import UIKit

/// Filmstrips and waveforms for the timeline. Pictures belong to moments of the source, not to a clip, so
/// trimming, splitting and moving clips reuse what is already here.
@Observable
final class ClipArt {
    /// Goes up when new pictures arrive, so the timeline draws again.
    private(set) var revision = 0

    private let project: String
    private let link: MacLink
    @ObservationIgnored private let tiles = NSCache<NSString, UIImage>()
    @ObservationIgnored private var waves: [String: [Float]] = [:]
    @ObservationIgnored private var asked: [String: Date] = [:]
    @ObservationIgnored private var queue: [(key: String, path: String, use: (Data) async -> Void)] = []
    @ObservationIgnored private var running = 0
    /// One session, so many small pictures share a few connections.
    @ObservationIgnored private var session: (host: String, value: URLSession)?

    private static let steps: [Double] = [0.25, 0.5, 1, 2, 5, 10, 30, 60, 300, 900]
    private static let perChunk = 12
    private static let binRates: [Double] = [50, 10, 2]
    private static let bins = 256

    init(project: String, link: MacLink) {
        self.project = project
        self.link = link
        tiles.countLimit = 1500
    }

    /// The coarsest spacing whose tiles still sit next to each other at this zoom.
    static func step(secondsPerTile: Double) -> Double { steps.last { $0 <= secondsPerTile } ?? steps[0] }

    /// The picture at a source time, or nil while it loads.
    func tile(_ media: String, at seconds: Double, step: Double, length: Double) -> UIImage? {
        guard seconds.isFinite, step.isFinite, step > 0, length.isFinite else { return nil }
        let step = length > 0 ? step : 1
        let index = length > 0 ? max(0, Int(min(max(0, seconds), max(0, length - 0.01)) / step)) : 0
        if let image = tiles.object(forKey: "\(media)|\(step)|\(index)" as NSString) { return image }
        let first = index / Self.perChunk * Self.perChunk
        let from = Double(first) * step, to = length > 0 ? min(length, from + step * Double(Self.perChunk)) : 0
        let count = length > 0 ? max(1, Int(((to - from) / step).rounded(.up))) : 1
        ask("strip|\(media)|\(step)|\(first)", "/media/\(media)/strip?from=\(from)&to=\(to)&count=\(count)") { [weak self] data in
            let slices = await Self.decodeTiles(data, count: count)
            guard let self else { return }
            for (tile, image) in slices {
                self.tiles.setObject(image, forKey: "\(media)|\(step)|\(first + tile)" as NSString)
            }
        }
        return nil
    }

    /// Loudness between two source times, 0 to 1, or nil while it loads.
    func level(_ media: String, from: Double, to: Double) -> Float? {
        guard from.isFinite, to.isFinite else { return nil }
        let rate = Self.binRates.last { 1 / $0 <= max(to - from, 0.02) } ?? Self.binRates[0]
        let first = Int(min(max(0, from) * rate, Double(Int.max / 2))), chunk = first / Self.bins
        let key = "wave|\(media)|\(rate)|\(chunk)"
        guard let values = waves[key] else {
            let start = Double(chunk * Self.bins) / rate
            ask(key, "/media/\(media)/wave?from=\(start)&to=\(start + Double(Self.bins) / rate)&bins=\(Self.bins)") { [weak self] data in
                let parsed = await Self.decodeWave(data)
                self?.waves[key] = parsed
            }
            return nil
        }
        let low = first - chunk * Self.bins, high = min(values.count, max(low + 1, Int(min(max(0, to) * rate, Double(Int.max / 2))) - chunk * Self.bins))
        return low < high ? values[low..<high].max() : 0
    }

    // MARK: Loading

    private func ask(_ key: String, _ path: String, _ use: @escaping (Data) async -> Void) {
        // A failed picture is tried again after a while, not at every redraw.
        if let last = asked[key], last.timeIntervalSinceNow > -20 { return }
        asked[key] = .now
        queue.append((key, path, use))
        next()
    }

    private func next() {
        guard running < 3, let web = link.web, let host = web.host else { return }
        // Newest first: the user looks at what scrolled into view last.
        guard let job = queue.popLast(), let url = web.url("/v1/projects/\(project)" + job.path) else { return }
        if queue.count > 40 { for old in queue.prefix(queue.count - 40) { asked[old.key] = nil }; queue.removeFirst(queue.count - 40) }
        if session?.host != host { session?.value.finishTasksAndInvalidate(); session = (host, web.session()) }
        guard let session = session?.value else { return }
        running += 1
        Task {
            if let (data, response) = try? await session.data(from: url), (response as? HTTPURLResponse)?.statusCode == 200 {
                await job.use(data)
                revision &+= 1
            }
            running -= 1
            next()
        }
        next()
    }

    @concurrent private nonisolated static func decodeTiles(_ data: Data, count: Int) async -> [(Int, UIImage)] {
        guard count > 0, let sheet = UIImage(data: data)?.cgImage else { return [] }
        let width = sheet.width / count
        guard width > 0, sheet.height > 0 else { return [] }
        var out: [(Int, UIImage)] = []
        out.reserveCapacity(count)
        for tile in 0..<count {
            if let cut = sheet.cropping(to: CGRect(x: tile * width, y: 0, width: width, height: sheet.height)) {
                out.append((tile, UIImage(cgImage: cut)))
            }
        }
        return out
    }

    @concurrent private nonisolated static func decodeWave(_ data: Data) async -> [Float] {
        (try? JSON(data))?["bins"].array?.map { Float($0.double ?? 0) } ?? []
    }

    func close() {
        session?.value.finishTasksAndInvalidate()
        session = nil
        for item in queue { asked[item.key] = nil }
        queue = []
    }
}
