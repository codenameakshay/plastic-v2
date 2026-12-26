import Foundation
import Observation

/// Downloads files from the Mac to disk, in the background and with resume, so a file of many gigabytes needs no
/// memory and goes on while the phone is locked. Any screen can use it:
/// `try await ExportDownloader.shared.fetch(id: "package-1", path: "/v1/packages/1", name: "Film.plasticproj", web: web)`
@Observable
final class ExportDownloader {
    static let shared = ExportDownloader()
    static let sessionIdentifier = "com.codenameakshay.plasticremote.export-downloads"

    enum State: Equatable {
        case downloading(progress: Double, received: Int64, total: Int64)
        case paused(progress: Double)
        case completed(url: URL)
        case failed(String)
    }

    private(set) var states: [String: State] = [:]

    /// Task identifiers cancelled and replaced by `move(to:)`, so their late callbacks never affect the replacement task.
    @ObservationIgnored private var replacedTasks: Set<Int> = []
    @ObservationIgnored private var lastMoveTarget: URL?
    @ObservationIgnored private var backgroundCompletion: (() -> Void)?
    @ObservationIgnored private var session: URLSession!
    /// Taken away by the user. Anything else that arrives is welcome, also when iOS finished it while the app was closed.
    @ObservationIgnored private var removed: Set<String> = []
    @ObservationIgnored private var waiting: [String: [CheckedContinuation<URL, Error>]] = [:]

    private init() {
        let config = URLSessionConfiguration.background(withIdentifier: Self.sessionIdentifier)
        config.isDiscretionary = false
        config.sessionSendsLaunchEvents = true
        config.tlsMinimumSupportedProtocolVersion = .TLSv13
        config.timeoutIntervalForRequest = 60
        config.timeoutIntervalForResource = 24 * 60 * 60
        session = URLSession(configuration: config, delegate: Proxy(owner: self), delegateQueue: nil)
        Task {
            // iOS kept these going while the app was closed.
            for task in await session.allTasks where task.state == .running {
                guard let id = Self.parse(task.taskDescription)?.id, states[id] == nil else { continue }
                states[id] = .downloading(progress: 0, received: 0, total: 0)
            }
        }
    }

    func setBackgroundCompletion(_ handler: @escaping () -> Void) {
        backgroundCompletion = handler
    }

    // MARK: Any file

    /// Returns the file on this phone, and downloads it first when needed. `id` names the content: a new version
    /// needs a new ID. It must not contain `|` or `/`. A pause throws `CancellationError`.
    func fetch(id: String, path: String, name: String, web: Web) async throws -> URL {
        try await start(id: id, path: path, name: name, web: web)
        switch states[id] {
        case .completed(let url): return url
        case .failed(let message): throw MacLink.MacError(errorDescription: message)
        case .downloading: return try await withCheckedThrowingContinuation { waiting[id, default: []].append($0) }
        case .paused, nil: throw CancellationError()
        }
    }

    /// Starts or resumes a download. `states[id]` tells how it goes.
    func start(id: String, path: String, name: String, web: Web) async throws {
        if let existing = existing(id: id, name: name) { states[id] = .completed(url: existing); return }
        if case .downloading = states[id] { return }
        removed.remove(id)
        guard let url = web.url(path) else { throw MacLink.Offline() }
        states[id] = .downloading(progress: 0, received: 0, total: 0)
        if await session.allTasks.contains(where: { $0.state == .running && Self.parse($0.taskDescription)?.id == id }) { return }
        // The download may have been removed or paused while awaiting the session's task list.
        guard !removed.contains(id), case .downloading = states[id] else { return }
        let saved = resumeFile(id)
        let task: URLSessionDownloadTask
        if let data = try? Data(contentsOf: saved) {
            // If this fails, the next try starts from the beginning.
            try? FileManager.default.removeItem(at: saved)
            task = session.downloadTask(withResumeData: data)
        } else {
            task = session.downloadTask(with: URLRequest(url: url, cachePolicy: .reloadIgnoringLocalCacheData))
        }
        task.taskDescription = "\(id)|\(name)"
        task.resume()
    }

    nonisolated static func needsMove(taskURL: URL?, targetURL: URL?) -> Bool {
        guard let taskURL, let targetURL else { return false }
        return taskURL.host()?.lowercased() != targetURL.host()?.lowercased() || taskURL.port != targetURL.port
    }

