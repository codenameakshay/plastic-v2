import CryptoKit
import Foundation
import Observation
import os
import UIKit

/// Cached project list and recently opened project documents for offline launch and editing.
nonisolated enum ProjectCache {
    static let maxDocuments = 20
    static var defaultRoot: URL { URL.applicationSupportDirectory.appending(path: "plastic-cache", directoryHint: .isDirectory) }
    static var defaultPosterRoot: URL { URL.cachesDirectory.appending(path: "plastic-art", directoryHint: .isDirectory) }
    /// A large project takes long to write, so that happens off the main thread, in the order it was asked for.
    private static let queue = DispatchQueue(label: "plastic-cache", qos: .userInitiated)
    static func later(_ work: @escaping @Sendable () -> Void) { queue.async(execute: work) }
    /// Reads and parses a copy, after what is still being written.
    @concurrent static func snapshot(for projectID: String, macID: String, root: URL = defaultRoot) async -> JSON? {
        guard let data = queue.sync(execute: { loadSnapshot(for: projectID, macID: macID, root: root) }),
              let snapshot = try? JSON(data), snapshot["project"].object != nil else { return nil }
        return snapshot
    }

    static func saveLibrary(_ reply: JSON, macID: String, root: URL = defaultRoot) {
        let dir = macDir(macID, root: root)
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        try? reply.data.write(to: dir.appending(path: "library.json"), options: [.atomic, .completeFileProtectionUntilFirstUserAuthentication])
        // A project's ID comes from its folder. A new one in the folder of a deleted one must not open as the old one.
        let docs = docsDir(macID, root: root)
        let there = Set(((reply["projects"].array ?? []) + (reply["elsewhere"].array ?? [])).compactMap { $0["id"].string })
        let index = readIndex(docs)
        let kept = index.filter { there.contains($0.key) }
        guard kept.count < index.count else { return }
        writeIndex(kept, to: docs)
        for id in index.keys where kept[id] == nil { try? FileManager.default.removeItem(at: docs.appending(path: docFilename(id))) }
    }

    static func loadLibrary(macID: String, root: URL = defaultRoot) -> JSON? {
        let file = macDir(macID, root: root).appending(path: "library.json")
        guard let data = try? Data(contentsOf: file) else { return nil }
        return try? JSON(data)
    }

    static func cachedProjectIDs(macID: String, root: URL = defaultRoot) -> Set<String> {
        let docs = docsDir(macID, root: root)
        let index = readIndex(docs)
        return Set(index.keys.filter { FileManager.default.fileExists(atPath: docs.appending(path: docFilename($0)).path(percentEncoded: false)) })
    }

    static func loadSnapshot(for projectID: String, macID: String, root: URL = defaultRoot) -> Data? {
        let file = docsDir(macID, root: root).appending(path: docFilename(projectID))
        return try? Data(contentsOf: file)
    }

    /// Writes the new document first, updates the recency index, then removes evicted older documents.
    static func saveSnapshot(
        _ data: Data,
        for projectID: String,
        macID: String,
        now: TimeInterval = Date.now.timeIntervalSince1970,
        maxCount: Int = maxDocuments,
        root: URL = defaultRoot
    ) {
        let docs = docsDir(macID, root: root)
        try? FileManager.default.createDirectory(at: docs, withIntermediateDirectories: true)
        let target = docs.appending(path: docFilename(projectID))
        guard (try? data.write(to: target, options: [.atomic, .completeFileProtectionUntilFirstUserAuthentication])) != nil else { return }
        var index = readIndex(docs)
        index[projectID] = now
        let sorted = index.sorted { $0.value > $1.value }
        let kept = Dictionary(uniqueKeysWithValues: sorted.prefix(max(1, maxCount)).map { ($0.key, $0.value) })
        writeIndex(kept, to: docs)
        // By what is there and not by the index, which can be damaged. What it forgot would stay for good.
        let wanted = Set(kept.keys.map(docFilename) + ["index.json"])
        for name in (try? FileManager.default.contentsOfDirectory(atPath: docs.path(percentEncoded: false))) ?? [] where !wanted.contains(name) {
            try? FileManager.default.removeItem(at: docs.appending(path: name))
        }
    }

    static func touchSnapshot(
        for projectID: String,
        macID: String,
        now: TimeInterval = Date.now.timeIntervalSince1970,
        root: URL = defaultRoot
    ) {
        let docs = docsDir(macID, root: root)
        guard FileManager.default.fileExists(atPath: docs.appending(path: docFilename(projectID)).path(percentEncoded: false)) else { return }
        var index = readIndex(docs)
        index[projectID] = now
        writeIndex(index, to: docs)
    }

    /// Deletes cached project list, cached documents, and cached poster artwork.
    static func clear(root: URL = defaultRoot, posterRoot: URL = defaultPosterRoot) {
        // After the writes under way, or one of them would bring a copy back.
        queue.sync {
            try? FileManager.default.removeItem(at: root)
            try? FileManager.default.removeItem(at: posterRoot)
        }
    }

    private static func macDir(_ macID: String, root: URL) -> URL {
        root.appending(path: safeKey(macID), directoryHint: .isDirectory)
    }

    private static func docsDir(_ macID: String, root: URL) -> URL {
        macDir(macID, root: root).appending(path: "docs", directoryHint: .isDirectory)
    }

    private static func docFilename(_ projectID: String) -> String { "\(safeKey(projectID)).json" }

    private static func safeKey(_ value: String) -> String {
        SHA256.hash(data: Data(value.utf8)).prefix(16).map { String(format: "%02x", $0) }.joined()
    }

    private static func readIndex(_ docs: URL) -> [String: TimeInterval] {
        guard let data = try? Data(contentsOf: docs.appending(path: "index.json")),
              let decoded = try? JSONDecoder().decode([String: TimeInterval].self, from: data) else { return [:] }
        return decoded
    }

    private static func writeIndex(_ index: [String: TimeInterval], to docs: URL) {
        guard let data = try? JSONEncoder().encode(index) else { return }
        try? data.write(to: docs.appending(path: "index.json"), options: [.atomic, .completeFileProtectionUntilFirstUserAuthentication])
    }
}

