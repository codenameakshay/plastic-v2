import CryptoKit
import Foundation
import ImageIO
import Observation
import os
import PhotosUI
import SwiftUI
import UniformTypeIdentifiers

/// Resumable 8 MB chunked uploads over a background `URLSession` with pinning and client certificate.
/// Survives bad networks, backgrounding, app kill, and Mac service restarts.
@Observable
final class Uploads: NSObject {
    static let shared = Uploads()
    static let partSize: Int64 = 8 * 1024 * 1024
    /// Parts handed to iOS at once. In the background iOS wakes the app rarely, so it needs more to work on.
    private var window: Int { UIApplication.shared.applicationState == .background ? 24 : 4 }
    static let sessionIdentifier = "com.codenameakshay.plasticremote.uploads"

    /// Set by `AppDelegate` when iOS wakes the app for background session events.
    static var backgroundCompletionHandler: (() -> Void)?

    struct NewProjectSpec: Codable, Equatable, Sendable {
        var name: String
        var width: Int64
        var height: Int64
        var fps: Int64
    }

    enum State: String, Codable, Equatable, Sendable {
        case preparing, uploading, finishing, paused, failed, done
    }

    struct Item: Identifiable, Codable, Equatable, Sendable {
        var id: String
        var name: String
        var localFile: String
        var size: Int64
        var sha256: String?
        var projectID: String?
        var newProject: NewProjectSpec?
        var place: Bool
        var atFlicks: Int64?
        var relinkMediaID: String?
        var serverID: String?
        var partsTotal: Int
        var receivedParts: [Int]
        var state: State
        var error: String?
        var createdMediaID: String?
        var createdProjectID: String?
        /// Files chosen together. The Mac puts their clips one after another.
        var batch: String?
        /// What the Mac does with the finished file: `checking`, `converting` or `adding`.
        var stage: String?
        /// A portable project, which the Mac opens as a project of its own. Nil in a queue from an older version.
        var archive: Bool?
        /// The file is a song for under the video.
        var music: Song?

        var progress: Double {
            if state == .done { return 1 }
            guard partsTotal > 0 else { return 0 }
            return Double(receivedParts.count) / Double(partsTotal)
        }

        var statusText: String {
            switch state {
            case .preparing: "Preparing…"
            case .uploading: "Uploading \(receivedParts.count)/\(partsTotal)"
            case .finishing:
                switch stage {
                case "converting": "Converting on Mac…"
                case "adding": "Adding…"
                default: "Checking on Mac…"
                }
            case .paused: "Paused (\(receivedParts.count)/\(partsTotal))"
            case .failed: error ?? "Upload failed"
            case .done: "Added"
            }
        }
    }

    struct Song: Codable, Equatable, Sendable {
        var volume: Int64
        var underSpeech: Bool
        /// Replaces existing unlocked music from the playhead on, only once the song is ready on the Mac.
        var replace: Bool?
    }

    static func newBatch() -> String { String(UUID().uuidString.lowercased().filter { $0 != "-" }.prefix(12)) }

    private(set) var items: [Item] = []
    @ObservationIgnored var link: MacLink?
    /// Files that Photos still has to hand over. From iCloud that can take minutes.
    struct Gathering: Equatable {
        let projectID: String?
        var done: Int
        let total: Int
    }
    struct GatherWarning: Equatable, Identifiable {
        let id = UUID()
        let projectID: String?
        let message: String
    }

    private(set) var gathered: [UUID: Gathering] = [:]
    /// Shown after returning to the app when Photos could not hand over every picked item before suspension.
    private(set) var gatherWarning: GatherWarning?

    func dismissGatherWarning() { gatherWarning = nil }

    nonisolated static func missingMessage(missing: Int, total: Int) -> String? {
        guard missing > 0 else { return nil }
        if total <= 1 || missing == 1 {
            return "1 item from Photos could not be added before Plastic was paused. Pick it again."
        }
        return "\(missing) of \(total) items from Photos could not be added before Plastic was paused. Pick them again."
    }

    /// Incremented every time an upload finishes so SwiftUI views can react with `.onChange`.
    private(set) var lastFinished: FinishedEvent?

    struct FinishedEvent: Equatable {
        let seq: Int
        let result: JSON
        let archive: Bool
    }

    @ObservationIgnored private var nextFinishedSeq = 0
    private nonisolated static let log = Logger(subsystem: "com.codenameakshay.plasticremote", category: "uploads")

