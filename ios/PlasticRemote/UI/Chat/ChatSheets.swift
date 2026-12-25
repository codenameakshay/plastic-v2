import AVKit
import PhotosUI
import SwiftUI

struct ChatHistorySheet: View {
    @Bindable var store: ChatStore
    @Environment(\.dismiss) private var dismiss

    /// Opening another conversation would drop the draft, so that needs a yes.
    @State private var opening: ChatHistorySummary?
    @State private var renaming: ChatHistorySummary?
    @State private var renameText = ""
    @State private var deleting: ChatHistorySummary?

    var body: some View {
        NavigationStack {
            List {
                if let error = store.historyError {
                    Text(error)
                        .font(.caption)
                        .foregroundStyle(Theme.error)
                        .listRowBackground(Theme.surface)
                }
                if store.history.isEmpty {
                    ContentUnavailableView("No conversations found", systemImage: "bubble.left")
                        .listRowBackground(Color.clear)
                } else {
                    ForEach(store.history) { item in
                        Button {
                            if item.active { dismiss() } else if store.hasDraft { opening = item } else { open(item) }
                        } label: {
                            HStack {
                                VStack(alignment: .leading, spacing: 4) {
                                    Text(item.title)
                                        .font(.body)
                                        .foregroundStyle(Theme.text)
                                        .lineLimit(2)
                                    Text(ageText(item.updated, now: .now))
                                        .font(.caption)
                                        .foregroundStyle(Theme.tertiary)
                                }
                                Spacer(minLength: 8)
                                if item.active {
                                    Text("Open").font(.caption2.weight(.semibold)).foregroundStyle(Theme.accent)
                                } else if item.background {
                                    Text("Running").font(.caption2.weight(.semibold)).foregroundStyle(Theme.warning)
                                }
                            }
                            .frame(minHeight: 44)
                        }
                        .listRowBackground(Theme.surface)
                        .swipeActions(edge: .trailing, allowsFullSwipe: false) {
                            if !item.background && !(item.active && store.isBusy) {
                                Button("Delete", role: .destructive) { deleting = item }
                            }
                            Button("Rename") {
                                renaming = item
                                renameText = item.title
                            }
                            .tint(Theme.accent)
                        }
                        .accessibilityIdentifier("chat.history.item.\(item.id)")
                    }
                }
            }
            .listStyle(.insetGrouped)
            .scrollContentBackground(.hidden)
            .background(Theme.page)
            .searchable(text: $store.historyQuery, prompt: "Find a conversation")
            .onChange(of: store.historyQuery) {
                Task { await store.loadHistory() }
            }
            .navigationTitle("History")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Done") { dismiss() }
                }
            }
            .task {
                store.historyQuery = ""
                await store.loadHistory()
            }
            .confirmationDialog(
                "Your draft is not sent. Clear it to open this conversation?",
                isPresented: Binding(get: { opening != nil }, set: { if !$0 { opening = nil } }),
                titleVisibility: .visible
            ) {
                Button("Clear draft and open", role: .destructive) {
                    guard let item = opening else { return }
                    opening = nil
                    store.clearDraft()
                    open(item)
                }
                Button("Cancel", role: .cancel) { opening = nil }
            }
            .alert("Rename conversation", isPresented: Binding(get: { renaming != nil }, set: { if !$0 { renaming = nil } })) {
                TextField("Conversation name", text: $renameText)
                Button("Cancel", role: .cancel) { renaming = nil }
                Button("Save") {
                    guard let item = renaming else { return }
                    let title = renameText
                    renaming = nil
                    Task { _ = await store.renameConversation(item.id, title: title) }
                }
            }
            .confirmationDialog(
                "Permanently delete “\(deleting?.title ?? "")”?",
                isPresented: Binding(get: { deleting != nil }, set: { if !$0 { deleting = nil } }),
                titleVisibility: .visible
            ) {
                Button("Delete", role: .destructive) {
                    guard let item = deleting else { return }
                    deleting = nil
                    Task { _ = await store.deleteConversation(item.id) }
                }
                Button("Cancel", role: .cancel) { deleting = nil }
            }
        }
    }

    private func open(_ item: ChatHistorySummary) {
        Task { if await store.openConversation(item.id) { dismiss() } }
    }
}

