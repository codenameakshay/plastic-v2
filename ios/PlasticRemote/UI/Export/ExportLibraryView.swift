import SwiftUI

struct ExportLibraryView: View {
    let store: ExportStore
    @State private var shareURL: URL?
    @State private var filesURL: URL?
    @State private var pendingDelete: ExportFileRecord?
    @State private var logOf: ExportFileRecord?

    var body: some View {
        Group {
            if store.loadingExports && store.exports.isEmpty {
                ProgressView("Loading exports…").frame(maxWidth: .infinity, maxHeight: .infinity)
            } else if store.exports.isEmpty {
                ContentUnavailableView(
                    "No exports yet",
                    systemImage: "square.and.arrow.up",
                    description: Text("Finished and failed exports stay here, with their logs.")
                )
            } else {
                List {
                    ForEach(store.exports) { file in
                        ExportRow(
                            store: store,
                            file: file,
                            onShare: { shareURL = $0 },
                            onSaveToFiles: { filesURL = $0 },
                            onShowLog: { logOf = file },
                            onDelete: { pendingDelete = file }
                        )
                        .listRowBackground(Theme.surface)
                    }
                }
                .listStyle(.insetGrouped)
                .scrollContentBackground(.hidden)
                .refreshable { await store.refreshExports() }
            }
        }
        .safeAreaInset(edge: .bottom, spacing: 0) {
            if let status = store.statusMessage {
                Label(status, systemImage: "checkmark.circle.fill")
                    .font(.footnote.weight(.medium))
                    .foregroundStyle(Theme.waveform)
                    .frame(maxWidth: .infinity, minHeight: 44)
                    .background(.bar)
                    .accessibilityIdentifier("export.files.status")
                    .task(id: status) {
                        try? await Task.sleep(for: .seconds(4))
                        if !Task.isCancelled { store.clearStatus() }
                    }
            }
        }
        .confirmationDialog("Delete this export?", isPresented: Binding(
            get: { pendingDelete != nil },
            set: { if !$0 { pendingDelete = nil } }
        ), titleVisibility: .visible) {
            if let file = pendingDelete {
                Button(file.error == nil ? "Delete \(file.name) from your Mac" : "Delete this entry", role: .destructive) {
                    store.deleteExport(file)
                    pendingDelete = nil
                }
            }
            Button("Cancel", role: .cancel) { pendingDelete = nil }
        }
        .modifier(ExportFileSheets(store: store, shareURL: $shareURL, filesURL: $filesURL, logOf: $logOf))
    }
}

private struct ExportRow: View {
    let store: ExportStore
    let file: ExportFileRecord
    let onShare: (URL) -> Void
    let onSaveToFiles: (URL) -> Void
    let onShowLog: () -> Void
    let onDelete: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 12) {
                thumbnail
                VStack(alignment: .leading, spacing: 3) {
                    Text(file.name).font(.subheadline.weight(.medium)).lineLimit(1)
                    HStack(spacing: 6) {
                        Text(file.summary.first?.value ?? file.kind.capitalized)
                        Text("·")
                        if file.error == nil { Text(file.formattedSize).monospacedDigit() }
                        else { Text("Failed").foregroundStyle(Theme.error) }
                        if let w = file.width, let h = file.height {
                            Text("·")
                            Text("\(w)×\(h)").monospacedDigit()
                        }
                    }
                    .font(.caption)
                    .foregroundStyle(Theme.tertiary)
                    // The app has a TimelineView of its own.
                    SwiftUI.TimelineView(.everyMinute) { _ in
                        Text(ageText(file.createdDate, now: .now))
                    }
                    .font(.caption2)
                    .foregroundStyle(Theme.tertiary)
                }
                Spacer(minLength: 0)
            }
            if let error = file.error {
                Text(error).font(.caption).foregroundStyle(Theme.error).lineLimit(4)
            }
            ExportDownloadStatus(store: store, file: file)
            HStack(spacing: 8) {
                if file.error == nil {
                    if file.canSaveToPhotos {
                        let saved = store.savedToPhotos.contains(file.id)
                        let saving = store.savingToPhotos.contains(file.id)
                        actionButton(
                            saved ? "Saved to Photos" : saving ? "Saving…" : "Photos",
                            systemImage: saved ? "checkmark.circle.fill" : saving ? "arrow.down.circle" : "photo.badge.arrow.down",
                            id: "export.file.photos"
                        ) {
                            Task { await store.saveToPhotos(file) }
                        }
                        .disabled(saved || saving)
                    }
                    actionButton("Share", systemImage: "square.and.arrow.up", id: "export.file.share") {
                        Task { if let url = await store.local(file) { onShare(url) } }
                    }
                    actionButton("Files", systemImage: "folder", id: "export.file.files") {
                        Task { if let url = await store.local(file) { onSaveToFiles(url) } }
                    }
                }
                Spacer(minLength: 0)
                Menu {
                    if file.error == nil, store.downloader.existing(id: file.id, name: file.name) == nil {
                        Button("Download", systemImage: "arrow.down.circle") { store.download(file) }
                    }
                    if file.hasLog {
                        Button("View log", systemImage: "doc.text", action: onShowLog)
                    }
                    Button("Delete", systemImage: "trash", role: .destructive, action: onDelete)
                } label: {
                    Image(systemName: "ellipsis.circle")
                        .frame(width: 44, height: 44)
                }
                .accessibilityLabel("More actions")
                .accessibilityIdentifier("export.file.more")
            }
        }
        .padding(.vertical, 4)
        .task(id: file.id) {
            await store.loadThumbnail(for: file)
        }
    }

    private var thumbnail: some View {
        ZStack {
            RoundedRectangle(cornerRadius: 8).fill(Theme.raised)
            if let img = store.thumbnailCache[file.id] {
                Image(uiImage: img).resizable().scaledToFill()
            } else {
                Image(systemName: iconName).foregroundStyle(Theme.secondary)
            }
        }
        .frame(width: 64, height: 48)
        .clipShape(.rect(cornerRadius: 8))
    }

    private var iconName: String {
        switch file.kind {
        case "video": "film"
        case "audio": "waveform"
        case "gif": "sparkles.rectangle.stack"
        case "frame": "photo"
        case "subtitles": "captions.bubble"
        case "package": "archivebox"
        default: "doc"
        }
    }

    private func actionButton(_ label: String, systemImage: String, id: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            // The icon is above the text, so three of them fit in a row without breaking a word.
            VStack(spacing: 3) {
                Image(systemName: systemImage).font(.body).frame(height: 20)
                Text(label).font(.caption2.weight(.medium)).lineLimit(1).minimumScaleFactor(0.7)
            }
            .frame(minWidth: 44, minHeight: 44)
        }
        .buttonStyle(.quiet)
        .controlSize(.small)
        .accessibilityIdentifier(id)
    }
}