    @ObservationIgnored private var bgSession: URLSession!
    @ObservationIgnored private var readyTask: Task<Void, Never>?
    /// Parts iOS is sending now, keyed by task identifier so an old cancelled task never removes a newer one's slot or file.
    @ObservationIgnored private var inFlightTasks: [Int: (id: String, part: Int, file: URL?)] = [:]
    /// Parts currently being sliced to disk before their upload task exists.
    @ObservationIgnored private var preparingParts: [String: Set<Int>] = [:]
    /// Active `/finish` HTTP sessions so a host change can cancel one stuck on a dead address.
    @ObservationIgnored private var finishSessions: [String: (url: URL, session: URLSession)] = [:]
    @ObservationIgnored private var driving: Set<String> = []
    @ObservationIgnored private var retries: [String: Int] = [:]
    @ObservationIgnored private let queueFile: URL
    @ObservationIgnored private let folder: URL
    @ObservationIgnored private var macPin: Pin?
    @ObservationIgnored private var macPublicID: String?

    override init() {
        folder = URL.applicationSupportDirectory.appending(path: "plastic-uploads", directoryHint: .isDirectory)
        queueFile = folder.appending(path: "queue.json")
        super.init()
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        items = (try? JSONDecoder().decode([Item].self, from: Data(contentsOf: queueFile))) ?? []
        if let mac = PairedMac.saved() {
            macPin = mac.pin
            macPublicID = mac.publicID
        }
        let config = URLSessionConfiguration.background(withIdentifier: Self.sessionIdentifier)
        config.isDiscretionary = false
        config.sessionSendsLaunchEvents = true
        config.waitsForConnectivity = true
        config.tlsMinimumSupportedProtocolVersion = .TLSv13
        config.httpMaximumConnectionsPerHost = 4
        bgSession = URLSession(configuration: config, delegate: self, delegateQueue: nil)
        readyTask = Task {
            for task in await bgSession.allTasks where task.state == .running || task.state == .suspended {
                if let (id, part) = Self.name(task.taskDescription) {
                    inFlightTasks[task.taskIdentifier] = (id, part, nil)
                }
            }
            resumeAll()
        }
    }

    private func flyingParts(for id: String) -> Set<Int> {
        var parts = preparingParts[id, default: []]
        for entry in inFlightTasks.values where entry.id == id { parts.insert(entry.part) }
        return parts
    }

    nonisolated static func needsMove(taskURL: URL?, targetURL: URL?) -> Bool {
        guard let taskURL, let targetURL else { return false }
        return taskURL.host()?.lowercased() != targetURL.host()?.lowercased() || taskURL.port != targetURL.port
    }

    private nonisolated static func name(_ description: String?) -> (id: String, part: Int)? {
        guard let description, let split = description.lastIndex(of: ":"), let part = Int(description[description.index(after: split)...]) else { return nil }
        return (String(description[..<split]), part)
    }

    func attach(link: MacLink) {
        self.link = link
        if let mac = link.mac {
            macPin = mac.pin
            macPublicID = mac.publicID
        } else {
            macPin = nil
            macPublicID = nil
        }
        guard link.phase != .removed, link.phase != .unpaired else { return }
        if link.phase == .online, let target = link.web?.url("/") { move(to: target) }
        resumeAll()
    }

    /// iOS sends a part to the address it began with, for hours if it has to. After a network change the Mac is at
    /// another one, so those parts start again there.
    private func move(to target: URL) {
        for (id, entry) in finishSessions where Self.needsMove(taskURL: entry.url, targetURL: target) {
            entry.session.invalidateAndCancel()
            finishSessions[id] = nil
        }
        Task {
            for task in await bgSession.allTasks
            where (task.state == .running || task.state == .suspended) && Self.needsMove(taskURL: task.originalRequest?.url, targetURL: target) {
                task.cancel()
            }
        }
    }

    func resumeAll() {
        for item in items where item.state == .preparing || item.state == .uploading || item.state == .finishing {
            Task { await drive(item.id) }
        }
    }

    // MARK: Enqueue