struct ChatConfigSheet: View {
    let store: ChatStore
    let onOpenAgents: () -> Void
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            Form {
                Section("Agent") {
                    if store.providers.isEmpty {
                        Text(store.providerError ?? "No enabled local agent found on your Mac.")
                            .font(.subheadline)
                            .foregroundStyle(Theme.secondary)
                    } else {
                        Picker("Agent", selection: Binding(
                            get: { store.selectedProvider ?? "" },
                            set: { store.setProvider($0) }
                        )) {
                            ForEach(store.providers) { provider in
                                Text(provider.label).tag(provider.id)
                            }
                        }
                        .pickerStyle(.segmented)
                        .disabled(store.isBusy)
                        .accessibilityIdentifier("chat.config.provider")
                    }
                    Button("Agent settings…", action: onOpenAgents)
                        .accessibilityIdentifier("chat.config.agents")
                }

                if let catalog = store.currentCatalog {
                    Section {
                        if catalog.loading {
                            HStack(spacing: 10) {
                                ProgressView().controlSize(.small)
                                Text("Checking available models…")
                                    .foregroundStyle(Theme.secondary)
                            }
                        } else {
                            Picker("Model", selection: Binding(
                                get: { catalog.selectedModel ?? "" },
                                set: { store.setModel($0.isEmpty ? nil : $0) }
                            )) {
                                Text("Default").tag("")
                                ForEach(catalog.models) { model in
                                    Text(model.id).tag(model.id)
                                }
                            }
                            .disabled(catalog.locked || store.isBusy)
                            .accessibilityIdentifier("chat.config.model")

                            if !catalog.activeEfforts.isEmpty {
                                Picker("Effort", selection: Binding(
                                    get: { catalog.selectedEffort ?? "" },
                                    set: { store.setEffort($0.isEmpty ? nil : $0) }
                                )) {
                                    Text("Default").tag("")
                                    ForEach(catalog.activeEfforts, id: \.self) { effort in
                                        Text(effort.capitalized).tag(effort)
                                    }
                                }
                                .disabled(catalog.locked || store.isBusy)
                                .accessibilityIdentifier("chat.config.effort")
                            }
                        }
                    } header: {
                        Text("Model")
                    } footer: {
                        if catalog.locked {
                            Text("Model and effort are locked once a conversation starts. Start a new chat to change them.")
                        }
                    }
                }

                if !store.allSkills.isEmpty {
                    Section("Skills") {
                        ForEach(store.allSkills) { skill in
                            Toggle(skill.label, isOn: Binding(
                                get: { store.enabledSkills.contains(skill.id) },
                                set: { _ in store.toggleSkill(skill.id) }
                            ))
                            .disabled(store.isBusy)
                            .accessibilityIdentifier("chat.config.skill.\(skill.id)")
                        }
                    }
                }
            }
            .scrollContentBackground(.hidden)
            .background(Theme.page)
            .navigationTitle("Chat settings")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button("Done") { dismiss() }
                }
            }
        }
    }
}

struct ChatAgentsSheet: View {
    let store: ChatStore
    @Environment(\.dismiss) private var dismiss
    @State private var confirmInstall: ChatAgentStatus?