/// How long things take on this phone. Read with: log show --predicate 'category == "timing"'
nonisolated enum Timing {
    private static let log = Logger(subsystem: "com.codenameakshay.plasticremote", category: "timing")
    static func note(_ what: String, since start: ContinuousClock.Instant) {
        log.notice("\(what, privacy: .public) \((ContinuousClock.now - start) / .milliseconds(1), format: .fixed(precision: 1), privacy: .public) ms")
    }
}

/// One open project: what the Mac holds, plus the edits still on their way there.
@Observable
final class Editor {
    let link: MacLink
    let id: String
    let player: Player
    let jobs: JobStore
    let art: ClipArt
    let timeline = TimelineStore()

    /// What the screen shows: the Mac's project with this phone's unanswered edits on top.
    private(set) var doc = Doc()
    private(set) var loaded = false
    private(set) var problem: String?
    /// The open Mac window has edits that it has not saved, which the phone cannot see.
    private(set) var dirtyOnMac = false
    private(set) var macWindow = MacWindowState()
    var selection: Set<String> = [] {
        didSet {
            // The Mac applies some edits to the first selected clip only. Keep the one chosen first.
            if let lead, selection.contains(lead) { return }
            lead = selection.subtracting(oldValue).min() ?? selection.min()
        }
    }
    /// The clip whose values the panels show when several are selected. Set it only through `choose`.
    private(set) var lead: String?

    /// Makes one of the selected clips the lead, or selects it alone.
    func choose(_ item: String) {
        if !selection.contains(item) { selection = [item] }
        lead = item
    }
    /// What to tell the user. An error stays until it is tapped away, and later messages show below it.
    var notice: Notice? {
        get { failure ?? message }
        set { if newValue?.isError == true { failure = newValue } else { message = newValue } }
    }
    private(set) var failure: Notice?
    private(set) var message: Notice?
    var initialChatDraft: String?
    @ObservationIgnored var onChatEvent: ((JSON) -> Void)?

    struct Notice: Equatable, Identifiable {
        var text: String
        var isError = false
        /// A locked track that stood in the way. The timeline offers to unlock it.
        var unlock: String?
        let id = UUID()
    }

    func dismiss(_ notice: Notice) {
        if failure?.id == notice.id { failure = nil }
        if message?.id == notice.id { message = nil }
    }

    /// An edit the Mac has not confirmed. Saved to disk, so closing the app or losing the network keeps it.
    private struct Pending: Codable {
        var op: String
        var method: String
        var params: Data
        /// Ops that show the likely result until the Mac answers.
        var guess: Data
        /// For undo and redo: the revision on screen when nothing else waited. The Mac refuses a step from another one,
        /// which would take back what someone else did in the meantime.
        var seen: String?
    }

    /// An edit whose RPC reply arrived before `project.changed`, kept until `truth` catches up.
    private struct Settling {
        var op: String
        var revision: String?
        var guess: Data
    }

