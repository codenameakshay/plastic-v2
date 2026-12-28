import AVFoundation
import ImageIO
import UIKit
import UniformTypeIdentifiers

/// A file on its way to the chat. The pieces go in order, and the Mac says after each how much it has.
nonisolated struct ChatUpload: Identifiable, Equatable, Sendable {
    /// 32 hexadecimal digits. It is also the attachment's ID on the Mac.
    let id: String
    let name: String
    let kind: ChatFileRef.Kind
    let file: URL
    let size: Int64
    var sent: Int64 = 0
    var error: String?

    var attachmentID: String { "upload:\(id)" }
    var progress: Double { size > 0 ? min(1, Double(sent) / Double(size)) : 0 }

    static func newID() -> String { UUID().uuidString.replacing("-", with: "").lowercased() }

    static func kind(of name: String) -> ChatFileRef.Kind {
        guard let type = UTType(filenameExtension: (name as NSString).pathExtension) else { return .file }
        return type.conforms(to: .image) ? .image : type.conforms(to: .audiovisualContent) ? .media : .file
    }

    /// Copies a picked file into this app, off the main actor: a long recording takes a while.
    @concurrent static func make(from url: URL, name: String) async throws -> ChatUpload {
        let scoped = url.startAccessingSecurityScopedResource()
        defer { if scoped { url.stopAccessingSecurityScopedResource() } }
        let id = newID()
        let folder = URL.temporaryDirectory.appending(path: "chat-uploads", directoryHint: .isDirectory)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        var (file, name) = (folder.appending(path: url.pathExtension.isEmpty ? id : "\(id).\(url.pathExtension)"), name)
        try FileManager.default.copyItem(at: url, to: file)
        // Agents read JPEG and PNG, not the HEIC that the camera makes.
        if let picture = await Uploads.wholePicture(file) {
            try? FileManager.default.removeItem(at: file)
            (file, name) = (picture, (name as NSString).deletingPathExtension + "." + picture.pathExtension)
        }
        let size = Int64(try file.resourceValues(forKeys: [.fileSizeKey]).fileSize ?? 0)
        guard size > 0 else {
            try? FileManager.default.removeItem(at: file)
            throw MacLink.MacError(errorDescription: "\(name) is empty.")
        }
        return ChatUpload(id: id, name: name, kind: kind(of: name), file: file, size: size)
    }

    func discard() { try? FileManager.default.removeItem(at: file) }

    /// Sends the piece that the Mac needs next. A refusal is a `MacError`; anything else is the network.
    @concurrent func sendPiece(project: String, web: Web?) async throws -> JSON {
        guard let web, let url = web.url(path(project: project)) else { throw MacLink.Offline() }
        let handle = try FileHandle(forReadingFrom: file)
        defer { try? handle.close() }
        try handle.seek(toOffset: UInt64(sent))
        var request = URLRequest(url: url)
        request.httpMethod = "POST"
        request.timeoutInterval = 60
        request.setValue("application/octet-stream", forHTTPHeaderField: "Content-Type")
        // The Mac takes pieces of up to 8 MB.
        request.httpBody = try handle.read(upToCount: 8 * 1024 * 1024) ?? Data()
        let session = web.session()
        defer { session.finishTasksAndInvalidate() }
        let (data, response) = try await session.data(for: request)
        try Web.check(response, data)
        return try JSON(data)
    }

    func path(project: String) -> String {
        var parts = URLComponents()
        parts.path = "/v1/chat/uploads/\(id)"
        parts.queryItems = [
            URLQueryItem(name: "project", value: project), URLQueryItem(name: "name", value: name),
            URLQueryItem(name: "size", value: String(size)), URLQueryItem(name: "offset", value: String(sent)),
        ]
        // A plus sign means a space to the Mac.
        parts.percentEncodedQuery = parts.percentEncodedQuery?.replacing("+", with: "%2B")
        return parts.string ?? parts.path
    }

    /// The finished attachment, or nil while the Mac still waits for more.
    func attachment(from reply: JSON) -> ChatDraftAttachment? {
        guard reply["id"].string == id else { return nil }
        return ChatDraftAttachment(
            id: attachmentID,
            source: .upload(id: id),
            name: reply["name"].string ?? name,
            kind: reply["kind"].string.flatMap(ChatFileRef.Kind.init) ?? kind,
            previewToken: reply["token"].string
        )
    }

    @concurrent static func thumbnail(of file: URL, kind: ChatFileRef.Kind) async -> UIImage? {
        switch kind {
        case .image:
            let options = [
                kCGImageSourceCreateThumbnailFromImageAlways: true,
                kCGImageSourceCreateThumbnailWithTransform: true,
                kCGImageSourceThumbnailMaxPixelSize: 160,
            ] as CFDictionary
            guard let source = CGImageSourceCreateWithURL(file as CFURL, nil),
                  let image = CGImageSourceCreateThumbnailAtIndex(source, 0, options) else { return nil }
            return UIImage(cgImage: image)
        case .media:
            let generator = AVAssetImageGenerator(asset: AVURLAsset(url: file))
            generator.appliesPreferredTrackTransform = true
            generator.maximumSize = CGSize(width: 160, height: 160)
            guard let image = try? await generator.image(at: .zero).image else { return nil }
            return UIImage(cgImage: image)
        case .file:
            return nil
        }
    }
}