    var body: some View {
        NavigationStack {
            List {
                if let error = store.agentsError {
                    Text(error)
                        .font(.caption)
                        .foregroundStyle(Theme.error)
                        .listRowBackground(Theme.surface)
                }
                ForEach(store.agents) { agent in
                    VStack(alignment: .leading, spacing: 8) {
                        HStack {
                            VStack(alignment: .leading, spacing: 2) {
                                Text(agent.label).font(.body.weight(.semibold)).foregroundStyle(Theme.text)
                                Text(agent.statusLine).font(.caption).foregroundStyle(Theme.secondary)
                            }
                            Spacer(minLength: 8)
                            if agent.installed {
                                Toggle("Enable \(agent.label)", isOn: Binding(
                                    get: { agent.enabled },
                                    set: { store.setAgentEnabled(agent.id, enabled: $0) }
                                ))
                                .labelsHidden()
                                .accessibilityIdentifier("chat.agents.toggle.\(agent.id)")
                            }
                        }
                        if let job = store.installJob(agent), !agent.installed {
                            JobRow(job: job, store: store.editor.jobs)
                            if job.isDone {
                                Text("Homebrew finished, but Plastic can't find the program. Check it on your Mac, then check again.")
                                    .font(.caption)
                                    .foregroundStyle(Theme.warning)
                            }
                        }
                        if !agent.installed, store.installJob(agent)?.isRunning != true {
                            if store.brewAvailable {
                                Button("Install \(agent.label)…") { confirmInstall = agent }
                                    .buttonStyle(.bordered)
                                    .frame(minHeight: 44)
                                    .accessibilityIdentifier("chat.agents.install.\(agent.id)")
                            } else {
                                Text("Install the CLI or Homebrew on your Mac, then check again.")
                                    .font(.caption)
                                    .foregroundStyle(Theme.tertiary)
                            }
                        }
                    }
                    .padding(.vertical, 4)
                    .listRowBackground(Theme.surface)
                    .onChange(of: store.installJob(agent)?.isRunning) { before, _ in
                        if before == true { Task { await store.loadAgents(recheck: true) } }
                    }
                }
                Section {
                    Button {
                        Task { await store.loadAgents(recheck: true) }
                    } label: {
                        HStack {
                            Text("Check again")
                            Spacer()
                            if store.checkingAgents { ProgressView().controlSize(.small) }
                        }
                        .frame(minHeight: 44)
                    }
                    .disabled(store.checkingAgents)
                    .listRowBackground(Theme.surface)
                    .accessibilityIdentifier("chat.agents.recheck")
                }
            }
            .listStyle(.insetGrouped)
            .scrollContentBackground(.hidden)
            .background(Theme.page)
            .navigationTitle("Local agents")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button("Done") { dismiss() }
                }
            }
            .task { await store.loadAgents(recheck: true) }
            .refreshable { await store.loadAgents(recheck: true) }
            .confirmationDialog(
                "Install \(confirmInstall?.label ?? "") with Homebrew on your Mac?",
                isPresented: Binding(get: { confirmInstall != nil }, set: { if !$0 { confirmInstall = nil } }),
                titleVisibility: .visible
            ) {
                Button("Install") {
                    guard let agent = confirmInstall else { return }
                    confirmInstall = nil
                    store.installAgent(agent.id)
                }
                Button("Cancel", role: .cancel) { confirmInstall = nil }
            }
        }
    }
}

struct ChatPresetsSheet: View {
    let store: ChatStore
    let onPick: (String) -> Void
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            List {
                ForEach(store.presets) { preset in
                    Button {
                        onPick(preset.prompt)
                        dismiss()
                    } label: {
                        VStack(alignment: .leading, spacing: 4) {
                            Text(preset.label).font(.body.weight(.semibold)).foregroundStyle(Theme.text)
                            Text(preset.prompt).font(.caption).foregroundStyle(Theme.secondary).lineLimit(3)
                        }
                        .padding(.vertical, 4)
                    }
                    .listRowBackground(Theme.surface)
                    .accessibilityIdentifier("chat.preset.\(preset.id)")
                }
            }
            .listStyle(.insetGrouped)
            .scrollContentBackground(.hidden)
            .background(Theme.page)
            .navigationTitle("Edit prompts")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Close") { dismiss() }
                }
            }
        }
    }
}

