import AVKit
import PhotosUI
import SwiftUI
import UniformTypeIdentifiers

struct RecipeDetailView: View {
    let link: MacLink
    let recipe: RecipeSummary
    let projects: [ProjectCard]
    let onOpenProject: (ProjectCard, String) -> Void

    @State private var detail: JSON?
    @State private var inputs: [String: String] = [:]
    @State private var starterItems: [PhotosPickerItem] = []
    @State private var starterFiles: [URL] = []
    @State private var showFiles = false
    @State private var projectName = ""
    @State private var showProjectPicker = false
    @State private var showPreviewErrorDetails = false
    @State private var previewPlayer: AVPlayer?
    @State private var previewLoadTask: Task<Void, Never>?
    @State private var previewFileURL: URL?
    @State private var isPlaying = false
    @State private var isMuted = true
    @State private var position = 0.0
    @State private var seeking = false
    @State private var duration = 1.0
    @State private var previewJobID: String?
    @State private var startJobID: String?
    @State private var starting = false
    @State private var jobs: JobStore
    @State private var error: String?
    @State private var previewError: String?

    init(link: MacLink, recipe: RecipeSummary, projects: [ProjectCard], onOpenProject: @escaping (ProjectCard, String) -> Void) {
        self.link = link
        self.recipe = recipe
        self.projects = projects
        self.onOpenProject = onOpenProject
        _jobs = State(initialValue: JobStore(link: link))
    }

