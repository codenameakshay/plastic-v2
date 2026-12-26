import Foundation
import Observation
import Photos
import UIKit

/// App-wide coordinator for automatic "Save to Photos when done" and "Share when done" deliveries.
/// Outlives individual open editors so closing a project or restarting the app never drops a finished video.
@Observable
final class ExportDelivery {
    static let shared = ExportDelivery()

    private static let photosPrefix = "export-photos-"
    private static let photosPendingKey = "export-photos-pending"
    private static let doneKey = "export-photos-done"
    private static let sharePendingKey = "export-share-pending"
    private static let shareDoneKey = "export-share-done"
    private static let maxHistory = 200

    struct NoticeEvent: Equatable {
        let seq: Int
        let notice: Editor.Notice
    }

    private(set) var savingToPhotos: Set<String> = []
    private(set) var savedToPhotos: Set<String> = []
    private(set) var noticeEvent: NoticeEvent?

    /// The project whose Export panel is open. The person waits there, so the share sheet may open over it.
    @ObservationIgnored var watched: String?
    /// Export job ID -> project ID waiting to be saved to Photos automatically. One project can have several.
    @ObservationIgnored private var pendingPhotos: [String: String] = [:]
    /// Job IDs already saved to Photos automatically, persisted for exactly-once delivery across restarts.
    @ObservationIgnored private var autoSavedJobs: [String] = []
    /// Export job ID -> project ID waiting to be downloaded and opened in the share sheet when done.
    @ObservationIgnored private var pendingShares: [String: String] = [:]
    @ObservationIgnored private var autoSharedJobs: [String] = []
    @ObservationIgnored private var deliveringPhotos: Set<String> = []
    @ObservationIgnored private var deliveringShares: Set<String> = []
    @ObservationIgnored private var nextNoticeSeq = 0
    @ObservationIgnored private weak var link: MacLink?

    private let defaults: UserDefaults

    init(defaults: UserDefaults = .standard) {
        self.defaults = defaults
        loadPersisted()
    }

    func attach(link: MacLink) {
        self.link = link
    }

    private func loadPersisted() {
        autoSavedJobs = defaults.stringArray(forKey: Self.doneKey) ?? []
        autoSharedJobs = defaults.stringArray(forKey: Self.shareDoneKey) ?? []
        if let savedShares = defaults.dictionary(forKey: Self.sharePendingKey) as? [String: String] {
            pendingShares = savedShares
        }
        pendingPhotos = defaults.dictionary(forKey: Self.photosPendingKey) as? [String: String] ?? [:]
        // An older version kept one job for each project, under a key of its own.
        for (key, value) in defaults.dictionaryRepresentation() where key.hasPrefix(Self.photosPrefix) {
            guard let jobID = value as? String else { continue }
            if !jobID.isEmpty, !autoSavedJobs.contains(jobID) { pendingPhotos[jobID] = String(key.dropFirst(Self.photosPrefix.count)) }
            defaults.removeObject(forKey: key)
        }
        defaults.set(pendingPhotos, forKey: Self.photosPendingKey)
    }

    func pendingPhotoJobs(for projectID: String) -> [String] { pendingPhotos.filter { $0.value == projectID }.keys.sorted() }

    func isPendingPhotos(jobID: String) -> Bool { pendingPhotos[jobID] != nil }

    func isPendingShare(jobID: String) -> Bool { pendingShares[jobID] != nil }

    func expectPhotos(jobID: String, projectID: String) {
        guard !autoSavedJobs.contains(jobID) else { return }
        pendingPhotos[jobID] = projectID
        defaults.set(pendingPhotos, forKey: Self.photosPendingKey)
    }

    func clearPhotos(jobID: String) {
        guard pendingPhotos.removeValue(forKey: jobID) != nil else { return }
        defaults.set(pendingPhotos, forKey: Self.photosPendingKey)
    }

    func expectShare(jobID: String, projectID: String) {
        guard !autoSharedJobs.contains(jobID) else { return }
        pendingShares[jobID] = projectID
        defaults.set(pendingShares, forKey: Self.sharePendingKey)
    }

    func clearShare(jobID: String) {
        pendingShares.removeValue(forKey: jobID)
        defaults.set(pendingShares, forKey: Self.sharePendingKey)
    }

    func markAutoSaved(jobID: String) {
        if !autoSavedJobs.contains(jobID) {
            autoSavedJobs.append(jobID)
            if autoSavedJobs.count > Self.maxHistory { autoSavedJobs.removeFirst(autoSavedJobs.count - Self.maxHistory) }
            defaults.set(autoSavedJobs, forKey: Self.doneKey)
        }
        clearPhotos(jobID: jobID)
    }

