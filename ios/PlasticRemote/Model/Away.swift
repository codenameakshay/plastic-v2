import BackgroundTasks
import UIKit
import UserNotifications

/// What the Mac does for the user goes on when they leave the app or lock the phone. This keeps the phone listening
/// meanwhile, so it can say when an export, a chat turn or other work is done. iOS shows it as a Live Activity.
final class Away {
    static let shared = Away()

    nonisolated struct Work: Equatable, Sendable {
        var title: String
        var detail = ""
        /// Nil when the Mac can't tell.
        var progress: Double?
    }

    private var work: [String: Work] = [:]
    private var task: BGContinuedProcessingTask?
    private var asked: String?
    /// Projects whose open `ExportStore` sends its own richer export notices.
    private var exportEditors: [String: Int] = [:]
    /// iOS ends work that seems stuck, so work without a number of its own creeps ahead.
    private var creep: Task<Void, Never>?
    /// Where this phone's iOS has no such work, as in the simulator, it still gives half a minute.
    private var moment = UIBackgroundTaskIdentifier.invalid

    private var isAway: Bool { UIApplication.shared.applicationState != .active }

    private init() {
        NotificationCenter.default.addObserver(forName: UIApplication.didBecomeActiveNotification, object: nil, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated {
                guard let self, !self.work.isEmpty else { return }
                self.askToStay()
            }
        }
    }

    func registerExportEditor(_ project: String) { exportEditors[project, default: 0] += 1 }
    func unregisterExportEditor(_ project: String) {
        let left = exportEditors[project, default: 0] - 1
        exportEditors[project] = left > 0 ? left : nil
    }

    /// Work began or went on. Call it as often as something changes.
    func going(_ id: String, _ now: Work) {
        let changed = work[id] != now
        work[id] = now
        if task == nil, asked == nil, moment == .invalid { askToStay() }
        if changed { show() }
    }

    /// Work ended. `notice` goes to the lock screen when the user is somewhere else.
    func over(_ id: String, notice: (title: String, body: String)? = nil) {
        if let notice { say(id, notice.title, notice.body) }
        guard work.removeValue(forKey: id) != nil else { return }
        if work.isEmpty { leave(success: true) } else { show() }
    }

    func say(_ id: String, _ title: String, _ body: String) {
        guard isAway else { return }
        let content = UNMutableNotificationContent()
        content.title = title
        content.body = String(body.prefix(200))
        content.sound = .default
        UNUserNotificationCenter.current().add(UNNotificationRequest(identifier: id, content: content, trigger: nil))
    }

    /// Asks once, when the user starts something worth waiting for.
    func mayNotify() {
        UNUserNotificationCenter.current().requestAuthorization(options: [.alert, .sound]) { @Sendable _, _ in }
    }

    // MARK: Staying awake

    private func askToStay() {
        // iOS takes this only while the user is in the app.
        guard task == nil, asked == nil, !isAway, let first = work.values.first else { return }
        guard let bundle = Bundle.main.bundleIdentifier, !bundle.isEmpty else {
            fallBackToBackgroundTask()
            return
        }
        let id = "\(bundle).work.\(UUID().uuidString.replacingOccurrences(of: "-", with: "").prefix(12))"
        let registered = BGTaskScheduler.shared.register(forTaskWithIdentifier: id, using: .main) { task in
            MainActor.assumeIsolated { Away.shared.stay(task as? BGContinuedProcessingTask) }
        }
        guard registered else {
            fallBackToBackgroundTask()
            return
        }
        asked = id
        let request = BGContinuedProcessingTaskRequest(identifier: id, title: first.title, subtitle: "On your Mac")
        request.strategy = .fail
        do { try BGTaskScheduler.shared.submit(request) } catch {
            asked = nil
            fallBackToBackgroundTask()
        }
    }

    private func fallBackToBackgroundTask() {
        guard moment == .invalid else { return }
        moment = UIApplication.shared.beginBackgroundTask(withName: "work") {
            MainActor.assumeIsolated { Away.shared.leave(success: false) }
        }
    }

