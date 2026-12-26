import Foundation
import Observation
import PhotosUI
import SwiftUI

@Observable
final class ChatStore {
    /// One store for each project, for as long as the app runs. The chat sheet comes and goes. The draft, its
    /// attachments and the files on their way stay.
    private static var stores: [String: ChatStore] = [:]

    static func of(_ editor: Editor) -> ChatStore {
        let store = stores[editor.id] ?? ChatStore(editor: editor)
        stores[editor.id] = store
        if store.editor !== editor { store.editor = editor }
        editor.onChatEvent = { [weak store] in store?.handleEvent($0) }
        return store
    }

    private(set) var editor: Editor
    let art: ArtStore

    private(set) var loaded = false
    private(set) var loading = false
    private(set) var sending = false
    private(set) var error: String?
    var notice: String?

    private(set) var conversationID: String?
    private(set) var rows: [ChatRow] = []
    private(set) var status: ChatStatus?
    private(set) var queued: [ChatQueuedItem] = []
    private(set) var repair: ChatRepair?
    private(set) var background: ChatBackground?
    private(set) var backgroundStatus: ChatStatus?
    /// The turn that runs in the Plastic window, and its conversation.
    private(set) var windowStatus: ChatStatus?
    private(set) var windowConversation: String?
    private(set) var selectedProvider: String?
    private(set) var providers: [ChatProvider] = []
    private(set) var providerError: String?
    private(set) var catalogs: [String: ChatCatalog] = [:]
    private(set) var enabledSkills: Set<String> = []
    private(set) var allSkills: [ChatSkill] = []
    private(set) var examples: [ChatPromptItem] = []
    private(set) var presets: [ChatPromptItem] = []
    private(set) var missingMedia: [ChatMissingMedia] = []
    /// Folders on the Mac that hold missing files.
    private(set) var attachmentLimit = 8
    private(set) var maxMessageBytes = 32 * 1024
    private(set) var imageAspects: [String] = []
    private(set) var imageDurations: [Int] = []
    private(set) var imageDuration = 5
    private(set) var brewAvailable = false

    private(set) var history: [ChatHistorySummary] = []
    private(set) var historyError: String?
    var historyQuery = ""
    private(set) var agents: [ChatAgentStatus] = []
    private(set) var agentsError: String?
    private(set) var checkingAgents = false

    /// Kept on disk, so closing the app does not lose what was typed.
    var draft = "" {
        didSet {
            UserDefaults.standard.set(draft.isEmpty ? nil : draft, forKey: "chat-draft-\(editor.id)")
            if !sending { forgetPendingOpIfChanged() }
        }
    }
    private(set) var attachments: [ChatDraftAttachment] = []
    private(set) var uploads: [ChatUpload] = []
    /// Pictures of the attachments that this phone sent, by attachment ID.
    private(set) var thumbnails: [String: UIImage] = [:]
    var expandedMessages: Set<Int> = []
    var expandedToolRuns: Set<Int> = []
    var runningToolsExpanded = false
    var followLatest = true
    var copiedIndex: Int?
    var image = ChatImageForm()

    @ObservationIgnored private var lastSeq: Int64 = 0
    @ObservationIgnored private var followed = false
    /// The question that the user was told about.
    @ObservationIgnored private var asked: String?
    @ObservationIgnored private var fileCache: [String: Data] = [:]
    @ObservationIgnored private var isReloading = false
    @ObservationIgnored private var needsReload = false
    @ObservationIgnored private var copiedReset: Task<Void, Never>?
    @ObservationIgnored private var skillSave: Task<Void, Never>?
    @ObservationIgnored private var skillSaves = 0
    /// The job that adds files from the Mac to the project, for the next message.
    private var macJob: String?

    private init(editor: Editor) {
        self.editor = editor
        art = ArtStore(link: editor.link)
        draft = UserDefaults.standard.string(forKey: "chat-draft-\(editor.id)") ?? ""
    }