    /// iOS keeps asking the address that a download began with. After a network change the Mac is at another one,
    /// so what still runs begins again there.
    func move(to web: Web) {
        guard let target = web.url("/") else { return }
        if Self.needsMove(taskURL: lastMoveTarget, targetURL: target) {
            // Saved resume data is bound to the old address and would hang if resumed after a network change.
            let files = (try? FileManager.default.contentsOfDirectory(at: folder(), includingPropertiesForKeys: nil)) ?? []
            for file in files where file.pathExtension == "resume" { try? FileManager.default.removeItem(at: file) }
        }
        lastMoveTarget = target
        Task {
            for task in await session.allTasks where task.state == .running {
                guard let (id, name) = Self.parse(task.taskDescription),
                      let old = task.originalRequest?.url ?? task.currentRequest?.url,
                      Self.needsMove(taskURL: old, targetURL: target),
                      let query = URLComponents(url: old, resolvingAgainstBaseURL: false),
                      let url = web.url(query.percentEncodedPath + (query.percentEncodedQuery.map { "?" + $0 } ?? "")) else { continue }
                replacedTasks.insert(task.taskIdentifier)
                task.cancel()
                let fresh = session.downloadTask(with: URLRequest(url: url, cachePolicy: .reloadIgnoringLocalCacheData))
                fresh.taskDescription = "\(id)|\(name)"
                fresh.resume()
                states[id] = .downloading(progress: 0, received: 0, total: 0)
            }
        }
    }

    func pause(_ id: String) {
        Task {
            var found = false
            for task in await session.allTasks where Self.parse(task.taskDescription)?.id == id {
                guard let task = task as? URLSessionDownloadTask else { continue }
                found = true
                keep(await task.cancelByProducingResumeData(), of: id)
            }
            if !found, case .downloading = states[id] {
                keep(nil, of: id)
            }
        }
    }

    func existing(id: String, name: String) -> URL? {
        let file = file(id, name)
        return FileManager.default.fileExists(atPath: file.path(percentEncoded: false)) ? file : nil
    }

    func remove(id: String) {
        states[id] = nil
        removed.insert(id)
        finish(id, .failure(CancellationError()))
        try? FileManager.default.removeItem(at: folder().appending(path: id))
        try? FileManager.default.removeItem(at: resumeFile(id))
        Task {
            for task in await session.allTasks where Self.parse(task.taskDescription)?.id == id {
                task.cancel()
            }
        }
    }

    // MARK: Results

    private func finish(_ id: String, _ result: Result<URL, Error>) {
        for one in waiting.removeValue(forKey: id) ?? [] { one.resume(with: result) }
    }

    /// Stops with what is there. "Resume" goes on from this point.
    private func keep(_ data: Data?, of id: String) {
        if let data { try? data.write(to: resumeFile(id), options: .atomic) }
        let progress: Double = if case .downloading(let done, _, _) = states[id] { done } else if case .paused(let done) = states[id] { done } else { 0 }
        states[id] = .paused(progress: progress)
        finish(id, .failure(CancellationError()))
    }

    fileprivate func recordProgress(id: String, taskID: Int, received: Int64, total: Int64) {
        guard !replacedTasks.contains(taskID), case .downloading = states[id] else { return }
        states[id] = .downloading(progress: total > 0 ? min(1, Double(received) / Double(total)) : 0, received: received, total: total)
    }

    fileprivate func recordFinished(id: String, name: String, taskID: Int, staged: URL) {
        if replacedTasks.remove(taskID) != nil || removed.contains(id) {
            try? FileManager.default.removeItem(at: staged)
            return
        }
        let target = file(id, name)
        do {
            try FileManager.default.createDirectory(at: target.deletingLastPathComponent(), withIntermediateDirectories: true)
            try? FileManager.default.removeItem(at: target)
            try FileManager.default.moveItem(at: staged, to: target)
            states[id] = .completed(url: target)
            finish(id, .success(target))
        } catch {
            try? FileManager.default.removeItem(at: staged)
            recordFailure(id: id, taskID: taskID, message: "Could not save the downloaded file.", resumeData: nil, cancelled: false)
        }
    }

    fileprivate func recordFailure(id: String, taskID: Int, message: String, resumeData: Data?, cancelled: Bool) {
        if replacedTasks.remove(taskID) != nil || removed.contains(id) { return }
        if cancelled { keep(resumeData, of: id); return }
        if let resumeData { try? resumeData.write(to: resumeFile(id), options: .atomic) }
        states[id] = .failed(message)
        finish(id, .failure(MacLink.MacError(errorDescription: message)))
    }

    fileprivate func finishBackgroundEvents() {
        backgroundCompletion?()
        backgroundCompletion = nil
    }

    // MARK: Places

    private func folder() -> URL {
        let folder = URL.cachesDirectory.appending(path: "PlasticExports", directoryHint: .isDirectory)
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        return folder
    }

