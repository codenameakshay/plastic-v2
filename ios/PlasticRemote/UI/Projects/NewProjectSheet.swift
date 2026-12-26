import AVFoundation
import PhotosUI
import SwiftUI
import UniformTypeIdentifiers

/// Creates a new project with name, frame shape, frame rate, and optional initial media.
/// When media is picked, the first finished upload creates and opens the project immediately.
struct NewProjectSheet: View {
    let link: MacLink
    let uploads: Uploads
    let shapes: [ProjectShapePreset]
    let fpsOptions: [Int64]
    /// Files from the share sheet of another app. More can arrive while this is open.
    @Binding var footage: [URL]
    let onOpen: (ProjectCard) -> Void
    let onWaitingForUpload: (ProjectCard) -> Void

    @Environment(\.dismiss) private var dismiss
    @State private var name = ""
    /// The tag of "Same as the first video".
    private static let match = "match"
    @State private var selectedShapeID = "landscape"
    @State private var place = true
    @State private var fps: Int64 = 30
    @State private var pickedPhotos: [PhotosPickerItem] = []
    /// Kept when adding media fails after the project was made, so trying again does not make a second one.
    @State private var created: ProjectCard?
    @State private var pickedFiles: [URL] = []
    @State private var showFileImporter = false
    @State private var showCamera = false
    @State private var busy = false
    @State private var stage: String?
    @State private var createTask: Task<Void, Never>?
    /// Files already copied from Photos while reading the first video's shape, handed directly to `Uploads`.
    @State private var preloadedPhotos: [Int: PickedMediaFile] = [:]
    @State private var error: String?

    private var selectedShape: ProjectShapePreset? {
        shapes.first { $0.id == selectedShapeID } ?? shapes.first
    }
    private var mediaCount: Int { pickedPhotos.count + pickedFiles.count }