    var displayItems: [ChatDisplayItem] { ChatDisplayItem.group(rows) }
    var isBusy: Bool { status != nil }
    var isIdle: Bool { status == nil }
    var windowBusy: Bool { windowStatus != nil }
    var hasDraft: Bool { !draft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || !attachments.isEmpty || !uploads.isEmpty }
    /// The question to answer here, from this phone's turn or the window's. One from the background waits for Reopen.
    var question: ChatQuestion? { status?.pendingQuestion ?? windowStatus?.pendingQuestion }
    var canAttach: Bool { attachments.count + uploads.count < attachmentLimit }

    var currentCatalog: ChatCatalog? {
        selectedProvider.flatMap { catalogs[$0] }
    }

    /// What the next message runs with, such as "Claude Code · opus · high".
    var modelLabel: String? {
        guard let provider = providers.first(where: { $0.id == selectedProvider }) else { return nil }
        return [provider.label, currentCatalog?.selectedModel ?? "Default model", currentCatalog?.selectedEffort]
            .compactMap { $0 }.joined(separator: " · ")
    }

    var canSend: Bool {
        hasDraft
            && uploads.isEmpty
            && macFiles == nil
            && !sending
            && !windowBusy
            && background == nil
            && repair == nil
            && status?.state != "undoing"
            && selectedProvider != nil
            && currentCatalog?.loading != true
    }

    var composerStatusText: String? {
        if editor.link.phase != .online { return sending ? "Goes out when your Mac is back." : "Offline. A message waits for your Mac." }
        if windowBusy { return "A chat turn is running on your Mac." }
        if status?.state == "undoing" { return "Restoring revision…" }
        if uploads.contains(where: { $0.error != nil }) { return "A file did not arrive. Send it again or remove it." }
        if !uploads.isEmpty { return "Sending files to your Mac…" }
        if macFiles != nil { return "Adding files from your Mac…" }
        if currentCatalog?.loading == true { return "Checking models…" }
        if loaded, selectedProvider == nil { return "No enabled local agent." }
        return nil
    }

    // MARK: Loading & Sync

    func loadState() async {
        if isReloading {
            needsReload = true
            return
        }
        isReloading = true
        if !loaded { loading = true }
        defer { loading = false; isReloading = false }
        repeat {
            needsReload = false
            do {
                let state = try await editor.ask("chat.state")
                applyFullState(state)
                error = nil
            } catch {
                self.error = error.localizedDescription
            }
        } while needsReload
    }

    func handleEvent(_ event: JSON) {
        switch event["event"].string {
        case "resync":
            Task { await loadState() }
        case "chat.changed":
            let seq = event["seq"].int ?? 0
            if seq <= lastSeq { return }
            if seq != lastSeq + 1 {
                Task { await loadState() }
                return
            }
            let fromRow = Int(event["from_row"].int ?? 0)
            let rowCount = Int(event["row_count"].int ?? 0)
            let incoming = (event["rows"].array ?? []).enumerated().map { ChatRow($1, fallbackIndex: fromRow + $0) }
            guard fromRow >= 0 && fromRow <= rows.count else {
                Task { await loadState() }
                return
            }
            var next = Array(rows.prefix(fromRow))
            next.append(contentsOf: incoming)
            guard next.count == rowCount else {
                Task { await loadState() }
                return
            }
            lastSeq = seq
            rows = next
            applyLive(event)
            if !event["setup"].isNull { applySetup(event["setup"]) }
        default:
            break
        }
    }

    /// What an event and the whole state both have.
    private func applyLive(_ json: JSON) {
        let conversation = json["conversation"].string
        // A new conversation gets its ID when the Mac first saves it. What is unfolded stays.
        if conversationID != nil, conversation != conversationID {
            expandedMessages.removeAll()
            expandedToolRuns.removeAll()
        }
        conversationID = conversation
        status = ChatStatus(json["status"])
        queued = (json["queued"].array ?? []).map(ChatQueuedItem.init)
        repair = ChatRepair(json["repair"])
        background = ChatBackground(json["background"])
        backgroundStatus = ChatStatus(json["background"]["status"])
        windowStatus = ChatStatus(json["window"])
        windowConversation = json["window"]["conversation"].string
        follow()
        missingMedia = (json["missing_media"].array ?? []).map(ChatMissingMedia.init)
    }

