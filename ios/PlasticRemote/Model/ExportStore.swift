import Foundation
import Observation
import Photos
import UIKit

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
    /// Exports on their way to Photos, and those that are there.
    private(set) var savingToPhotos: Set<String> = []
    private(set) var savedToPhotos: Set<String> = []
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
    /// The export whose video still has to go to Photos. On disk, so it also happens when the app was closed meanwhile.
    private var forPhotos: String? {
        get { UserDefaults.standard.string(forKey: "export-photos-\(editor.id)") }
        set { UserDefaults.standard.set(newValue, forKey: "export-photos-\(editor.id)") }
    }

    private var passed: Passed?
    @ObservationIgnored private var catalogueRevision: String?
    @ObservationIgnored private var replaces = false
    /// The check or start that Cancel stops.
    @ObservationIgnored private var work: Task<Void, Never>?
    @ObservationIgnored private var saving: Task<Void, Never>?
    @ObservationIgnored private var estimateTask: Task<Void, Never>?
    @ObservationIgnored private var notifiedJobs: Set<String> = []
    @ObservationIgnored private var delivering: String?
    /// Permanent failure reason from the last `saveToPhotos`, so `deliver` knows whether to retry later.
    @ObservationIgnored private var lastSavePermanentFailure = false

    init(editor: Editor) {
        self.editor = editor
        // The app may have been closed while the Mac went on.
        if let job = UserDefaults.standard.string(forKey: "export-job-\(editor.id)") {
            phase = .job(job)
            Task { await sync() }
        } else if forPhotos != nil {
            Task { await sync() }
        }
    }

    /// True while a finished export or saved job still needs to sync once the Mac is online.
    var needsSync: Bool {
        if forPhotos != nil { return true }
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

    nonisolated enum DeliveryAction: Equatable {
        case wait
        case clear
        case save(String, ExportFileRecord)
    }

    nonisolated static func deliveryAction(
        forPhotos: String?,
        goesToPhotos: Bool,
        delivering: String?,
        outcome: ExportOutcome?,
        savedToPhotos: Set<String>,
        savingToPhotos: Set<String>
    ) -> DeliveryAction {
        guard let job = forPhotos else { return .wait }
        guard goesToPhotos else { return .clear }
        guard delivering != job else { return .wait }
        guard let outcome else { return .wait }
        guard outcome.error == nil, !outcome.cancelled, let file = outcome.files.first(where: { $0.kind == "video" }) else {
            return .clear
        }
        if savedToPhotos.contains(file.id) { return .clear }
        if savingToPhotos.contains(file.id) { return .wait }
        return .save(job, file)
    }

    /// Saves the finished video that waits for it.
    private func deliver() {
        let action = Self.deliveryAction(
            forPhotos: forPhotos,
            goesToPhotos: goesToPhotos,
            delivering: delivering,
            outcome: forPhotos.flatMap { outcome(of: $0) },
            savedToPhotos: savedToPhotos,
            savingToPhotos: savingToPhotos
        )
        switch action {
        case .wait: return
        case .clear:
            forPhotos = nil
            return
        case .save(let job, let file):
            delivering = job
            let workID = "save-\(job)"
            Away.shared.going(workID, Away.Work(title: "Saving to Photos", detail: file.name))
            Task {
                defer {
                    if delivering == job { delivering = nil }
                    Away.shared.over(workID)
                }
                if await saveToPhotos(file) {
                    if forPhotos == job { forPhotos = nil }
                    Away.shared.say("export-\(job)", "Saved to Photos", file.name)
                } else if lastSavePermanentFailure {
                    if forPhotos == job { forPhotos = nil }
                    Away.shared.say("export-\(job)", "Not saved to Photos", error ?? "Open Plastic to try again.")
                }
            }
        }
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
            if catalogue == nil { draft.loadSaved(from: json, catalogue: fresh) }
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
            Away.shared.say("export-\(job.id)", "Export complete", goesToPhotos && forPhotos == job.id ? "\(name) is on its way to Photos." : "\(name) is ready to download.")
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
        if hasResult, forPhotos == nil, savingToPhotos.isEmpty { dismissToForm() }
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
        forPhotos = goesToPhotos && draft.destination == "video" ? job.id : nil
        await refreshExports()
        // A short one can be over already.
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
        guard savingToPhotos.insert(file.id).inserted else { return false }
        defer { savingToPhotos.remove(file.id) }
        lastSavePermanentFailure = false
        statusMessage = nil
        error = nil
        let access = await PHPhotoLibrary.requestAuthorization(for: .addOnly)
        guard access == .authorized || access == .limited else {
            lastSavePermanentFailure = true
            error = "Allow Photos access in Settings to save exports."
            return false
        }
        guard let url = await local(file) else {
            lastSavePermanentFailure = error != nil && editor.link.phase == .online
            return false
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
            if let job = file.job, forPhotos == job { forPhotos = nil }
            statusMessage = "Saved to Photos."
            return true
        } catch {
            lastSavePermanentFailure = true
            self.error = error.localizedDescription
            return false
        }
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