    /// What to select when the change of an edit is here. Its answer can come first.
    private struct Choice {
        var revision: String?
        var isStep: Bool
        var answer: JSON
        /// The project and the selection when the edit was made.
        var before: Doc
        var chosen: Set<String>
    }

    @ObservationIgnored private var truth = Doc()
    /// The selection at each revision, for undo.
    @ObservationIgnored private var selected: [String: Set<String>] = [:]
    /// Watched by the screen, which says how many edits wait.
    private var pending: [Pending] = []
    /// Edits that the user took back before the Mac heard of them.
    private var takenBack: [Pending] = []
    @ObservationIgnored private var settling: [Settling] = []
    @ObservationIgnored private var seenOps: Set<String> = []
    @ObservationIgnored private var choice: Choice?
    /// The selection when each edit was made.
    @ObservationIgnored private var chosen: [String: Set<String>] = [:]
    @ObservationIgnored private var waiters: [String: CheckedContinuation<JSON, Error>] = [:]
    @ObservationIgnored private var pumping = false
    @ObservationIgnored private var loading: Task<Void, Never>?
    @ObservationIgnored private var closing: Task<Void, Never>?
    @ObservationIgnored private var isLoading = false
    @ObservationIgnored private var loadToken = 0
    @ObservationIgnored private var resyncs = 0
    /// What the Mac saved for the edit before.
    @ObservationIgnored private var answered: String?
    /// Another editor of this project has the waiting edits now.
    @ObservationIgnored private var handedOver = false
    /// No view shows this editor, so it must only finish sending its outbox and never open a player.
    @ObservationIgnored private var closed = false
    /// Last snapshot received from the Mac, so live changes can be persisted back to disk on close.
    @ObservationIgnored private var cachedSnapshot: JSON?
    @ObservationIgnored private var cachedRevision = ""
    /// The Mac that this project is on. After pairing with another one, nothing may be written under that one's name.
    @ObservationIgnored private var cachedMac: String?
    private var loadedFromCache = false
    /// The Mac itself sent this project, so what it says about its window is known too.
    var isCurrent: Bool { loaded && !loadedFromCache }

    private struct WeakEditor { weak var value: Editor? }
    /// Projects that are open on screen, so background delivery never duplicates them.
    private static var active: [String: WeakEditor] = [:]
    /// Projects that are not open but still have edits for the Mac.
    private(set) static var delivering: [String: Editor] = [:]
    /// Says that such an edit was refused, when no editor is there to say it.
    static var onRefused: ((String) -> Void)?

    static func open(_ id: String, link: MacLink) -> Editor {
        delivering.removeValue(forKey: id)?.handedOver = true
        active[id]?.value?.handedOver = true
        return Editor(id: id, link: link)
    }

    /// Sends the edits that an earlier run of the app could not, also when nobody opens their project again.
    static func deliver(link: MacLink) {
        active = active.filter { $0.value.value != nil }
        let files = (try? FileManager.default.contentsOfDirectory(atPath: URL.applicationSupportDirectory.path(percentEncoded: false))) ?? []
        for file in files where file.hasPrefix("edits-") && file.hasSuffix(".json") {
            let id = String(file.dropFirst(6).dropLast(5))
            if delivering[id] != nil || active[id]?.value != nil { continue }
            let editor = Editor(id: id, link: link, background: true)
            if editor.waitingEdits > 0 { delivering[id] = editor }
        }
    }

    /// Restarts background delivery when the Mac comes back online, for example after re-pairing.
    static func resumeDelivering(link: MacLink) {
        deliver(link: link)
        for editor in delivering.values { editor.pump() }
    }

    /// Drops waiting edits when the phone pairs with a different Mac so they are never sent to the wrong machine.
    static func discardAll() {
        for editor in delivering.values {
            editor.handedOver = true
            editor.closed = true
        }
        for entry in active.values {
            entry.value?.handedOver = true
            entry.value?.closed = true
        }
        delivering.removeAll()
        active.removeAll()
        let files = (try? FileManager.default.contentsOfDirectory(atPath: URL.applicationSupportDirectory.path(percentEncoded: false))) ?? []
        for file in files where file.hasPrefix("edits-") && file.hasSuffix(".json") {
            try? FileManager.default.removeItem(at: URL.applicationSupportDirectory.appending(path: file))
        }
    }

