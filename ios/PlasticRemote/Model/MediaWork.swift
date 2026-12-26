import Foundation
import Observation
import Photos

/// Jobs that the media screens started. Kept while the app runs, so closing a panel loses nothing.
@Observable
final class MediaWork {
    static let shared = MediaWork()

    /// What was asked for, by job, so a failed one can be changed and tried again.
    private(set) var requests: [String: JSON] = [:]
    private var dismissed: Set<String> = []

    func remember(_ request: JSON, for job: String) { requests[job] = request }
    func dismiss(_ job: String) { dismissed.insert(job) }

    /// Running jobs, and failed ones and new images until the user puts them away.
    func shown(_ editor: Editor) -> [Job] {
        editor.jobs.jobs.filter {
            $0.kind == "media" && $0.project == editor.id && ($0.isRunning || $0.isFailed || ($0.isDone && requests[$0.id] != nil)) && !dismissed.contains($0.id)
        }
    }
}

/// Brings one file from the Mac to this iPhone. It goes straight to disk, and goes on after a lost connection.
@Observable
final class MediaSaver {
    enum State: Equatable { case idle, loading(Double?), ready(URL), failed(String) }

    private(set) var state = State.idle
    @ObservationIgnored private var work: Task<Void, Never>?

    private var tempFolder: URL { URL.temporaryDirectory.appending(path: "saved", directoryHint: .isDirectory) }

    func start(_ web: Web?, path: String, name: String) {
        cancel()
        state = .loading(nil)
        work = Task {
            do {
                guard let web, let url = web.url(path) else { throw MacLink.Offline() }
                let folder = tempFolder
                try? FileManager.default.removeItem(at: folder)
                try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
                let raw = (name as NSString).lastPathComponent.replacingOccurrences(of: "/", with: "-").replacingOccurrences(of: "\\", with: "-")
                let safe = (raw.isEmpty || raw == "." || raw == "..") ? "file" : raw
                let target = folder.appending(path: safe)
                try await load(url, web, to: target)
                state = .ready(target)
            } catch {
                if !Task.isCancelled { state = .failed(error.localizedDescription) }
            }
        }
    }

    func cancel() {
        work?.cancel()
        work = nil
        try? FileManager.default.removeItem(at: tempFolder)
        state = .idle
    }

    private func load(_ url: URL, _ web: Web, to target: URL) async throws {
        let plain = web.session()
        let configuration = plain.configuration
        plain.invalidateAndCancel()
        var resume: Data?
        for attempt in 0... {
            let (events, sink) = AsyncThrowingStream<Double, any Error>.makeStream(bufferingPolicy: .bufferingNewest(1))
            let session = URLSession(configuration: configuration, delegate: Receiver(web: web, target: target, sink: sink), delegateQueue: nil)
            defer { session.invalidateAndCancel() }
            let usedResume = resume != nil
            let task = resume.map(session.downloadTask(withResumeData:)) ?? session.downloadTask(with: url)
            task.resume()
            do {
                for try await part in events { state = .loading(part) }
                try Task.checkCancellation()
                return
            } catch let error as URLError where attempt < 5 && !Task.isCancelled {
                // If a resumed request failed (for example after a host change), fall back to a fresh request.
                resume = usedResume ? nil : error.downloadTaskResumeData
                try await Task.sleep(for: .seconds(1 << attempt))
            }
        }
    }

    /// Photos takes pictures and videos. Everything else goes through the share sheet.
    nonisolated static func addToPhotos(_ file: URL, isVideo: Bool) async throws {
        let access = await PHPhotoLibrary.requestAuthorization(for: .addOnly)
        guard access == .authorized || access == .limited else {
            throw MacLink.MacError(errorDescription: "Allow Photos access in Settings to save there.")
        }
        try await PHPhotoLibrary.shared().performChanges {
            if isVideo { PHAssetChangeRequest.creationRequestForAssetFromVideo(atFileURL: file) }
            else { PHAssetChangeRequest.creationRequestForAssetFromImage(atFileURL: file) }
        }
    }

    private nonisolated final class Receiver: NSObject, URLSessionDownloadDelegate, Sendable {
        let web: Web
        let target: URL
        let sink: AsyncThrowingStream<Double, any Error>.Continuation

        init(web: Web, target: URL, sink: AsyncThrowingStream<Double, any Error>.Continuation) {
            self.web = web
            self.target = target
            self.sink = sink
        }

        func urlSession(_ session: URLSession, didReceive challenge: URLAuthenticationChallenge) async -> (URLSession.AuthChallengeDisposition, URLCredential?) {
            await web.urlSession(session, didReceive: challenge)
        }

        func urlSession(_ session: URLSession, downloadTask: URLSessionDownloadTask, didWriteData bytesWritten: Int64,
                        totalBytesWritten: Int64, totalBytesExpectedToWrite: Int64) {
            if totalBytesExpectedToWrite > 0 { sink.yield(Double(totalBytesWritten) / Double(totalBytesExpectedToWrite)) }
        }

        func urlSession(_ session: URLSession, downloadTask: URLSessionDownloadTask, didFinishDownloadingTo location: URL) {
            do {
                let status = (downloadTask.response as? HTTPURLResponse)?.statusCode ?? 0
                guard (200..<300).contains(status) else {
                    let answer = (try? FileHandle(forReadingFrom: location))?.readData(ofLength: 2000) ?? Data()
                    throw MacLink.MacError(errorDescription: (try? JSON(answer))?["error"].string ?? "The Mac answered with error \(status).")
                }
                // iOS removes the file when this method returns.
                try? FileManager.default.removeItem(at: target)
                try FileManager.default.moveItem(at: location, to: target)
            } catch { sink.finish(throwing: error) }
        }

        func urlSession(_ session: URLSession, task: URLSessionTask, didCompleteWithError error: (any Error)?) {
            sink.finish(throwing: error)
        }
    }
}

extension Editor {
    /// Selects a clip that a job or an upload made. The change itself reaches the phone a moment later.
    func select(made item: String?) {
        guard let item else { return }
        Task {
            for _ in 0..<30 {
                if doc.item(item) != nil { selection = [item]; return }
                try? await Task.sleep(for: .milliseconds(100))
            }
        }
    }

    /// Applies a preset and says what the Mac did with it, such as where a layer went.
    func applyPreset(_ method: String, _ params: JSON, done: String, then: ((JSON) -> Void)? = nil) {
        run(method, params.merging(["at": .int(playhead)])) { [weak self] answer in
            self?.notice = Notice(text: answer["note"].string ?? done)
            then?(answer)
        }
    }
}