    func markAutoShared(jobID: String) {
        if !autoSharedJobs.contains(jobID) {
            autoSharedJobs.append(jobID)
            if autoSharedJobs.count > Self.maxHistory { autoSharedJobs.removeFirst(autoSharedJobs.count - Self.maxHistory) }
            defaults.set(autoSharedJobs, forKey: Self.shareDoneKey)
        }
        clearShare(jobID: jobID)
    }

    func wasAutoSaved(jobID: String) -> Bool { autoSavedJobs.contains(jobID) }

    func discardAll() {
        pendingPhotos.removeAll()
        defaults.removeObject(forKey: Self.photosPendingKey)
        pendingShares.removeAll()
        autoSavedJobs.removeAll()
        autoSharedJobs.removeAll()
        defaults.removeObject(forKey: Self.doneKey)
        defaults.removeObject(forKey: Self.sharePendingKey)
        defaults.removeObject(forKey: Self.shareDoneKey)
        savingToPhotos.removeAll()
        savedToPhotos.removeAll()
    }

    func emitNotice(_ text: String, isError: Bool = false) {
        nextNoticeSeq &+= 1
        noticeEvent = NoticeEvent(seq: nextNoticeSeq, notice: Editor.Notice(text: text, isError: isError))
    }

    nonisolated enum ShareDecision: Equatable {
        case wait
        case clear
        case share(ExportFileRecord)
    }

    nonisolated static func shareAction(
        jobID: String,
        pending: Bool,
        alreadyShared: Bool,
        isAppActive: Bool,
        outcome: ExportOutcome?
    ) -> ShareDecision {
        guard pending else { return .wait }
        guard !alreadyShared else { return .clear }
        guard let outcome else { return .wait }
        guard outcome.error == nil, !outcome.cancelled, let file = outcome.files.first else { return .clear }
        guard isAppActive else { return .clear }
        return .share(file)
    }

    func handleJobFinished(_ job: Job, link: MacLink? = nil) {
        guard job.kind == "export", !job.isRunning else { return }
        let activeLink = link ?? self.link
        if isPendingPhotos(jobID: job.id) {
            let outcome = ExportOutcome.of(job.id, job: job, records: [], upToDate: false)
            deliverPhotoOutcome(jobID: job.id, outcome: outcome, link: activeLink)
        }
        if pendingShares[job.id] != nil {
            let outcome = ExportOutcome.of(job.id, job: job, records: [], upToDate: false)
            deliverShareOutcome(jobID: job.id, outcome: outcome, link: activeLink)
        }
    }

    /// Re-checks every pending Photos or Share delivery after a reconnect or app restart.
    func syncPending(link: MacLink, jobs: [Job]) async {
        self.link = link
        let byID = Dictionary(uniqueKeysWithValues: jobs.map { ($0.id, $0) })
        let photoSnapshot = pendingPhotos
        for (jobID, projectID) in photoSnapshot {
            if autoSavedJobs.contains(jobID) { clearPhotos(jobID: jobID); continue }
            let job = byID[jobID]
            if let job, job.isRunning { continue }
            var records: [ExportFileRecord] = []
            var upToDate = false
            if job == nil {
                if let reply = try? await link.ask("export.list", ["project": .string(projectID)]) {
                    records = (reply["exports"].array ?? []).map(ExportFileRecord.init)
                    upToDate = true
                }
            }
            let outcome = ExportOutcome.of(jobID, job: job, records: records, upToDate: upToDate)
            deliverPhotoOutcome(jobID: jobID, outcome: outcome, link: link)
        }
        let shareSnapshot = pendingShares
        for (jobID, projectID) in shareSnapshot {
            if autoSharedJobs.contains(jobID) { clearShare(jobID: jobID); continue }
            let job = byID[jobID]
            if let job, job.isRunning { continue }
            var records: [ExportFileRecord] = []
            var upToDate = false
            if job == nil {
                if let reply = try? await link.ask("export.list", ["project": .string(projectID)]) {
                    records = (reply["exports"].array ?? []).map(ExportFileRecord.init)
                    upToDate = true
                }
            }
            let outcome = ExportOutcome.of(jobID, job: job, records: records, upToDate: upToDate)
            deliverShareOutcome(jobID: jobID, outcome: outcome, link: link)
        }
    }