    /// Tells the lock screen how the turn goes. Reading a chat for the first time is no news.
    private func follow() {
        let id = "chat-\(editor.id)", name = editor.doc.name.isEmpty ? "Plastic" : editor.doc.name
        if let question = (status ?? backgroundStatus)?.pendingQuestion {
            if asked != question.id { Away.shared.over(id, notice: ("\(name): a question for you", question.prompts.first?.question ?? "Open Plastic to answer.")) }
            asked = question.id
        } else if let turn = status ?? backgroundStatus, turn.isTurn {
            asked = nil
            Away.shared.going(id, Away.Work(title: "Chat: \(name)", detail: turn.runningTools.last?.label ?? turn.badgeText))
            followed = true
        } else if followed {
            followed = false
            let last = rows.last { !$0.text.isEmpty && $0.kind == .assistant }?.text
            Away.shared.over(id, notice: ("\(name): chat is done", last ?? "Open Plastic to see the result."))
        }
    }

    /// Agents, models and skills. The Mac sends them again when they change, for example when it has found the models.
    private func applySetup(_ json: JSON) {
        selectedProvider = json["selected_provider"].string
        providers = (json["providers"].array ?? []).map(ChatProvider.init)
        providerError = json["provider_error"].string
        var parsedCatalogs: [String: ChatCatalog] = [:]
        for (key, value) in json["catalogs"].object ?? [:] {
            parsedCatalogs[key] = ChatCatalog(value)
        }
        catalogs = parsedCatalogs
        // An event from before the last tap must not undo it.
        if skillSaves == 0 { enabledSkills = Set((json["skills"].array ?? []).compactMap(\.string)) }
    }

    private func applyFullState(_ json: JSON) {
        loaded = true
        lastSeq = json["seq"].int ?? lastSeq
        rows = (json["rows"].array ?? []).enumerated().map { ChatRow($1, fallbackIndex: $0) }
        applyLive(json)
        applySetup(json["setup"])
        allSkills = (json["all_skills"].array ?? []).map(ChatSkill.init)
        examples = (json["examples"].array ?? []).enumerated().map { ChatPromptItem($1, fallbackID: "example-\($0)") }
        presets = (json["presets"].array ?? []).enumerated().map { ChatPromptItem($1, fallbackID: "preset-\($0)") }
        if let limit = json["attachment_limit"].int { attachmentLimit = Int(limit) }
        if let max = json["max_message_bytes"].int { maxMessageBytes = Int(max) }
        imageAspects = (json["image_aspects"].array ?? []).compactMap(\.string)
        imageDurations = (json["image_durations"].array ?? []).compactMap { $0.int.map(Int.init) }
        if let seconds = json["image_duration"].int { imageDuration = Int(seconds) }
        brewAvailable = json["brew_available"].bool ?? false
    }

    // MARK: Messaging

    func send() {
        guard canSend else { return }
        let text = draft.trimmingCharacters(in: .whitespacesAndNewlines)
        guard text.utf8.count <= maxMessageBytes else {
            error = "The message exceeds 32 KB. Shorten it and retry."
            return
        }
        let sentAttachments = attachments
        let sentDraft = draft
        sending = true
        Away.shared.mayNotify()
        // The same message after a restart of the app has the same name, so the Mac never runs it twice.
        let fingerprint = Self.sendFingerprint(text: text, attachments: sentAttachments.map(\.id))
        let key = "chat-op-\(editor.id)", names = UserDefaults.standard.stringArray(forKey: key) ?? []
        let op = names.count == 2 && names[1] == fingerprint ? names[0] : UUID().uuidString
        UserDefaults.standard.set([op, fingerprint], forKey: key)
        followLatest = true
        error = nil
        Task {
            defer { sending = false }
            do {
                // The Mac knows a repeated `op`, so this can go out again after a lost connection. The draft stays until then.
                _ = try await editor.link.ask("chat.send", [
                    "project": .string(editor.id),
                    "op": .string(op),
                    "text": .string(text),
                    "playhead": .int(editor.player.frame),
                    "selection": .array(editor.selection.sorted().map(JSON.string)),
                    "attachments": .array(sentAttachments.map(\.requestJSON)),
                ], repeats: true)
                UserDefaults.standard.removeObject(forKey: key)
                if draft == sentDraft { draft = "" }
                attachments.removeAll { sentAttachments.contains($0) }
                for sent in sentAttachments { thumbnails[sent.id] = nil }
                await loadState()
            } catch {
                // Keep the op when disconnected or removed so a retry after reconnecting still deduplicates.
                if error is MacLink.MacError { UserDefaults.standard.removeObject(forKey: key) }
                // The Mac writes the reason why an agent did not start into the conversation.
                await loadState()
                self.error = error.localizedDescription
            }
        }
    }

