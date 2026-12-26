import PhotosUI
import SwiftUI
import UniformTypeIdentifiers

/// Kind, format, size, rate and range, as the Mac window lists them on every export page.
struct ExportSummaryView: View {
    let facts: [ExportFact]
    var name: String?
    var folder: String?

    var body: some View {
        if !facts.isEmpty || name != nil {
            VStack(spacing: 6) {
                if let name { row("File", name) }
                if let folder, !folder.isEmpty { row("Folder", folder) }
                ForEach(facts) { row($0.label, $0.value) }
            }
            .padding(12)
            .background(Theme.surface, in: .rect(cornerRadius: 12))
            .accessibilityIdentifier("export.summary")
        }
    }

    private func row(_ label: String, _ value: String) -> some View {
        HStack(alignment: .top) {
            Text(label).foregroundStyle(Theme.tertiary)
            Spacer(minLength: 12)
            Text(value).monospacedDigit().multilineTextAlignment(.trailing)
        }
        .font(.caption)
        .accessibilityElement(children: .combine)
    }
}

struct ExportCheckingView: View {
    let store: ExportStore

    var body: some View {
        VStack(spacing: 14) {
            Spacer()
            ProgressView().controlSize(.large)
            Text("Checking the export…").font(.headline)
            Text("Your Mac looks for gaps, flashes and cut words before it exports.")
                .font(.caption).foregroundStyle(Theme.tertiary).multilineTextAlignment(.center)
            ExportSummaryView(facts: store.estimate?.summary ?? [])
            Spacer()
            Button("Cancel") { store.dismissToForm() }
                .buttonStyle(.quiet)
                .frame(minHeight: 44)
                .accessibilityIdentifier("export.verify.cancel")
        }
        .padding(20)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}

struct ExportWarningsView: View {
    let store: ExportStore
    let result: ExportCheckResult

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            VStack(alignment: .leading, spacing: 4) {
                Label("Review quick verify", systemImage: "exclamationmark.triangle.fill")
                    .font(.headline)
                    .foregroundStyle(Theme.warning)
                Text("Export is paused until you review these findings or choose Export anyway.")
                    .font(.subheadline)
                    .foregroundStyle(Theme.secondary)
            }
            ScrollView {
                VStack(spacing: 10) {
                    ForEach(result.warnings) { warning in
                        HStack(alignment: .top, spacing: 10) {
                            VStack(alignment: .leading, spacing: 4) {
                                Text(warning.message).font(.subheadline).foregroundStyle(Theme.text)
                                if let time = warning.timeLabel {
                                    Text(time).font(.caption.monospacedDigit()).foregroundStyle(Theme.tertiary)
                                }
                            }
                            Spacer(minLength: 0)
                            if warning.frame != nil || warning.item != nil {
                                Button("Jump") { store.jumpToWarning(warning) }
                                    .buttonStyle(.quiet)
                                    .frame(minHeight: 44)
                                    .accessibilityIdentifier("export.warning.jump")
                            }
                        }
                        .padding(12)
                        .background(Theme.surface, in: .rect(cornerRadius: 12))
                    }
                    ExportSummaryView(facts: store.estimate?.summary ?? [])
                }
            }
            VStack(spacing: 10) {
                Button {
                    store.exportAnyway(result)
                } label: {
                    Text("Export anyway")
                        .font(.body.weight(.semibold))
                        .frame(maxWidth: .infinity, minHeight: 48)
                }
                .buttonStyle(.prominent)
                .tint(Theme.warning)
                .accessibilityIdentifier("export.anyway")
                HStack(spacing: 10) {
                    Button("Check again") { store.verify() }
                        .buttonStyle(.quiet)
                        .frame(maxWidth: .infinity, minHeight: 44)
                        .accessibilityIdentifier("export.verify.again")
                    Button("Cancel", role: .cancel) { store.dismissToForm() }
                        .buttonStyle(.quiet)
                        .frame(maxWidth: .infinity, minHeight: 44)
                        .accessibilityIdentifier("export.warnings.cancel")
                }
            }
        }
        .padding(16)
    }
}

/// Files that the timeline needs and the Mac cannot find. The user sends each one from the phone, or lets the Mac
/// look for all of them in its folders.
struct ExportMissingView: View {
    let store: ExportStore
    let listed: [ExportMissingMedia]

    @State private var target: ExportMissingMedia?
    @State private var showPhotos = false
    @State private var showFiles = false
    @State private var picked: PhotosPickerItem?
    /// The upload that replaces each file.
    @State private var sent: [String: String] = [:]
    @State private var remaining: Set<String>?
    @State private var showFind = false
    @State private var problem: String?

