import Foundation
import Observation
import SwiftUI

/// Long work on the Mac: transcribing, generating, exporting. It goes on when the phone disconnects.
nonisolated struct Job: Identifiable, Equatable, Sendable {
    fileprivate(set) var json: JSON
    var id: String { json["id"].string ?? "" }
    var title: String { json["title"].string ?? "" }
    var kind: String { json["kind"].string ?? "" }
    var project: String? { json["project"].string }
    var progress: Double? { json["progress"].double }
    var detail: String { json["detail"].string ?? "" }
    var result: JSON { json["result"] }
    var isRunning: Bool { json["state"] == "running" }
    var isDone: Bool { json["state"] == "done" }
    var isFailed: Bool { json["state"] == "failed" }
}

@Observable
final class JobStore {
    private(set) var jobs: [Job] = []
    /// Gets each job once, when it ends. Also after a lost connection, for a job that was seen running.
    @ObservationIgnored var ended: (Job) -> Void = { _ in }
    private let link: MacLink

    init(link: MacLink) { self.link = link }

    func load() async {
        guard let list = try? await link.ask("jobs.list", repeats: true)["jobs"].array else { return }
        let before = jobs, running = Set(jobs.filter(\.isRunning).map(\.id))
        jobs = list.map(Job.init)
        for job in jobs where !job.isRunning && running.contains(job.id) { ended(job) }
        // The Mac keeps its list only while the service runs, so what is gone from it did not finish. Exports have a list of their own.
        for var lost in before where lost.isRunning && lost.kind != "export" && job(lost.id) == nil {
            lost.json["state"] = "failed"
            lost.json["detail"] = "Plastic on your Mac restarted before this was done. Start it again."
            jobs.append(lost)
            ended(lost)
        }
    }

    func take(_ event: JSON) {
        guard event["event"] == "job.changed" else { return }
        let job = Job(json: event["job"])
        let wasOver = self.job(job.id).map { !$0.isRunning } ?? false
        if let index = jobs.firstIndex(where: { $0.id == job.id }) { jobs[index] = job } else { jobs.append(job) }
        if !job.isRunning, !wasOver { ended(job) }
    }

    func job(_ id: String?) -> Job? { jobs.first { $0.id == id } }

    func cancel(_ job: Job) { Task { try? await link.ask("jobs.cancel", ["job": .string(job.id)]) } }

    /// Starts work through any method that answers with a job.
    func start(_ method: String, _ params: JSON) async throws -> Job {
        let job = Job(json: try await link.ask(method, params)["job"])
        if self.job(job.id) == nil { jobs.append(job) }
        return job
    }
}

/// One running or finished job, for any screen that starts work.
struct JobRow: View {
    let job: Job
    let store: JobStore

    var body: some View {
        HStack(spacing: 12) {
            VStack(alignment: .leading, spacing: 5) {
                Text(job.title).font(.subheadline.weight(.medium))
                if job.isRunning {
                    if let progress = job.progress { ProgressView(value: progress) } else { ProgressView().controlSize(.small) }
                }
                if !job.detail.isEmpty { Text(job.detail).font(.caption).foregroundStyle(job.isFailed ? Theme.error : Theme.tertiary).lineLimit(3) }
            }
            Spacer(minLength: 0)
            if job.isRunning { Button("Cancel", systemImage: "xmark.circle.fill") { store.cancel(job) }.labelStyle(.iconOnly).buttonStyle(.borderless).frame(width: 44, height: 44) }
            else if job.isDone { Image(systemName: "checkmark.circle.fill").foregroundStyle(Theme.waveform).accessibilityLabel("Done") }
        }
        // Not combined: Cancel must stay a button of its own.
        .accessibilityElement(children: .contain)
    }
}