    init(id: String, link: MacLink, background: Bool = false) {
        self.id = id
        self.link = link
        self.closed = background
        jobs = JobStore(link: link)
        art = ClipArt(project: id, link: link)
        player = Player(project: id, link: link)
        if !background { Self.active[id] = WeakEditor(value: self) }
        pending = (try? JSONDecoder().decode([Pending].self, from: Data(contentsOf: file))) ?? []
        if !pending.isEmpty { pump() }
        jobs.ended = { [weak self] job in
            guard let self, job.project == self.id, let notice = Self.outcome(of: job) else { return }
            self.notice = notice
        }
        player.onProblem = { [weak self] in self?.notice = Notice(text: $0, isError: true) }
    }

    private var file: URL {
        URL.applicationSupportDirectory.appending(path: "edits-\(id).json")
    }

    var waitingEdits: Int { pending.count }
    var canUndo: Bool { doc.canUndo || !shownPending.isEmpty }
    var canRedo: Bool { doc.canRedo || !takenBack.isEmpty }
    var playhead: Int64 { player.frame * doc.canvas.frame }
    var primary: Item? { selection.count == 1 ? selection.first.flatMap(doc.item) : nil }

    // MARK: Keeping up with the Mac

    static let openTimeout: Duration = .seconds(15)
    struct TooSlow: LocalizedError { var errorDescription: String? }

    /// Whether loading goes on by itself. A project on screen must not stay old after one bad moment, but a refusal
    /// from the Mac would only come again.
    nonisolated static func keepsLoading(loaded: Bool, online: Bool, after error: Error) -> Bool {
        loaded && online && !(error is MacLink.MacError)
    }

    static func withTimeout<T: Sendable>(
        _ duration: Duration,
        message: String,
        operation: @escaping @MainActor () async throws -> T
    ) async throws -> T {
        try await withThrowingTaskGroup(of: T.self) { group in
            group.addTask { try await operation() }
            group.addTask {
                try await Task.sleep(for: duration)
                throw TooSlow(errorDescription: message)
            }
            defer { group.cancelAll() }
            guard let first = try await group.next() else { throw CancellationError() }
            return first
        }
    }

    private func loadCachedIfNeeded() async {
        guard !loaded, let macID = link.mac?.publicID,
              let snapshot = await ProjectCache.snapshot(for: id, macID: macID) else { return }
        guard !loaded, !Task.isCancelled, !closed, !handedOver, link.mac?.publicID == macID else { return }
        truth = Doc(snapshot: snapshot)
        cachedSnapshot = snapshot
        cachedRevision = truth.revision
        cachedMac = macID
        loadedFromCache = true
        loaded = true
        problem = nil
        rebuild()
    }

    /// Keeps the project as it is now for a start without the Mac. Also when the app goes to the background, because
    /// iOS can end it there without a word.
    func keepCopy() {
        guard loaded, !loadedFromCache, !handedOver, truth.revision != cachedRevision,
              let macID = cachedMac, link.mac?.publicID == macID, let snapshot = cachedSnapshot else { return }
        cachedRevision = truth.revision
        let time = UIApplication.shared.beginBackgroundTask(withName: "project-copy")
        ProjectCache.later { [id, truth] in
            ProjectCache.saveSnapshot(Self.snapshot(of: truth, over: snapshot).data, for: id, macID: macID)
            Task { @MainActor in UIApplication.shared.endBackgroundTask(time) }
        }
    }

    /// The last waiting edits went out while no screen showed the project, so the copy does not have them yet.
    private func renewCopy() async {
        guard let macID = link.mac?.publicID, let raw = try? await link.web?.data("/v1/projects/\(id)"),
              closed, !handedOver, link.mac?.publicID == macID else { return }
        ProjectCache.later { [id] in ProjectCache.saveSnapshot(raw, for: id, macID: macID) }
    }

    /// The project as the Mac would send it. `snapshot` has the fields that the phone does not know.
    nonisolated static func snapshot(of truth: Doc, over snapshot: JSON) -> JSON {
        var snapshot = snapshot
        var project = snapshot["project"]
        project["name"] = .string(truth.name)
        project["canvas"] = project["canvas"].merging([
            "width": .number(truth.canvas.width),
            "height": .number(truth.canvas.height),
            "fps": .int(truth.canvas.fps),
        ])
        project["tracks"] = .array(truth.tracks.map { track in
            var obj = track.json
            obj["items"] = .array(track.items.map(\.json))
            return obj
        })
        project["media"] = .object(truth.media)
        project["markers"] = .array(truth.markers)
        snapshot["project"] = project
        snapshot["revision"] = .string(truth.revision)
        snapshot["can_undo"] = .bool(truth.canUndo)
        snapshot["can_redo"] = .bool(truth.canRedo)
        snapshot["frames"] = .int(truth.frames)
        snapshot["mac_window"] = .null
        snapshot["dirty_on_mac"] = .bool(false)
        return snapshot
    }