    func deliverPhotoOutcome(jobID: String, outcome: ExportOutcome?, link: MacLink? = nil) {
        if autoSavedJobs.contains(jobID) { return clearPhotos(jobID: jobID) }
        guard !deliveringPhotos.contains(jobID), let outcome else { return }
        guard outcome.error == nil, !outcome.cancelled, let file = outcome.files.first(where: { $0.kind == "video" }) else {
            return clearPhotos(jobID: jobID)
        }
        if savedToPhotos.contains(file.id) { return markAutoSaved(jobID: jobID) }
        guard file.canSaveToPhotos else {
            clearPhotos(jobID: jobID)
            return emitNotice("Photos can't hold “\(file.name)”. It takes MP4 and MOV videos. The file is in Export, under Files.", isError: true)
        }
        guard !savingToPhotos.contains(file.id), let activeLink = link ?? self.link else { return }
        deliveringPhotos.insert(jobID)
        let workID = "save-\(jobID)"
        Away.shared.going(workID, Away.Work(title: "Saving to Photos", detail: file.name))
        Task {
            defer {
                deliveringPhotos.remove(jobID)
                Away.shared.over(workID)
            }
            let result = await saveToPhotos(file, jobID: jobID, link: activeLink)
            if result.saved {
                markAutoSaved(jobID: jobID)
                emitNotice("Saved “\(file.name)” to Photos.")
                Away.shared.say("export-\(jobID)", "Saved to Photos", file.name)
            } else if result.permanent {
                clearPhotos(jobID: jobID)
                let reason = result.error ?? "Open Plastic to try again."
                emitNotice("Could not save to Photos: \(reason)", isError: true)
                Away.shared.say("export-\(jobID)", "Not saved to Photos", reason)
            }
        }
    }

    private func deliverShareOutcome(jobID: String, outcome: ExportOutcome?, link: MacLink?) {
        let decision = Self.shareAction(
            jobID: jobID,
            pending: pendingShares[jobID] != nil,
            alreadyShared: autoSharedJobs.contains(jobID),
            isAppActive: UIApplication.shared.applicationState == .active,
            outcome: outcome
        )
        switch decision {
        case .wait: return
        case .clear:
            markAutoShared(jobID: jobID)
            return
        case .share(let file):
            guard !deliveringShares.contains(jobID), let activeLink = link ?? self.link, let web = activeLink.web else { return }
            deliveringShares.insert(jobID)
            let projectID = pendingShares[jobID]
            Task {
                defer { deliveringShares.remove(jobID) }
                do {
                    let url = try await ExportDownloader.shared.fetch(id: file.id, path: "/v1/exports/\(file.id)", name: file.name, web: web)
                    // The person may have shared it by hand meanwhile.
                    guard pendingShares[jobID] != nil else { return }
                    markAutoShared(jobID: jobID)
                    guard UIApplication.shared.applicationState == .active else { return }
                    if !Self.presentShareSheet(url: url, watching: watched != nil && watched == projectID) {
                        emitNotice("“\(file.name)” is ready to share. Open Export, then Files.")
                    }
                } catch is CancellationError {
                    clearShare(jobID: jobID)
                } catch {
                    clearShare(jobID: jobID)
                    emitNotice("Could not download “\(file.name)” to share. \(error.localizedDescription)", isError: true)
                }
            }
        }
    }

    struct SaveResult {
        var saved: Bool
        var permanent: Bool
        var error: String?
    }

    func saveToPhotos(_ file: ExportFileRecord, jobID: String? = nil, link: MacLink?) async -> SaveResult {
        guard savingToPhotos.insert(file.id).inserted else {
            return SaveResult(saved: false, permanent: false, error: nil)
        }
        defer { savingToPhotos.remove(file.id) }
        let access = await PHPhotoLibrary.requestAuthorization(for: .addOnly)
        guard access == .authorized || access == .limited else {
            return SaveResult(saved: false, permanent: true, error: "Allow Photos access in Settings to save exports.")
        }
        guard let web = link?.web else {
            return SaveResult(saved: false, permanent: false, error: MacLink.Offline().localizedDescription)
        }
        let url: URL
        do {
            url = try await ExportDownloader.shared.fetch(id: file.id, path: "/v1/exports/\(file.id)", name: file.name, web: web)
        } catch is CancellationError {
            return SaveResult(saved: false, permanent: false, error: nil)
        } catch {
            let permanent = link?.phase == .online
            return SaveResult(saved: false, permanent: permanent, error: error.localizedDescription)
        }
        let isVideo = file.kind == "video"
        do {
            try await PHPhotoLibrary.shared().performChanges { @Sendable in
                if isVideo {
                    PHAssetChangeRequest.creationRequestForAssetFromVideo(atFileURL: url)
                } else {
                    PHAssetChangeRequest.creationRequestForAssetFromImage(atFileURL: url)
                }
            }
            savedToPhotos.insert(file.id)
            if let resolvedJob = jobID ?? file.job { markAutoSaved(jobID: resolvedJob) }
            return SaveResult(saved: true, permanent: false, error: nil)
        } catch {
            return SaveResult(saved: false, permanent: true, error: error.localizedDescription)
        }
    }