    /// Copies (or moves a temp file) into private storage and queues a resumable upload.
    @discardableResult
    func enqueue(
        fileURL: URL,
        suggestedName: String? = nil,
        projectID: String? = nil,
        newProject: NewProjectSpec? = nil,
        place: Bool = false,
        atFlicks: Int64? = nil,
        relinkMediaID: String? = nil,
        batch: String? = nil,
        archive: Bool = false,
        music: Song? = nil,
        moveIfTemp: Bool = false
    ) throws -> String {
        let localID = "up-\(UUID().uuidString.replacingOccurrences(of: "-", with: "").prefix(20).lowercased())"
        let itemDir = folder.appending(path: localID, directoryHint: .isDirectory)
        try FileManager.default.createDirectory(at: itemDir, withIntermediateDirectories: true)
        let ext = fileURL.pathExtension
        let safeName = (suggestedName ?? fileURL.lastPathComponent).isEmpty ? "upload.\(ext)" : (suggestedName ?? fileURL.lastPathComponent)
        let dest = itemDir.appending(path: ext.isEmpty ? "source" : "source.\(ext)")
        let scoped = fileURL.startAccessingSecurityScopedResource()
        defer { if scoped { fileURL.stopAccessingSecurityScopedResource() } }
        if FileManager.default.fileExists(atPath: dest.path()) {
            try FileManager.default.removeItem(at: dest)
        }
        do { try Self.bring(fileURL, to: dest, move: moveIfTemp) } catch {
            try? FileManager.default.removeItem(at: itemDir)
            throw error
        }
        let values = try dest.resourceValues(forKeys: [.fileSizeKey])
        let size = Int64(values.fileSize ?? 0)
        guard size > 0 else {
            try? FileManager.default.removeItem(at: itemDir)
            throw MacLink.MacError(errorDescription: "That file is empty.")
        }
        let parts = Int((size + Self.partSize - 1) / Self.partSize)
        let item = Item(
            id: localID,
            name: safeName,
            localFile: dest.lastPathComponent,
            size: size,
            sha256: nil,
            projectID: projectID,
            newProject: newProject,
            place: place,
            atFlicks: atFlicks,
            relinkMediaID: relinkMediaID,
            serverID: nil,
            partsTotal: parts,
            receivedParts: [],
            state: .preparing,
            error: nil,
            createdMediaID: nil,
            createdProjectID: nil,
            batch: batch,
            archive: archive,
            music: music
        )
        items.append(item)
        // Not in the list on disk means gone with the app, so the caller must keep its original.
        do { try persist() } catch {
            items.removeLast()
            try? FileManager.default.removeItem(at: itemDir)
            throw MacLink.MacError(errorDescription: "This iPhone can't save the upload. Free some space, then try again.")
        }
        Self.log.info("queued \(localID, privacy: .public) \(size) bytes")
        Task { await drive(localID) }
        return localID
    }

    /// Moves or copies a file into the queue. A file that cannot be moved is copied, and one that cannot be copied stays.
    nonisolated static func bring(_ file: URL, to dest: URL, move: Bool) throws {
        if move, (try? FileManager.default.moveItem(at: file, to: dest)) != nil { return }
        try FileManager.default.copyItem(at: file, to: dest)
        if move { try? FileManager.default.removeItem(at: file) }
    }

    /// iOS can hand over a copy in an Inbox folder of this app, which nobody else removes. Any other file is the user's.
    nonisolated static func isInboxCopy(_ file: URL, home: URL = .homeDirectory) -> Bool {
        let file = file.resolvingSymlinksInPath().pathComponents, home = home.resolvingSymlinksInPath().pathComponents
        return file.starts(with: home) && file.dropFirst(home.count).dropLast().contains { $0.hasSuffix("Inbox") }
    }

    /// Removes an inbox copy, and its temporary `*-Inbox` folder when we made one for it.
    nonisolated static func removeInboxCopy(_ file: URL, home: URL = .homeDirectory) {
        guard isInboxCopy(file, home: home) else { return }
        let fm = FileManager.default
        try? fm.removeItem(at: file)
        let parent = file.deletingLastPathComponent()
        let temp = URL.temporaryDirectory.resolvingSymlinksInPath().pathComponents
        let parentParts = parent.resolvingSymlinksInPath().pathComponents
        if parent.lastPathComponent.hasSuffix("-Inbox"), parentParts.starts(with: temp), parentParts.count > temp.count {
            try? fm.removeItem(at: parent)
        }
    }