    func load() {
        guard !closed, !handedOver else { return }
        loading?.cancel()
        loadToken &+= 1
        let token = loadToken
        loading = Task {
            isLoading = true
            defer { if loadToken == token { isLoading = false } }
            await loadCachedIfNeeded()
            if link.phase != .online {
                // With a cached copy open, stay usable offline and wait for the Mac to return.
                if !loaded { problem = MacLink.Offline().localizedDescription }
                return
            }
            // A new try, so the reason why the last one failed is over.
            if !loaded { problem = nil }
            var delay = 0.5
            while !Task.isCancelled, !closed, !handedOver {
                do {
                    let projectID = id
                    let macLink = link
                    var snapshot = try await Self.withTimeout(
                        Self.openTimeout,
                        message: "Your Mac took too long to open this project. Make sure it is awake and try again."
                    ) {
                        try await macLink.ask("project.open", ["project": .string(projectID)], stops: true)
                    }
                    guard let web = link.web else {
                        if !loaded { problem = MacLink.Offline().localizedDescription }
                        return
                    }
                    let macID = link.mac?.publicID
                    if loaded, let now = snapshot["revision"].string, now == truth.revision {
                        // After a short drop nothing changed, so a slow network need not carry the project again.
                        truth.read(status: snapshot)
                        if let macID { ProjectCache.later { ProjectCache.touchSnapshot(for: projectID, macID: macID) } }
                    } else {
                        let raw = try await web.data("/v1/projects/\(id)")
                        try Task.checkCancellation()
                        snapshot = try await Self.parse(raw)
                        try Task.checkCancellation()
                        truth = Doc(snapshot: snapshot)
                        cachedSnapshot = snapshot
                        cachedRevision = truth.revision
                        // The phone may have forgotten this Mac while the project was on its way.
                        if let macID, link.mac?.publicID == macID {
                            cachedMac = macID
                            ProjectCache.later { ProjectCache.saveSnapshot(raw, for: projectID, macID: macID) }
                        }
                    }
                    try Task.checkCancellation()
                    settling.removeAll()
                    loadedFromCache = false
                    dirtyOnMac = snapshot["dirty_on_mac"].bool ?? false
                    if !snapshot["mac_window"].isNull {
                        macWindow = MacWindowState(snapshot["mac_window"])
                        dirtyOnMac = macWindow.open && macWindow.dirty
                    } else {
                        macWindow = MacWindowState()
                    }
                    problem = nil
                    loaded = true
                    rebuild()
                    applyDeferredSelection()
                    if !pending.isEmpty { pump() }
                    await jobs.load()
                    player.open(frames: truth.frames, canvas: truth.canvas)
                    return
                } catch is CancellationError {
                    if !Task.isCancelled, !loaded {
                        problem = "Opening this project was interrupted. Try again."
                    }
                    return
                } catch {
                    // Stay usable if a cached copy is already on screen while offline.
                    if loadedFromCache && link.phase != .online { return }
                    problem = error.localizedDescription
                    guard Self.keepsLoading(loaded: loaded, online: link.phase == .online, after: error) else { return }
                    try? await Task.sleep(for: .seconds(delay))
                    delay = min(delay * 2, 8)
                }
            }
        }
    }

    @concurrent private nonisolated static func parse(_ data: Data) async throws -> JSON { try JSON(data) }

    /// The screen is there, also again after something covered it.
    func appear() {
        guard !handedOver else { return }
        closing?.cancel()
        closing = nil
        closed = false
        if Self.delivering[id] === self { Self.delivering[id] = nil }
        Self.active[id] = WeakEditor(value: self)
        load()
    }

    func close() {
        keepCopy()
        closed = true
        if Self.active[id]?.value === self { Self.active[id] = nil }
        loading?.cancel()
        loading = nil
        isLoading = false
        player.close()
        art.close()
        if !handedOver, !pending.isEmpty {
            if Self.delivering[id] !== self { Self.delivering[id]?.handedOver = true }
            Self.delivering[id] = self
        }
        closing?.cancel()
        closing = nil
        if !handedOver {
            closing = Task {
                guard closed, !handedOver else { return }
                try? await link.ask("project.close", ["project": .string(id)])
            }
        }
    }