    nonisolated static func sendFingerprint(text: String, attachments: [String]) -> String {
        "\(text)\0\(attachments.joined(separator: "\u{1f}"))"
    }

    private func forgetPendingOpIfChanged() {
        let key = "chat-op-\(editor.id)"
        guard let names = UserDefaults.standard.stringArray(forKey: key), names.count == 2 else { return }
        let current = Self.sendFingerprint(text: draft.trimmingCharacters(in: .whitespacesAndNewlines), attachments: attachments.map(\.id))
        if names[1] != current { UserDefaults.standard.removeObject(forKey: key) }
    }

    func stop() {
        Task {
            do {
                _ = try await editor.ask("chat.stop")
            } catch {
                self.error = error.localizedDescription
            }
        }
    }

    func steer(_ item: ChatQueuedItem) {
        Task {
            do {
                _ = try await editor.ask("chat.queue.steer", ["id": .int(item.id)])
            } catch {
                self.error = error.localizedDescription
            }
        }
    }

    func removeQueued(_ item: ChatQueuedItem) {
        Task {
            do {
                _ = try await editor.ask("chat.queue.remove", ["id": .int(item.id)])
            } catch {
                self.error = error.localizedDescription
            }
        }
    }

    func answer(questionID: String, answers: [JSON]) async throws {
        _ = try await editor.ask("chat.answer", [
            "question_id": .string(questionID),
            "answers": .array(answers),
        ])
        await loadState()
    }

    func undo(row: Int) {
        Task {
            do {
                _ = try await editor.ask("chat.undo", ["row": .int(Int64(row))])
            } catch {
                self.error = error.localizedDescription
            }
        }
    }

    func retry() {
        Task {
            do {
                let blocked = repair != nil
                applyFullState(try await editor.ask("chat.retry"))
                error = nil
                // Without a blocked message, Retry looks for an agent and sends the draft, like the Mac.
                if !blocked { send() }
            } catch {
                self.error = error.localizedDescription
            }
        }
    }

    func discardRepair() {
        Task {
            do {
                let state = try await editor.ask("chat.discard")
                applyFullState(state)
            } catch {
                self.error = error.localizedDescription
            }
        }
    }

    func copy(_ text: String, rowIndex: Int) {
        UIPasteboard.general.string = text
        copiedIndex = rowIndex
        copiedReset?.cancel()
        copiedReset = Task {
            try? await Task.sleep(for: .milliseconds(1500))
            if !Task.isCancelled && copiedIndex == rowIndex { copiedIndex = nil }
        }
    }

    func restoreRequest(_ prompt: String) {
        draft = prompt
    }

    /// Starts the draft with a prompt. What the user wrote stays, after it.
    func applyPrompt(_ prompt: String) {
        draft = draft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ? prompt : prompt + "\n" + draft
    }

    // MARK: Conversations

    func newChat() {
        guard ensureDraftEmpty(for: "starting a new chat") else { return }
        Task {
            do {
                let state = try await editor.ask("chat.new")
                applyFullState(state)
                error = nil
                followLatest = true
            } catch {
                self.error = error.localizedDescription
            }
        }
    }

    func closeChat() {
        guard ensureDraftEmpty(for: "closing this conversation") else { return }
        Task {
            do {
                let state = try await editor.ask("chat.close")
                applyFullState(state)
                error = nil
            } catch {
                self.error = error.localizedDescription
            }
        }
    }

    func reopenBackground() {
        guard ensureDraftEmpty(for: "reopening the previous conversation") else { return }
        Task {
            do {
                let state = try await editor.ask("chat.background.reopen")
                applyFullState(state)
                error = nil
                followLatest = true
            } catch {
                self.error = error.localizedDescription
            }
        }
    }

    private func ensureDraftEmpty(for action: String) -> Bool {
        if hasDraft { notice = "Send or clear the draft before \(action)." }
        return !hasDraft
    }