    /// A folder for each file, so the share sheet shows its real name.
    private func file(_ id: String, _ name: String) -> URL {
        let raw = name.replacingOccurrences(of: "/", with: "-").replacingOccurrences(of: "\\", with: "-")
        let safe = (raw.isEmpty || raw == "." || raw == "..") ? "export" : raw
        return folder().appending(path: id, directoryHint: .isDirectory).appending(path: safe)
    }

    private func resumeFile(_ id: String) -> URL { folder().appending(path: "\(id).resume") }

    private nonisolated static func parse(_ description: String?) -> (id: String, name: String)? {
        guard let description, let split = description.firstIndex(of: "|") else { return nil }
        return (String(description[..<split]), String(description[description.index(after: split)...]))
    }

    /// Separate `URLSessionDownloadDelegate` so delegate callbacks never touch main-actor isolation unsafely.
    private nonisolated final class Proxy: NSObject, URLSessionDownloadDelegate, @unchecked Sendable {
        weak var owner: ExportDownloader?

        init(owner: ExportDownloader) {
            self.owner = owner
        }

        func urlSession(
            _ session: URLSession,
            didReceive challenge: URLAuthenticationChallenge,
            completionHandler: @escaping (URLSession.AuthChallengeDisposition, URLCredential?) -> Void
        ) {
            guard let mac = PairedMac.saved() else {
                if challenge.protectionSpace.authenticationMethod == NSURLAuthenticationMethodServerTrust {
                    completionHandler(.cancelAuthenticationChallenge, nil)
                } else {
                    completionHandler(.performDefaultHandling, nil)
                }
                return
            }
            switch challenge.protectionSpace.authenticationMethod {
            case NSURLAuthenticationMethodServerTrust:
                guard let trust = challenge.protectionSpace.serverTrust, mac.pin.matches(trust) else {
                    completionHandler(.cancelAuthenticationChallenge, nil)
                    return
                }
                completionHandler(.useCredential, URLCredential(trust: trust))
            case NSURLAuthenticationMethodClientCertificate:
                guard let identity = PhoneKey.identity(for: mac.publicID) else {
                    completionHandler(.performDefaultHandling, nil)
                    return
                }
                completionHandler(.useCredential, URLCredential(identity: identity, certificates: nil, persistence: .forSession))
            default:
                completionHandler(.performDefaultHandling, nil)
            }
        }

        func urlSession(
            _ session: URLSession,
            downloadTask: URLSessionDownloadTask,
            didWriteData bytesWritten: Int64,
            totalBytesWritten: Int64,
            totalBytesExpectedToWrite: Int64
        ) {
            guard let info = ExportDownloader.parse(downloadTask.taskDescription) else { return }
            let taskID = downloadTask.taskIdentifier
            Task { @MainActor [weak owner] in
                owner?.recordProgress(id: info.id, taskID: taskID, received: totalBytesWritten, total: totalBytesExpectedToWrite)
            }
        }

        func urlSession(_ session: URLSession, downloadTask: URLSessionDownloadTask, didFinishDownloadingTo location: URL) {
            guard let info = ExportDownloader.parse(downloadTask.taskDescription) else { return }
            let taskID = downloadTask.taskIdentifier
            var problem: String?
            // Move out of URLSession's temp path synchronously before returning.
            let staging = FileManager.default.temporaryDirectory.appending(path: "plastic-dl-\(UUID().uuidString)")
            if let status = (downloadTask.response as? HTTPURLResponse)?.statusCode, !(200..<300).contains(status) {
                problem = status == 404 ? "This file is no longer on your Mac." : "Download failed with error \(status)."
            } else {
                do { try FileManager.default.moveItem(at: location, to: staging) } catch { problem = error.localizedDescription }
            }
            Task { @MainActor [weak owner, problem] in
                if let problem { owner?.recordFailure(id: info.id, taskID: taskID, message: problem, resumeData: nil, cancelled: false) }
                else { owner?.recordFinished(id: info.id, name: info.name, taskID: taskID, staged: staging) }
            }
        }

        func urlSession(_ session: URLSession, task: URLSessionTask, didCompleteWithError error: Error?) {
            guard let error, let info = ExportDownloader.parse(task.taskDescription) else { return }
            let taskID = task.taskIdentifier
            let resumeData = (error as NSError).userInfo[NSURLSessionDownloadTaskResumeData] as? Data
            let message = error.localizedDescription, cancelled = (error as? URLError)?.code == .cancelled
            Task { @MainActor [weak owner] in
                owner?.recordFailure(id: info.id, taskID: taskID, message: message, resumeData: resumeData, cancelled: cancelled)
            }
        }

        func urlSessionDidFinishEvents(forBackgroundURLSession session: URLSession) {
            Task { @MainActor [weak owner] in
                owner?.finishBackgroundEvents()
            }
        }
    }
}