    func take(_ event: JSON) {
        jobs.take(event)
        switch event["event"].string {
        case "resync":
            resyncs &+= 1
            if let op = event["op"].string {
                if seenOps.count > 200 { seenOps.removeAll() }
                seenOps.insert(op)
                settling.removeAll { $0.op == op }
            }
            load()
            onChatEvent?(event)
        case "chat.changed" where event["project"].string == id:
            onChatEvent?(event)
        case "project.changed" where event["project"].string == id:
            if let op = event["op"].string {
                if seenOps.count > 200 { seenOps.removeAll() }
                seenOps.insert(op)
                settling.removeAll { $0.op == op }
            }
            guard loaded else { return }
            if truth.take(event) {
                settling.removeAll { $0.revision == truth.revision }
                rebuild()
                applyDeferredSelection()
                player.changed(frames: truth.frames, canvas: truth.canvas)
            } else if isLoading || event["revision"].string != truth.revision {
                load()
            }
        case "problem" where event["project"].string == id:
            notice = Notice(text: event["message"].string ?? "Something went wrong on your Mac.", isError: true)
        case "mac.window" where event["project"].string == id:
            updateMacWindow(event["mac_window"])
        default: break
        }
    }

    /// Pending edits still visible on screen: a waiting undo hides the waiting edit before it, and a redo restores it.
    private var shownPending: [Pending] {
        var shown: [Pending] = []
        var undone: [Pending] = []
        for edit in pending {
            if edit.method == "edit.undo" {
                if let last = shown.popLast() { undone.append(last) }
            } else if edit.method == "edit.redo" {
                if let back = undone.popLast() { shown.append(back) }
            } else {
                undone.removeAll()
                shown.append(edit)
            }
        }
        return shown
    }

    private func rebuild() {
        var next = truth
        for edit in settling {
            for op in (try? JSON(edit.guess))?.array ?? [] { next.guess(op) }
        }
        for edit in shownPending {
            for op in (try? JSON(edit.guess))?.array ?? [] { next.guess(op) }
        }
        doc = next
        selection = selection.filter { doc.item($0) != nil }
    }

    // MARK: Editing

    /// Makes an undoable edit. It shows at once and reaches the Mac when it can.
    func apply(_ ops: [JSON], _ label: String) {
        guard !ops.isEmpty else { return }
        run("edit.apply", ["label": .string(label + " (iPhone)"), "ops": .array(ops)], guess: ops)
    }

    /// Runs an `edit.` method from a button. `done` shows only when the Mac did it; a refusal shows its own notice.
    /// What the Mac says about the result, such as "Split 3 clips.", comes before `done`.
    func run(_ method: String, _ params: JSON = [:], guess: [JSON] = [], done: String? = nil, then: ((JSON) -> Void)? = nil) {
        Task {
            guard let answer = try? await perform(method, params, guess: guess) else { return }
            if let text = answer["note"].string ?? done { notice = Notice(text: text) }
            then?(answer)
        }
    }

    /// Selects what an edit made, or what was selected before an undone one.
    private func select(_ next: Choice) {
        // The user chose something else in the meantime. A late answer must not take that back.
        guard selection == next.chosen.filter({ doc.item($0) != nil }) else { return }
        if next.isStep {
            if let then = next.revision.flatMap({ selected[$0] }) { selection = then.filter { doc.item($0) != nil } }
        } else if !next.before.revision.isEmpty, let made = Self.made(by: next.answer, before: next.before, now: doc, selection: selection) {
            selection = made
        }
    }

    private func applyDeferredSelection() {
        guard let next = choice, next.revision == nil || next.revision == truth.revision else { return }
        choice = nil
        select(next)
    }

    /// How work on the sound ended. It takes long, so the button that started it is often gone by then.
    static func outcome(of job: Job) -> Notice? {
        guard job.kind == "sound" else { return nil }
        if job.isFailed { return Notice(text: job.detail.isEmpty ? "\(job.title) did not work." : job.detail, isError: true) }
        guard job.isDone else { return nil }
        // Work on one clip names its action. What only measures shows its numbers in Audio.
        return (AudioModel.summary(job.result) ?? job.result["action"].string.map { "\($0): done." }).map { Notice(text: $0) }
    }

    /// The clips to select because an edit made or replaced them, or nil. A clip that was there `before` was only moved or
    /// changed, and the user did not choose it. A group that the user picked stays, unless the edit made a new group.
    static func made(by answer: JSON, before: Doc, now: Doc, selection: Set<String>) -> Set<String>? {
        let added = (answer["added"].array ?? []).compactMap(\.string).filter { now.item($0) != nil }
        if added.count > 1 { return Set(added) }
        guard selection.count <= 1, let one = added.first ?? answer["selected"].string, before.item(one) == nil, now.item(one) != nil else { return nil }
        return [one]
    }