    private var missing: [ExportMissingMedia] {
        guard let remaining else { return listed }
        return listed.filter { remaining.contains($0.id) }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Label(missing.isEmpty ? "Ready to retry" : "Missing media", systemImage: missing.isEmpty ? "checkmark.circle.fill" : "exclamationmark.circle.fill")
                .font(.headline)
                .foregroundStyle(missing.isEmpty ? Theme.waveform : Theme.error)
            Text(missing.isEmpty ? "The media is linked again." : "Your Mac cannot find these files. Send them from this iPhone, or look for them on your Mac.")
                .font(.subheadline)
                .foregroundStyle(Theme.secondary)
            ScrollView {
                VStack(spacing: 8) {
                    ForEach(missing) { row($0) }
                    if !missing.isEmpty {
                        Button("Find on your Mac", systemImage: "magnifyingglass") { showFind = true }
                            .buttonStyle(.quiet)
                            .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
                            .accessibilityIdentifier("export.relink.search")
                    }
                    if let problem { Text(problem).font(.caption).foregroundStyle(Theme.error).frame(maxWidth: .infinity, alignment: .leading) }
                    ExportSummaryView(facts: store.estimate?.summary ?? [])
                }
            }
            HStack(spacing: 10) {
                ExportStartButton(store: store, title: "Retry export")
                    .accessibilityIdentifier("export.retry")
                Button("Back") { store.dismissToForm() }
                    .buttonStyle(.quiet)
                    .frame(maxWidth: .infinity, minHeight: 44)
                    .accessibilityIdentifier("export.missing.back")
            }
        }
        .padding(16)
        .sheet(isPresented: $showFind, onDismiss: { Task { await refreshMissing() } }) { FindMissingSheet(editor: store.editor) }
        .task(id: store.editor.doc.revision) { await refreshMissing() }
        .onChange(of: Uploads.shared.items.filter { sent.values.contains($0.id) }.map(\.state)) { _, _ in
            Task { await refreshMissing() }
        }
        .photosPicker(isPresented: $showPhotos, selection: $picked, matching: target?.kind == "image" ? PHPickerFilter.images : PHPickerFilter.videos, preferredItemEncoding: .current)
        .fileImporter(isPresented: $showFiles, allowedContentTypes: types(target?.kind)) { result in
            guard case .success(let url) = result, let target else { return }
            do { sent[target.id] = try Uploads.shared.enqueue(fileURL: url, projectID: store.editor.id, relinkMediaID: target.id) }
            catch { problem = error.localizedDescription }
        }
        .onChange(of: picked) { _, photo in
            guard let photo, let target else { return }
            picked = nil
            Task { sent[target.id] = await Uploads.shared.enqueue(photos: [photo], projectID: store.editor.id, relinkMediaID: target.id).first }
        }
    }

    private func refreshMissing() async {
        guard let reply = try? await store.editor.ask("library.missing") else { return }
        let ids = (reply["missing"].array ?? []).compactMap { $0["id"].string }
        remaining = Set(ids)
    }

    private func types(_ kind: String?) -> [UTType] {
        switch kind {
        case "video": [.movie, .video]
        case "audio": [.audio]
        case "image": [.image]
        default: [.movie, .video, .audio, .image]
        }
    }

    private func row(_ media: ExportMissingMedia) -> some View {
        let upload = Uploads.shared.items.first { $0.id == sent[media.id] }
        return VStack(alignment: .leading, spacing: 8) {
            HStack {
                Image(systemName: upload?.state == .done ? "checkmark.circle.fill" : "link.badge.plus")
                    .foregroundStyle(upload?.state == .done ? Theme.waveform : Theme.error)
                Text(media.name).font(.subheadline)
                Spacer()
            }
            if let upload {
                Text(upload.state == .done ? "Relinked" : upload.statusText)
                    .font(.caption).foregroundStyle(upload.state == .failed ? Theme.error : Theme.secondary)
                if upload.state != .done, upload.state != .failed { ProgressView(value: upload.progress) }
            }
            if upload == nil || upload?.state == .failed {
                HStack(spacing: 8) {
                    if media.kind != "audio" {
                        Button("Photos", systemImage: "photo") { target = media; showPhotos = true }
                            .frame(minHeight: 44)
                            .accessibilityIdentifier("export.relink.photos")
                    }
                    Button("Files", systemImage: "folder") { target = media; showFiles = true }
                        .frame(minHeight: 44)
                        .accessibilityIdentifier("export.relink.files")
                }
                .buttonStyle(.quiet)
            }
        }
        .padding(12)
        .background(Theme.surface, in: .rect(cornerRadius: 10))
    }

}

