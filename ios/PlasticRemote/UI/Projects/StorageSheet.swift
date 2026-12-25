import SwiftUI

struct StorageSheet: View {
    let link: MacLink
    /// Only the project list moves the library. An open project would go on in the old one.
    let canMove: Bool

    @Environment(\.dismiss) private var dismiss
    @State private var report: StorageReport?
    @State private var destinations: [Destination] = []
    @State private var movingOnMac = false
    @State private var chosen: Destination?
    @State private var error: String?
    @State private var jobs: JobStore
    @State private var moveJobID: String?

    private struct Destination: Identifiable, Equatable {
        var id: String
        var name: String
        var free: Int64
    }

    init(link: MacLink, canMove: Bool) {
        self.link = link
        self.canMove = canMove
        _jobs = State(initialValue: JobStore(link: link))
    }

    /// Also finds a move that began before this sheet opened.
    private var moveJob: Job? { jobs.job(moveJobID) ?? jobs.jobs.last { $0.kind == "library_move" && $0.isRunning } }

    var body: some View {
        NavigationStack {
            List {
                if let error, report != nil {
                    Text(error).font(.footnote).foregroundStyle(Theme.error).listRowBackground(Theme.surface)
                }
                if let report {
                    Section("Library folder") {
                        Text(report.location)
                            .font(.footnote.monospaced())
                            .foregroundStyle(Theme.secondary)
                        if report.overridden {
                            Text("Set by PLASTIC_LIBRARY on your Mac.").font(.caption).foregroundStyle(Theme.tertiary)
                        } else if !canMove {
                            Text("To move the library, close this project and choose Storage in the project list.")
                                .font(.caption).foregroundStyle(Theme.tertiary)
                        }
                    }
                    .listRowBackground(Theme.surface)

                    if canMove, !report.overridden { moveSection(needed: report.projectBytes + report.temporaryBytes + report.deletedBytes) }

                    Section("Totals") {
                        LabeledContent("Projects", value: formatBytes(report.projectBytes))
                        LabeledContent("Temporary cache", value: formatBytes(report.temporaryBytes))
                        LabeledContent("Deleted projects", value: formatBytes(report.deletedBytes))
                        LabeledContent("Free on disk", value: formatBytes(report.freeBytes))
                    }
                    .listRowBackground(Theme.surface)

                    if !report.projects.isEmpty {
                        Section("By project") {
                            ForEach(Array(report.projects.enumerated()), id: \.offset) { _, row in
                                LabeledContent(row.name, value: formatBytes(row.bytes))
                            }
                        }
                        .listRowBackground(Theme.surface)
                    }
                }
            }
            .scrollContentBackground(.hidden)
            .background(Theme.page)
            .overlay {
                if let error, report == nil {
                    ContentUnavailableView("Can't read storage", systemImage: "internaldrive", description: Text(error))
                } else if report == nil {
                    ProgressView("Scanning library…")
                }
            }
            .navigationTitle("Storage")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Done") { dismiss() } }
            }
            .confirmationDialog("Move the library to \(chosen?.name ?? "")?",
                                isPresented: Binding(get: { chosen != nil }, set: { if !$0 { chosen = nil } }),
                                titleVisibility: .visible, presenting: chosen) { place in
                Button("Copy and switch") { Task { await move(to: place) } }
                Button("Cancel", role: .cancel) {}
            } message: { _ in
                Text("Your Mac copies and checks every project, then uses the copy. The old folder stays where it is. Close all projects first.")
            }
            .onAppear { link.listen("storage_sheet", event: { jobs.take($0) }, online: { Task { await jobs.load() } }) }
            .onDisappear { link.stopListening("storage_sheet") }
            .onChange(of: moveJob?.isRunning) { _, running in if running != true { Task { await load() } } }
            .task {
                await jobs.load()
                await load()
            }
        }
    }

    private func moveSection(needed: Int64) -> some View {
        Section {
            if let job = moveJob {
                JobRow(job: job, store: jobs)
                if job.isFailed { Text(job.detail).font(.caption).foregroundStyle(Theme.error).textSelection(.enabled) }
            }
            if movingOnMac, moveJob?.isRunning != true {
                Text("Plastic on your Mac moves the library now.").font(.subheadline).foregroundStyle(Theme.warning)
            } else if moveJob?.isRunning != true {
                ForEach(destinations) { place in
                    Button { chosen = place } label: {
                        LabeledContent {
                            Text(place.free < needed ? "Not enough space" : "\(formatBytes(place.free)) free")
                        } label: {
                            Label(place.name, systemImage: "internaldrive")
                        }
                    }
                    .disabled(place.free < needed)
                    .accessibilityIdentifier("storage.destination.\(place.name)")
                }
            }
        } header: {
            Text("Move library to")
        } footer: {
            if destinations.isEmpty { Text("Connect another drive to your Mac to move the library there.") }
        }
        .listRowBackground(Theme.surface)
    }

    private func move(to place: Destination) async {
        error = nil
        do { moveJobID = try await jobs.start("library.move", ["destination": .string(place.id)]).id } catch { self.error = error.localizedDescription }
    }

    private func load() async {
        do {
            let reply = try await link.ask("library.storage", repeats: true)
            report = StorageReport(reply)
            movingOnMac = reply["moving"].bool ?? false
            destinations = (reply["destinations"].array ?? []).map {
                Destination(id: $0["id"].string ?? "", name: $0["name"].string ?? "", free: $0["free_bytes"].int ?? 0)
            }
            error = nil
        } catch {
            self.error = error.localizedDescription
        }
    }
}