    func patch(_ item: String, _ set: JSON, _ label: String = "Change") {
        apply([["op": "patch", "item": .string(item), "set": set]], label)
    }

    /// An edit that the Mac has not been asked for yet just goes away again. The first one may be on its way already.
    func undo() {
        if pending.count > 1, let last = pending.last, last.method != "edit.undo", last.method != "edit.redo" {
            settle(last.op)
            chosen[last.op] = nil
            takenBack.append(last)
            rebuild()
            waiters.removeValue(forKey: last.op)?.resume(throwing: CancellationError())
            return
        }
        Task { try? await perform("edit.undo") }
    }

    func redo() {
        guard let last = takenBack.popLast() else { Task { try? await perform("edit.redo") }; return }
        Task { _ = try? await perform(last.method, (try? JSON(last.params)) ?? [:], guess: (try? JSON(last.guess))?.array ?? [], redoes: true) }
    }

    /// Runs any `edit.` method. The edit is on disk before it is sent, goes out in order, and is sent again
    /// after a lost connection or a restart until the Mac answers. A refusal shows as a notice.
    @discardableResult
    func perform(_ method: String, _ params: JSON = [:], guess: [JSON] = [], batch: String? = nil, redoes: Bool = false) async throws -> JSON {
        guard !macWindow.readOnly else {
            // The Mac would refuse it. Without this the edit shows for a moment and goes away again.
            let refusal = MacLink.MacError(errorDescription: macWindow.readOnlyReason ?? "This project is read-only. Restart Plastic on your Mac to update before editing.")
            player.draft([])
            notice = Notice(text: refusal.localizedDescription, isError: true)
            throw refusal
        }
        if !selection.isEmpty { selected[truth.revision] = selection }
        let isStep = method == "edit.undo" || method == "edit.redo"
        if !redoes { takenBack = [] }
        // Edits of one batch are one undo step on the Mac.
        let name = batch.map { "batch-\($0)-\(UUID().uuidString)" } ?? UUID().uuidString
        let currentRevision = settling.last?.revision ?? (truth.revision.isEmpty ? nil : truth.revision)
        let edit = Pending(op: name, method: method, params: params.data, guess: JSON.array(guess).data,
                           seen: isStep && pending.isEmpty ? currentRevision : nil)
        pending.append(edit)
        chosen[edit.op] = selection
        store()
        rebuild()
        return try await withCheckedThrowingContinuation { continuation in
            waiters[edit.op] = continuation
            pump()
        }
    }

