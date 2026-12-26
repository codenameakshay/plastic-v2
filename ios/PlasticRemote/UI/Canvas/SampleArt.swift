import Foundation
import Observation
import UIKit

/// Fetches and caches Mac-rendered catalog samples, scopes, and full-res viewer snapshots.
@Observable
final class SampleArt {
    let link: MacLink
    private(set) var revision = 0

    @ObservationIgnored private var cache: [String: UIImage] = [:]
    @ObservationIgnored private var inFlight: Set<String> = []
    @ObservationIgnored private var failed: [String: Date] = [:]
    @ObservationIgnored private let diskRoot: URL

    init(link: MacLink) {
        self.link = link
        diskRoot = URL.cachesDirectory.appending(path: "plastic-samples", directoryHint: .isDirectory)
        try? FileManager.default.createDirectory(at: diskRoot, withIntermediateDirectories: true)
    }

    func titleSample(project: String, preset: String) -> UIImage? {
        let encoded = preset.addingPercentEncoding(withAllowedCharacters: .urlPathAllowed) ?? preset
        return cached(key: "title:\(preset)", path: "/v1/projects/\(project)/samples/title/\(encoded)", disk: true)
    }

    func fontSample(_ family: String) -> UIImage? {
        // A slash would end the path early. Not on disk: a font can change on the Mac.
        let encoded = family.addingPercentEncoding(withAllowedCharacters: .alphanumerics) ?? family
        return cached(key: "font:\(family)", path: "/v1/fonts/sample/\(encoded)", disk: false)
    }

    func transitionSample(project: String, preset: String) -> UIImage? {
        let encoded = preset.addingPercentEncoding(withAllowedCharacters: .urlPathAllowed) ?? preset
        return cached(key: "trans:\(preset)", path: "/v1/projects/\(project)/samples/transition/\(encoded)", disk: true)
    }

    func lookSample(project: String, look: String) -> UIImage? {
        let encoded = look.addingPercentEncoding(withAllowedCharacters: .urlPathAllowed) ?? look
        return cached(key: "look:\(look)", path: "/v1/projects/\(project)/samples/look/\(encoded)", disk: true)
    }

    func effectSample(project: String, kind: String, frame: Int64) -> UIImage? {
        let encoded = kind.addingPercentEncoding(withAllowedCharacters: .urlPathAllowed) ?? kind
        return cached(key: "fx:\(project):\(kind):\(frame)", path: "/v1/projects/\(project)/samples/effect/\(encoded)?frame=\(frame)", disk: false)
    }

    func layoutSample(project: String, preset: String) -> UIImage? {
        let encoded = preset.addingPercentEncoding(withAllowedCharacters: .urlPathAllowed) ?? preset
        return cached(key: "layout:\(preset)", path: "/v1/projects/\(project)/samples/layout/\(encoded)", disk: true)
    }

    func fetchScope(project: String, frame: Int64, draft: Bool, kind: ScopeKind, compare: CompareMode?, item: String?) async -> UIImage? {
        var path = "/v1/projects/\(project)/scope?frame=\(frame)&kind=\(kind.rawValue)&draft=\(draft)"
        if let compare { path += "&compare=\(compare.rawValue)" }
        if let item, let enc = item.addingPercentEncoding(withAllowedCharacters: .urlQueryAllowed) { path += "&item=\(enc)" }
        return await fetchImage(path: path)
    }

    func framePNG(project: String, frame: Int64, compare: CompareMode?, item: String?) async throws -> Data {
        var path = "/v1/projects/\(project)/frame?frame=\(frame)"
        if let compare { path += "&compare=\(compare.rawValue)" }
        if let item, let enc = item.addingPercentEncoding(withAllowedCharacters: .urlQueryAllowed) { path += "&item=\(enc)" }
        guard let web = link.web else { throw MacLink.Offline() }
        return try await web.data(path)
    }

    func fetchFrameImage(project: String, frame: Int64, compare: CompareMode?, item: String?) async -> UIImage? {
        guard let png = try? await framePNG(project: project, frame: frame, compare: compare, item: item) else { return nil }
        return await Self.decode(png)
    }

    func fetchLookPreview(project: String, look: String, frame: Int64, items: [String]) async -> UIImage? {
        let encoded = look.addingPercentEncoding(withAllowedCharacters: .urlPathAllowed) ?? look
        let csv = items.joined(separator: ",").addingPercentEncoding(withAllowedCharacters: .urlQueryAllowed) ?? ""
        return await fetchImage(path: "/v1/projects/\(project)/samples/look/\(encoded)?preview=1&frame=\(frame)&items=\(csv)")
    }

    /// The project's own picture with a layout that is not saved. An error says why there is none.
    func layoutPreview(project: String, preset: String, frame: Int64) async throws -> UIImage {
        let encoded = preset.addingPercentEncoding(withAllowedCharacters: .urlPathAllowed) ?? preset
        guard let web = link.web else { throw MacLink.Offline() }
        guard let image = await Self.decode(try await web.data("/v1/projects/\(project)/samples/layout/\(encoded)?frame=\(frame)")) else {
            throw MacLink.MacError(errorDescription: "The picture could not be read.")
        }
        return image
    }

    private func cached(key: String, path: String, disk: Bool) -> UIImage? {
        _ = revision
        if let image = cache[key] { return image }
        guard !inFlight.contains(key) else { return nil }
        if let last = failed[key], Date.now.timeIntervalSince(last) < 15 { return nil }
        let file = diskFile(for: key)
        inFlight.insert(key)
        Task {
            defer { inFlight.remove(key) }
            if disk, let saved = await Self.readDisk(file) {
                cache[key] = saved
                revision &+= 1
                return
            }
            guard let data = try? await link.web?.data(path),
                  let image = await Self.decode(data, saveTo: disk ? file : nil) else {
                failed[key] = .now
                return
            }
            failed[key] = nil
            cache[key] = image
            revision &+= 1
        }
        return nil
    }

    private func fetchImage(path: String) async -> UIImage? {
        guard let web = link.web, let data = try? await web.data(path) else { return nil }
        return await Self.decode(data)
    }

    @concurrent private nonisolated static func readDisk(_ file: URL) async -> UIImage? {
        guard let data = try? Data(contentsOf: file) else { return nil }
        return UIImage(data: data)?.preparingForDisplay()
    }

    @concurrent private nonisolated static func decode(_ data: Data, saveTo file: URL? = nil) async -> UIImage? {
        if let file { try? data.write(to: file, options: .atomic) }
        return UIImage(data: data)?.preparingForDisplay()
    }

    private func diskFile(for key: String) -> URL {
        let safe = key.unicodeScalars.map { CharacterSet.alphanumerics.contains($0) ? String($0) : "_" }.joined()
        return diskRoot.appending(path: String(safe.prefix(120)) + ".png")
    }
}
