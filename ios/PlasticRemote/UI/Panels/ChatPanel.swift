import PhotosUI
import SwiftUI
import UniformTypeIdentifiers

struct ChatPanel: View {
    let editor: Editor

    var body: some View {
        Once { ChatStore.of(editor) } content: { ChatScreen(editor: editor, store: $0) }
    }
}

/// Ask, watch, ask again: playing and undo stay in reach while the chat covers the timeline.
private struct ChatPlayBar: View {
    let editor: Editor
    @Environment(ViewerModel.self) private var viewer: ViewerModel?
    private var player: Player { editor.player }

    var body: some View {
        HStack(spacing: 4) {
            Button(player.isPlaying ? "Pause" : "Play", systemImage: player.isPlaying ? "pause.fill" : "play.fill") {
                if let viewer { viewer.togglePlay(editor) } else { player.toggle() }
            }
            .frame(width: 44, height: 44)
            .contentShape(.rect)
            .accessibilityIdentifier("chat.play")
            Slider(value: Binding(get: { Double(player.frame) }, set: { player.seek(Int64($0.rounded())) }), in: 0...Double(max(editor.doc.frames - 1, 1)))
                .accessibilityLabel("Position")
                .accessibilityValue(timecode(player.frame, fps: editor.doc.canvas.fps))
                .accessibilityIdentifier("chat.position")
            Text(timecode(player.frame, fps: editor.doc.canvas.fps)).font(.caption.monospacedDigit()).foregroundStyle(Theme.secondary)
                .padding(.horizontal, 4)
            Button("Undo", systemImage: "arrow.uturn.backward") { editor.undo() }
                .frame(width: 44, height: 44)
                .contentShape(.rect)
                .disabled(!editor.canUndo || editor.macWindow.readOnly)
                .accessibilityIdentifier("chat.undo")
        }
        .labelStyle(.iconOnly)
        .buttonStyle(.borderless)
        .tint(Theme.text)
        .padding(.horizontal, 8)
        .modifier(DenseBar())
        .background(Theme.surface)
    }
}

private struct ChatScreen: View {
    let editor: Editor
    @Bindable var store: ChatStore
    @State private var showHistory = false
    @State private var showConfig = false
    @State private var openAgentsAfterConfig = false
    @State private var showAgents = false
    @State private var showPresets = false
    @State private var showMediaPicker = false
    @State private var showGenerateImage = false
    @State private var showFileImporter = false
    @State private var showPhotoPicker = false
    @State private var showRelink = false
    @State private var showMacFiles = false
    /// The jobs from before the list of Mac files opened.
    @State private var knownJobs: Set<String> = []
    @State private var photoItems: [PhotosPickerItem] = []
    @State private var previewFile: ChatFileRef?
    @State private var userScrolls = false
    @FocusState private var composerFocused: Bool
    @Environment(\.isBeside) private var isBeside