    /// Whether the share sheet may open by itself: only over the Export panel, where the person waits for it. Anywhere
    /// else it would take away what they are doing, such as a clip under their finger.
    nonisolated static func mayOpenShare(sheets: Int, watching: Bool, typing: Bool) -> Bool {
        watching && sheets <= 1 && !typing
    }

    private static func isTyping(in view: UIView) -> Bool {
        (view.isFirstResponder && view is UIKeyInput) || view.subviews.contains(where: isTyping)
    }

    /// False when it did not open.
    static func presentShareSheet(url: URL, watching: Bool) -> Bool {
        let scenes = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }
        let activeScene = scenes.first { $0.activationState == .foregroundActive } ?? scenes.first
        let window = activeScene?.windows.first { $0.windowLevel == .normal && $0.isKeyWindow }
            ?? activeScene?.windows.first { $0.windowLevel == .normal }
        guard let window, var top = window.rootViewController else { return false }
        var sheets = 0
        while let next = top.presentedViewController, !next.isBeingDismissed { (top, sheets) = (next, sheets + 1) }
        guard mayOpenShare(sheets: sheets, watching: watching, typing: isTyping(in: window)) else { return false }
        let sheet = UIActivityViewController(activityItems: [url], applicationActivities: nil)
        if let popover = sheet.popoverPresentationController {
            popover.sourceView = top.view
            popover.sourceRect = CGRect(x: top.view.bounds.midX, y: top.view.bounds.midY, width: 1, height: 1)
            popover.permittedArrowDirections = []
        }
        top.present(sheet, animated: true)
        return true
    }
}

/// The Export sheet of one open project. It lives as long as the editor, so closing the sheet loses nothing.
@Observable
final class ExportStore {
    enum Phase: Equatable {
        case form
        case checking
        case warnings(ExportCheckResult)
        case missing([ExportMissingMedia])
        /// One export, running or finished, until the user taps Done.
        case job(String)
    }

    /// Quick verify found nothing, for exactly this project and these options.
    private struct Passed {
        var checked: String?
        var revision: String
        var options: JSON
    }

    let editor: Editor
    let downloader = ExportDownloader.shared

    private(set) var catalogue: ExportOptionsCatalogue?
    private(set) var loading = false
    private(set) var error: String?
    private(set) var estimate: ExportEstimate?
    private(set) var problem: String?
    private(set) var exports: [ExportFileRecord] = []
    private(set) var running: ExportRunning?
    private(set) var loadingExports = false
    private(set) var progress: ExportProgressState?
    private(set) var cancelling: String?
    private(set) var thumbnailCache: [String: UIImage] = [:]
    private(set) var watermarkClean: UIImage?
    private(set) var watermarkMarked: UIImage?
    private(set) var savingFrame = false
    /// Exports on their way to Photos, and those that are there. Shared across the app so background saves stay in sync.
    var savingToPhotos: Set<String> { ExportDelivery.shared.savingToPhotos }
    var savedToPhotos: Set<String> { ExportDelivery.shared.savedToPhotos }
    private(set) var statusMessage: String?
    /// The job list and the export list are both from this connection.
    private(set) var upToDate = false

    var draft = ExportDraft()
    var phase: Phase = .form { didSet { remember() } }
    var showAdvanced = false
    var showExportsTab = false
    /// Finished videos go to Photos by themselves. That is what most people export for.
    var goesToPhotos = UserDefaults.standard.object(forKey: "export-to-photos") as? Bool ?? true {
        didSet { UserDefaults.standard.set(goesToPhotos, forKey: "export-to-photos") }
    }
    /// Downloads by itself when the export ends while the app is open, and opens the share sheet if the Export panel is too.
    var shareWhenDone = UserDefaults.standard.object(forKey: "export-share-when-done") as? Bool ?? false {
        didSet { UserDefaults.standard.set(shareWhenDone, forKey: "export-share-when-done") }
    }
    /// The exports whose video still has to go to Photos. `ExportDelivery` keeps them, so it also runs when the project is closed or the app restarts.
    private var forPhotos: [String] { ExportDelivery.shared.pendingPhotoJobs(for: editor.id) }

    nonisolated static let primaryDestinations: Set<String> = ["video", "audio", "gif", "frame"]