    private var previewJob: Job? { jobs.job(previewJobID) }
    private var startJob: Job? { jobs.job(startJobID) }
    private var isStarting: Bool { starting || startJob?.isRunning == true }
    private var requiredInputs: [String] { (detail?["inputs"].array ?? []).compactMap(\.string) }
    private var kitFiles: [String] { (detail?["files"].array ?? []).compactMap(\.string) }
    private var instructions: String { detail?["instructions"].string ?? "" }
    private var previewSource: String { detail?["preview_source"].string ?? "" }
    private var aspect: Double { detail?["aspect"].double ?? (recipe.fixed ? 4.0 / 3.0 : 16.0 / 9.0) }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 18) {
                previewCard

                if !requiredInputs.isEmpty {
                    VStack(alignment: .leading, spacing: 12) {
                        Text("You bring").font(.headline)
                        ForEach(requiredInputs, id: \.self) { key in
                            VStack(alignment: .leading, spacing: 4) {
                                Text(key).font(.caption.weight(.medium)).foregroundStyle(Theme.secondary)
                                TextField("Enter \(key)…", text: Binding(
                                    get: { inputs[key] ?? "" },
                                    set: { inputs[key] = $0 }
                                ))
                                .padding(10)
                                .background(Theme.surface, in: RoundedRectangle(cornerRadius: 8))
                                .accessibilityIdentifier("recipe.input.\(key)")
                            }
                        }
                    }
                    .padding(14)
                    .background(Theme.raised.opacity(0.45), in: RoundedRectangle(cornerRadius: 12))
                }

                VStack(alignment: .leading, spacing: 8) {
                    Text("Starter media (optional)").font(.headline)
                    HStack(spacing: 20) {
                        PhotosPicker(selection: $starterItems, matching: .any(of: [.videos, .images]), preferredItemEncoding: .current) {
                            Label(starterItems.isEmpty ? "Photos" : "Photos (\(starterItems.count))", systemImage: "photo.on.rectangle.angled")
                        }
                        .frame(minHeight: 44)
                        .accessibilityIdentifier("recipe.starterMedia")
                        Button(starterFiles.isEmpty ? "Files" : "Files (\(starterFiles.count))", systemImage: "folder") { showFiles = true }
                            .frame(minHeight: 44)
                            .accessibilityIdentifier("recipe.starterFiles")
                        Spacer()
                        if !starterItems.isEmpty || !starterFiles.isEmpty {
                            Button("Clear") { starterItems = []; starterFiles = [] }
                                .frame(minHeight: 44)
                                .accessibilityIdentifier("recipe.clearMedia")
                        }
                    }
                    .font(.subheadline)
                    ForEach(starterFiles, id: \.self) { Text($0.lastPathComponent).font(.caption).foregroundStyle(Theme.tertiary).lineLimit(1) }
                }
                .padding(14)
                .background(Theme.surface, in: RoundedRectangle(cornerRadius: 12))

                VStack(alignment: .leading, spacing: 4) {
                    Text("Name of a new project").font(.caption.weight(.medium)).foregroundStyle(Theme.secondary)
                    TextField(recipe.name, text: $projectName)
                        .padding(10)
                        .background(Theme.surface, in: RoundedRectangle(cornerRadius: 8))
                        .accessibilityIdentifier("recipe.projectName")
                }

                if let job = startJob {
                    JobRow(job: job, store: jobs)
                        .padding(12)
                        .background(Theme.surface, in: RoundedRectangle(cornerRadius: 12))
                }

                if let error {
                    Text(error).font(.footnote).foregroundStyle(Theme.error)
                        .padding(.horizontal, 4)
                }

                VStack(alignment: .leading, spacing: 10) {
                    Text("What's in it").font(.headline)
                    Text(instructions).font(.subheadline).foregroundStyle(Theme.secondary)
                    if !kitFiles.isEmpty {
                        Divider()
                        ForEach(kitFiles, id: \.self) { file in
                            Text(file).font(.caption.monospaced()).foregroundStyle(Theme.tertiary)
                        }
                    }
                }
                .padding(14)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(Theme.surface, in: RoundedRectangle(cornerRadius: 12))

                VStack(spacing: 10) {
                    Button {
                        Task { await start(newProject: true, existing: nil) }
                    } label: {
                        Text(isStarting ? "Starting…" : "Start new remix")
                            .font(.headline)
                            .frame(maxWidth: .infinity, minHeight: 48)
                    }
                    .buttonStyle(.prominent)
                    .disabled(isStarting)
                    .accessibilityIdentifier("recipe.startNew")

                    Button {
                        showProjectPicker = true
                    } label: {
                        Text("Use existing project")
                            .font(.subheadline.weight(.semibold))
                            .frame(maxWidth: .infinity, minHeight: 44)
                    }
                    .buttonStyle(.bordered)
                    .disabled(isStarting || projects.isEmpty)
                    .accessibilityIdentifier("recipe.startExisting")
                }
            }
            .padding(16)
        }
        .background(Theme.page)
        .navigationTitle(recipe.name)
        .navigationBarTitleDisplayMode(.inline)
        // Leaving now would lose the new project, its chat draft and the starter media. Without the Mac nobody has to wait.
        .navigationBarBackButtonHidden(isStarting && link.phase == .online)
        .interactiveDismissDisabled(isStarting && link.phase == .online)
        .sheet(isPresented: $showProjectPicker) {
            NavigationStack {
                List(projects) { project in
                    Button {
                        showProjectPicker = false
                        Task { await start(newProject: false, existing: project) }
                    } label: {
                        Text(project.name).foregroundStyle(Theme.text)
                    }
                    .listRowBackground(Theme.surface)
                }
                .scrollContentBackground(.hidden)
                .background(Theme.page)
                .navigationTitle("Choose Project")
                .navigationBarTitleDisplayMode(.inline)
                .toolbar {
                    ToolbarItem(placement: .cancellationAction) {
                        Button("Cancel") { showProjectPicker = false }
                    }
                }
            }
        }
        .fileImporter(isPresented: $showFiles, allowedContentTypes: [.movie, .video, .image, .audio], allowsMultipleSelection: true) { result in
            switch result {
            case .success(let urls): starterFiles = urls
            case .failure(let problem): error = problem.localizedDescription
            }
        }
        .onAppear { link.listen("recipe_detail", event: { jobs.take($0) }, online: { Task { await jobs.load() } }) }
        .onDisappear {
            previewLoadTask?.cancel()
            previewLoadTask = nil
            previewPlayer?.pause()
            previewPlayer = nil
            if let url = previewFileURL {
                try? FileManager.default.removeItem(at: url)
                previewFileURL = nil
            }
            // Each recipe starts a render, and looking through a few would fill the Mac's job list.
            if let job = previewJob, job.isRunning { jobs.cancel(job) }
            link.stopListening("recipe_detail")
        }
        .onChange(of: previewJob?.json) { _, _ in
            guard let job = previewJob else { return }
            if job.isDone, let path = job.result["url"].string {
                previewLoadTask?.cancel()
                previewLoadTask = Task { await loadPreviewFile(path: path) }
            } else if job.isFailed {
                previewError = job.detail
            }
        }
        .onChange(of: startJob?.json) { _, _ in
            guard let job = startJob else { return }
            if job.isDone, let id = job.result["project"].string {
                let name = job.result["name"].string ?? recipe.name
                let prompt = job.result["prompt"].string ?? ""
                sendStarterMedia(to: id)
                let card = ProjectCard(json: ["id": .string(id), "name": .string(name)])
                onOpenProject(card, prompt)
            } else if job.isFailed {
                error = job.detail
            }
        }
        .task { await loadDetail() }
        .task(id: previewPlayer) {
            // Follows the player, because it stops at the end by itself and has its own buttons.
            while !Task.isCancelled, let player = previewPlayer {
                isPlaying = player.timeControlStatus != .paused
                isMuted = player.isMuted
                let current = player.currentTime().seconds
                if current.isFinite, !seeking { position = current }
                if let total = player.currentItem?.duration.seconds, total.isFinite, total > 0 {
                    duration = total
                }
                try? await Task.sleep(for: .milliseconds(100))
            }
        }
    }

    @ViewBuilder private var previewCard: some View {
        VStack(alignment: .leading, spacing: 10) {
            ZStack {
                if let previewPlayer {
                    VideoPlayer(player: previewPlayer)
                        .aspectRatio(aspect, contentMode: .fit)
                } else {
                    RecipeThumbnail(recipe: recipe)
                        .aspectRatio(aspect, contentMode: .fit)
                        .overlay {
                            if previewJob?.isRunning == true {
                                VStack(spacing: 8) {
                                    ProgressView().controlSize(.large)
                                    Text("Rendering preview…").font(.caption).foregroundStyle(.white)
                                }
                                .padding(14)
                                .background(.black.opacity(0.65), in: RoundedRectangle(cornerRadius: 12))
                            } else {
                                Button {
                                    Task { await renderPreview() }
                                } label: {
                                    Label("Play preview", systemImage: "play.fill")
                                        .font(.subheadline.weight(.semibold))
                                        .padding(.horizontal, 16).padding(.vertical, 10)
                                        .background(.black.opacity(0.7), in: Capsule())
                                        .foregroundStyle(.white)
                                }
                                .accessibilityIdentifier("recipe.preview")
                            }
                        }
                }
            }
            .clipShape(RoundedRectangle(cornerRadius: 10))

            if let player = previewPlayer {
                HStack(spacing: 12) {
                    Button(isPlaying ? "Pause" : "Play", systemImage: isPlaying ? "pause.fill" : "play.fill") {
                        togglePlay(player)
                    }
                    .labelStyle(.iconOnly)
                    .frame(width: 44, height: 44)
                    .accessibilityIdentifier("recipe.previewPlay")

                    Slider(value: $position, in: 0...max(duration, 0.1)) { editing in
                        seeking = editing
                        if !editing {
                            player.seek(to: CMTime(seconds: position, preferredTimescale: 600))
                        }
                    }

                    Text("\(Int(position))s / \(Int(duration))s")
                        .font(.caption.monospacedDigit()).foregroundStyle(Theme.tertiary)

                    Button(isMuted ? "Unmute" : "Mute", systemImage: isMuted ? "speaker.slash.fill" : "speaker.wave.2.fill") {
                        isMuted.toggle()
                        player.isMuted = isMuted
                    }
                    .labelStyle(.iconOnly)
                    .frame(width: 44, height: 44)
                    .accessibilityIdentifier("recipe.previewMute")
                }
            }

            if !previewSource.isEmpty {
                Text(previewSource).font(.caption).foregroundStyle(Theme.tertiary)
            }

            if let previewError {
                VStack(alignment: .leading, spacing: 6) {
                    HStack {
                        Text("Preview unavailable").font(.caption.weight(.semibold)).foregroundStyle(Theme.error)
                        Spacer()
                        Button(showPreviewErrorDetails ? "Hide details" : "Details") {
                            showPreviewErrorDetails.toggle()
                        }
                        .font(.caption)
                    }
                    if showPreviewErrorDetails {
                        Text(previewError).font(.caption2).foregroundStyle(Theme.tertiary)
                    }
                }
            }
        }
        .padding(12)
        .background(Theme.surface, in: RoundedRectangle(cornerRadius: 12))
    }

    private func loadDetail() async {
        do {
            let reply = try await link.ask("recipes.show", ["id": .string(recipe.id)], repeats: true)
            detail = reply
            if let existing = reply["preview_url"].string {
                await loadPreviewFile(path: existing)
            } else {
                await renderPreview()
            }
        } catch {
            self.error = error.localizedDescription
        }
    }

    private func renderPreview() async {
        guard previewJob?.isRunning != true else { return }
        previewError = nil
        do {
            let job = try await jobs.start("recipes.preview", ["id": .string(recipe.id)])
            previewJobID = job.id
        } catch {
            previewError = error.localizedDescription
        }
    }

    private func loadPreviewFile(path: String) async {
        guard let web = link.web else { return }
        do {
            let data = try await web.data(path)
            try Task.checkCancellation()
            let local = FileManager.default.temporaryDirectory.appending(path: "recipe-\(recipe.id).mp4")
            try await Self.writeFile(data, to: local)
            try Task.checkCancellation()
            previewFileURL = local
            let player = AVPlayer(url: local)
            player.isMuted = isMuted
            previewPlayer = player
            position = 0
            player.play()
        } catch is CancellationError {
        } catch {
            previewError = error.localizedDescription
        }
    }

    @concurrent private nonisolated static func writeFile(_ data: Data, to url: URL) async throws {
        try data.write(to: url, options: .atomic)
    }

    private func togglePlay(_ player: AVPlayer) {
        if isPlaying {
            player.pause()
        } else {
            if let total = player.currentItem?.duration.seconds, total.isFinite, position >= total - 0.1 {
                player.seek(to: .zero)
                position = 0
            }
            player.play()
        }
    }

    private func start(newProject: Bool, existing: ProjectCard?) async {
        guard !isStarting else { return }
        starting = true
        defer { starting = false }
        error = nil
        var inputMap: [String: JSON] = [:]
        for key in requiredInputs {
            let value = (inputs[key] ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
            if value.isEmpty {
                error = "Enter a value for \(key)."
                return
            }
            inputMap[key] = .string(value)
        }
        var params: JSON = [
            "id": .string(recipe.id),
            "inputs": .object(inputMap),
            "new_project": .bool(newProject),
        ]
        if let existing {
            params["project"] = .string(existing.id)
        } else {
            let name = projectName.trimmingCharacters(in: .whitespacesAndNewlines)
            params["name"] = .string(name.isEmpty ? recipe.name : name)
        }
        do {
            let job = try await jobs.start("recipes.start", params)
            startJobID = job.id
        } catch {
            self.error = error.localizedDescription
        }
    }

    /// The upload bar shows the progress of each file, and keeps one that failed with its reason.
    private func sendStarterMedia(to projectID: String) {
        for file in starterFiles {
            do { try Uploads.shared.enqueue(fileURL: file, projectID: projectID) } catch { self.error = error.localizedDescription }
        }
        let photos = starterItems
        if !photos.isEmpty { Task { _ = await Uploads.shared.enqueue(photos: photos, projectID: projectID) } }
        (starterFiles, starterItems) = ([], [])
    }
}