    var body: some View {
        NavigationStack {
            Form {
                Section("Project") {
                    TextField(mediaCount > 0 ? "Project name (optional)" : "Project name", text: $name)
                        .autocorrectionDisabled()
                        .accessibilityIdentifier("newProject.name")
                }

                if !shapes.isEmpty {
                    Section("Frame shape") {
                        Picker("Shape", selection: $selectedShapeID) {
                            if mediaCount > 0 { Text("Same as the first video").tag(Self.match) }
                            ForEach(shapes) { shape in
                                Text("\(shape.label) (\(shape.width)×\(shape.height))").tag(shape.id)
                            }
                        }
                        .accessibilityIdentifier("newProject.shape")
                    }
                }

                if !fpsOptions.isEmpty, selectedShapeID != Self.match {
                    Section("Frame rate") {
                        Picker("FPS", selection: $fps) {
                            ForEach(fpsOptions, id: \.self) { rate in
                                Text("\(rate) fps").tag(rate)
                            }
                        }
                        .pickerStyle(.segmented)
                        .accessibilityIdentifier("newProject.fps")
                    }
                }

                Section("Start with media (optional)") {
                    let photoLabel = pickedPhotos.isEmpty ? "Pick from Photos" : "\(pickedPhotos.count) selected from Photos"
                    PhotosPicker(selection: $pickedPhotos, selectionBehavior: .ordered, matching: .any(of: [.videos, .images]), preferredItemEncoding: .current) {
                        Label(photoLabel, systemImage: "photo.on.rectangle")
                    }
                    .frame(minHeight: 44)
                    .accessibilityIdentifier("newProject.pickPhotos")

                    Button {
                        showFileImporter = true
                    } label: {
                        Label(
                            pickedFiles.isEmpty ? "Choose from Files" : "\(pickedFiles.count) chosen from Files",
                            systemImage: "folder"
                        )
                    }
                    .frame(minHeight: 44)
                    .accessibilityIdentifier("newProject.pickFiles")

                    if Camera.available {
                        Button { showCamera = true } label: { Label("Film a clip", systemImage: "camera") }
                            .frame(minHeight: 44)
                            .accessibilityIdentifier("newProject.film")
                    }

                    if mediaCount > 0 {
                        Toggle("Place on the timeline", isOn: $place)
                            .accessibilityIdentifier("newProject.place")
                        Text("The project opens when the first file is there. The others follow by themselves, in the order you chose them.")
                            .font(.caption)
                            .foregroundStyle(Theme.tertiary)
                    }
                }

                if let stage {
                    Section {
                        HStack(spacing: 10) {
                            ProgressView()
                            Text(stage).font(.subheadline).foregroundStyle(Theme.secondary)
                        }
                        .accessibilityElement(children: .combine)
                        .accessibilityIdentifier("newProject.stage")
                    }
                }

                if let error {
                    Section {
                        Text(error).foregroundStyle(Theme.error).font(.footnote)
                            .accessibilityIdentifier("newProject.error")
                    }
                }
            }
            // Other files now would not be the ones that are being copied.
            .disabled(busy)
            .scrollContentBackground(.hidden)
            .background(Theme.page)
            .navigationTitle("New project")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") {
                        createTask?.cancel()
                        createTask = nil
                        cleanPreloaded()
                        dismiss()
                    }
                    .disabled(created != nil && busy)
                    .accessibilityIdentifier("newProject.cancel")
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button(busy ? "Creating…" : "Create") {
                        createTask?.cancel()
                        createTask = Task { await create() }
                    }
                    .disabled(busy || (mediaCount == 0 && name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty))
                    .accessibilityIdentifier("newProject.create")
                }
            }
            .fileImporter(
                isPresented: $showFileImporter,
                allowedContentTypes: [.movie, .video, .image, .audio],
                allowsMultipleSelection: true
            ) { result in
                if case .success(let urls) = result {
                    // A clip that was filmed or shared here is not in Files, so choosing there leaves it.
                    pickedFiles = pickedFiles.filter { Uploads.isInboxCopy($0) } + urls
                }
            }
            .background { Color.clear.camera(isPresented: $showCamera) { pickedFiles.append($0) } }
            .onDisappear {
                // The camera covers this sheet, and what was filmed before is still wanted then.
                guard !showCamera else { return }
                createTask?.cancel()
                createTask = nil
                cleanPreloaded()
                for file in pickedFiles { Uploads.removeInboxCopy(file) }
            }
            .onChange(of: pickedPhotos) { _, _ in cleanPreloaded() }
            .onChange(of: mediaCount > 0) { _, hasMedia in
                // The frame of the footage is nearly always the right one. Another choice stays.
                if hasMedia, selectedShapeID == "landscape" { selectedShapeID = Self.match }
                if !hasMedia, selectedShapeID == Self.match { selectedShapeID = shapes.first?.id ?? "landscape" }
            }
            .onChange(of: footage, initial: true) { _, files in pickedFiles += files.filter { !pickedFiles.contains($0) } }
            .onAppear {
                if let firstFps = fpsOptions.first, !fpsOptions.contains(fps) {
                    fps = fpsOptions.contains(30) ? 30 : firstFps
                }
            }
        }
    }

    private func cleanPreloaded() {
        for file in preloadedPhotos.values { try? FileManager.default.removeItem(at: file.url) }
        preloadedPhotos.removeAll()
    }

    private func create() async {
        let trimmed = name.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty || mediaCount > 0, let shape = selectedShape else { return }
        busy = true
        error = nil
        stage = "Preparing…"
        defer {
            busy = false
            stage = nil
            createTask = nil
        }
        do {
            let project = try await made(trimmed, shape)
            try Task.checkCancellation()
            if mediaCount == 0 {
                dismiss()
                onOpen(project)
                return
            }
            stage = "Starting upload…"
            let batch = pickedFiles.count > 1 ? Uploads.newBatch() : nil
            while let file = pickedFiles.first {
                try uploads.enqueue(fileURL: file, projectID: project.id, place: place, batch: batch)
                pickedFiles.removeFirst()
                Uploads.removeInboxCopy(file)
            }
            let photos = pickedPhotos, place = place
            let handedOver = preloadedPhotos
            preloadedPhotos.removeAll()
            onWaitingForUpload(project)
            dismiss()
            // Photos may have to fetch the remaining items from iCloud first. The list of uploads shows how far that is.
            if !photos.isEmpty {
                Task { await uploads.enqueue(photos: photos, projectID: project.id, place: place, preloaded: handedOver) }
            }
        } catch is CancellationError {
            return
        } catch {
            self.error = error.localizedDescription
        }
    }

    private func made(_ name: String, _ shape: ProjectShapePreset) async throws -> ProjectCard {
        if let created { return created }
        var format = ClipFormat(width: shape.width, height: shape.height, fps: fps)
        if selectedShapeID == Self.match, let clip = await firstVideo() { format = clip.even }
        try Task.checkCancellation()
        stage = "Creating project…"
        let wish: JSON = [
            "name": .string(name),
            "width": .int(format.width),
            "height": .int(format.height),
            "fps": .int(format.rate(in: fpsOptions)),
        ]
        let link = link
        let project = ProjectCard(json: try await link.ask("library.create", wish))
        // Cancel does not stop the Mac. What it still made goes to its Trash.
        if Task.isCancelled {
            Task { try? await link.ask("library.delete", ["projects": [.string(project.id)]]) }
            throw CancellationError()
        }
        created = project
        return project
    }

    /// Reads the frame of the first video that was picked. Photos leave the preset as it is: a camera's still is
    /// far larger than a video frame. Any transferred Photos file is kept in `preloadedPhotos` so upload reuses it.
    private func firstVideo() async -> ClipFormat? {
        for file in pickedFiles {
            guard !Task.isCancelled else { return nil }
            let scoped = file.startAccessingSecurityScopedResource()
            defer { if scoped { file.stopAccessingSecurityScopedResource() } }
            if let format = await ClipFormat.read(video: file) { return format }
        }
        for (index, photo) in pickedPhotos.enumerated() where photo.supportedContentTypes.contains(where: { $0.conforms(to: .movie) }) {
            guard !Task.isCancelled else { return nil }
            let file: PickedMediaFile
            if let existing = preloadedPhotos[index] {
                file = existing
            } else {
                stage = "Getting first video from Photos…"
                guard let loaded = try? await photo.loadTransferable(type: PickedMediaFile.self) else { continue }
                if Task.isCancelled {
                    try? FileManager.default.removeItem(at: loaded.url)
                    return nil
                }
                preloadedPhotos[index] = loaded
                file = loaded
            }
            if let format = await ClipFormat.read(video: file.url) { return format }
        }
        return nil
    }
}