    func clearDraft() {
        draft = ""
        attachments = []
        thumbnails = [:]
        for upload in uploads { removeUpload(upload.id) }
        macJob = nil
        UserDefaults.standard.removeObject(forKey: "chat-op-\(editor.id)")
    }

    // MARK: Configuration

    func setProvider(_ providerID: String) {
        Task {
            do {
                _ = try await editor.ask("chat.provider", ["provider": .string(providerID)])
                await loadState()
            } catch {
                self.error = error.localizedDescription
            }
        }
    }

    func setModel(_ model: String?) {
        guard let selectedProvider else { return }
        Task {
            do {
                _ = try await editor.ask("chat.model", [
                    "provider": .string(selectedProvider),
                    "model": model.map(JSON.string) ?? .null,
                ])
                await loadState()
            } catch {
                self.error = error.localizedDescription
            }
        }
    }

    func setEffort(_ effort: String?) {
        guard let selectedProvider else { return }
        Task {
            do {
                _ = try await editor.ask("chat.model", [
                    "provider": .string(selectedProvider),
                    "effort": effort.map(JSON.string) ?? .null,
                ])
                await loadState()
            } catch {
                self.error = error.localizedDescription
            }
        }
    }

    func toggleSkill(_ topic: String) {
        enabledSkills.formSymmetricDifference([topic])
        let next = enabledSkills, before = skillSave
        skillSaves += 1
        skillSave = Task {
            // Each request has the whole set, so an older one must not arrive last.
            await before?.value
            var problem: String?
            do { _ = try await editor.ask("chat.skills", ["skills": .array(next.sorted().map(JSON.string))]) }
            catch { problem = error.localizedDescription }
            skillSaves -= 1
            if let problem {
                await loadState()
                error = problem
            }
        }
    }

    // MARK: History

    func loadHistory() async {
        let query = historyQuery
        do {
            let reply = try await editor.ask("chat.history.list", ["query": .string(query)])
            guard query == historyQuery else { return }
            history = (reply["conversations"].array ?? []).map(ChatHistorySummary.init)
            historyError = nil
        } catch {
            historyError = error.localizedDescription
        }
    }

    func openConversation(_ id: String) async -> Bool {
        do {
            let state = try await editor.ask("chat.history.open", ["conversation": .string(id)])
            applyFullState(state)
            followLatest = true
            historyError = nil
            return true
        } catch {
            historyError = error.localizedDescription
            return false
        }
    }

    func renameConversation(_ id: String, title: String) async -> Bool {
        do {
            _ = try await editor.ask("chat.history.rename", ["conversation": .string(id), "title": .string(title)])
            await loadHistory()
            return true
        } catch {
            historyError = error.localizedDescription
            return false
        }
    }

    func deleteConversation(_ id: String) async -> Bool {
        do {
            let state = try await editor.ask("chat.history.delete", ["conversation": .string(id)])
            applyFullState(state)
            await loadHistory()
            return true
        } catch {
            historyError = error.localizedDescription
            return false
        }
    }

    // MARK: Agents

    func loadAgents(recheck: Bool = false) async {
        checkingAgents = recheck
        defer { checkingAgents = false }
        do {
            let reply = try await editor.link.ask(recheck ? "chat.agents.recheck" : "chat.agents.list")
            agents = ChatAgentStatus.list(reply["agents"], known: agents)
            brewAvailable = reply["brew_available"].bool ?? brewAvailable
            agentsError = reply["error"].string
        } catch {
            agentsError = error.localizedDescription
        }
    }

    /// The newest install of an agent. The Mac keeps it, so it is here again after the sheet or the app was closed.
    func installJob(_ agent: ChatAgentStatus) -> Job? {
        editor.jobs.jobs.last { $0.kind == "agent_install" && $0.title == "Install \(agent.label)" }
    }

    func setAgentEnabled(_ provider: String, enabled: Bool) {
        Task {
            do {
                let reply = try await editor.link.ask("chat.agents.set", [
                    "provider": .string(provider),
                    "enabled": .bool(enabled),
                ])
                agents = ChatAgentStatus.list(reply["agents"], known: agents)
                await loadState()
            } catch {
                agentsError = error.localizedDescription
            }
        }
    }