    var body: some View {
        VStack(spacing: 0) {
            if !isBeside, editor.loaded, editor.doc.frames > 0 { ChatPlayBar(editor: editor) }
            if let status = store.status {
                activityBar(status) { EmptyView() }
            }
            if let status = store.windowStatus {
                activityBar(status, title: "In Plastic on your Mac") {
                    // The transcript follows the window's turn when both show the same conversation.
                    if let id = store.windowConversation, id != store.conversationID {
                        Button("Show") { Task { if !(await store.openConversation(id)) { store.notice = store.historyError } } }
                            .disabled(store.hasDraft)
                            .buttonStyle(.bordered)
                            .frame(minHeight: 44)
                            .accessibilityIdentifier("chat.window.show")
                    }
                }
            }
            if let background = store.background {
                activityBar(store.backgroundStatus, title: background.label) {
                    Button("Reopen") { store.reopenBackground() }
                        .buttonStyle(.bordered)
                        .frame(minHeight: 44)
                        .accessibilityIdentifier("chat.background.reopen")
                }
            }
            if let notice = store.notice {
                Text(notice)
                    .font(.caption.weight(.medium))
                    .foregroundStyle(Theme.text)
                    .padding(.horizontal, 14)
                    .padding(.vertical, 8)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .background(Theme.accent.opacity(0.2))
                    .task(id: notice) {
                        try? await Task.sleep(for: .seconds(3))
                        if store.notice == notice { store.notice = nil }
                    }
            }
            if let error = store.error {
                HStack(spacing: 8) {
                    Text(error)
                        .font(.caption)
                        .foregroundStyle(Theme.error)
                        .frame(maxWidth: .infinity, alignment: .leading)
                    Button("Dismiss", systemImage: "xmark") { store.dismissError() }
                        .labelStyle(.iconOnly)
                        .font(.caption2)
                        .foregroundStyle(Theme.error)
                        .frame(width: 44, height: 44)
                }
                .padding(.horizontal, 14)
                .padding(.vertical, 6)
                .background(Theme.error.opacity(0.14))
            }

            transcript
            composerArea
        }
        .background(Theme.page)
        .toolbar {
            ToolbarItemGroup(placement: .topBarTrailing) {
                Button("History", systemImage: "clock.arrow.circlepath") { showHistory = true }
                    .disabled(store.isBusy || !store.queued.isEmpty)
                    .accessibilityIdentifier("chat.history")
                Menu {
                    Button("Settings", systemImage: "slider.horizontal.3") { showConfig = true }
                    Button("Local agents", systemImage: "cpu") { showAgents = true }
                    Button("Edit prompts", systemImage: "text.badge.star") { showPresets = true }
                    Button("Generate image", systemImage: "wand.and.stars") { showGenerateImage = true }
                    if !store.missingMedia.isEmpty {
                        Button("Relink missing media", systemImage: "link") { showRelink = true }
                    }
                    Divider()
                    if !store.rows.isEmpty {
                        Button("Close conversation", systemImage: "xmark.circle") { store.closeChat() }
                    }
                    Button("New chat", systemImage: "square.and.pencil") { store.newChat() }
                    if store.hasDraft {
                        Button("Clear draft", systemImage: "trash", role: .destructive) { store.clearDraft() }
                    }
                } label: {
                    Label("More", systemImage: "ellipsis.circle")
                }
                .accessibilityIdentifier("chat.menu")
            }
        }
        .sheet(isPresented: $showHistory) { ChatHistorySheet(store: store) }
        .sheet(isPresented: $showConfig, onDismiss: {
            if openAgentsAfterConfig {
                openAgentsAfterConfig = false
                showAgents = true
            }
        }) {
            ChatConfigSheet(store: store) {
                openAgentsAfterConfig = true
                showConfig = false
            }
        }
        .sheet(isPresented: $showAgents) { ChatAgentsSheet(store: store) }
        .sheet(isPresented: $showPresets) { ChatPresetsSheet(store: store) { store.applyPrompt($0) } }
        .sheet(isPresented: $showMediaPicker) { ChatMediaPickerSheet(store: store) }
        .sheet(isPresented: $showMacFiles, onDismiss: { store.awaitMacFiles(besides: knownJobs) }) { MacFilesSheet(editor: editor, places: false) }
        .onChange(of: store.macFiles?.json, initial: true) { store.attachMacFiles() }
        .sheet(isPresented: $showGenerateImage) { ChatGenerateImageSheet(store: store) }
        .sheet(isPresented: $showRelink) { ChatRelinkSheet(store: store) }
        .sheet(item: $previewFile) { file in ChatFilePreviewSheet(file: file, store: store) }
        .photosPicker(
            isPresented: $showPhotoPicker,
            selection: $photoItems,
            maxSelectionCount: store.attachmentLimit,
            matching: .any(of: [.images, .videos]),
            preferredItemEncoding: .current
        )
        .fileImporter(
            isPresented: $showFileImporter,
            allowedContentTypes: [.data],
            allowsMultipleSelection: true
        ) { result in
            guard case .success(let urls) = result else { return }
            Task {
                for url in urls { await store.attach(file: url, name: url.lastPathComponent) }
            }
        }
        .onChange(of: photoItems) { _, items in
            guard !items.isEmpty else { return }
            photoItems = []
            Task { await store.attach(photos: items) }
        }
        .onAppear {
            if let prompt = editor.initialChatDraft {
                store.applyPrompt(prompt)
                editor.initialChatDraft = nil
            }
        }
        // Events that came while the phone was away are lost, so each new connection asks for everything.
        .task(id: editor.link.phase == .online) {
            if editor.link.phase == .online { await store.loadState() }
        }
    }