    /// Loads original-quality photos or videos from `PhotosPickerItem`s and queues each one.
    /// `preloaded` supplies files that were already transferred (for example to read the first video's shape)
    /// so they are moved directly instead of copied a second time.
    func enqueue(
        photos: [PhotosPickerItem],
        projectID: String? = nil,
        newProject: NewProjectSpec? = nil,
        place: Bool = false,
        atFlicks: Int64? = nil,
        relinkMediaID: String? = nil,
        preloaded: [Int: PickedMediaFile] = [:]
    ) async -> [String] {
        var created: [String] = []
        var unused = preloaded
        let bgGuard = GatherBackgroundGuard()
        bgGuard.begin()
        defer {
            bgGuard.end()
            for file in unused.values { try? FileManager.default.removeItem(at: file.url) }
        }
        let gathering = UUID()
        gathered[gathering] = Gathering(projectID: projectID, done: 0, total: photos.count)
        defer { gathered[gathering] = nil }
        let batch = photos.count > 1 ? Self.newBatch() : nil
        for (index, photo) in photos.enumerated() {
            // What Photos handed over before still goes.
            if bgGuard.expired, unused[index] == nil { continue }
            gathered[gathering]?.done = index
            var picked: URL?
            do {
                let transferred: PickedMediaFile
                if let already = unused.removeValue(forKey: index) {
                    transferred = already
                } else {
                    guard let loaded = try await photo.loadTransferable(type: PickedMediaFile.self) else {
                        throw MacLink.MacError(errorDescription: "Photos could not hand over this item.")
                    }
                    transferred = loaded
                }
                picked = transferred.url
                let id = try enqueue(
                    fileURL: transferred.url,
                    suggestedName: transferred.filename ?? "photo-\(index + 1).\(transferred.url.pathExtension)",
                    projectID: projectID,
                    newProject: newProject,
                    place: place,
                    atFlicks: atFlicks,
                    relinkMediaID: relinkMediaID,
                    batch: batch,
                    moveIfTemp: true
                )
                created.append(id)
            } catch {
                // It is still in Photos, and a copy that nobody knows of would fill the phone.
                if let picked { try? FileManager.default.removeItem(at: picked) }
                let failID = "fail-\(UUID().uuidString.prefix(8))"
                items.append(Item(
                    id: failID, name: "Media \(index + 1)", localFile: "", size: 0,
                    sha256: nil, projectID: projectID, newProject: newProject, place: place,
                    atFlicks: atFlicks, relinkMediaID: relinkMediaID, serverID: nil,
                    partsTotal: 0, receivedParts: [], state: .failed,
                    error: error.localizedDescription, createdMediaID: nil, createdProjectID: nil
                ))
                save()
            }
        }
        let missing = photos.count - created.count
        if bgGuard.expired, let message = Self.missingMessage(missing: missing, total: photos.count) {
            gatherWarning = GatherWarning(projectID: projectID, message: message)
            Away.shared.say("photos-missing-\(gathering.uuidString)", "Photos import stopped early", message)
        }
        return created
    }

    /// Holds an iOS background task assertion while Photos hands over picked items.
    private final class GatherBackgroundGuard {
        private(set) var expired = false
        private var taskID = UIBackgroundTaskIdentifier.invalid

        func begin() {
            taskID = UIApplication.shared.beginBackgroundTask(withName: "photos-import") { [weak self] in
                MainActor.assumeIsolated {
                    self?.expired = true
                    self?.end()
                }
            }
        }

        func end() {
            guard taskID != .invalid else { return }
            let ended = taskID
            taskID = .invalid
            UIApplication.shared.endBackgroundTask(ended)
        }
    }

    // MARK: Controls

    func pause(_ id: String) {
        guard let idx = index(id) else { return }
        items[idx].state = .paused
        save()
        Task {
            let tasks = await bgSession.allTasks
            for task in tasks where task.taskDescription?.hasPrefix("\(id):") == true {
                task.cancel()
            }
        }
        resumeAll()
    }

    func resume(_ id: String) {
        guard let idx = index(id) else { return }
        // A retry after failure re-registers idempotently via client_id so a cleaned-up Mac folder still recovers.
        if items[idx].state == .failed { items[idx].serverID = nil }
        items[idx].error = nil
        retries[id] = nil
        items[idx].state = items[idx].serverID == nil ? .preparing : .uploading
        save()
        Task { await drive(id) }
    }

    func retry(_ id: String) { resume(id) }

