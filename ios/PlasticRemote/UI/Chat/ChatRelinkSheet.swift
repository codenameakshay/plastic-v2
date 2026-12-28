import PhotosUI
import SwiftUI
import UniformTypeIdentifiers

/// Every missing file of the project: found again on the Mac, or sent from this phone.
struct ChatRelinkSheet: View {
    let store: ChatStore
    @Environment(\.dismiss) private var dismiss

    @State private var showFind = false
    @State private var target: ChatMissingMedia?
    @State private var showFiles = false
    @State private var showPhotos = false
    @State private var photos: [PhotosPickerItem] = []
    @State private var error: String?

    var body: some View {
        NavigationStack {
            List {
                if let error {
                    Text(error).font(.caption).foregroundStyle(Theme.error).listRowBackground(Theme.surface)
                }
                if store.missingMedia.isEmpty {
                    ContentUnavailableView("No missing media", systemImage: "checkmark.circle", description: Text("Try your request again."))
                        .listRowBackground(Color.clear)
                } else {
                    Section {
                        Button("Find on your Mac", systemImage: "magnifyingglass") { showFind = true }
                            .frame(minHeight: 44)
                            .accessibilityIdentifier("chat.relink.look")
                    } footer: {
                        Text("Connect the drive that holds the files first.")
                    }
                    .listRowBackground(Theme.surface)

                    Section("Missing files") {
                        ForEach(store.missingMedia) { media in
                            HStack {
                                Text(media.name).foregroundStyle(Theme.text).lineLimit(2)
                                Spacer(minLength: 8)
                                Menu("Send file") {
                                    Button("Photos & videos", systemImage: "photo.on.rectangle") { target = media; showPhotos = true }
                                    Button("Choose file", systemImage: "folder") { target = media; showFiles = true }
                                }
                                .frame(minHeight: 44)
                                .accessibilityLabel("Send a file for \(media.name)")
                                .accessibilityIdentifier("chat.relink.send.\(media.id)")
                            }
                        }
                    }
                    .listRowBackground(Theme.surface)
                }
            }
            .listStyle(.insetGrouped)
            .scrollContentBackground(.hidden)
            .background(Theme.page)
            .safeAreaInset(edge: .bottom) { UploadQueueBar(uploads: Uploads.shared, projectID: store.editor.id) }
            .navigationTitle("Relink media")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) { Button("Done") { dismiss() } }
            }
            .photosPicker(isPresented: $showPhotos, selection: $photos, maxSelectionCount: 1, matching: .any(of: [.images, .videos]), preferredItemEncoding: .current)
            .fileImporter(isPresented: $showFiles, allowedContentTypes: [.movie, .audio, .image]) { result in
                guard case .success(let url) = result, let target else { return }
                do {
                    try Uploads.shared.enqueue(fileURL: url, projectID: store.editor.id, relinkMediaID: target.id)
                } catch {
                    self.error = error.localizedDescription
                }
            }
            .onChange(of: photos) { _, items in
                guard !items.isEmpty, let target else { return }
                photos = []
                Task { _ = await Uploads.shared.enqueue(photos: items, projectID: store.editor.id, relinkMediaID: target.id) }
            }
            .sheet(isPresented: $showFind, onDismiss: { Task { await store.loadState() } }) { FindMissingSheet(editor: store.editor) }
            .task { await store.loadState() }
        }
    }
}