    /// True when any option tucked behind "More options" differs from its default, so the section stays open.
    nonisolated static func hasNonDefaultMoreOptions(
        draft: ExportDraft,
        catalogue: ExportOptionsCatalogue
    ) -> Bool {
        if !primaryDestinations.contains(draft.destination) { return true }
        if draft.rangeMode != "entire" { return true }
        if draft.normalizeLoudness { return true }
        if !draft.burnCaptions || draft.srtSidecar || draft.vttSidecar || draft.subtitleTrack { return true }
        if draft.folder != "beside" { return true }
        let name = draft.name.trimmingCharacters(in: .whitespacesAndNewlines)
        if !name.isEmpty, name != catalogue.defaultName, draft.destination != "frame" { return true }
        if draft.customWidth != nil || draft.customHeight != nil || draft.bitrate != nil || draft.watermark { return true }
        if draft.destination == "gif" {
            if draft.gifRateIndex != catalogue.gif.defaultRateIndex
                || draft.gifPaletteIndex != catalogue.gif.defaultPaletteIndex
                || draft.gifDitherIndex != catalogue.gif.defaultDitherIndex
                || draft.gifStartFlicks != nil || draft.gifEndFlicks != nil {
                return true
            }
        }
        if draft.destination == "video" {
            let clean = ExportDraft()
            if draft.activePreset(in: catalogue.presets) == nil, draft.formatIndex != clean.formatIndex || draft.codecIndex != clean.codecIndex
                || draft.fpsIndex != clean.fpsIndex || draft.sizeIndex != clean.sizeIndex || draft.aspectIndex != clean.aspectIndex
                || draft.qualityIndex != clean.qualityIndex {
                return true
            }
        }
        return false
    }

    private var passed: Passed?
    @ObservationIgnored private var catalogueRevision: String?
    @ObservationIgnored private var replaces = false
    /// The check or start that Cancel stops.
    @ObservationIgnored private var work: Task<Void, Never>?
    @ObservationIgnored private var saving: Task<Void, Never>?
    @ObservationIgnored private var estimateTask: Task<Void, Never>?
    @ObservationIgnored private var notifiedJobs: Set<String> = []

    init(editor: Editor) {
        self.editor = editor
        // The app may have been closed while the Mac went on.
        if let job = UserDefaults.standard.string(forKey: "export-job-\(editor.id)") {
            phase = .job(job)
            Task { await sync() }
        } else if !forPhotos.isEmpty {
            Task { await sync() }
        }
    }

    /// True while a finished export or saved job still needs to sync once the Mac is online.
    var needsSync: Bool {
        if !forPhotos.isEmpty { return true }
        if case .job = phase { return true }
        return false
    }

    private func remember() {
        let job: String? = if case .job(let id) = phase { id } else { nil }
        UserDefaults.standard.set(job, forKey: "export-job-\(editor.id)")
    }

    private var options: JSON { draft.toJSON(selection: editor.selection) }

    private var runningJob: Job? {
        editor.jobs.jobs.first { $0.kind == "export" && $0.project == editor.id && $0.isRunning }
    }

    /// Fraction 0...1 shown on the editor's Export toolbar button while exporting.
    var buttonProgress: Double? {
        guard let job = runningJob else { return nil }
        if let progress = progress(of: job.id), progress.percent > 0 { return Double(progress.percent) / 100 }
        return job.progress ?? 0.05
    }

    /// A finished export waits to be looked at.
    var hasResult: Bool {
        if case .job(let id) = phase { outcome(of: id) != nil } else { false }
    }

    var checkPassed: Bool {
        guard let passed, editor.waitingEdits == 0 else { return false }
        return passed.revision == editor.doc.revision && passed.options == options
    }

    var currentDestination: ExportDestinationOption? {
        catalogue?.destinations.first { $0.id == draft.destination }
    }

    var currentFormat: ExportFormatOption? {
        catalogue?.formats.first { $0.index == draft.formatIndex }
    }

    var currentCodec: ExportCodecOption? {
        currentFormat?.codecs.first { $0.index == draft.codecIndex }
    }

    /// The preset whose codec is in no list, such as ProRes 4444. Codec and quality are then not a choice.
    var hasOwnCodec: Bool {
        guard let preset = catalogue?.presets.first(where: { $0.id == draft.presetID }) else { return false }
        return preset.codecIndex == nil
    }

    func progress(of job: String) -> ExportProgressState? { progress?.job == job ? progress : nil }

    func outcome(of job: String) -> ExportOutcome? {
        ExportOutcome.of(job, job: editor.jobs.job(job), records: exports, upToDate: upToDate)
    }

    // MARK: - Loading

    /// What `sync` depends on. The open sheet runs it again when one of these changes.
    var syncKey: [String] {
        let job = if case .job(let id) = phase { editor.jobs.job(id)?.json["state"].string } else { runningJob?.id }
        return [editor.link.phase == .online ? "online" : "offline", editor.doc.revision, job ?? ""]
    }

    /// Catches up after a reconnect, an edit or the end of an export. The draft stays.
    func sync() async {
        guard editor.link.phase == .online else { upToDate = false; return }
        await editor.jobs.load()
        if case .form = phase, let running = runningJob { phase = .job(running.id) }
        if catalogue == nil || catalogueRevision != editor.doc.revision { await reload() }
        if await refreshExports(), editor.link.phase == .online { upToDate = true }
        deliver()
    }