    func cancel(_ id: String) {
        guard let idx = index(id) else { return }
        let serverID = items[idx].serverID
        items.remove(at: idx)
        save()
        try? FileManager.default.removeItem(at: itemDir(id))
        Task {
            let tasks = await bgSession.allTasks
            for task in tasks where task.taskDescription?.hasPrefix("\(id):") == true {
                task.cancel()
            }
            if let serverID, let web = link?.web, let url = web.url("/v1/uploads/\(serverID)") {
                let session = web.session()
                defer { session.finishTasksAndInvalidate() }
                var req = URLRequest(url: url)
                req.httpMethod = "DELETE"
                _ = try? await session.data(for: req)
            }
        }
        resumeAll()
    }

    func dismissDone() {
        items.removeAll { $0.state == .done }
        save()
    }

    func items(for projectID: String?) -> [Item] {
        guard let projectID else { return items }
        return items.filter { $0.projectID == projectID || $0.createdProjectID == projectID }
    }

    // MARK: Upload engine

    /// Moves one upload forward from whatever state it is in. Safe to call at any time.
    private func drive(_ id: String) async {
        await readyTask?.value
        if let link, link.phase == .removed || link.phase == .unpaired { return }
        // iOS can wake the app only for uploads, before anything has connected. The saved address is enough then.
        guard let web = link?.web ?? PairedMac.saved().map({ Web(mac: $0, host: $0.lastHost) }), driving.insert(id).inserted else { return }
        defer { driving.remove(id) }
        if let mac = link?.mac { (macPin, macPublicID) = (mac.pin, mac.publicID) }
        do {
            guard let item = active(id) else { return }
            if item.sha256 == nil {
                if let whole = await Self.wholePicture(sourceURL(item)) {
                    let old = sourceURL(item)
                    let size = Int64((try? whole.resourceValues(forKeys: [.fileSizeKey]))?.fileSize ?? 0)
                    update(id) {
                        $0.name = ($0.name as NSString).deletingPathExtension + "." + whole.pathExtension
                        $0.localFile = whole.lastPathComponent
                        $0.size = size
                        $0.partsTotal = Int((size + Self.partSize - 1) / Self.partSize)
                    }
                    try? FileManager.default.removeItem(at: old)
                }
                guard let item = active(id) else { return }
                let digest = try await Self.sha256(fileURL: sourceURL(item))
                update(id) { $0.sha256 = digest }
                Self.log.info("hashed \(id, privacy: .public)")
            }
            guard let item = active(id) else { return }
            // The Mac knows best which parts it has, also after it restarted or this app was killed.
            if flyingParts(for: id).isEmpty {
                let status = if let server = item.serverID { try await fetchStatus(web: web, serverID: server) } else { try await createOnMac(web: web, item: item) }
                if status["state"] == "finished", !status["result"].isNull { complete(id, result: status["result"]); return }
                update(id) {
                    $0.serverID = status["id"].string ?? id
                    $0.receivedParts = (status["received"].array ?? []).compactMap { $0.int.map(Int.init) }
                    $0.state = .uploading
                }
            }
            guard let item = active(id) else { return }
            let missing = (0..<item.partsTotal).filter { !item.receivedParts.contains($0) }
            if missing.isEmpty {
                if !waitsForEarlier(id) { try await finishOnMac(web: web, id: id) }
                return
            }
            let flying = flyingParts(for: id)
            for part in missing.filter({ !flying.contains($0) }).prefix(max(0, window - flying.count)) {
                try await startPart(web: web, item: item, part: part)
            }
        } catch { stumble(id, error) }
    }

    private func active(_ id: String) -> Item? {
        index(id).map { items[$0] }.flatMap { [.preparing, .uploading, .finishing].contains($0.state) ? $0 : nil }
    }

    /// Clips of one batch go on the timeline in the order they were chosen, so a file waits for those before it.
    private func waitsForEarlier(_ id: String) -> Bool {
        guard let at = index(id), items[at].place, let batch = items[at].batch else { return false }
        return items[..<at].contains { $0.batch == batch && active($0.id) != nil }
    }

    private func update(_ id: String, _ change: (inout Item) -> Void) {
        guard let i = index(id) else { return }
        change(&items[i])
        save()
    }

