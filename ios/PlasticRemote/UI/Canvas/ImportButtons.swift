import PhotosUI
import SwiftUI
import UniformTypeIdentifiers

/// Photos, Files and the camera, for a screen that puts what it imports straight to use.
struct ImportButtons: View {
    let editor: Editor
    /// Also puts each file on the timeline.
    var place = false
    /// One picture or video, instead of any number of files.
    var single = false
    /// The IDs of the uploads that started.
    var started: ([String]) -> Void = { _ in }

    @State private var photos: [PhotosPickerItem] = []
    @State private var showPhotos = false
    @State private var showFiles = false
    @State private var showCamera = false

    var body: some View {
        HStack(spacing: 10) {
            Button("Photos", systemImage: "photo.on.rectangle") { showPhotos = true }
                .accessibilityIdentifier("import.photos")
                .photosPicker(isPresented: $showPhotos, selection: $photos, maxSelectionCount: single ? 1 : nil, selectionBehavior: .ordered,
                              matching: .any(of: [.videos, .images]), preferredItemEncoding: .current)
            Button("Files", systemImage: "folder") { showFiles = true }
                .accessibilityIdentifier("import.files")
                .fileImporter(isPresented: $showFiles, allowedContentTypes: single ? [.movie, .video, .image] : [.movie, .video, .image, .audio],
                              allowsMultipleSelection: !single) { take($0) }
            if Camera.available {
                Button("Film", systemImage: "camera") { showCamera = true }
                    .accessibilityIdentifier("import.camera")
                    .camera(isPresented: $showCamera) { take(.success([$0])) }
            }
        }
        .buttonStyle(.quiet)
        .controlSize(.large)
        .disabled(editor.macWindow.readOnly)
        .onChange(of: photos) { _, picked in
            guard !picked.isEmpty else { return }
            photos = []
            Task { started(await Uploads.shared.enqueue(photos: picked, projectID: editor.id, place: place)) }
        }
    }

    private func take(_ result: Result<[URL], Error>) {
        do {
            let files = try result.get()
            // Files chosen together follow each other and are one undo step.
            let batch = files.count > 1 ? Uploads.newBatch() : nil
            started(try files.map { try Uploads.shared.enqueue(fileURL: $0, projectID: editor.id, place: place, batch: batch) })
            for file in files where Uploads.isInboxCopy(file) { try? FileManager.default.removeItem(at: file) }
        } catch {
            editor.notice = Editor.Notice(text: error.localizedDescription, isError: true)
        }
    }
}