struct ExportRunningView: View {
    let store: ExportStore
    let jobID: String
    let close: () -> Void
    @State private var confirmCancel = false

    private var job: Job? { store.editor.jobs.job(jobID) }
    private var progress: ExportProgressState? { store.progress(of: jobID) }
    private var percent: Int { progress?.percent ?? Int(((job?.progress ?? 0) * 100).rounded()) }
    private var cancelling: Bool { store.cancelling == jobID }
    private var stageLabel: String {
        if store.editor.link.phase != .online { return "Waiting for your Mac…" }
        if cancelling { return "Cancelling export…" }
        if let progress { return progress.stageLabel }
        if let detail = job?.detail, !detail.isEmpty { return detail }
        return "Preparing export…"
    }

    var body: some View {
        VStack(spacing: 20) {
            ScrollView {
                VStack(spacing: 20) {
                    ZStack {
                        Circle().stroke(Theme.raised, lineWidth: 8)
                        Circle()
                            .trim(from: 0, to: max(0.02, Double(percent) / 100))
                            .stroke(Theme.accent, style: StrokeStyle(lineWidth: 8, lineCap: .round))
                            .rotationEffect(.degrees(-90))
                            .animation(.easeOut(duration: 0.25), value: percent)
                        Text("\(percent)%")
                            .font(.title.weight(.bold).monospacedDigit())
                            .accessibilityIdentifier("export.progress.percent")
                    }
                    .frame(width: 120, height: 120)
                    .padding(.top, 20)

                    VStack(spacing: 6) {
                        Text(stageLabel).font(.headline)
                        if let progress {
                            HStack(spacing: 14) {
                                Text("Elapsed \(formatDuration(progress.elapsedSeconds))")
                                if let eta = progress.remainingSeconds {
                                    Text("Left \(formatDuration(eta))")
                                }
                                if let speed = progress.speed, speed > 0 {
                                    Text(String(format: "%.1f×", speed))
                                }
                            }
                            .font(.caption.monospacedDigit())
                            .foregroundStyle(Theme.secondary)
                        }
                        Text("This keeps running on your Mac if you close the sheet or lock your phone.")
                            .font(.caption)
                            .foregroundStyle(Theme.tertiary)
                            .multilineTextAlignment(.center)
                            .padding(.top, 4)
                    }
                    if let running = store.running, running.job == jobID {
                        ExportSummaryView(facts: running.summary, name: running.name, folder: running.folderLabel)
                    }
                }
            }

            VStack(spacing: 10) {
                Button("Continue in background", action: close)
                    .buttonStyle(.prominent)
                    .frame(maxWidth: .infinity, minHeight: 48)
                    .accessibilityIdentifier("export.progress.background")
                Button(cancelling ? "Cancelling…" : "Cancel export", role: .destructive) { confirmCancel = true }
                    .buttonStyle(.quiet)
                    .frame(maxWidth: .infinity, minHeight: 44)
                    .disabled(cancelling)
                    .accessibilityIdentifier("export.progress.cancel")
            }
        }
        .padding(20)
        .confirmationDialog("Cancel this export?", isPresented: $confirmCancel, titleVisibility: .visible) {
            Button("Cancel export", role: .destructive) { store.cancelExport(jobID) }
            Button("Keep exporting", role: .cancel) {}
        }
    }

    private func formatDuration(_ secs: Double) -> String {
        guard secs.isFinite else { return "0:00" }
        let total = max(0, Int(min(secs.rounded(.up), Double(Int.max / 2))))
        return String(format: "%d:%02d", total / 60, total % 60)
    }
}

struct ExportOutcomeView: View {
    let store: ExportStore
    let outcome: ExportOutcome
    let close: () -> Void

    @State private var showDetails = false
    @State private var shareURL: URL?
    @State private var filesURL: URL?
    @State private var logOf: ExportFileRecord?
    @State private var busyAction = false

    private var file: ExportFileRecord? { outcome.files.first }
    private var warnings: [String] { outcome.record?.warnings ?? [] }

