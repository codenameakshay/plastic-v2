import Foundation

nonisolated struct ChatFileRef: Identifiable, Equatable, Sendable {
    enum Kind: String, Sendable {
        case image, media, file

        /// From the type of a file in the project's library.
        static func library(_ type: String?) -> Kind {
            switch type {
            case "image": .image
            case "video", "audio": .media
            default: .file
            }
        }
    }

    var token: String?
    /// The ID of a file in the project's library.
    var media: String?
    var name: String
    var kind: Kind
    var available: Bool

    var id: String { media ?? token ?? name }

    /// Where the Mac serves the file. Library files have an address of their own. For the others the Mac gives a token.
    func path(project: String) -> String? {
        if let media { return "/v1/projects/\(project)/media/\(media)/file" }
        return token.map { "/v1/chat/files/\(project)/\($0)" }
    }

    init(token: String? = nil, media: String? = nil, name: String, kind: Kind) {
        (self.token, self.media, self.name, self.kind, available) = (token, media, name, kind, true)
    }

    init(_ json: JSON) {
        token = json["token"].string
        name = json["name"].string ?? "File"
        kind = json["kind"].string.flatMap(Kind.init) ?? .file
        available = json["available"].bool ?? false
    }
}

nonisolated struct ChatRow: Identifiable, Equatable, Sendable {
    enum Kind: String, Sendable {
        case user, attachments, assistant, tool, error, note, edits
    }

    let index: Int
    let kind: Kind
    let text: String
    let provider: String?
    let providerLabel: String?
    let expandable: Bool
    let links: [ChatFileRef]
    let files: [ChatFileRef]
    let toolLabel: String?
    let toolSummary: String?
    let toolInput: String?
    let toolResult: String?
    let toolDone: Bool
    let mediaError: Bool
    let restorePrompt: String?
    let editCount: Int64
    let undoState: String?
    let blockMessage: String?

    var id: Int { index }

    init(_ json: JSON, fallbackIndex: Int) {
        index = json["index"].int.map(Int.init) ?? fallbackIndex
        kind = json["kind"].string.flatMap(Kind.init) ?? .note
        text = json["text"].string ?? ""
        provider = json["provider"].string
        providerLabel = json["provider_label"].string
        expandable = json["expandable"].bool ?? false
        links = (json["links"].array ?? []).map(ChatFileRef.init)
        files = (json["files"].array ?? []).map(ChatFileRef.init)
        toolLabel = json["label"].string
        toolSummary = json["summary"].string
        toolInput = json["input"].string
        toolResult = json["result"].string
        toolDone = json["done"].bool ?? false
        mediaError = json["media_error"].bool ?? false
        restorePrompt = json["restore_prompt"].string
        editCount = json["count"].int ?? 0
        undoState = json["undo_state"].string
        blockMessage = json["block_message"].string
    }
}

/// Groups consecutive `.tool` rows into a single collapsible run, matching the Mac transcript.
nonisolated enum ChatDisplayItem: Identifiable, Equatable, Sendable {
    case row(ChatRow)
    case toolRun(startIndex: Int, tools: [ChatRow])

    var id: Int {
        switch self {
        case .row(let row): row.index
        case .toolRun(let startIndex, _): startIndex
        }
    }

    var toolSummary: String {
        guard case .toolRun(_, let tools) = self, let first = tools.first else { return "" }
        if tools.count == 1 {
            return first.toolSummary ?? "1 tool action"
        }
        return "\(tools.count) tool actions"
    }

    static func group(_ rows: [ChatRow]) -> [ChatDisplayItem] {
        var out: [ChatDisplayItem] = []
        var i = 0
        while i < rows.count {
            if rows[i].kind == .tool {
                let start = rows[i].index
                var run: [ChatRow] = []
                while i < rows.count && rows[i].kind == .tool {
                    run.append(rows[i])
                    i += 1
                }
                out.append(.toolRun(startIndex: start, tools: run))
            } else {
                out.append(.row(rows[i]))
                i += 1
            }
        }
        return out
    }
}