    /// Saves the finished videos that wait for it through the app-wide delivery coordinator.
    private func deliver() {
        for job in forPhotos { ExportDelivery.shared.deliverPhotoOutcome(jobID: job, outcome: outcome(of: job), link: editor.link) }
    }

    func reload() async {
        loading = true
        defer { loading = false }
        let revision = editor.doc.revision
        do {
            let json = try await editor.ask("export.options")
            // A newer load is under way.
            guard catalogue == nil || revision == editor.doc.revision else { return }
            let fresh = ExportOptionsCatalogue(json)
            if catalogue == nil {
                draft.loadSaved(from: json, catalogue: fresh)
                if Self.hasNonDefaultMoreOptions(draft: draft, catalogue: fresh) {
                    showAdvanced = true
                }
            }
            catalogue = fresh
            catalogueRevision = revision
            error = nil
        } catch {
            self.error = error.localizedDescription
        }
        await refreshEstimate()
    }

    @discardableResult
    func refreshExports() async -> Bool {
        loadingExports = true
        defer { loadingExports = false }
        guard let json = try? await editor.ask("export.list") else { return false }
        exports = (json["exports"].array ?? []).map(ExportFileRecord.init)
        running = json["running"].isNull ? nil : ExportRunning(json["running"])
        return true
    }

    // MARK: - Events

    func take(_ event: JSON) {
        switch event["event"].string {
        case "export.progress" where event["project"].string == editor.id:
            progress = ExportProgressState(event)
        case "job.changed":
            let job = Job(json: event["job"])
            guard job.kind == "export", job.project == editor.id, !job.isRunning, notifiedJobs.insert(job.id).inserted else { return }
            notifyIfBackground(job)
            ExportDelivery.shared.handleJobFinished(job, link: editor.link)
            Task {
                await refreshExports()
                deliver()
            }
        default: break
        }
    }

    // MARK: - Notifications

    private func notifyIfBackground(_ job: Job) {
        if job.isDone {
            let name = job.result["files"][0]["name"].string ?? "Your file"
            Away.shared.say("export-\(job.id)", "Export complete", ExportDelivery.shared.isPendingPhotos(jobID: job.id) ? "\(name) is on its way to Photos." : "\(name) is ready to download.")
        } else if job.isFailed {
            Away.shared.say("export-\(job.id)", "Export failed", job.detail.isEmpty ? "Open Plastic to see what happened." : job.detail)
        }
    }

    // MARK: - Options & Estimate

    func scheduleEstimate() {
        statusMessage = nil
        estimateTask?.cancel()
        estimateTask = Task {
            try? await Task.sleep(for: .milliseconds(180))
            guard !Task.isCancelled else { return }
            await refreshEstimate()
        }
    }

    func refreshEstimate() async {
        let asked = options
        do {
            let fresh = ExportEstimate(try await editor.ask("export.estimate", ["options": asked]))
            // An answer to older choices must not undo newer ones.
            guard asked == options else { return }
            estimate = fresh
            problem = fresh.problem
            if draft.destination == "gif", draft.gifStartFlicks != nil, let range = fresh.gifRange {
                draft.gifStartFlicks = range.lowerBound
                draft.gifEndFlicks = range.upperBound
            }
        } catch is MacLink.Offline {
        } catch {
            if asked == options { problem = error.localizedDescription }
        }
    }

    func saveOptions() {
        let options = self.options, before = saving
        saving = Task {
            // An older choice must not arrive last.
            await before?.value
            _ = try? await editor.ask("export.save_options", ["options": options])
        }
    }

    /// Changes the draft, remembers it for the project and asks for the new size.
    func update(_ change: (inout ExportDraft) -> Void) {
        change(&draft)
        saveOptions()
        scheduleEstimate()
    }

    func changeCanvasFPS(_ fps: Int) {
        editor.run("edit.canvas_fps", ["fps": .int(Int64(fps))], done: "Project frame rate is now \(fps) fps")
    }

    /// Returns what is wrong with the typed time, or nil.
    func applyTime(edge: String, text: String) async -> String? {
        do {
            let range = try await editor.ask("export.parse_time", ["text": .string(text), "edge": .string(edge), "options": options])
            update {
                $0.customStartFlicks = range["start_flicks"].int
                $0.customEndFlicks = range["end_flicks"].int
                $0.rangeMode = "custom"
            }
            return nil
        } catch {
            return error.localizedDescription
        }
    }