/// The image form. It stays after a failure, so the prompt can be changed and tried again.
struct ChatImageForm {
    var prompt = ""
    var aspect = "Project"
    /// Nil is the Mac's own default.
    var duration: Int?
    var reference: ChatDraftAttachment?
    var loadingReference = false
    var job: String?
    var error: String?
}

/// Gives a player a file from the Mac piece by piece, so a long recording starts at once and never fills memory.
/// The player can't open the address itself: only `Web` checks the Mac's certificate and shows this phone's.
nonisolated final class ChatMediaLoader: NSObject, AVAssetResourceLoaderDelegate, @unchecked Sendable {
    private let url: URL
    private let ext: String
    private let session: URLSession
    private let queue = DispatchQueue(label: "plastic.chat-media")
    /// Used on `queue` only.
    private var running: [ObjectIdentifier: Task<Void, Never>] = [:]

    init(url: URL, name: String, web: Web) {
        self.url = url
        ext = (name as NSString).pathExtension
        session = web.session()
    }

    deinit { session.invalidateAndCancel() }

    /// The asset does not keep its loader. Keep both.
    func asset() -> AVURLAsset? {
        guard let address = URL(string: "plastic-chat://file") else { return nil }
        let asset = AVURLAsset(url: address)
        asset.resourceLoader.setDelegate(self, queue: queue)
        return asset
    }

    func resourceLoader(_ resourceLoader: AVAssetResourceLoader, shouldWaitForLoadingOfRequestedResource loadingRequest: AVAssetResourceLoadingRequest) -> Bool {
        // The player hands the request over and waits. Only this task uses it from here on.
        nonisolated(unsafe) let request = loadingRequest
        let id = ObjectIdentifier(loadingRequest)
        running[id] = Task {
            do {
                try await answer(request)
                request.finishLoading()
            } catch {
                if !Task.isCancelled { request.finishLoading(with: error) }
            }
            queue.async { self.running[id] = nil }
        }
        return true
    }

    func resourceLoader(_ resourceLoader: AVAssetResourceLoader, didCancel loadingRequest: AVAssetResourceLoadingRequest) {
        running.removeValue(forKey: ObjectIdentifier(loadingRequest))?.cancel()
    }

    private func answer(_ request: AVAssetResourceLoadingRequest) async throws {
        let wanted = request.dataRequest
        var offset = wanted?.requestedOffset ?? 0
        let stop: Int64? = wanted.flatMap { $0.requestsAllDataToEndOfResource ? nil : $0.requestedOffset + Int64($0.requestedLength) }
        while true {
            if Task.isCancelled || request.isCancelled { throw CancellationError() }
            if let stop, offset >= stop { return }
            let last = min(offset + 1024 * 1024, stop ?? .max) - 1
            guard last >= offset else { return }
            var ask = URLRequest(url: url)
            ask.setValue("bytes=\(offset)-\(last)", forHTTPHeaderField: "Range")
            let (data, response) = try await session.data(for: ask)
            guard let http = response as? HTTPURLResponse, http.statusCode == 206, !data.isEmpty,
                  let total = http.value(forHTTPHeaderField: "Content-Range").flatMap(Self.total) else { throw URLError(.badServerResponse) }
            if let info = request.contentInformationRequest, info.contentLength == 0 {
                // A library file can have any name, so its type may be only in the answer.
                info.contentType = [UTType(filenameExtension: ext), http.mimeType.flatMap { UTType(mimeType: $0) }]
                    .compactMap { $0 }.first { !$0.isDynamic }?.identifier
                info.contentLength = total
                info.isByteRangeAccessSupported = true
            }
            guard let wanted else { return }
            wanted.respond(with: data)
            offset += Int64(data.count)
            if offset >= min(stop ?? total, total) { return }
        }
    }

    /// The size of the whole file, from `bytes 0-1/2048`.
    static func total(_ range: String) -> Int64? { range.split(separator: "/").last.flatMap { Int64($0) } }
}