nonisolated struct ChatRunningTool: Identifiable, Equatable, Sendable {
    let id: String
    let label: String
    let name: String
    let elapsedSeconds: Int64

    init(_ json: JSON, index: Int) {
        let label = json["label"].string ?? json["name"].string ?? "Tool"
        self.id = "\(index)-\(label)"
        self.label = label
        self.name = json["name"].string ?? "Tool"
        self.elapsedSeconds = json["elapsed_seconds"].int ?? 0
    }
}

nonisolated struct ChatOption: Identifiable, Equatable, Sendable {
    let index: Int
    let label: String
    let description: String

    var id: Int { index }
}

nonisolated struct ChatPrompt: Identifiable, Equatable, Sendable {
    let index: Int
    let header: String
    let question: String
    let multiple: Bool
    let other: Bool
    let options: [ChatOption]

    var id: Int { index }
}

nonisolated struct ChatQuestion: Identifiable, Equatable, Sendable {
    let id: String
    let prompts: [ChatPrompt]

    init?(_ json: JSON) {
        guard let id = json["id"].string, let list = json["questions"].array, !list.isEmpty else { return nil }
        self.id = id
        self.prompts = list.enumerated().map { index, item in
            let options = (item["options"].array ?? []).enumerated().map { optIdx, opt in
                ChatOption(
                    index: optIdx,
                    label: opt["label"].string ?? "",
                    description: opt["description"].string ?? ""
                )
            }
            return ChatPrompt(
                index: index,
                header: item["header"].string ?? "",
                question: item["question"].string ?? "",
                multiple: item["multiSelect"].bool ?? false,
                other: item["isOther"].bool ?? true,
                options: options
            )
        }
    }
}

nonisolated struct ChatStatus: Equatable, Sendable {
    let state: String
    let agent: String?
    let agentLabel: String?
    let runningTools: [ChatRunningTool]
    let pendingQuestion: ChatQuestion?

    init?(_ json: JSON) {
        guard let state = json["state"].string else { return nil }
        self.state = state
        agent = json["agent"].string
        agentLabel = json["agent_label"].string
        runningTools = (json["running_tools"].array ?? []).enumerated().map { ChatRunningTool($1, index: $0) }
        pendingQuestion = ChatQuestion(json["pending_question"])
    }

    var badgeText: String {
        switch state {
        case "starting": "Starting…"
        case "running": "Running"
        case "awaiting_answer": "Waiting for your reply"
        case "stopping": "Stopping…"
        case "undoing": "Restoring revision…"
        default: state.capitalized
        }
    }

    var isTurn: Bool { state != "undoing" }
    var isStopping: Bool { state == "stopping" }
}

nonisolated struct ChatQueuedItem: Identifiable, Equatable, Sendable {
    let id: Int64
    let text: String
    let label: String
    let attachments: Int
    let canSteer: Bool

    init(_ json: JSON) {
        id = json["id"].int ?? 0
        text = json["text"].string ?? ""
        label = json["label"].string ?? "Queued message"
        attachments = Int(json["attachments"].int ?? 0)
        canSteer = json["can_steer"].bool ?? false
    }
}

nonisolated struct ChatRepair: Equatable, Sendable {
    let provider: String
    let providerLabel: String
    let reason: String
    let title: String
    let message: String
    let loginCommand: String?

    init?(_ json: JSON) {
        guard let provider = json["provider"].string else { return nil }
        self.provider = provider
        providerLabel = json["provider_label"].string ?? provider
        reason = json["reason"].string ?? ""
        title = json["title"].string ?? "Agent needs attention"
        message = json["message"].string ?? ""
        loginCommand = json["login_command"].string
    }
}

nonisolated struct ChatBackground: Equatable, Sendable {
    let conversation: String?
    let reason: String
    let label: String

    init?(_ json: JSON) {
        guard let label = json["label"].string else { return nil }
        conversation = json["conversation"].string
        reason = json["reason"].string ?? "running"
        self.label = label
    }
}

nonisolated struct ChatProvider: Identifiable, Equatable, Sendable {
    let id: String
    let label: String

    init(_ json: JSON) {
        id = json["id"].string ?? ""
        label = json["label"].string ?? id
    }
}