/// The frame size and rate of a clip as it is shown, so an upright iPhone video is 1080 × 1920.
nonisolated struct ClipFormat: Equatable, Sendable {
    var width: Int64
    var height: Int64
    var fps: Double

    init(width: Int64, height: Int64, fps: Int64) { (self.width, self.height, self.fps) = (width, height, Double(fps)) }

    init(size: CGSize, turned: CGAffineTransform, fps: Double) {
        let shown = CGRect(origin: .zero, size: size).applying(turned)
        let w = shown.width.isFinite ? Int64(min(max(0, shown.width.rounded()), 100_000)) : 1920
        let h = shown.height.isFinite ? Int64(min(max(0, shown.height.rounded()), 100_000)) : 1080
        (width, height, self.fps) = (w, h, fps.isFinite && fps > 0 ? fps : 30)
    }

    @concurrent static func read(video: URL) async -> ClipFormat? {
        guard let track = try? await AVURLAsset(url: video).loadTracks(withMediaType: .video).first,
              let (size, turned, rate) = try? await track.load(.naturalSize, .preferredTransform, .nominalFrameRate) else { return nil }
        return ClipFormat(size: size, turned: turned, fps: Double(rate))
    }

    /// The Mac takes even sizes between 160 and 7680.
    var even: ClipFormat {
        var copy = self
        let w = min(max(160, width - width % 2), 7680)
        let h = min(max(160, height - height % 2), 7680)
        (copy.width, copy.height) = (w, h)
        return copy
    }

    /// The nearest rate that the Mac offers: 29.97 is 30.
    func rate(in rates: [Int64]) -> Int64 {
        rates.min { abs(Double($0) - fps) < abs(Double($1) - fps) } ?? Int64(fps.rounded())
    }
}