    /// Only a refusal from the Mac fails an upload. Anything else is the network, and it tries again by itself.
    private func stumble(_ id: String, _ error: Error) {
        guard active(id) != nil else { return }
        if error is MacLink.MacError || error is CocoaError {
            update(id) { $0.state = .failed; $0.error = error.localizedDescription }
            resumeAll()
            return
        }
        let tries = retries[id, default: 0]
        retries[id] = tries + 1
        Task {
            try? await Task.sleep(for: .seconds(min(30, 1 << min(tries, 5))))
            await drive(id)
        }
    }

    private func createOnMac(web: Web, item: Item) async throws -> JSON {
        guard let url = web.url("/v1/uploads") else { throw MacLink.Offline() }
        var body: JSON = [
            "client_id": .string(item.id),
            "name": .string(item.name),
            "size": .int(item.size),
            "place": .bool(item.place),
        ]
        if let projectID = item.projectID { body["project"] = .string(projectID) }
        if let newProj = item.newProject {
            body["new_project"] = [
                "name": .string(newProj.name),
                "width": .int(newProj.width),
                "height": .int(newProj.height),
                "fps": .int(newProj.fps),
            ]
        }
        if let at = item.atFlicks { body["at"] = .int(at) }
        if let relink = item.relinkMediaID { body["relink_media"] = .string(relink) }
        if item.archive == true { body["archive"] = true }
        if let music = item.music {
            var payload: JSON = ["volume": .int(music.volume), "under_speech": .bool(music.underSpeech)]
            if music.replace == true { payload["replace"] = true }
            body["music"] = payload
        }
        if let batch = item.batch { body["batch"] = .string(batch) }
        let session = web.session()
        defer { session.finishTasksAndInvalidate() }
        var req = URLRequest(url: url)
        req.httpMethod = "POST"
        req.setValue("application/json", forHTTPHeaderField: "Content-Type")
        req.httpBody = body.data
        let (data, response) = try await session.data(for: req)
        try Web.check(response, data)
        return try JSON(data)
    }

    private func fetchStatus(web: Web, serverID: String) async throws -> JSON {
        let data = try await web.data("/v1/uploads/\(serverID)")
        return try JSON(data)
    }

    private func startPart(web: Web, item: Item, part: Int) async throws {
        guard let serverID = item.serverID, let url = web.url("/v1/uploads/\(serverID)/\(part)") else {
            throw MacLink.Offline()
        }
        // Each attempt uses its own file so a late cancel of an earlier attempt never deletes this one.
        let chunkURL = itemDir(item.id).appending(path: "part-\(part)-\(UUID().uuidString.prefix(8)).bin")
        let offset = Int64(part) * Self.partSize
        let length = min(Self.partSize, item.size - offset)
        let source = sourceURL(item)
        preparingParts[item.id, default: []].insert(part)
        defer { preparingParts[item.id]?.remove(part) }
        do {
            try await Self.writePart(source: source, to: chunkURL, offset: offset, length: length)
        } catch {
            try? FileManager.default.removeItem(at: chunkURL)
            throw error
        }
        guard active(item.id) != nil else {
            try? FileManager.default.removeItem(at: chunkURL)
            return
        }

        var req = URLRequest(url: url)
        req.httpMethod = "PUT"
        req.setValue("application/octet-stream", forHTTPHeaderField: "Content-Type")
        let task = bgSession.uploadTask(with: req, fromFile: chunkURL)
        task.taskDescription = "\(item.id):\(part)"
        inFlightTasks[task.taskIdentifier] = (item.id, part, chunkURL)
        task.resume()
        Self.log.info("sending \(item.id, privacy: .public) part \(part)")
    }

    @concurrent private nonisolated static func writePart(source: URL, to chunkURL: URL, offset: Int64, length: Int64) async throws {
        let handle = try FileHandle(forReadingFrom: source)
        defer { try? handle.close() }
        try handle.seek(toOffset: UInt64(max(0, offset)))
        let chunk = try handle.read(upToCount: max(0, Int(length))) ?? Data()
        try chunk.write(to: chunkURL, options: .atomic)
    }

