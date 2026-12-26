import PhotosUI
import SwiftUI
import UniformTypeIdentifiers

struct MediaDetailSheet: View {
    let editor: Editor
    let entry: MediaEntry
    let art: ArtStore
    let uploads: Uploads
    let onDeleted: () -> Void

    @Environment(\.dismiss) private var dismiss
    @State private var details: JSON?
    @State private var error: String?
    @State private var source: SourceSheetItem?
    @State private var showInsights = false
    @State private var showFind = false
    @State private var showRelinkPhotos = false
    @State private var showRelinkFiles = false
    @State private var pickedRelinkPhoto: PhotosPickerItem?
    @State private var confirmDelete = false
    @State private var relinking: String?
    @State private var saver = MediaSaver()

    var body: some View {
        NavigationStack {
            List {
                if entry.exists {
                    Section {
                        if let poster = art.mediaPoster(project: editor.id, media: entry.id, version: entry.posterKey) {
                            Image(uiImage: poster)
                                .resizable()
                                .scaledToFit()
                                .frame(maxWidth: .infinity, maxHeight: 180)
                                .clipShape(.rect(cornerRadius: 10))
                                .listRowBackground(Color.clear)
                                .accessibilityHidden(true)
                        }
                        if entry.isAudio, let bins = art.waveform(project: editor.id, media: entry.id) {
                            CardWaveform(bins: bins)
                                .frame(height: 56)
                                .listRowBackground(Theme.surface)
                        }
                    }
                }

                if let error {
                    Text(error).font(.footnote).foregroundStyle(Theme.error).listRowBackground(Theme.surface)
                }
                if let relinking, let item = uploads.items.first(where: { $0.id == relinking }) {
                    Section { Text(item.state == .done ? "Relinked." : item.statusText).font(.footnote).foregroundStyle(item.state == .failed ? Theme.error : Theme.secondary) }
                        .listRowBackground(Theme.surface)
                }

                Section("Actions") {
                    if entry.exists, entry.isVideo || entry.isAudio {
                        Button("Preview source", systemImage: "play.rectangle") {
                            editor.player.pause()
                            source = SourceSheetItem(id: entry.id)
                        }
                        .frame(minHeight: 44)
                        .accessibilityIdentifier("media.detail.previewSource")
                    }
                    if entry.exists {
                        Button("Add at playhead", systemImage: "plus.rectangle.on.rectangle") {
                            editor.insert(entry)
                            dismiss()
                        }
                        .frame(minHeight: 44)
                        .accessibilityIdentifier("media.detail.insert")
                    }
                    if entry.supportsInsights {
                        Button("Insights & transcript", systemImage: "text.magnifyingglass") { showInsights = true }
                            .frame(minHeight: 44)
                            .accessibilityIdentifier("media.detail.insights")
                    }
                    if entry.missing {
                        Button("Find on your Mac", systemImage: "magnifyingglass") { showFind = true }
                            .frame(minHeight: 44)
                            .accessibilityIdentifier("media.detail.find")
                        Menu("Send a copy from this iPhone", systemImage: "link.badge.plus") {
                            Button("Photos", systemImage: "photo.on.rectangle") { showRelinkPhotos = true }
                            Button("Files", systemImage: "folder") { showRelinkFiles = true }
                        }
                        .frame(minHeight: 44)
                        .accessibilityIdentifier("media.detail.relinkUpload")
                    }
                    // A graphic is mostly code inside the project. Only some have a file of their own.
                    if entry.exists, !entry.isCode || details?["exists"].bool == true {
                        SaveRows(saver: saver, kind: entry.kind) {
                            saver.start(editor.link.web, path: "/v1/projects/\(editor.id)/media/\(entry.id)/file", name: entry.filename)
                        }
                    }
                    Button("Delete from library", systemImage: "trash", role: .destructive) { Task { await askDelete() } }
                        .frame(minHeight: 44)
                        .accessibilityIdentifier("media.detail.delete")
                }
                .listRowBackground(Theme.surface)

                Section("Details") {
                    LabeledContent("Name", value: entry.name)
                    LabeledContent("Type", value: entry.kind.capitalized)
                    LabeledContent("Status", value: entry.missing ? "Missing file" : "Ready")
                    if let d = entry.durationLabel { LabeledContent("Duration", value: d) }
                    if let size = details?["file_size"].int { LabeledContent("Size", value: formatBytes(size)) }
                    if let v = details?["video"], !v.isNull {
                        if let w = v["width"].int, let h = v["height"].int { LabeledContent("Resolution", value: "\(w)×\(h)") }
                        if let codec = v["codec"].string { LabeledContent("Video codec", value: codec) }
                        if let fps = v["fps"].double, fps > 0 { LabeledContent("Frame rate", value: String(format: "%.2f fps", fps)) }
                        if v["hlg"].bool == true { LabeledContent("Color", value: "HLG HDR") }
                    }
                    if let a = details?["audio"], !a.isNull {
                        if let codec = a["codec"].string { LabeledContent("Audio codec", value: codec) }
                        if let rate = a["sample_rate"].int { LabeledContent("Sample rate", value: "\(rate) Hz") }
                        if let ch = a["channels"].int { LabeledContent("Channels", value: "\(ch)") }
                    }
                }
                .listRowBackground(Theme.surface)

                if let used = details?["used_in"].array, !used.isEmpty {
                    Section("On the timeline") {
                        ForEach(used, id: \.self) { clip in
                            Button {
                                guard let id = clip["item"].string, let start = clip["start"].int else { return }
                                editor.choose(id)
                                editor.player.seek(start / max(editor.doc.canvas.frame, 1))
                                dismiss()
                            } label: {
                                LabeledContent(clip["name"].string ?? "Clip", value: timecode((clip["start"].int ?? 0) / max(editor.doc.canvas.frame, 1), fps: editor.doc.canvas.fps))
                            }
                            .frame(minHeight: 44)
                            .accessibilityHint("Goes to this clip")
                        }
                    }
                    .listRowBackground(Theme.surface)
                }
            }
            .scrollContentBackground(.hidden)
            .background(Theme.page)
            .navigationTitle(entry.name)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Done") { dismiss() } }
            }
            .sheet(item: $source) { item in
                SourcePlayerSheet(editor: editor, mediaID: item.id, jumpSeconds: item.jumpSeconds).presentationDetents([.large, .medium])
            }
            .sheet(isPresented: $showInsights) { MediaInsightsSheet(editor: editor, entry: entry) }
            .sheet(isPresented: $showFind) { FindMissingSheet(editor: editor) }
            .photosPicker(isPresented: $showRelinkPhotos, selection: $pickedRelinkPhoto, matching: .any(of: [.videos, .images]), preferredItemEncoding: .current)
            .fileImporter(isPresented: $showRelinkFiles, allowedContentTypes: [.movie, .video, .image, .audio]) { result in
                do { relinking = try uploads.enqueue(fileURL: result.get(), projectID: editor.id, relinkMediaID: entry.id) } catch { self.error = error.localizedDescription }
            }
            .onChange(of: pickedRelinkPhoto) { _, picked in
                guard let picked else { return }
                pickedRelinkPhoto = nil
                Task { relinking = await uploads.enqueue(photos: [picked], projectID: editor.id, relinkMediaID: entry.id).first }
            }
            .confirmationDialog("Delete \"\(entry.name)\" from the library?", isPresented: $confirmDelete, titleVisibility: .visible) {
                Button("Delete", role: .destructive) { Task { await delete() } }
            } message: {
                Text("The file itself stays on your Mac. You can undo this.")
            }
            .task { await loadDetails() }
            .onDisappear { saver.cancel() }
        }
    }

    private func loadDetails() async {
        do { details = try await editor.ask("media.details", ["media": .string(entry.id)]) } catch { self.error = error.localizedDescription }
    }

    private func askDelete() async {
        do {
            error = try await editor.ask("media.delete_check", ["media": [.string(entry.id)]])["refusal"].string
            confirmDelete = error == nil
        } catch { self.error = error.localizedDescription }
    }

    private func delete() async {
        do {
            try await editor.perform("edit.media.delete", ["media": [.string(entry.id)]])
            onDeleted()
            dismiss()
        } catch { self.error = error.localizedDescription }
    }
}

struct CardWaveform: View {
    let bins: [Double]

    var body: some View {
        SwiftUI.Canvas { context, size in
            guard !bins.isEmpty else { return }
            let step = size.width / CGFloat(bins.count)
            let mid = size.height / 2
            for (index, value) in bins.enumerated() {
                let h = max(2, CGFloat(min(max(value, 0), 1)) * size.height * 0.85)
                let rect = CGRect(x: CGFloat(index) * step + 0.5, y: mid - h / 2, width: max(1.5, step - 1.5), height: h)
                context.fill(Path(roundedRect: rect, cornerRadius: 1), with: .color(Theme.waveform))
            }
        }
        .accessibilityLabel("Waveform preview")
    }
}