    private func stay(_ task: BGContinuedProcessingTask?) {
        guard let task else { return }
        // Never overwrite an active task or keep a stale one alive without completing it, or iOS terminates the app.
        guard self.task == nil, !work.isEmpty, task.identifier == asked else {
            if task.identifier == asked { asked = nil }
            task.setTaskCompleted(success: true)
            return
        }
        self.task = task
        task.progress.totalUnitCount = 1000
        task.expirationHandler = { [weak task] in
            Task { @MainActor in Away.shared.expire(task) }
        }
        creep = Task {
            while !Task.isCancelled {
                show()
                try? await Task.sleep(for: .seconds(2))
            }
        }
        show()
    }

    private func expire(_ expired: BGContinuedProcessingTask?) {
        if let expired, self.task !== expired {
            expired.setTaskCompleted(success: false)
            return
        }
        leave(success: false)
    }

    nonisolated static func nextProgress(current: Int64, work: [Work]) -> Int64 {
        let done = work.compactMap(\.progress).filter(\.isFinite).map { min(max($0, 0), 1) }
        // Never back, and never full before the end.
        let next = !work.isEmpty && done.count == work.count
            ? Int64((done.reduce(0, +) / Double(done.count)) * 980)
            : current + max(1, (950 - current) / 60)
        return min(980, max(current, next))
    }

    private func show() {
        guard let task else { return }
        task.progress.completedUnitCount = Self.nextProgress(current: task.progress.completedUnitCount, work: Array(work.values))
        let first = work.min { $0.key < $1.key }?.value
        task.updateTitle(work.count > 1 ? "\(work.count) things on your Mac" : first?.title ?? "Plastic", subtitle: first?.detail ?? "")
    }

    private func leave(success: Bool) {
        creep?.cancel()
        creep = nil
        if let task {
            if success { task.progress.completedUnitCount = task.progress.totalUnitCount }
            task.setTaskCompleted(success: success)
        } else if let asked {
            BGTaskScheduler.shared.cancel(taskRequestWithIdentifier: asked)
        }
        task = nil
        asked = nil
        if moment != .invalid { UIApplication.shared.endBackgroundTask(moment) }
        moment = .invalid
    }

    // MARK: Jobs

    func attach(link: MacLink) {
        ExportDelivery.shared.attach(link: link)
        link.listen("away", event: { [weak self] event in
            if event["event"] == "job.changed" { self?.take(Job(json: event["job"]), link: link) }
        }, online: { [weak self] in
            Task {
                // What ended while nobody listened must still notify and must not hold the phone awake.
                guard let list = try? await link.ask("jobs.list", repeats: true)["jobs"].array else { return }
                let jobs = list.map(Job.init)
                let byID = Dictionary(uniqueKeysWithValues: jobs.map { ("job-\($0.id)", $0) })
                for id in self?.work.keys.filter({ $0.hasPrefix("job-") }) ?? [] {
                    if let job = byID[id] {
                        if !job.isRunning { self?.take(job, link: link) }
                    } else {
                        self?.over(id)
                    }
                }
                await ExportDelivery.shared.syncPending(link: link, jobs: jobs)
            }
        })
    }

    private func take(_ job: Job, link: MacLink? = nil) {
        let id = "job-\(job.id)"
        if job.isRunning { return going(id, Work(title: job.title, detail: job.detail, progress: job.progress)) }
        let goesToPhotos = ExportDelivery.shared.isPendingPhotos(jobID: job.id)
        if job.kind == "export" {
            ExportDelivery.shared.handleJobFinished(job, link: link)
        }
        // An open ExportStore sends its own richer export notices. When the editor is closed, Away sends them here.
        let handledByExport = job.kind == "export" && job.project.map { exportEditors[$0, default: 0] > 0 } == true
        guard work[id] != nil || goesToPhotos, !handledByExport else { return over(id) }
        let noticeID = job.kind == "export" ? "export-\(job.id)" : id
        let fileName = job.result["files"][0]["name"].string
        let notice: (String, String)? = job.isDone
            ? (job.kind == "export"
               ? ("Export complete", goesToPhotos ? "\(fileName ?? "Your video") is on its way to Photos." : fileName.map { "\($0) is ready to download." } ?? "Open Plastic to see it.")
               : ("\(job.title): done", "Open Plastic to see it."))
            : job.isFailed
                ? (job.kind == "export" ? ("Export failed", job.detail.isEmpty ? "Open Plastic to see what happened." : job.detail)
                   : ("\(job.title) did not work", job.detail.isEmpty ? "Open Plastic to see why." : job.detail))
                : nil
        if let notice { say(noticeID, notice.0, notice.1) }
        over(id)
    }
}