nonisolated struct ChatModelEntry: Identifiable, Equatable, Sendable {
    let id: String
    let efforts: [String]

    init(_ json: JSON) {
        id = json["id"].string ?? ""
        efforts = (json["efforts"].array ?? []).compactMap(\.string)
    }
}

nonisolated struct ChatCatalog: Equatable, Sendable {
    var loading: Bool
    var models: [ChatModelEntry]
    var defaultEfforts: [String]
    var selectedModel: String?
    var selectedEffort: String?
    var locked: Bool

    init(_ json: JSON) {
        loading = json["loading"].bool ?? false
        models = (json["models"].array ?? []).map(ChatModelEntry.init)
        defaultEfforts = (json["default_efforts"].array ?? []).compactMap(\.string)
        selectedModel = json["selected_model"].string
        selectedEffort = json["selected_effort"].string
        locked = json["locked"].bool ?? false
    }

    var activeEfforts: [String] {
        guard let selectedModel else { return defaultEfforts }
        return models.first(where: { $0.id == selectedModel })?.efforts ?? defaultEfforts
    }
}

nonisolated struct ChatSkill: Identifiable, Equatable, Sendable {
    let id: String
    let label: String

    init(_ json: JSON) {
        id = json["id"].string ?? ""
        label = json["label"].string ?? id
    }
}

nonisolated struct ChatPromptItem: Identifiable, Equatable, Sendable {
    let id: String
    let label: String
    let prompt: String

    init(_ json: JSON, fallbackID: String) {
        id = json["id"].string ?? fallbackID
        label = json["label"].string ?? ""
        prompt = json["prompt"].string ?? ""
    }
}

nonisolated struct ChatMissingMedia: Identifiable, Equatable, Sendable {
    let id: String
    let name: String

    init(_ json: JSON) {
        id = json["id"].string ?? ""
        name = json["name"].string ?? id
    }
}

nonisolated struct ChatHistorySummary: Identifiable, Equatable, Sendable {
    let id: String
    let title: String
    let updated: Date
    let active: Bool
    let background: Bool

    init(_ json: JSON) {
        id = json["id"].string ?? ""
        title = json["title"].string ?? "Conversation"
        let ms = json["updated_ns"].int ?? 0
        updated = Date(timeIntervalSince1970: TimeInterval(ms) / 1000.0)
        active = json["active"].bool ?? false
        background = json["background"].bool ?? false
    }
}

nonisolated struct ChatAgentStatus: Identifiable, Equatable, Sendable {
    let id: String
    let label: String
    let enabled: Bool
    let installed: Bool
    var signedIn: Bool?
    let loginCommand: String

    /// Only a check says whether an agent is signed in. Until the next one the last answer stands.
    static func list(_ json: JSON, known: [ChatAgentStatus]) -> [ChatAgentStatus] {
        (json.array ?? []).map { entry in
            var agent = ChatAgentStatus(entry)
            if agent.signedIn == nil { agent.signedIn = known.first { $0.id == agent.id }?.signedIn }
            return agent
        }
    }

    init(_ json: JSON) {
        id = json["id"].string ?? ""
        label = json["label"].string ?? id
        enabled = json["enabled"].bool ?? false
        installed = json["installed"].bool ?? false
        signedIn = json["signed_in"].bool
        loginCommand = json["login_command"].string ?? ""
    }

    var statusLine: String {
        if !installed { return "Not installed" }
        switch signedIn {
        case true: return "Signed in"
        case false: return id == "codex"
            ? "For OpenAI, run `\(loginCommand)` in Terminal on your Mac. Custom providers can still work."
            : "Run `\(loginCommand)` in Terminal on your Mac."
        case nil: return "Installed"
        }
    }
}

nonisolated struct ChatDraftAttachment: Identifiable, Equatable, Sendable {
    enum Source: Equatable, Sendable {
        case media(id: String)
        case upload(id: String)
    }

    let id: String
    let source: Source
    let name: String
    let kind: ChatFileRef.Kind
    let previewToken: String?

    /// The file to look at before the message goes out.
    var file: ChatFileRef? {
        switch source {
        case .media(let id): ChatFileRef(media: id, name: name, kind: kind)
        case .upload: previewToken.map { ChatFileRef(token: $0, name: name, kind: kind) }
        }
    }

    var requestJSON: JSON {
        switch source {
        case .media(let mediaID): ["media": .string(mediaID)]
        case .upload(let uploadID): ["upload": .string(uploadID)]
        }
    }
}

