import SwiftUI

/// Finds files that moved on the Mac and points the project at them again. Nothing is uploaded.
struct FindMissingSheet: View {
    let editor: Editor
    @State private var job: String?
    @State private var missing: [MissingMatch] = []
    @State private var complete = true
    /// The chosen file for each missing one.
    @State private var picks: [String: String] = [:]
    /// Files that the user pointed at, by the missing one. A file that was renamed is found only this way.
    @State private var pointed: [String: MacFile] = [:]
    @State private var pointing: MissingMatch?
    @State private var error: String?
    @State private var busy = false
    @State private var picksFolder = false
    @Environment(\.dismiss) private var dismiss

    private var running: Job? { editor.jobs.job(job).flatMap { $0.isRunning ? $0 : nil } }
    /// Also true before the first search has its job.
    private var looking: Bool { running != nil || (job == nil && error == nil) }

    var body: some View {
        NavigationStack {
            List {
                if let running { JobRow(job: running, store: editor.jobs).listRowBackground(Theme.surface) }
                if let error { Text(error).font(.footnote).foregroundStyle(Theme.error).listRowBackground(Theme.surface) }
                if !complete {
                    Text("There are too many files to look at all of them. Search in one folder instead.")
                        .font(.footnote).foregroundStyle(Theme.warning).listRowBackground(Theme.surface)
                }
                ForEach(missing) { item in
                    Section(item.name) {
                        if item.files.isEmpty {
                            Text(looking ? "Looking for \(item.filename)…"
                                 : "No file named \(item.filename) was found. Connect its drive, search in another folder, or choose the file yourself.")
                                .font(.footnote).foregroundStyle(Theme.tertiary)
                        }
                        ForEach(item.files) { file in row(file, for: item) }
                        if let file = pointed[item.id], !item.files.contains(where: { $0.id == file.id }) { row(file, for: item, pointed: true) }
                        Button("Choose on your Mac…", systemImage: "desktopcomputer") { pointing = item }
                            .frame(minHeight: 44)
                            .accessibilityIdentifier("missing.choose.\(item.id)")
                    }
                    .listRowBackground(Theme.surface)
                }
            }
            .scrollContentBackground(.hidden)
            .background(Theme.page)
            .navigationTitle("Find missing files")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Close") { dismiss() } }
                ToolbarItem(placement: .primaryAction) {
                    Button("Search in a folder", systemImage: "folder.badge.questionmark") { picksFolder = true }
                        .disabled(running != nil)
                        .accessibilityIdentifier("missing.folder")
                }
            }
            .safeAreaInset(edge: .bottom) {
                if !picks.isEmpty {
                    Button(picks.count == 1 ? "Relink 1 file" : "Relink \(picks.count) files") { Task { await relink() } }
                        .buttonStyle(.prominent).controlSize(.large).disabled(busy).padding(8)
                        .accessibilityIdentifier("missing.relink")
                }
            }
            .sheet(isPresented: $picksFolder) { MacFolderPicker(editor: editor) { folder in Task { await search(in: folder.id) } } }
            .sheet(item: $pointing) { item in
                MacFilePicker(editor: editor) { file in
                    pointed[item.id] = file
                    picks[item.id] = file.id
                }
            }
            .task {
                guard job == nil else { return }
                await list()
                await search(in: nil)
            }
            .onChange(of: editor.jobs.job(job)) { _, now in if let now { take(now) } }
        }
    }

    private func row(_ file: MacFile, for item: MissingMatch, pointed: Bool = false) -> some View {
        let on = picks[item.id] == file.id
        return Button { picks[item.id] = on ? nil : file.id } label: {
            HStack(spacing: 12) {
                Image(systemName: file.symbol).foregroundStyle(Theme.tertiary).frame(width: 24)
                VStack(alignment: .leading, spacing: 2) {
                    if pointed { Text(file.name).font(.subheadline).foregroundStyle(Theme.text) }
                    Text(file.facts).font(pointed ? .caption : .subheadline).foregroundStyle(pointed ? Theme.tertiary : Theme.text)
                    if pointed { Text("Your choice. Your Mac checks it when you relink.").font(.caption).foregroundStyle(Theme.tertiary) }
                    else if let difference = file.difference { Text("Not the same: \(difference)").font(.caption).foregroundStyle(Theme.warning) }
                    else { Text("Same length and size of picture").font(.caption).foregroundStyle(Theme.tertiary) }
                }
                Spacer(minLength: 0)
                Image(systemName: on ? "checkmark.circle.fill" : "circle").foregroundStyle(on ? Theme.accent : Theme.tertiary)
            }
            .frame(minHeight: 44)
        }
        .accessibilityAddTraits(on ? .isSelected : [])
        .accessibilityIdentifier("missing.file.\(item.id)")
    }

    /// Shows what is missing at once. A search can take minutes, and nobody has to wait for it to point at a file.
    private func list() async {
        guard let answer = try? await editor.ask("media.missing") else { return }
        missing = (answer["missing"].array ?? []).map(MissingMatch.init)
    }

    private func search(in folder: String?) async {
        error = nil
        var params: JSON = ["project": .string(editor.id)]
        if let folder { params["folder"] = .string(folder) }
        do {
            let started = try await editor.jobs.start("media.find_missing", params)
            job = started.id
            // It may be done before the phone knows its ID.
            if let now = editor.jobs.job(started.id) { take(now) }
        } catch { self.error = error.localizedDescription }
    }

    private func take(_ now: Job) {
        if now.isFailed { error = now.detail }
        guard now.isDone else { return }
        missing = (now.result["missing"].array ?? []).map(MissingMatch.init)
        complete = now.result["complete"].bool ?? true
        // What the user pointed at wins over what the search found.
        let found = Dictionary(missing.compactMap { item in item.best.map { (item.id, $0) } }, uniquingKeysWith: { first, _ in first })
        picks = found.merging(pointed.mapValues(\.id)) { $1 }.filter { pick in missing.contains { $0.id == pick.key } }
    }

    private func relink() async {
        busy = true
        defer { busy = false }
        do {
            let count = picks.count
            try await editor.perform("edit.media.relink", ["files": .object(picks.mapValues(JSON.string))])
            editor.notice = Editor.Notice(text: count == 1 ? "Relinked 1 file." : "Relinked \(count) files.")
            missing.removeAll { picks[$0.id] != nil }
            picks = [:]
            if missing.isEmpty { dismiss() }
        } catch { self.error = error.localizedDescription }
    }
}