    func applyGifRange(start: String, end: String) async -> String? {
        do {
            let range = try await editor.ask("export.gif_range", ["start": .string(start), "end": .string(end)])
            draft.gifStartFlicks = range["start_flicks"].int
            draft.gifEndFlicks = range["end_flicks"].int
            scheduleEstimate()
            return nil
        } catch {
            return error.localizedDescription
        }
    }

    func strip(from: Int64, to: Int64) async -> [ExportStripTile?]? {
        try? await editor.ask("export.strip", ["from": .int(from), "to": .int(to)])["tiles"].array?.map(ExportStripTile.init)
    }

    // MARK: - Quick verify & Start

    func verify() {
        // Replace was the answer for an earlier export, not for the one that may follow this check.
        replaces = false
        begin { try await $0.check(thenExport: false) }
    }

    /// `replacing` puts the new file in the place of the old one with the same name.
    func startExport(replacing: Bool = false) {
        Away.shared.mayNotify()
        // Asked now, while the user looks, and not when the export ends.
        if goesToPhotos, draft.destination == "video" { PHPhotoLibrary.requestAuthorization(for: .addOnly) { @Sendable _ in } }
        replaces = replacing
        let checked = checkPassed ? passed?.checked : nil
        let checks = currentDestination?.checks != false
        begin {
            if checks, checked == nil { try await $0.check(thenExport: true) }
            else { try await $0.launch(checked: checked) }
        }
    }

    func exportAnyway(_ result: ExportCheckResult) {
        begin { try await $0.launch(checked: result.checked, ignoring: result.warnings.map(\.message)) }
    }

    func clearStatus() { statusMessage = nil }

    /// The panel closed. A result that was seen makes room for the next export; the file stays in Files.
    func leave() {
        if hasResult, forPhotos.isEmpty, savingToPhotos.isEmpty { dismissToForm() }
    }

    func dismissToForm() {
        work?.cancel()
        phase = .form
        error = nil
        statusMessage = nil
    }

    private func begin(_ step: @escaping @MainActor (ExportStore) async throws -> Void) {
        work?.cancel()
        error = nil
        statusMessage = nil
        phase = .checking
        work = Task {
            do { try await step(self) } catch {
                guard !Task.isCancelled else { return }
                phase = .form
                self.error = error.localizedDescription
            }
        }
    }

    /// The Mac exports the project that it has saved, so this phone's last edits must be there first.
    private func sendEdits() async throws {
        for _ in 0..<50 where editor.waitingEdits > 0 { try await Task.sleep(for: .milliseconds(100)) }
        if editor.waitingEdits > 0 {
            throw MacLink.MacError(errorDescription: "Your last edits are still on their way to your Mac. Try again in a moment.")
        }
    }

    private func check(thenExport: Bool) async throws {
        try await sendEdits()
        let options = self.options, revision = editor.doc.revision
        let result = ExportCheckResult(try await editor.link.ask("export.check", ["project": .string(editor.id), "options": options], repeats: true))
        try Task.checkCancellation()
        passed = nil
        if !result.missingMedia.isEmpty { phase = .missing(result.missingMedia) }
        else if !result.warnings.isEmpty { phase = .warnings(result) }
        else {
            passed = Passed(checked: result.checked, revision: revision, options: options)
            if thenExport { try await launch(checked: result.checked) }
            else {
                phase = .form
                statusMessage = "Quick verify passed. Ready to export."
            }
        }
    }

    private func launch(checked: String?, ignoring warnings: [String] = []) async throws {
        try await sendEdits()
        try Task.checkCancellation()
        var params: JSON = ["options": options, "replace": .bool(replaces), "override_warnings": .array(warnings.map(JSON.string))]
        if let checked { params["checked"] = .string(checked) }
        let answer = try await editor.ask("export.start", params)
        if answer["recheck"].bool == true {
            // The project or the options changed since the check.
            try Task.checkCancellation()
            try await check(thenExport: true)
            return
        }
        let job = Job(json: answer["job"])
        // Its events may have come first.
        if editor.jobs.job(job.id) == nil { editor.jobs.take(["event": "job.changed", "job": answer["job"]]) }
        if Task.isCancelled { stop(job.id); return }
        phase = .job(job.id)
        if goesToPhotos, draft.destination == "video" { ExportDelivery.shared.expectPhotos(jobID: job.id, projectID: editor.id) }
        if shareWhenDone, draft.destination != "frame" {
            ExportDelivery.shared.expectShare(jobID: job.id, projectID: editor.id)
        }
        await refreshExports()
        // A short one can be over already.
        if let ended = editor.jobs.job(job.id) { ExportDelivery.shared.handleJobFinished(ended, link: editor.link) }
        deliver()
    }

    func cancelExport(_ job: String) {
        cancelling = job
        stop(job)
    }