struct ChatMediaPickerSheet: View {
    let store: ChatStore
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        let items = store.editor.doc.media.keys.sorted().compactMap { id -> (String, String, ChatFileRef.Kind)? in
            guard let media = store.editor.doc.media[id] else { return nil }
            return (id, media["name"].string ?? id, ChatFileRef.Kind.library(media["type"].string))
        }
        return NavigationStack {
            List {
                if items.isEmpty {
                    ContentUnavailableView("No media in project", systemImage: "photo.on.rectangle")
                        .listRowBackground(Color.clear)
                } else {
                    ForEach(items, id: \.0) { id, name, kind in
                        Button {
                            store.attachMedia(id: id)
                            dismiss()
                        } label: {
                            Label(name, systemImage: kind == .image ? "photo" : kind == .media ? "film" : "doc")
                                .foregroundStyle(Theme.text)
                                .frame(minHeight: 44)
                        }
                        .listRowBackground(Theme.surface)
                    }
                }
            }
            .listStyle(.insetGrouped)
            .scrollContentBackground(.hidden)
            .background(Theme.page)
            .navigationTitle("Project media")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { dismiss() }
                }
            }
        }
    }
}

struct ChatGenerateImageSheet: View {
    @Bindable var store: ChatStore
    @Environment(\.dismiss) private var dismiss

    @State private var submitting = false
    @State private var showPhotos = false
    @State private var photo: PhotosPickerItem?

    private var projectImages: [ChatDraftAttachment] {
        store.editor.doc.media.keys.sorted().compactMap { id in
            guard let media = store.editor.doc.media[id], media["type"].string == "image" else { return nil }
            return ChatDraftAttachment(id: "media:\(id)", source: .media(id: id), name: media["name"].string ?? id, kind: .image, previewToken: nil)
        }
    }

    var body: some View {
        let job = store.imageJob
        NavigationStack {
            Form {
                if store.editor.dirtyOnMac {
                    Section {
                        Label("The project has unsaved edits on your Mac.", systemImage: "exclamationmark.triangle")
                            .foregroundStyle(Theme.warning)
                        Button("Save on Mac") { Task { await store.editor.saveOnMac() } }
                            .frame(minHeight: 44)
                            .accessibilityIdentifier("chat.image.save")
                    } footer: {
                        Text("Save them before generating an image.")
                    }
                }
                Section("Image prompt") {
                    TextField("Describe the image…", text: $store.image.prompt, axis: .vertical)
                        .lineLimit(3...8)
                        .accessibilityIdentifier("chat.image.prompt")
                }
                Section {
                    Picker("Frame", selection: $store.image.aspect) {
                        ForEach(store.imageAspects, id: \.self) { Text($0).tag($0) }
                    }
                    Picker("Length on timeline", selection: Binding(
                        get: { store.image.duration ?? store.imageDuration },
                        set: { store.image.duration = $0 }
                    )) {
                        ForEach(store.imageDurations, id: \.self) { Text("\($0) s").tag($0) }
                    }
                    ChatStartsAtRow(editor: store.editor)
                } header: {
                    Text("Options")
                } footer: {
                    Text("The image goes at the playhead.")
                }
                Section("Reference image") {
                    if let reference = store.image.reference {
                        LabeledContent(reference.name) {
                            Button("Clear") { store.image.reference = nil }
                                .buttonStyle(.borderless)
                                .frame(minHeight: 44)
                                .accessibilityIdentifier("chat.image.reference.clear")
                        }
                    } else if store.image.loadingReference {
                        HStack(spacing: 10) {
                            ProgressView().controlSize(.small)
                            Text("Sending the picture to your Mac…").foregroundStyle(Theme.secondary)
                        }
                    } else {
                        Menu("Choose a picture") {
                            Button("Photos", systemImage: "photo.on.rectangle") { showPhotos = true }
                            ForEach(projectImages) { image in
                                Button(image.name) { store.image.reference = image }
                            }
                        }
                        .frame(minHeight: 44)
                        .accessibilityIdentifier("chat.image.reference")
                    }
                }
                if job != nil || store.image.error != nil {
                    Section("Status") {
                        if let job { JobRow(job: job, store: store.editor.jobs) }
                        if let error = store.image.error { Text(error).foregroundStyle(Theme.error) }
                        if job?.isFailed == true { Text("Change the prompt or the options, then generate again.").foregroundStyle(Theme.secondary) }
                    }
                }
            }
            .scrollContentBackground(.hidden)
            .background(Theme.page)
            .navigationTitle("Generate image")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Close") { dismiss() }
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button(job?.isFailed == true ? "Try again" : "Generate") {
                        submitting = true
                        Task {
                            await store.generateImage()
                            submitting = false
                        }
                    }
                    .disabled(submitting || job?.isRunning == true || store.editor.dirtyOnMac || store.image.loadingReference
                        || store.image.prompt.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                    .accessibilityIdentifier("chat.image.submit")
                }
            }
            // Agents read JPEG and PNG, so Photos converts a HEIC picture.
            .photosPicker(isPresented: $showPhotos, selection: $photo, matching: .images, preferredItemEncoding: .compatible)
            .onChange(of: photo) { _, picked in
                guard let picked else { return }
                photo = nil
                Task { await store.useReference(photo: picked) }
            }
        }
    }
}