    /// Sends the waiting edits one after another, so they reach the Mac in the order they were made, also after a restart.
    private func pump() {
        guard !pumping else { return }
        pumping = true
        Task {
            defer {
                pumping = false
                if pending.isEmpty, Self.delivering[id] === self {
                    Self.delivering[id] = nil
                    Task { await renewCopy() }
                }
            }
            while !handedOver, let edit = pending.first {
                let before = truth
                let resyncsBefore = resyncs
                let isStep = edit.method == "edit.undo" || edit.method == "edit.redo"
                do {
                    var params = ((try? JSON(edit.params)) ?? [:]).merging(["project": .string(id), "op": .string(edit.op)])
                    if isStep, let seen = edit.seen ?? answered { params["seen"] = .string(seen) }
                    let start = ContinuousClock.now
                    let answer = try await link.ask(edit.method, params, repeats: true)
                    Timing.note(edit.method, since: start)
                    if handedOver {
                        waiters.removeValue(forKey: edit.op)?.resume(returning: answer)
                        return
                    }
                    let revision = answer["revision"].string
                    let again = answer["repeated"].bool == true
                    let changed = answer["changed"].bool != false
                    // Save the resulting revision on a waiting undo/redo before persisting so an app kill keeps it.
                    if pending.count > 1, pending[1].seen == nil {
                        let next = pending[1]
                        if !isStep, next.method == "edit.undo", !changed || (again && revision == nil) {
                            pending.remove(at: 1)
                            chosen[next.op] = nil
                            waiters.removeValue(forKey: next.op)?.resume(throwing: CancellationError())
                        } else if next.method == "edit.undo" || next.method == "edit.redo", let revision {
                            pending[1].seen = revision
                        }
                    }
                    settle(edit.op)
                    answered = revision
                    // The Mac made this edit before it restarted and no longer knows the result, so load the project.
                    if again, !closed { load() }
                    let arrived = again || !changed || seenOps.contains(edit.op) || (revision != nil && revision == truth.revision)
                    if !arrived {
                        if resyncs != resyncsBefore, !closed {
                            // A resync without this op arrived while the edit ran; load fresh state instead of stranding a guess.
                            load()
                        } else {
                            settling.append(Settling(op: edit.op, revision: revision, guess: edit.guess))
                        }
                    }
                    rebuild()
                    // Without the choice at that time, the edit is from before a restart, and selects nothing.
                    if let then = chosen.removeValue(forKey: edit.op) {
                        let next = Choice(revision: revision, isStep: isStep,
                                          answer: answer, before: before, chosen: then)
                        if arrived { select(next) } else { choice = next }
                    }
                    if !changed, !closed { player.draft([]) }
                    waiters.removeValue(forKey: edit.op)?.resume(returning: answer)
                } catch where error is MacLink.Offline || error is Socket.Refused {
                    // Still on disk. It goes out when the Mac is back, or with the next launch.
                    let waiting = waiters
                    waiters.removeAll()
                    for continuation in waiting.values { continuation.resume(throwing: error) }
                    return
                } catch {
                    if handedOver {
                        waiters.removeValue(forKey: edit.op)?.resume(throwing: error)
                        return
                    }
                    // If this edit was refused, a waiting undo queued right after it must not undo an earlier edit.
                    if !isStep, pending.count > 1, pending[1].method == "edit.undo", pending[1].seen == nil {
                        let cancelled = pending.remove(at: 1)
                        chosen[cancelled.op] = nil
                        waiters.removeValue(forKey: cancelled.op)?.resume(throwing: CancellationError())
                    }
                    settle(edit.op)
                    chosen[edit.op] = nil
                    rebuild()
                    if !closed { player.draft([]) } // The picture may still show the edit as it was being dragged.
                    notice = Notice(text: error.localizedDescription, isError: true, unlock: lockedTrack(edit, error.localizedDescription))
                    if Self.delivering[id] === self { Self.onRefused?("An edit from before could not be made. \(error.localizedDescription)") }
                    waiters.removeValue(forKey: edit.op)?.resume(throwing: error)
                }
            }
        }
    }

    /// The locked track that made the Mac refuse an edit, if that was the reason.
    private func lockedTrack(_ edit: Pending, _ refusal: String) -> String? {
        guard refusal.localizedCaseInsensitiveContains("locked") else { return nil }
        let named = Set(((try? JSON(edit.params)) ?? .null).strings)
        return doc.tracks.first { track in
            track.locked && (named.contains(track.id) || refusal.contains("\"\(track.name)\"") || track.items.contains { named.contains($0.id) })
        }?.id
    }

    private func settle(_ op: String) {
        pending.removeAll { $0.op == op }
        store()
    }

    private func store() {
        if handedOver { return }
        if pending.isEmpty { try? FileManager.default.removeItem(at: file); return }
        do {
            try FileManager.default.createDirectory(at: .applicationSupportDirectory, withIntermediateDirectories: true)
            try JSONEncoder().encode(pending).write(to: file, options: [.atomic, .completeFileProtectionUntilFirstUserAuthentication])
        } catch where link.phase != .online {
            // The edit still goes out while the app runs. The user must know what closing it would cost.
            notice = Notice(text: "This iPhone can't save your waiting edits, probably because it is full. Keep Plastic open until your Mac is back.", isError: true)
        } catch {}
    }

    /// Asks the Mac about this project.
    func ask(_ method: String, _ params: JSON = [:]) async throws -> JSON {
        try await link.ask(method, params.merging(["project": .string(id)]))
    }

    func updateMacWindow(_ json: JSON) {
        macWindow = MacWindowState(json)
        dirtyOnMac = macWindow.open && macWindow.dirty
    }

    func refreshMacWindow() async {
        if let reply = try? await ask("mac.window") {
            updateMacWindow(reply)
        }
    }

    func saveOnMac() async {
        do {
            let reply = try await ask("mac.save")
            updateMacWindow(reply)
            notice = Notice(text: "Saved on Mac")
        } catch {
            notice = Notice(text: error.localizedDescription, isError: true)
        }
    }
}

private extension JSON {
    /// Every text inside, to find which clips and tracks a request names.
    nonisolated var strings: [String] {
        switch self {
        case .string(let text): [text]
        case .array(let list): list.flatMap(\.strings)
        case .object(let map): map.values.flatMap(\.strings)
        default: []
        }
    }
}