    /// Goes out again after a lost connection, so Cancel holds also when the phone is offline now.
    private func stop(_ job: String) {
        Task { _ = try? await editor.link.ask("jobs.cancel", ["job": .string(job)], repeats: true) }
    }

    func jumpToWarning(_ warning: ExportWarning) {
        if let frame = warning.frame { editor.player.seek(frame) }
        // Another selection would be another export range.
        let selectionIsRange = draft.rangeMode == "selection" && currentDestination?.takesRange == true
        if !selectionIsRange, let item = warning.item, editor.doc.item(item) != nil { editor.selection = [item] }
    }

    // MARK: - Finished files, thumbnails, watermark

    func deleteExport(_ file: ExportFileRecord) {
        Task {
            do {
                _ = try await editor.ask("export.delete", ["id": .string(file.id)])
                if let job = file.job {
                    ExportDelivery.shared.clearPhotos(jobID: job)
                    ExportDelivery.shared.clearShare(jobID: job)
                }
                downloader.remove(id: file.id)
                exports.removeAll { $0.id == file.id }
                thumbnailCache[file.id] = nil
            } catch {
                self.error = error.localizedDescription
            }
        }
    }

    func log(of file: ExportFileRecord) async -> String {
        do { return try await editor.ask("export.log", ["id": .string(file.id)])["log"].string ?? "" }
        catch { return error.localizedDescription }
    }

    func loadThumbnail(for file: ExportFileRecord) async {
        guard file.hasThumbnail, thumbnailCache[file.id] == nil, let web = editor.link.web else { return }
        guard let data = try? await web.data("/v1/exports/\(file.id)/thumb"), let img = await Self.decodeImage(data) else { return }
        thumbnailCache[file.id] = img
    }

    func loadWatermarkComparison() async {
        guard let web = editor.link.web else { return }
        let path = "/v1/exports/\(editor.id)/watermark?frame=\(editor.player.frame)&marked="
        async let cleanData = try? web.data(path + "false")
        async let markedData = try? web.data(path + "true")
        let (clean, marked) = await (cleanData, markedData)
        guard !Task.isCancelled else { return }
        async let cleanImg = Self.decodeImage(clean)
        async let markedImg = Self.decodeImage(marked)
        let (decodedClean, decodedMarked) = await (cleanImg, markedImg)
        guard !Task.isCancelled else { return }
        watermarkClean = decodedClean
        watermarkMarked = decodedMarked
    }

    @concurrent private nonisolated static func decodeImage(_ data: Data?) async -> UIImage? {
        guard let data else { return nil }
        return UIImage(data: data)?.preparingForDisplay()
    }

    /// The file on this phone. Nil after a pause, or with the reason in `error`.
    func local(_ file: ExportFileRecord) async -> URL? {
        error = nil
        // Whoever fetches it by hand does not need the share sheet a second time.
        if let job = file.job { ExportDelivery.shared.clearShare(jobID: job) }
        do {
            guard let web = editor.link.web else { throw MacLink.Offline() }
            return try await downloader.fetch(id: file.id, path: "/v1/exports/\(file.id)", name: file.name, web: web)
        } catch is CancellationError {
            return nil
        } catch {
            self.error = error.localizedDescription
            return nil
        }
    }

    func download(_ file: ExportFileRecord) { Task { _ = await local(file) } }

    @discardableResult
    func saveToPhotos(_ file: ExportFileRecord) async -> Bool {
        statusMessage = nil
        error = nil
        let result = await ExportDelivery.shared.saveToPhotos(file, jobID: file.job, link: editor.link)
        if result.saved {
            statusMessage = "Saved to Photos."
            return true
        }
        if let reason = result.error { error = reason }
        return false
    }

    func exportFrameToPhotos() {
        guard !savingFrame else { return }
        savingFrame = true
        error = nil
        statusMessage = nil
        var still = ExportDraft()
        still.destination = "frame"
        still.folder = draft.folder
        still.frameNumber = editor.player.frame
        let options = still.toJSON(selection: [])
        Task {
            defer { savingFrame = false }
            do {
                try await sendEdits()
                let job = try await editor.jobs.start("export.start", ["project": .string(editor.id), "options": options])
                while editor.jobs.job(job.id)?.isRunning == true { try await Task.sleep(for: .milliseconds(250)) }
                guard let ended = editor.jobs.job(job.id), ended.isDone else {
                    throw MacLink.MacError(errorDescription: editor.jobs.job(job.id)?.detail ?? "Could not export the frame. Try again.")
                }
                if await saveToPhotos(ExportFileRecord(ended.result["files"][0])) { statusMessage = "Saved frame to Photos." }
                await refreshExports()
            } catch {
                self.error = error.localizedDescription
            }
        }
    }
}