    func installAgent(_ provider: String) {
        Task {
            do {
                _ = try await editor.jobs.start("chat.agents.install", ["provider": .string(provider)])
                agentsError = nil
            } catch {
                agentsError = error.localizedDescription
            }
        }
    }

    // MARK: Attachments & Files

    func attachMedia(id: String) {
        guard hasRoom() else { return }
        guard !attachments.contains(where: { $0.source == .media(id: id) }) else { return }
        let media = editor.doc.media[id]
        attachments.append(ChatDraftAttachment(
            id: "media:\(id)",
            source: .media(id: id),
            name: media?["name"].string ?? id,
            kind: ChatFileRef.Kind.library(media?["type"].string),
            previewToken: nil
        ))
    }

    /// Files from the Mac join the project first, and then the message. Nil when none are on their way.
    var macFiles: Job? { editor.jobs.job(macJob) }

    /// Finds the import that the file list started. `known` are the jobs from before it opened.
    func awaitMacFiles(besides known: Set<String>) {
        guard let job = editor.jobs.jobs.last(where: { $0.kind == "media" && $0.project == editor.id && !known.contains($0.id) }) else { return }
        macJob = job.id
    }

    func attachMacFiles() {
        guard let job = macFiles, !job.isRunning else { return }
        macJob = nil
        if job.isFailed { error = job.detail }
        for id in (job.result["media"].array ?? []).compactMap(\.string) { attachMedia(id: id) }
    }

    func removeAttachment(_ attachment: ChatDraftAttachment) {
        attachments.removeAll { $0.id == attachment.id }
        thumbnails[attachment.id] = nil
    }

    private func hasRoom() -> Bool {
        if !canAttach { notice = "You can attach at most \(attachmentLimit) files." }
        return canAttach
    }

    /// Attaches a file with its own name and type. The message can go out when the file is on the Mac.
    func attach(file url: URL, name: String) async {
        guard hasRoom() else { return }
        do {
            let upload = try await ChatUpload.make(from: url, name: name)
            guard hasRoom() else { upload.discard(); return }
            uploads.append(upload)
            Task { thumbnails[upload.attachmentID] = await ChatUpload.thumbnail(of: upload.file, kind: upload.kind) }
            Task { await send(upload.id) }
        } catch {
            self.error = error.localizedDescription
        }
    }

    func attach(photos: [PhotosPickerItem]) async {
        for photo in photos {
            do {
                guard let picked = try await photo.loadTransferable(type: PickedMediaFile.self) else {
                    throw MacLink.MacError(errorDescription: "Photos could not hand over this item.")
                }
                await attach(file: picked.url, name: picked.filename ?? picked.url.lastPathComponent)
                try? FileManager.default.removeItem(at: picked.url)
            } catch {
                self.error = error.localizedDescription
            }
        }
    }

    func retryUpload(_ id: String) {
        guard let index = uploads.firstIndex(where: { $0.id == id }) else { return }
        uploads[index].error = nil
        Task { await send(id) }
    }

    func removeUpload(_ id: String) {
        guard let index = uploads.firstIndex(where: { $0.id == id }) else { return }
        let upload = uploads.remove(at: index)
        thumbnails[upload.attachmentID] = nil
        upload.discard()
    }

    /// Sends a file piece by piece. Each answer says how much the Mac has, so a lost connection costs one piece.
    private func send(_ id: String) async {
        while editor.link.mac != nil, let upload = uploads.first(where: { $0.id == id }), upload.error == nil {
            do {
                let reply = try await upload.sendPiece(project: editor.id, web: editor.link.web)
                guard let index = uploads.firstIndex(where: { $0.id == id }) else { return }
                guard let attachment = upload.attachment(from: reply) else {
                    let next = reply["received"].int ?? 0
                    if next <= uploads[index].sent {
                        uploads[index].error = "Upload stalled on your Mac."
                        return
                    }
                    uploads[index].sent = next
                    continue
                }
                uploads.remove(at: index)
                attachments.append(attachment)
                upload.discard()
            } catch where error is MacLink.MacError || error is CocoaError {
                guard let index = uploads.firstIndex(where: { $0.id == id }) else { return }
                uploads[index].error = error.localizedDescription
            } catch {
                // Only the network. It goes on by itself.
                try? await Task.sleep(for: .seconds(2))
            }
        }
    }