struct ChatFilePreviewSheet: View {
    let file: ChatFileRef
    let store: ChatStore
    @Environment(\.dismiss) private var dismiss

    @State private var image: UIImage?
    @State private var player: AVPlayer?
    /// The player does not keep its loader.
    @State private var loader: ChatMediaLoader?
    @State private var shared: URL?
    @State private var loading = true
    @State private var downloading = false
    @State private var error: String?

    var body: some View {
        NavigationStack {
            ZStack {
                Theme.page.ignoresSafeArea()
                if let image {
                    Image(uiImage: image)
                        .resizable()
                        .scaledToFit()
                        .padding()
                } else if let player {
                    VideoPlayer(player: player)
                } else if loading {
                    ProgressView().controlSize(.large)
                } else {
                    ContentUnavailableView(file.name, systemImage: "doc", description: Text(error ?? "Download this file to share or open it."))
                }
            }
            .safeAreaInset(edge: .bottom) {
                if let error, image != nil || player != nil {
                    Text(error).font(.caption).foregroundStyle(Theme.error).padding()
                }
            }
            .navigationTitle(file.name)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Done") { dismiss() }
                }
                ToolbarItem(placement: .topBarTrailing) {
                    if let shared {
                        ShareLink(item: shared)
                    } else if downloading {
                        ProgressView().controlSize(.small)
                    } else {
                        Button("Download", systemImage: "arrow.down.circle") { Task { await download() } }
                            .accessibilityIdentifier("chat.file.download")
                    }
                }
            }
            .task(id: file.id) { await show() }
            .onDisappear { player?.pause() }
        }
    }

    private func show() async {
        defer { loading = false }
        switch file.kind {
        case .image:
            if let data = await store.data(of: file) {
                let decoded = await Self.decodeImage(data)
                if !Task.isCancelled { image = decoded }
            }
            if image == nil { error = "This picture could not be loaded." }
        case .media:
            guard let source = store.mediaLoader(for: file), let asset = source.asset() else {
                error = MacLink.Offline().localizedDescription
                return
            }
            store.editor.player.pause()
            loader = source
            player = AVPlayer(playerItem: AVPlayerItem(asset: asset))
        case .file:
            break
        }
    }

    private func download() async {
        downloading = true
        defer { downloading = false }
        do {
            shared = try await store.localCopy(of: file)
            error = nil
        } catch {
            self.error = error.localizedDescription
        }
    }

    @concurrent private nonisolated static func decodeImage(_ data: Data) async -> UIImage? {
        UIImage(data: data)?.preparingForDisplay()
    }
}

private struct ChatStartsAtRow: View {
    let editor: Editor

    var body: some View {
        LabeledContent("Starts at", value: timecode(editor.player.frame, fps: editor.doc.canvas.fps))
    }
}