/// Parses fenced code blocks and inline timestamps for the phone chat transcript.
nonisolated enum ChatMarkdown {
    enum Block: Equatable, Sendable {
        case text(String)
        case code(language: String?, body: String)
    }

    static func blocks(from source: String) -> [Block] {
        var result: [Block] = []
        let lines = source.split(separator: "\n", omittingEmptySubsequences: false).map(String.init)
        var textBuffer: [String] = []
        var codeBuffer: [String] = []
        var codeLang: String?
        var inCode = false

        func flushText() {
            let joined = textBuffer.joined(separator: "\n").trimmingCharacters(in: .whitespacesAndNewlines)
            if !joined.isEmpty { result.append(.text(joined)) }
            textBuffer.removeAll(keepingCapacity: true)
        }

        for line in lines {
            let trimmed = line.trimmingCharacters(in: .whitespaces)
            if trimmed.hasPrefix("```") {
                if inCode {
                    result.append(.code(language: codeLang, body: codeBuffer.joined(separator: "\n")))
                    codeBuffer.removeAll(keepingCapacity: true)
                    codeLang = nil
                    inCode = false
                } else {
                    flushText()
                    let lang = String(trimmed.dropFirst(3)).trimmingCharacters(in: .whitespaces)
                    codeLang = lang.isEmpty ? nil : lang
                    inCode = true
                }
            } else if inCode {
                codeBuffer.append(line)
            } else {
                textBuffer.append(line)
            }
        }
        if inCode {
            result.append(.code(language: codeLang, body: codeBuffer.joined(separator: "\n")))
        } else {
            flushText()
        }
        return result
    }

    /// Parses `0:12`, `1:02.15`, or `01:02:03.5` into seconds.
    static func parseTimestamp(_ raw: String) -> Double? {
        let parts = raw.split(separator: ":")
        guard parts.count == 2 || parts.count == 3 else { return nil }
        if parts.count == 2 {
            guard let minutes = Double(parts[0]), let seconds = Double(parts[1]), seconds < 60 else { return nil }
            return minutes * 60 + seconds
        } else {
            guard let hours = Double(parts[0]), let minutes = Double(parts[1]), let seconds = Double(parts[2]),
                  minutes < 60, seconds < 60 else { return nil }
            return hours * 3600 + minutes * 60 + seconds
        }
    }

    static func attributed(_ source: String) -> AttributedString {
        let base = (try? AttributedString(
            markdown: source,
            options: .init(interpretedSyntax: .inlineOnlyPreservingWhitespace)
        )) ?? AttributedString(source)
        return linkTimestamps(in: base)
    }

    private static func linkTimestamps(in input: AttributedString) -> AttributedString {
        let timestampRegex = /\b(?:\d{1,2}:)?\d{1,2}:\d{2}(?:\.\d{1,2})?\b/
        var output = input
        let plain = String(output.characters)
        let matches = plain.matches(of: timestampRegex)
        for match in matches {
            let text = String(match.output)
            if match.range.lowerBound > plain.startIndex {
                let prev = plain[plain.index(before: match.range.lowerBound)]
                if prev.isNumber || prev == ":" || prev == "." { continue }
            }
            if match.range.upperBound < plain.endIndex {
                let next = plain[match.range.upperBound]
                if next.isNumber || next == ":" || next == "." { continue }
            }
            guard let seconds = parseTimestamp(text),
                  let start = AttributedString.Index(match.range.lowerBound, within: output),
                  let end = AttributedString.Index(match.range.upperBound, within: output) else { continue }
            // Skip inline code spans and existing links.
            let slice = output[start..<end]
            if slice.runs.contains(where: { $0.inlinePresentationIntent?.contains(.code) == true || $0.link != nil }) {
                continue
            }
            if let url = URL(string: "plastic-seek://\(seconds)") {
                output[start..<end].link = url
            }
        }
        return output
    }
}