    private func finishOnMac(web: Web, id: String) async throws {
        guard let i = index(id), let serverID = items[i].serverID, let sha = items[i].sha256,
              let url = web.url("/v1/uploads/\(serverID)/finish") else { return }
        items[i].state = .finishing
        items[i].stage = nil
        save()
        // A conversion can take minutes. The answer comes at its end, so ask in between what is going on.
        let watch = Task {
            while !Task.isCancelled {
                try? await Task.sleep(for: .seconds(2))
                guard !Task.isCancelled, let status = try? await fetchStatus(web: web, serverID: serverID) else { continue }
                if active(id)?.state == .finishing { update(id) { $0.stage = status["stage"].string } }
            }
        }
        defer { watch.cancel() }
        let session = web.session()
        finishSessions[id] = (url, session)
        defer {
            if finishSessions[id]?.session === session { finishSessions[id] = nil }
            session.finishTasksAndInvalidate()
        }
        var req = URLRequest(url: url)
        req.httpMethod = "POST"
        req.setValue("application/json", forHTTPHeaderField: "Content-Type")
        req.timeoutInterval = 300
        req.httpBody = (["sha256": .string(sha)] as JSON).data
        let (data, response) = try await session.data(for: req)
        try Web.check(response, data)
        complete(id, result: try JSON(data))
    }

    private func complete(_ id: String, result: JSON) {
        guard let i = index(id) else { return }
        items[i].state = .done
        Self.log.info("finished \(id, privacy: .public)")
        items[i].createdMediaID = result["media_id"].string
        items[i].createdProjectID = result["project"].string
        items[i].error = nil
        items.removeAll { $0.state == .done && $0.id != id }
        save()
        try? FileManager.default.removeItem(at: itemDir(id))
        resumeAll()
        nextFinishedSeq &+= 1
        lastFinished = FinishedEvent(seq: nextFinishedSeq, result: result, archive: items.first { $0.id == id }?.archive == true)
    }

    /// iPhone photos are stored in tiles and turned by a tag, which not every converter reads. The phone does it right,
    /// so it sends the whole upright picture. `nil` leaves the file to the Mac.
    @concurrent nonisolated static func wholePicture(_ file: URL) async -> URL? {
        guard ["heic", "heif"].contains(file.pathExtension.lowercased()), let source = CGImageSourceCreateWithURL(file as CFURL, nil) else { return nil }
        let index = CGImageSourceGetPrimaryImageIndex(source)
        guard let facts = CGImageSourceCopyPropertiesAtIndex(source, index, nil) as? [CFString: Any],
              let width = facts[kCGImagePropertyPixelWidth] as? Int, let height = facts[kCGImagePropertyPixelHeight] as? Int,
              let picture = CGImageSourceCreateThumbnailAtIndex(source, index, [
                  kCGImageSourceCreateThumbnailFromImageAlways: true, kCGImageSourceCreateThumbnailWithTransform: true,
                  kCGImageSourceThumbnailMaxPixelSize: max(width, height),
              ] as CFDictionary) else { return nil }
        let type: UTType = facts[kCGImagePropertyHasAlpha] as? Bool == true ? .png : .jpeg
        let target = file.deletingPathExtension().appendingPathExtension(type == .png ? "png" : "jpg")
        guard let out = CGImageDestinationCreateWithURL(target as CFURL, type.identifier as CFString, 1, nil) else { return nil }
        CGImageDestinationAddImage(out, picture, [
            kCGImageDestinationLossyCompressionQuality: 0.95, kCGImageDestinationOptimizeColorForSharing: true,
        ] as CFDictionary)
        return CGImageDestinationFinalize(out) ? target : nil
    }

    @concurrent private nonisolated static func sha256(fileURL: URL) async throws -> String {
        let handle = try FileHandle(forReadingFrom: fileURL)
        defer { try? handle.close() }
        var hasher = SHA256()
        while let chunk = try handle.read(upToCount: 1024 * 1024), !chunk.isEmpty {
            hasher.update(data: chunk)
        }
        return hasher.finalize().map { String(format: "%02x", $0) }.joined()
    }

    private func index(_ id: String) -> Int? { items.firstIndex { $0.id == id } }
    private func itemDir(_ id: String) -> URL { folder.appending(path: id, directoryHint: .isDirectory) }
    private func sourceURL(_ item: Item) -> URL { itemDir(item.id).appending(path: item.localFile) }

    private func save() { try? persist() }

    private func persist() throws {
        try JSONEncoder().encode(items).write(
            to: queueFile,
            options: [.atomic, .completeFileProtectionUntilFirstUserAuthentication]
        )
    }
}

// MARK: URLSession background delegate