    /// A running turn: here, in the background or in the Plastic window. Stop reaches all three.
    private func activityBar(_ status: ChatStatus?, title: String? = nil, @ViewBuilder more: () -> some View) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 10) {
                if status != nil { ProgressView().controlSize(.small) }
                VStack(alignment: .leading, spacing: 2) {
                    if let title { Text(title).font(.caption).foregroundStyle(Theme.secondary) }
                    if let status { Text(status.badgeText).font(.caption.weight(.semibold)).foregroundStyle(Theme.accent) }
                }
                Spacer(minLength: 0)
                if let status, !status.runningTools.isEmpty {
                    Button(store.runningToolsExpanded ? "Hide activity" : "Activity") {
                        withAnimation { store.runningToolsExpanded.toggle() }
                    }
                    .foregroundStyle(Theme.secondary)
                    .frame(minHeight: 44)
                    .accessibilityIdentifier("chat.activity.toggle")
                }
                more()
                if let status, status.isTurn, !status.isStopping {
                    Button("Stop") { store.stop() }
                        .foregroundStyle(Theme.error)
                        .buttonStyle(.bordered)
                        .frame(minHeight: 44)
                        .accessibilityIdentifier("chat.stop")
                }
            }
            .font(.caption.weight(.semibold))
            if store.runningToolsExpanded, let status {
                VStack(alignment: .leading, spacing: 4) {
                    ForEach(status.runningTools) { tool in
                        Text(tool.label)
                            .font(.caption2.monospaced())
                            .foregroundStyle(Theme.secondary)
                            .lineLimit(2)
                    }
                }
            }
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 6)
        .background(Theme.surface)
        .overlay(alignment: .bottom) { Divider().overlay(Theme.raised) }
    }

    private var transcript: some View {
        ScrollViewReader { proxy in
            ZStack(alignment: .bottomTrailing) {
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: 14) {
                        if !store.loaded {
                            notLoaded
                        } else if store.providers.isEmpty || store.providerError != nil || store.repair != nil {
                            agentProblemCard
                        } else if store.rows.isEmpty {
                            emptyState
                        }

                        ForEach(store.displayItems) { item in
                            switch item {
                            case .row(let row):
                                ChatMessageRowView(
                                    row: row,
                                    store: store,
                                    onPreviewFile: { previewFile = $0 },
                                    onRelink: { showRelink = true }
                                )
                                .id(item.id)
                            case .toolRun(let startIndex, let tools):
                                ChatToolRunView(
                                    startIndex: startIndex,
                                    tools: tools,
                                    summary: item.toolSummary,
                                    store: store
                                )
                                .id(item.id)
                            }
                        }

                        if let question = store.question {
                            ChatQuestionCard(question: question, store: store)
                                .id("question")
                        }

                        Color.clear
                            .frame(height: 1)
                            .id("bottom")
                    }
                    .padding(.horizontal, 14)
                    .padding(.vertical, 12)
                }
                .scrollDismissesKeyboard(.interactively)
                // Only the user's own scrolling ends following. A long new message must not.
                .onScrollPhaseChange { _, phase in userScrolls = phase == .interacting || phase == .decelerating }
                .onScrollGeometryChange(for: Bool.self) { geometry in
                    geometry.contentOffset.y + geometry.containerSize.height >= geometry.contentSize.height + geometry.contentInsets.bottom - 40
                } action: { _, atEnd in
                    if atEnd { store.followLatest = true } else if userScrolls { store.followLatest = false }
                }
                .onChange(of: store.rows.last?.text) {
                    if store.followLatest { proxy.scrollTo("bottom", anchor: .bottom) }
                }
                .onChange(of: store.rows.count) {
                    if store.followLatest {
                        withAnimation(.easeOut(duration: 0.2)) { proxy.scrollTo("bottom", anchor: .bottom) }
                    }
                }
                .onChange(of: store.question?.id) {
                    if store.followLatest {
                        withAnimation(.easeOut(duration: 0.2)) { proxy.scrollTo("bottom", anchor: .bottom) }
                    }
                }

                if !store.followLatest && !store.rows.isEmpty {
                    Button {
                        store.followLatest = true
                        withAnimation(.easeOut(duration: 0.2)) { proxy.scrollTo("bottom", anchor: .bottom) }
                    } label: {
                        Image(systemName: "arrow.down")
                            .font(.subheadline.weight(.semibold))
                            .foregroundStyle(Theme.text)
                            .frame(width: 44, height: 44)
                            .background(Theme.raised, in: .circle)
                            .shadow(radius: 4)
                    }
                    .padding(.trailing, 14)
                    .padding(.bottom, 10)
                    .accessibilityLabel("Jump to latest")
                    .accessibilityIdentifier("chat.jumpLatest")
                }
            }
        }
    }

    /// Until the Mac has answered once, nothing is known about its agents.
    @ViewBuilder private var notLoaded: some View {
        if editor.link.phase != .online {
            ContentUnavailableView("Not connected to your Mac", systemImage: "wifi.exclamationmark",
                                   description: Text("The chat opens when the connection is back."))
                .accessibilityIdentifier("chat.offline")
        } else if store.loading || store.error == nil {
            ProgressView("Loading chat…")
                .frame(maxWidth: .infinity)
                .padding(.top, 48)
        } else {
            Button("Try again") { Task { await store.loadState() } }
                .buttonStyle(.bordered)
                .frame(maxWidth: .infinity, minHeight: 44)
                .padding(.top, 48)
                .accessibilityIdentifier("chat.reload")
        }
    }

    private var emptyState: some View {
        VStack(alignment: .leading, spacing: 14) {
            VStack(alignment: .leading, spacing: 4) {
                Text("What would you like to edit?")
                    .font(.headline)
                    .foregroundStyle(Theme.text)
                Text("Ask about this cut, or start with an example below.")
                    .font(.subheadline)
                    .foregroundStyle(Theme.secondary)
            }
            VStack(alignment: .leading, spacing: 8) {
                ForEach(store.examples) { example in
                    Button {
                        store.applyPrompt(example.prompt)
                        composerFocused = true
                    } label: {
                        HStack {
                            Text(example.prompt)
                                .font(.subheadline)
                                .foregroundStyle(Theme.text)
                                .multilineTextAlignment(.leading)
                            Spacer(minLength: 0)
                            Image(systemName: "arrow.up.left")
                                .font(.caption)
                                .foregroundStyle(Theme.tertiary)
                        }
                        .padding(.horizontal, 14)
                        .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
                        .background(Theme.surface, in: .rect(cornerRadius: 12))
                    }
                    .buttonStyle(.plain)
                    .accessibilityIdentifier("chat.example.\(example.id)")
                }
            }
            if !store.presets.isEmpty {
                Button("Browse edit prompts…") { showPresets = true }
                    .font(.subheadline.weight(.medium))
                    .foregroundStyle(Theme.accent)
                    .frame(minHeight: 44)
                    .accessibilityIdentifier("chat.browsePresets")
            }
        }
        .padding(.top, 16)
    }

    private var agentProblemCard: some View {
        let title = store.repair?.title ?? "No enabled local agent"
        let message = store.repair?.message ?? store.providerError ?? "Enable Claude Code or Codex in Agent settings on your Mac."
        return VStack(alignment: .leading, spacing: 10) {
            Label(title, systemImage: "exclamationmark.triangle.fill")
                .font(.headline)
                .foregroundStyle(Theme.warning)
            Text(message)
                .font(.subheadline)
                .foregroundStyle(Theme.secondary)
                .textSelection(.enabled)
            HStack(spacing: 8) {
                Button("Agent settings") { showAgents = true }
                    .buttonStyle(.prominent)
                    .tint(Theme.accent)
                    .foregroundStyle(Theme.ink)
                    .frame(minHeight: 44)
                    .accessibilityIdentifier("chat.agent.settings")
                Button("Retry") { store.retry() }
                    .buttonStyle(.bordered)
                    .frame(minHeight: 44)
                    .accessibilityIdentifier("chat.agent.retry")
                if store.repair != nil {
                    Button("Discard") { store.discardRepair() }
                        .foregroundStyle(Theme.error)
                        .frame(minHeight: 44)
                        .accessibilityIdentifier("chat.agent.discard")
                }
            }
        }
        .padding(14)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Theme.surface, in: .rect(cornerRadius: 14))
    }

    private var composerArea: some View {
        VStack(alignment: .leading, spacing: 8) {
            if !store.queued.isEmpty {
                VStack(alignment: .leading, spacing: 6) {
                    Text("Queued messages")
                        .font(.caption2.weight(.semibold))
                        .foregroundStyle(Theme.tertiary)
                    ForEach(store.queued) { item in
                        HStack(spacing: 8) {
                            Text(item.label)
                                .font(.caption)
                                .foregroundStyle(Theme.text)
                                .lineLimit(1)
                            Spacer(minLength: 0)
                            if item.canSteer {
                                Button("Steer") { store.steer(item) }
                                    .font(.caption.weight(.semibold))
                                    .foregroundStyle(Theme.accent)
                                    .frame(minHeight: 44)
                                    .accessibilityIdentifier("chat.queue.steer.\(item.id)")
                            }
                            Button("Remove", systemImage: "xmark.circle.fill") { store.removeQueued(item) }
                                .labelStyle(.iconOnly)
                                .foregroundStyle(Theme.tertiary)
                                .frame(width: 44, height: 44)
                                .accessibilityIdentifier("chat.queue.remove.\(item.id)")
                        }
                        .padding(.horizontal, 10)
                        .background(Theme.surface, in: .rect(cornerRadius: 8))
                    }
                }
            }

            if !store.attachments.isEmpty || !store.uploads.isEmpty {
                ChatAttachmentStrip(store: store) { previewFile = $0 }
            }
            if let job = store.macFiles { JobRow(job: job, store: editor.jobs) }

            if let model = store.modelLabel {
                Button { showConfig = true } label: {
                    HStack(spacing: 4) {
                        Text(model).lineLimit(1)
                        Image(systemName: "chevron.right").font(.caption2)
                    }
                    .font(.caption)
                    .foregroundStyle(Theme.secondary)
                    .frame(minHeight: 44)
                    .contentShape(.rect)
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Chat settings, \(model)")
                .accessibilityIdentifier("chat.model")
            }

            if let hint = store.composerStatusText {
                Text(hint)
                    .font(.caption2)
                    .foregroundStyle(Theme.tertiary)
            }

            HStack(alignment: .bottom, spacing: 8) {
                Menu {
                    Button("Photos & videos", systemImage: "photo.on.rectangle") { showPhotoPicker = true }
                    Button("Project media", systemImage: "film.stack") { showMediaPicker = true }
                    Button("Choose file", systemImage: "doc") { showFileImporter = true }
                    Button("Choose on your Mac", systemImage: "desktopcomputer") {
                        knownJobs = Set(editor.jobs.jobs.map(\.id))
                        showMacFiles = true
                    }
                    .accessibilityIdentifier("chat.attach.mac")
                } label: {
                    Image(systemName: "plus")
                        .font(.body.weight(.semibold))
                        .foregroundStyle(Theme.text)
                        .frame(width: 44, height: 44)
                        .background(Theme.raised, in: .circle)
                }
                .disabled(!store.canAttach)
                .accessibilityLabel("Attach")
                .accessibilityIdentifier("chat.attach")

                TextField("Describe an edit…", text: $store.draft, axis: .vertical)
                    .lineLimit(1...6)
                    .textFieldStyle(.plain)
                    .padding(.horizontal, 12)
                    .padding(.vertical, 10)
                    .frame(minHeight: 44)
                    .background(Theme.raised, in: .rect(cornerRadius: 20))
                    .focused($composerFocused)
                    .accessibilityIdentifier("chat.composer")

                Button {
                    store.send()
                } label: {
                    Group {
                        if store.sending {
                            ProgressView().controlSize(.small)
                        } else {
                            Image(systemName: store.isBusy ? "text.append" : "arrow.up")
                                .font(.body.weight(.semibold))
                        }
                    }
                    .foregroundStyle(store.canSend ? Theme.ink : Theme.tertiary)
                    .frame(width: 44, height: 44)
                    .background(store.canSend ? Theme.accent : Theme.raised, in: .circle)
                }
                .disabled(!store.canSend)
                .accessibilityLabel(store.isBusy ? "Queue message" : "Send message")
                .accessibilityIdentifier(store.isBusy ? "chat.queue" : "chat.send")
            }
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 10)
        .background(Theme.surface)
        .overlay(alignment: .top) { Divider().overlay(Theme.raised) }
    }
}