    var body: some View {
        ScrollView {
            VStack(spacing: 18) {
                outcomeHeader
                if let file {
                    VStack(alignment: .leading, spacing: 4) {
                        Text(file.name).font(.subheadline.weight(.medium))
                        Text(file.formattedSize).font(.caption.monospacedDigit()).foregroundStyle(Theme.secondary)
                        ExportDownloadStatus(store: store, file: file)
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(12)
                    .background(Theme.surface, in: .rect(cornerRadius: 12))
                    ExportFileActions(
                        store: store,
                        file: file,
                        busy: $busyAction,
                        shareURL: $shareURL,
                        filesURL: $filesURL
                    )
                }
                if let file, let image = store.thumbnailCache[file.id] {
                    Image(uiImage: image)
                        .resizable()
                        .scaledToFit()
                        .frame(maxHeight: 200)
                        .clipShape(.rect(cornerRadius: 12))
                }
                ForEach(outcome.files.dropFirst()) { extra in
                    HStack {
                        Text(extra.name).font(.subheadline)
                        Spacer()
                        Button("Share", systemImage: "square.and.arrow.up") {
                            Task { if let url = await store.local(extra) { shareURL = url } }
                        }
                        .buttonStyle(.quiet)
                        .frame(minHeight: 44)
                        .accessibilityIdentifier("export.sidecar.share")
                    }
                    .padding(12)
                    .background(Theme.surface, in: .rect(cornerRadius: 12))
                }
                ExportSummaryView(facts: outcome.record?.summary ?? [])
                if !warnings.isEmpty {
                    DisclosureGroup("Details", isExpanded: $showDetails) {
                        VStack(alignment: .leading, spacing: 6) {
                            ForEach(Array(warnings.enumerated()), id: \.offset) { _, warning in
                                Text("• \(warning)").font(.caption).foregroundStyle(Theme.secondary)
                            }
                        }
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(.top, 6)
                    }
                    .accessibilityIdentifier("export.details")
                }
                if let record = outcome.record, record.hasLog {
                    Button("View log", systemImage: "doc.text") { logOf = record }
                        .frame(minHeight: 44)
                        .accessibilityIdentifier("export.log")
                }
                if let status = store.statusMessage {
                    Text(status).font(.footnote.weight(.medium)).foregroundStyle(Theme.waveform)
                }
                HStack(spacing: 10) {
                    Button(outcome.error == nil ? "Export another" : "Change settings") { store.dismissToForm() }
                        .buttonStyle(.quiet)
                        .frame(maxWidth: .infinity, minHeight: 44)
                        .accessibilityIdentifier("export.another")
                    Button("Done") {
                        store.dismissToForm()
                        close()
                    }
                    .buttonStyle(.prominent)
                    .frame(maxWidth: .infinity, minHeight: 44)
                    .accessibilityIdentifier("export.done")
                }
            }
            .padding(20)
        }
        .task(id: file?.id) { if let file { await store.loadThumbnail(for: file) } }
        .modifier(ExportFileSheets(store: store, shareURL: $shareURL, filesURL: $filesURL, logOf: $logOf))
    }

    private var outcomeHeader: some View {
        VStack(spacing: 8) {
            if let error = outcome.error {
                Image(systemName: "xmark.circle.fill").font(.system(size: 44)).foregroundStyle(Theme.error)
                Text("Export couldn’t finish").font(.title3.weight(.semibold))
                Text(error).font(.subheadline).foregroundStyle(Theme.secondary).multilineTextAlignment(.center)
                Text("Your settings are kept. You can also choose another folder.").font(.caption).foregroundStyle(Theme.tertiary)
            } else if outcome.cancelled {
                Image(systemName: "stop.circle.fill").font(.system(size: 44)).foregroundStyle(Theme.tertiary)
                Text("Export cancelled").font(.title3.weight(.semibold))
                Text("No new file was saved.").font(.subheadline).foregroundStyle(Theme.secondary)
            } else if !warnings.isEmpty {
                Label { Text("Export complete with warnings") } icon: { Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(Theme.warning) }
                    .font(.title3.weight(.semibold))
            } else {
                Label { Text("Export complete") } icon: { Image(systemName: "checkmark.circle.fill").foregroundStyle(Theme.waveform) }
                    .font(.title3.weight(.semibold))
            }
        }
        .accessibilityIdentifier("export.outcome")
    }
}

/// Share, Save to Files and the log, for every screen that lists exports.
struct ExportFileSheets: ViewModifier {
    let store: ExportStore
    @Binding var shareURL: URL?
    @Binding var filesURL: URL?
    @Binding var logOf: ExportFileRecord?

