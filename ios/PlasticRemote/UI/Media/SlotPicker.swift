import PhotosUI
import SwiftUI
import UniformTypeIdentifiers

/// Fills one slot of a layout from the library, or with a new file from this iPhone.
struct SlotPicker: View {
    let editor: Editor
    let layoutID: String
    let slotIndex: Int
    let onPicked: () -> Void
    @State private var art: ArtStore
    @State private var uploads = Uploads.shared
    @State private var entries: [MediaEntry] = []
    @State private var search = ""
    @State private var loaded = false
    @State private var error: String?
    @State private var photo: PhotosPickerItem?
    @State private var showPhotos = false
    @State private var showFiles = false
    /// The upload whose file goes into the slot as soon as the Mac has it.
    @State private var waiting: String?
    @Environment(\.dismiss) private var dismiss

    init(editor: Editor, layoutID: String, slotIndex: Int, onPicked: @escaping () -> Void) {
        self.editor = editor
        self.layoutID = layoutID
        self.slotIndex = slotIndex
        self.onPicked = onPicked
        _art = State(initialValue: ArtStore(link: editor.link))
    }

    var body: some View {
        NavigationStack {
            VStack(spacing: 0) {
                UploadQueueBar(uploads: uploads, projectID: editor.id)
                List {
                    if let error { Text(error).font(.footnote).foregroundStyle(Theme.error).listRowBackground(Theme.surface) }
                    ForEach(entries) { entry in
                        Button { Task { await fill(entry.id) } } label: {
                            HStack(spacing: 12) {
                                Color.clear.frame(width: 64, height: 36)
                                    .background {
                                        if entry.exists, let poster = art.mediaPoster(project: editor.id, media: entry.id, version: entry.posterKey) {
                                            Image(uiImage: poster).resizable().scaledToFill()
                                        } else { Theme.raised }
                                    }
                                    .clipShape(.rect(cornerRadius: 6))
                                VStack(alignment: .leading) {
                                    Text(entry.name).font(.subheadline).foregroundStyle(Theme.text).lineLimit(1)
                                    Text(entry.exists ? entry.kind.capitalized : "Missing").font(.caption2).foregroundStyle(entry.exists ? Theme.tertiary : Theme.warning)
                                }
                                Spacer()
                                if entry.exists { Text("Use").font(.caption.weight(.semibold)).foregroundStyle(Theme.accent) }
                            }
                            .frame(minHeight: 48)
                        }
                        .disabled(!entry.exists)
                        .listRowBackground(Theme.surface)
                        .accessibilityIdentifier("slot.media.\(entry.id)")
                    }
                }
                .scrollContentBackground(.hidden)
                .overlay {
                    if !loaded { ProgressView() }
                    else if entries.isEmpty {
                        ContentUnavailableView(search.isEmpty ? "No video or images" : "No matching media", systemImage: "photo.on.rectangle",
                                               description: Text(search.isEmpty ? "Tap + to add one from this iPhone." : "Try a different search."))
                    }
                }
            }
            .background(Theme.page)
            .navigationTitle("Fill slot \(slotIndex + 1)")
            .navigationBarTitleDisplayMode(.inline)
            .searchable(text: $search, prompt: "Search video and images")
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } }
                ToolbarItem(placement: .primaryAction) {
                    Menu("Import", systemImage: "plus") {
                        Button("Photos", systemImage: "photo.on.rectangle") { showPhotos = true }
                        Button("Files", systemImage: "folder") { showFiles = true }
                    }
                    .accessibilityIdentifier("slot.import")
                }
            }
            .photosPicker(isPresented: $showPhotos, selection: $photo, matching: .any(of: [.videos, .images]), preferredItemEncoding: .current)
            .fileImporter(isPresented: $showFiles, allowedContentTypes: [.movie, .video, .image]) { result in
                do { waiting = try uploads.enqueue(fileURL: result.get(), projectID: editor.id) } catch { self.error = error.localizedDescription }
            }
            .onChange(of: photo) { _, item in
                guard let item else { return }
                photo = nil
                Task { waiting = await uploads.enqueue(photos: [item], projectID: editor.id).first }
            }
            .onChange(of: uploads.lastFinished?.seq) { _, _ in
                guard let result = uploads.lastFinished?.result, let waiting, result["id"].string == waiting, let media = result["media_id"].string else { return }
                self.waiting = nil
                Task { await fill(media) }
            }
            .task(id: "\(search)|\(editor.doc.revision)") { await load() }
        }
    }

    private func load() async {
        if !search.isEmpty { try? await Task.sleep(for: .milliseconds(200)) } // One question for a word, not for each letter.
        guard !Task.isCancelled else { return }
        do {
            let answer = try await editor.link.ask("media.list", ["project": .string(editor.id), "search": .string(search)], repeats: true)
            guard !Task.isCancelled else { return }
            entries = (answer["media"].array ?? []).map(MediaEntry.init).filter { $0.isVideo || $0.isImage }
        } catch { self.error = error.localizedDescription }
        loaded = true
    }

    private func fill(_ media: String) async {
        do {
            try await editor.perform("edit.media.slot_fill", ["layout": .string(layoutID), "slot": .int(Int64(slotIndex)), "media": .string(media)])
            onPicked()
            dismiss()
        } catch { self.error = error.localizedDescription }
    }
}
