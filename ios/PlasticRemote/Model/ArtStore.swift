import Foundation
import Observation
import UIKit

/// Caches posters, filmstrip tiles, and waveforms from the Mac without blocking drawing.
/// The timeline can ask for `tiles(for:...)` synchronously and redraw when `revision` ticks.
@Observable
final class ArtStore {
    let link: MacLink
    /// Incremented whenever new artwork arrives so views redraw.
    private(set) var revision = 0

    @ObservationIgnored private var posters: [String: UIImage] = [:]
    @ObservationIgnored private var strips: [String: [UIImage]] = [:]
    @ObservationIgnored private var waves: [String: [Double]] = [:]
    @ObservationIgnored private var inFlight: Set<String> = []
    @ObservationIgnored private var failed: [String: Date] = [:]
    @ObservationIgnored private var etags: [String: String] = [:]
    @ObservationIgnored private let diskRoot: URL

    init(link: MacLink) {
        self.link = link
        diskRoot = URL.cachesDirectory.appending(path: "plastic-art", directoryHint: .isDirectory)
        try? FileManager.default.createDirectory(at: diskRoot, withIntermediateDirectories: true)
    }

    /// Returns cached poster for a project card, or nil while loading in the background. `version` changes with the
    /// project, so an edit, or a new project in the folder of a deleted one, gets a new picture.
    func projectPoster(for projectID: String, version: String) -> UIImage? {
        _ = revision
        let key = "proj:\(projectID):\(version)"
        if let image = posters[key] { return image }
        loadImage(key: key, path: "/v1/projects/\(projectID)/poster")
        return nil
    }

    /// Returns cached poster for a media asset, or nil while loading in the background.
    func mediaPoster(project: String, media: String, version: String = "") -> UIImage? {
        _ = revision
        let key = "poster:\(project):\(media):\(version)"
        if let image = posters[key] { return image }
        loadImage(key: key, path: "/v1/projects/\(project)/media/\(media)/poster")
        return nil
    }

    /// Non-blocking filmstrip tile lookup for timeline rendering.
    /// Returns cached tiles immediately (or falls back to cached media poster), and fetches missing strips asynchronously.
    func tiles(for item: Item, project: String, count: Int = 8) -> [UIImage]? {
        _ = revision
        guard let mediaID = item.media, item.kind == .video || item.kind == .image else { return nil }
        let clampedCount = max(1, min(36, count))
        let srcIn = Flicks.seconds(item.json["src_in"].int ?? 0)
        let speed = item.rate
        let span = max(0, Flicks.seconds(item.duration) * max(speed, 0.01))
        let from = item.kind == .image ? 0 : srcIn
        let to = item.kind == .image ? 0 : srcIn + span
        let key = String(format: "strip:%@:%@:%.2f:%.2f:%d", project, mediaID, from, to, clampedCount)
        if let cached = strips[key] { return cached }

        let path = String(format: "/v1/projects/%@/media/%@/strip?from=%.3f&to=%.3f&count=%d", project, mediaID, from, to, clampedCount)
        fetchData(key: key, path: path) { [weak self] data in
            let result = await Self.decodeStrip(data, count: clampedCount)
            guard let self, !result.isEmpty else { return }
            self.strips[key] = result
            self.revision &+= 1
        }
        if let fallback = mediaPoster(project: project, media: mediaID) {
            return Array(repeating: fallback, count: clampedCount)
        }
        return nil
    }

    /// Returns cached waveform peaks (0...1), or nil while loading asynchronously.
    func waveform(project: String, media: String, from: Double? = nil, to: Double? = nil, bins: Int = 48) -> [Double]? {
        _ = revision
        let clampedBins = max(1, min(512, bins))
        let key: String
        let path: String
        if let from, let to {
            key = String(format: "wave:%@:%@:%.2f:%.2f:%d", project, media, from, to, clampedBins)
            path = String(format: "/v1/projects/%@/media/%@/wave?from=%.3f&to=%.3f&bins=%d", project, media, from, to, clampedBins)
        } else {
            key = "wave:\(project):\(media):card"
            path = "/v1/projects/\(project)/media/\(media)/wave"
        }
        if let cached = waves[key] { return cached }
        fetchData(key: key, path: path) { [weak self] data in
            let values = await Self.decodeWave(data)
            guard let self, let values else { return }
            self.waves[key] = values
            self.revision &+= 1
        }
        return nil
    }

    func clearProject(_ projectID: String) {
        posters = posters.filter { !$0.key.contains(":\(projectID):") }
        strips = strips.filter { !$0.key.contains(":\(projectID):") }
        waves = waves.filter { !$0.key.contains(":\(projectID):") }
    }