    func body(content: Content) -> some View {
        content
            .sheet(item: Binding(get: { shareURL.map(URLWrapper.init) }, set: { shareURL = $0?.url })) { ExportShareSheet(url: $0.url) }
            .sheet(item: Binding(get: { filesURL.map(URLWrapper.init) }, set: { filesURL = $0?.url })) { ExportSaveToFilesSheet(url: $0.url) }
            .sheet(item: $logOf) { ExportLogSheet(store: store, file: $0) }
    }
}

struct ExportLogSheet: View {
    let store: ExportStore
    let file: ExportFileRecord
    @Environment(\.dismiss) private var dismiss
    @State private var text: String?

    var body: some View {
        NavigationStack {
            ScrollView {
                if let text {
                    Text(text)
                        .font(.caption.monospaced())
                        .textSelection(.enabled)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding()
                } else {
                    ProgressView().padding(40)
                }
            }
            .frame(maxWidth: .infinity)
            .background(Theme.page)
            .navigationTitle("Export log")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button("Done") { dismiss() }
                }
            }
            .task { text = await store.log(of: file) }
        }
    }
}

/// How the download of one file to this phone goes.
struct ExportDownloadStatus: View {
    let store: ExportStore
    let file: ExportFileRecord

    var body: some View {
        switch store.downloader.states[file.id] {
        case .downloading(let progress, _, _):
            HStack(spacing: 10) {
                ProgressView(value: progress).accessibilityLabel("Downloading to this iPhone")
                Button("Pause", systemImage: "pause.circle.fill") { store.downloader.pause(file.id) }
                    .labelStyle(.iconOnly)
                    .buttonStyle(.borderless)
                    .frame(minWidth: 44, minHeight: 44)
                    .accessibilityIdentifier("export.download.pause")
            }
        case .paused(let progress):
            HStack(spacing: 10) {
                ProgressView(value: progress).accessibilityLabel("Download paused")
                resume("Resume")
            }
        case .failed(let message):
            HStack(spacing: 10) {
                Text(message).font(.caption).foregroundStyle(Theme.error)
                Spacer(minLength: 0)
                resume("Try again")
            }
        default: EmptyView()
        }
    }

    private func resume(_ label: String) -> some View {
        Button(label) { store.download(file) }
            .font(.caption.weight(.semibold))
            .buttonStyle(.borderless)
            .frame(minHeight: 44)
            .accessibilityIdentifier("export.download.resume")
    }
}

struct ExportFileActions: View {
    let store: ExportStore
    let file: ExportFileRecord
    @Binding var busy: Bool
    @Binding var shareURL: URL?
    @Binding var filesURL: URL?

    var body: some View {
        VStack(spacing: 8) {
            if file.canSaveToPhotos {
                if store.savedToPhotos.contains(file.id) {
                    Label("Saved to Photos", systemImage: "checkmark.circle.fill")
                        .foregroundStyle(Theme.waveform)
                        .frame(maxWidth: .infinity, minHeight: 44)
                        .accessibilityIdentifier("export.savedToPhotos")
                } else if store.savingToPhotos.contains(file.id) {
                    Button {} label: {
                        HStack(spacing: 8) {
                            ProgressView().controlSize(.small)
                            Text("Saving to Photos…")
                        }
                        .frame(maxWidth: .infinity, minHeight: 44)
                    }
                    .buttonStyle(.prominent)
                    .disabled(true)
                    .accessibilityIdentifier("export.savingToPhotos")
                } else {
                    Button {
                        run { await store.saveToPhotos(file) }
                    } label: {
                        Label("Save to Photos", systemImage: "photo.badge.arrow.down").frame(maxWidth: .infinity, minHeight: 44)
                    }
                    .buttonStyle(.prominent)
                    .disabled(busy)
                    .accessibilityIdentifier("export.action.photos")
                }
            }
            HStack(spacing: 8) {
                Button {
                    run { shareURL = await store.local(file) }
                } label: {
                    Label("Share", systemImage: "square.and.arrow.up")
                        .frame(maxWidth: .infinity, minHeight: 44)
                }
                .buttonStyle(.quiet)
                .disabled(busy)
                .accessibilityIdentifier("export.action.share")

                Button {
                    run { filesURL = await store.local(file) }
                } label: {
                    Label("Save to Files", systemImage: "folder")
                        .frame(maxWidth: .infinity, minHeight: 44)
                }
                .buttonStyle(.quiet)
                .disabled(busy)
                .accessibilityIdentifier("export.action.files")
            }
        }
    }

    private func run(_ action: @escaping @MainActor () async -> Void) {
        guard !busy else { return }
        busy = true
        Task {
            await action()
            busy = false
        }
    }
}