extension Uploads: URLSessionTaskDelegate, URLSessionDelegate {
    nonisolated func urlSession(
        _ session: URLSession,
        task: URLSessionTask,
        didCompleteWithError error: Error?
    ) {
        guard let (id, part) = Self.name(task.taskDescription) else { return }
        let status = (task.response as? HTTPURLResponse)?.statusCode ?? 0
        let cancelled = (error as? URLError)?.code == .cancelled
        let taskID = task.taskIdentifier
        Self.log.info("sent \(id, privacy: .public) part \(part) status \(status)")
        Task { @MainActor in
            let entry = self.inFlightTasks.removeValue(forKey: taskID)
            if let file = entry?.file {
                try? FileManager.default.removeItem(at: file)
            } else if !self.flyingParts(for: id).contains(part) {
                try? FileManager.default.removeItem(at: self.itemDir(id).appending(path: "part-\(part).bin"))
            }
            if cancelled {
                // If the user resumed immediately after pausing, kick the engine now that this slot freed up.
                if self.active(id) != nil { await self.drive(id) }
                return
            }
            guard self.active(id) != nil else { return }
            if (200..<300).contains(status), error == nil {
                self.retries[id] = nil
                self.update(id) { if !$0.receivedParts.contains(part) { $0.receivedParts.append(part) } }
                await self.drive(id)
            } else if status == 507 {
                self.update(id) { $0.state = .failed; $0.error = "Your Mac is out of space. Free some, then try again." }
                self.resumeAll()
            } else {
                // Asking the Mac what it has settles whether this part arrived.
                self.stumble(id, error ?? URLError(.badServerResponse))
            }
        }
    }

    nonisolated func urlSessionDidFinishEvents(forBackgroundURLSession session: URLSession) {
        Task { @MainActor in
            Self.backgroundCompletionHandler?()
            Self.backgroundCompletionHandler = nil
        }
    }

    nonisolated func urlSession(
        _ session: URLSession,
        didReceive challenge: URLAuthenticationChallenge
    ) async -> (URLSession.AuthChallengeDisposition, URLCredential?) {
        let (pin, publicID) = await MainActor.run { (self.macPin, self.macPublicID) }
        switch challenge.protectionSpace.authenticationMethod {
        case NSURLAuthenticationMethodServerTrust:
            guard let trust = challenge.protectionSpace.serverTrust,
                  let pin, pin.matches(trust) else { return (.cancelAuthenticationChallenge, nil) }
            return (.useCredential, URLCredential(trust: trust))
        case NSURLAuthenticationMethodClientCertificate:
            guard let publicID, let identity = PhoneKey.identity(for: publicID) else {
                return (.performDefaultHandling, nil)
            }
            return (.useCredential, URLCredential(identity: identity, certificates: nil, persistence: .forSession))
        default:
            return (.performDefaultHandling, nil)
        }
    }
}

/// Transfers original-quality photo or video files from `PhotosPicker`.
nonisolated struct PickedMediaFile: Transferable {
    let url: URL
    let filename: String?

    static var transferRepresentation: some TransferRepresentation {
        FileRepresentation(contentType: .movie) { file in
            SentTransferredFile(file.url)
        } importing: { received in
            let name = received.file.lastPathComponent
            let ext = received.file.pathExtension.isEmpty ? "mov" : received.file.pathExtension
            let dest = FileManager.default.temporaryDirectory.appending(path: "pick-\(UUID().uuidString).\(ext)")
            try FileManager.default.copyItem(at: received.file, to: dest)
            return Self(url: dest, filename: name)
        }
        FileRepresentation(contentType: .image) { file in
            SentTransferredFile(file.url)
        } importing: { received in
            let name = received.file.lastPathComponent
            let ext = received.file.pathExtension.isEmpty ? "heic" : received.file.pathExtension
            let dest = FileManager.default.temporaryDirectory.appending(path: "pick-\(UUID().uuidString).\(ext)")
            try FileManager.default.copyItem(at: received.file, to: dest)
            return Self(url: dest, filename: name)
        }
        FileRepresentation(contentType: .audio) { file in
            SentTransferredFile(file.url)
        } importing: { received in
            let name = received.file.lastPathComponent
            let ext = received.file.pathExtension.isEmpty ? "m4a" : received.file.pathExtension
            let dest = FileManager.default.temporaryDirectory.appending(path: "pick-\(UUID().uuidString).\(ext)")
            try FileManager.default.copyItem(at: received.file, to: dest)
            return Self(url: dest, filename: name)
        }
    }
}
