import SwiftUI

/// Rows that bring a file from the Mac to this iPhone and end in Photos or the share sheet.
struct SaveRows: View {
    let saver: MediaSaver
    /// `video` and `image` can go to Photos.
    let kind: String
    let start: () -> Void
    @State private var saved = false
    @State private var error: String?

    var body: some View {
        switch saver.state {
        case .idle:
            Button("Save to iPhone", systemImage: "arrow.down.circle", action: start)
                .frame(minHeight: 44)
                .accessibilityIdentifier("save.start")
        case .loading(let part):
            HStack {
                ProgressView(value: part) { Text("Copying from your Mac…").font(.subheadline) }
                Button("Cancel", systemImage: "xmark.circle.fill") { saver.cancel() }
                    .labelStyle(.iconOnly).buttonStyle(.borderless).frame(width: 44, height: 44)
            }
        case .failed(let reason):
            Text(reason).font(.footnote).foregroundStyle(Theme.error)
            Button("Try again", systemImage: "arrow.clockwise", action: start).frame(minHeight: 44)
        case .ready(let file):
            if kind == "video" || kind == "image" {
                Button(saved ? "Saved to Photos" : "Save to Photos", systemImage: saved ? "checkmark.circle.fill" : "photo.badge.plus") {
                    Task {
                        do {
                            try await MediaSaver.addToPhotos(file, isVideo: kind == "video")
                            (saved, error) = (true, nil)
                        } catch { self.error = "Photos did not take this file. Use Share instead. \(error.localizedDescription)" }
                    }
                }
                .disabled(saved)
                .frame(minHeight: 44)
                .accessibilityIdentifier("save.photos")
            }
            ShareLink(item: file) { Label("Share or save to Files", systemImage: "square.and.arrow.up") }
                .frame(minHeight: 44)
                .accessibilityIdentifier("save.share")
            if let error { Text(error).font(.footnote).foregroundStyle(Theme.error) }
        }
    }
}

/// Saves the part of a file that one clip uses. The Mac cuts it first, however long that takes.
struct ClipSaveSheet: View {
    let editor: Editor
    let item: Item
    @State private var saver = MediaSaver()
    @State private var job: String?
    @State private var error: String?
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            List {
                Section {
                    if let job = editor.jobs.job(job), !job.isDone { JobRow(job: job, store: editor.jobs) }
                    if let error {
                        Text(error).font(.footnote).foregroundStyle(Theme.error)
                        Button("Try again") { Task { await prepare() } }.frame(minHeight: 44)
                    }
                    if editor.jobs.job(job)?.isDone == true { SaveRows(saver: saver, kind: item.kind.rawValue, start: fetch) }
                } footer: {
                    Text("Only the part on the timeline, without effects. Use Export for the finished picture.")
                }
                .listRowBackground(Theme.surface)
            }
            .scrollContentBackground(.hidden)
            .background(Theme.page)
            .navigationTitle(item.title)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Done") { dismiss() } } }
        }
        .presentationDetents([.medium])
        .task { if job == nil { await prepare() } }
        .onChange(of: editor.jobs.job(job)) { _, _ in follow() }
        .onDisappear { saver.cancel() }
    }

    private func prepare() async {
        error = nil
        do {
            job = try await editor.jobs.start("media.download_clip", ["project": .string(editor.id), "item": .string(item.id)]).id
            follow()
        } catch { self.error = error.localizedDescription }
    }

    private func follow() {
        guard let job = editor.jobs.job(job) else { return }
        if job.isFailed { error = job.detail }
        if job.isDone, saver.state == .idle { fetch() }
    }

    private func fetch() {
        guard let result = editor.jobs.job(job)?.result, let path = result["url"].string else { return }
        saver.start(editor.link.web, path: path, name: result["filename"].string ?? "clip.mp4")
    }
}