    // MARK: Internals

    private func diskFile(for key: String) -> URL {
        let safe = key.unicodeScalars.map { CharacterSet.alphanumerics.contains($0) ? String($0) : "_" }.joined()
        return diskRoot.appending(path: String(safe.prefix(120)))
    }

    private func shouldSkip(_ key: String) -> Bool {
        if inFlight.contains(key) { return true }
        if let last = failed[key], Date.now.timeIntervalSince(last) < 15 { return true }
        return false
    }

    private func loadImage(key: String, path: String) {
        guard !shouldSkip(key) else { return }
        let file = diskFile(for: key)
        let web = link.web
        let url = web?.url(path)
        let savedETag = etags[key]
        inFlight.insert(key)
        Task {
            defer { inFlight.remove(key) }
            if let saved = await Self.readDiskImage(file) {
                posters[key] = saved
                revision &+= 1
                return
            }
            guard let web, let url else { return }
            let session = web.session()
            defer { session.finishTasksAndInvalidate() }
            var request = URLRequest(url: url)
            request.cachePolicy = .useProtocolCachePolicy
            if let savedETag { request.setValue(savedETag, forHTTPHeaderField: "If-None-Match") }
            do {
                let (data, response) = try await session.data(for: request)
                try Web.check(response, data)
                if let http = response as? HTTPURLResponse, let etag = http.value(forHTTPHeaderField: "ETag") {
                    etags[key] = etag
                }
                guard let image = await Self.decodeAndSave(data, to: file) else { return }
                failed[key] = nil
                posters[key] = image
                revision &+= 1
            } catch {
                failed[key] = .now
            }
        }
    }

    private func fetchData(key: String, path: String, onSuccess: @escaping (Data) async -> Void) {
        guard !shouldSkip(key), let web = link.web, let url = web.url(path) else { return }
        let file = diskFile(for: key)
        let savedETag = etags[key]
        inFlight.insert(key)
        Task {
            defer { inFlight.remove(key) }
            let session = web.session()
            defer { session.finishTasksAndInvalidate() }
            var request = URLRequest(url: url)
            request.cachePolicy = .useProtocolCachePolicy
            if let savedETag { request.setValue(savedETag, forHTTPHeaderField: "If-None-Match") }
            do {
                let (data, response) = try await session.data(for: request)
                if let http = response as? HTTPURLResponse, http.statusCode == 304,
                   let cached = await Self.readDiskData(file) {
                    failed[key] = nil
                    await onSuccess(cached)
                    return
                }
                try Web.check(response, data)
                if let http = response as? HTTPURLResponse, let etag = http.value(forHTTPHeaderField: "ETag") {
                    etags[key] = etag
                }
                await Self.writeDiskData(data, to: file)
                failed[key] = nil
                await onSuccess(data)
            } catch {
                failed[key] = .now
            }
        }
    }

    @concurrent private nonisolated static func readDiskImage(_ file: URL) async -> UIImage? {
        guard let data = try? Data(contentsOf: file) else { return nil }
        return UIImage(data: data)?.preparingForDisplay()
    }

    @concurrent private nonisolated static func decodeAndSave(_ data: Data, to file: URL) async -> UIImage? {
        try? data.write(to: file, options: .atomic)
        return UIImage(data: data)?.preparingForDisplay()
    }

    @concurrent private nonisolated static func readDiskData(_ file: URL) async -> Data? {
        try? Data(contentsOf: file)
    }

    @concurrent private nonisolated static func writeDiskData(_ data: Data, to file: URL) async {
        try? data.write(to: file, options: .atomic)
    }

    @concurrent private nonisolated static func decodeStrip(_ data: Data, count: Int) async -> [UIImage] {
        guard count > 0, let sheet = UIImage(data: data), let cg = sheet.cgImage else { return [] }
        let tileW = cg.width / count
        let tileH = cg.height
        guard tileW > 0, tileH > 0 else { return [] }
        var result: [UIImage] = []
        result.reserveCapacity(count)
        for idx in 0..<count {
            let rect = CGRect(x: idx * tileW, y: 0, width: tileW, height: tileH)
            if let slice = cg.cropping(to: rect) {
                result.append(UIImage(cgImage: slice))
            }
        }
        return result
    }

    @concurrent private nonisolated static func decodeWave(_ data: Data) async -> [Double]? {
        (try? JSON(data))?["bins"].array?.compactMap(\.double)
    }
}