    // MARK: Images

    var imageJob: Job? { editor.jobs.job(image.job) }

    /// Uploads a picture for the image form and waits for it.
    func useReference(photo: PhotosPickerItem) async {
        image.loadingReference = true
        defer { image.loadingReference = false }
        do {
            guard let picked = try await photo.loadTransferable(type: PickedMediaFile.self) else {
                throw MacLink.MacError(errorDescription: "Photos could not hand over this picture.")
            }
            defer { try? FileManager.default.removeItem(at: picked.url) }
            var upload = try await ChatUpload.make(from: picked.url, name: picked.filename ?? picked.url.lastPathComponent)
            defer { upload.discard() }
            while true {
                let reply = try await upload.sendPiece(project: editor.id, web: editor.link.web)
                if let attachment = upload.attachment(from: reply) { image.reference = attachment; return }
                let next = reply["received"].int ?? 0
                if next <= upload.sent {
                    throw MacLink.MacError(errorDescription: "Upload stalled on your Mac.")
                }
                upload.sent = next
            }
        } catch {
            image.error = error.localizedDescription
        }
    }

    func generateImage() async {
        image.error = nil
        do {
            var params: JSON = [
                "project": .string(editor.id),
                "prompt": .string(image.prompt),
                "start": .number(Double(editor.player.frame) / max(Double(editor.doc.canvas.fps), 1)),
                "aspect": .string(image.aspect),
                "duration": .int(Int64(image.duration ?? imageDuration)),
            ]
            if let reference = image.reference { params["reference"] = reference.requestJSON }
            image.job = try await editor.jobs.start("chat.generate_image", params).id
        } catch {
            image.error = error.localizedDescription
        }
    }

    func data(of file: ChatFileRef) async -> Data? {
        guard let path = file.path(project: editor.id) else { return nil }
        if let cached = fileCache[path] { return cached }
        guard let data = try? await editor.link.web?.data(path) else { return nil }
        // A library file can be relinked to another one. A token always means the same file.
        if file.media == nil { fileCache[path] = data }
        return data
    }

    /// Fetches a file from the Mac to share it. It goes straight to storage, however large it is.
    func localCopy(of file: ChatFileRef) async throws -> URL {
        guard let path = file.path(project: editor.id), let web = editor.link.web, let url = web.url(path) else { throw MacLink.Offline() }
        let folder = URL.temporaryDirectory.appending(path: "chat-\(file.id)", directoryHint: .isDirectory)
        let rawName = file.name.replacing("/", with: "-").replacing("\\", with: "-")
        let safeName = (rawName.isEmpty || rawName == "." || rawName == "..") ? "file" : rawName
        let local = folder.appending(path: safeName)
        if file.media == nil, FileManager.default.fileExists(atPath: local.path(percentEncoded: false)) { return local }
        let session = web.session()
        defer { session.finishTasksAndInvalidate() }
        let (temp, response) = try await session.download(from: url)
        guard (response as? HTTPURLResponse)?.statusCode == 200 else {
            throw MacLink.MacError(errorDescription: "Your Mac no longer has this file.")
        }
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        try? FileManager.default.removeItem(at: local)
        try FileManager.default.moveItem(at: temp, to: local)
        return local
    }

    func mediaLoader(for file: ChatFileRef) -> ChatMediaLoader? {
        guard let path = file.path(project: editor.id), let web = editor.link.web, let url = web.url(path) else { return nil }
        return ChatMediaLoader(url: url, name: file.name, web: web)
    }

    func dismissError() { error = nil }

    func seekToTimestamp(_ seconds: Double) {
        guard seconds.isFinite else { return }
        let fps = max(Double(editor.doc.canvas.fps), 1)
        let target = Int64(min(max(0, seconds * fps), Double(Int64.max / 2)).rounded())
        let clamped = max(0, min(target, max(editor.doc.frames - 1, 0)))
        // Whoever taps a moment in an answer wants to see it.
        editor.player.seek(clamped)
        if !editor.player.isPlaying { editor.player.play() }
    }
}
