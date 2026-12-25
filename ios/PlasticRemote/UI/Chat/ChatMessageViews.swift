import SwiftUI

struct ChatMessageRowView: View {
    let row: ChatRow
    let store: ChatStore
    let onPreviewFile: (ChatFileRef) -> Void
    let onRelink: () -> Void

    @State private var showErrorDetails = false

    var body: some View {
        switch row.kind {
        case .user:
            userBubble
        case .assistant:
            assistantBubble
        case .attachments:
            VStack(alignment: .trailing, spacing: 6) {
                // By position: one message can name the same file twice.
                ForEach(Array(row.files.enumerated()), id: \.offset) { _, file in
                    ChatFileCard(file: file, store: store, onOpen: { onPreviewFile(file) })
                }
            }
            .frame(maxWidth: .infinity, alignment: .trailing)
        case .error:
            errorCard
        case .note:
            Text(row.text)
                .font(.caption.weight(.medium))
                .foregroundStyle(Theme.warning)
                .padding(.horizontal, 10)
                .padding(.vertical, 5)
                .background(Theme.raised, in: .capsule)
                .frame(maxWidth: .infinity, alignment: .center)
        case .edits:
            editsRow
        case .tool:
            EmptyView()
        }
    }

    private var userBubble: some View {
        let expanded = store.expandedMessages.contains(row.index)
        let collapsed = row.expandable && !expanded
        return VStack(alignment: .trailing, spacing: 4) {
            VStack(alignment: .leading, spacing: 6) {
                Text(row.text)
                    .font(.body)
                    .foregroundStyle(Theme.text)
                    .lineLimit(collapsed ? 8 : nil)
                    .textSelection(.enabled)
                if row.expandable {
                    expandToggle(expanded: expanded)
                }
            }
            .padding(.horizontal, 14)
            .padding(.vertical, 10)
            .background(Theme.raised, in: .rect(cornerRadius: 16))
            .frame(maxWidth: 320, alignment: .trailing)

            copyButton(label: "Copy message")
        }
        .frame(maxWidth: .infinity, alignment: .trailing)
        .contextMenu {
            Button("Copy message", systemImage: "doc.on.doc") { store.copy(row.text, rowIndex: row.index) }
        }
        .accessibilityIdentifier("chat.row.\(row.index)")
    }

    private var assistantBubble: some View {
        let expanded = store.expandedMessages.contains(row.index)
        let collapsed = row.expandable && !expanded
        return VStack(alignment: .leading, spacing: 6) {
            if let label = row.providerLabel {
                Text(label)
                    .font(.caption.weight(.medium))
                    .foregroundStyle(Theme.secondary)
            }
            ChatMarkdownView(text: row.text) { seconds in
                store.seekToTimestamp(seconds)
            }
            .frame(maxHeight: collapsed ? 170 : nil, alignment: .top)
            .clipped()
            if row.expandable {
                expandToggle(expanded: expanded)
            }
            if !row.links.isEmpty {
                VStack(alignment: .leading, spacing: 6) {
                    ForEach(Array(row.links.enumerated()), id: \.offset) { _, file in
                        ChatFileCard(file: file, store: store, onOpen: { onPreviewFile(file) })
                    }
                }
            }
            copyButton(label: "Copy reply")
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .contextMenu {
            Button("Copy reply", systemImage: "doc.on.doc") { store.copy(row.text, rowIndex: row.index) }
        }
        .accessibilityIdentifier("chat.row.\(row.index)")
    }

    private var errorCard: some View {
        let title = row.mediaError ? "Source media is missing" : "Chat couldn’t finish"
        let subtitle = row.mediaError
            ? "Relink the missing file, then try your request again."
            : "Try sending your request again."
        return VStack(alignment: .leading, spacing: 8) {
            Label(title, systemImage: "exclamationmark.triangle.fill")
                .font(.subheadline.weight(.semibold))
                .foregroundStyle(Theme.error)
            Text(subtitle)
                .font(.caption)
                .foregroundStyle(Theme.secondary)

            HStack(spacing: 8) {
                if row.mediaError {
                    Button("Relink media", action: onRelink)
                        .buttonStyle(.prominent)
                        .tint(Theme.accent)
                        .foregroundStyle(Theme.ink)
                        .frame(minHeight: 44)
                        .accessibilityIdentifier("chat.error.relink")
                }
                if !row.mediaError, let restore = row.restorePrompt, store.draft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                    Button("Restore request") { store.restoreRequest(restore) }
                        .buttonStyle(.bordered)
                        .frame(minHeight: 44)
                        .accessibilityIdentifier("chat.error.restore")
                }
                Button(showErrorDetails ? "Hide details" : "Details") {
                    withAnimation { showErrorDetails.toggle() }
                }
                .font(.caption.weight(.medium))
                .foregroundStyle(Theme.secondary)
                .frame(minHeight: 44)
                .accessibilityIdentifier("chat.error.details")
            }

            if showErrorDetails {
                Text(row.text)
                    .font(.caption.monospaced())
                    .foregroundStyle(Theme.secondary)
                    .textSelection(.enabled)
                    .padding(10)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .background(Theme.page, in: .rect(cornerRadius: 8))
            }
        }
        .padding(12)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Theme.raised, in: .rect(cornerRadius: 12))
    }

    private var editsRow: some View {
        let noun = row.editCount == 1 ? "edit" : "edits"
        let text: String = switch row.undoState {
        case "undone": "\(row.editCount) \(noun) undone"
        case "blocked": "\(row.editCount) \(noun) applied · \(row.blockMessage ?? "Cannot undo")"
        default: "\(row.editCount) \(noun) applied"
        }
        let color = row.undoState == "undone" ? Theme.accent : Theme.waveform
        return HStack(spacing: 10) {
            HStack(spacing: 6) {
                Circle().fill(color).frame(width: 6, height: 6)
                Text(text)
                    .font(.caption.weight(.medium))
                    .foregroundStyle(color)
                    .lineLimit(2)
            }
            Spacer(minLength: 0)
            if row.undoState == "available" && store.isIdle && store.background == nil && !store.windowBusy {
                Button(row.editCount > 1 ? "Undo all" : "Undo") { store.undo(row: row.index) }
                    .font(.caption.weight(.semibold))
                    .buttonStyle(.bordered)
                    .frame(minHeight: 44)
                    .accessibilityIdentifier("chat.edits.undo.\(row.index)")
            }
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 6)
        .background(Theme.raised, in: .rect(cornerRadius: 10))
    }

    private func expandToggle(expanded: Bool) -> some View {
        Button(expanded ? "Show less" : "Show full message") {
            if expanded { store.expandedMessages.remove(row.index) }
            else { store.expandedMessages.insert(row.index) }
        }
        .font(.caption.weight(.medium))
        .foregroundStyle(Theme.accent)
        .frame(minHeight: 44)
        .accessibilityIdentifier("chat.expand.\(row.index)")
    }

    private func copyButton(label: String) -> some View {
        let copied = store.copiedIndex == row.index
        return Button {
            store.copy(row.text, rowIndex: row.index)
        } label: {
            Label(copied ? "Copied" : label, systemImage: copied ? "checkmark" : "doc.on.doc")
                .font(.caption2)
                .foregroundStyle(copied ? Theme.waveform : Theme.tertiary)
                .frame(minWidth: 44, minHeight: 44)
        }
        .buttonStyle(.plain)
        .accessibilityIdentifier("chat.copy.\(row.index)")
    }
}

struct ChatToolRunView: View {
    let startIndex: Int
    let tools: [ChatRow]
    let summary: String
    let store: ChatStore

    private var expanded: Bool { store.expandedToolRuns.contains(startIndex) }
    private var allDone: Bool { tools.allSatisfy(\.toolDone) }

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Button {
                withAnimation(.easeInOut(duration: 0.18)) {
                    if expanded { store.expandedToolRuns.remove(startIndex) }
                    else { store.expandedToolRuns.insert(startIndex) }
                }
            } label: {
                HStack(spacing: 8) {
                    if allDone {
                        Image(systemName: "wrench.and.screwdriver")
                            .font(.caption)
                            .foregroundStyle(Theme.tertiary)
                    } else {
                        ProgressView().controlSize(.mini)
                    }
                    Text(summary)
                        .font(.caption.weight(.medium))
                        .foregroundStyle(Theme.secondary)
                    Spacer(minLength: 0)
                    Text(expanded ? "Hide" : "Details")
                        .font(.caption)
                        .foregroundStyle(Theme.tertiary)
                    Image(systemName: expanded ? "chevron.down" : "chevron.right")
                        .font(.caption2)
                        .foregroundStyle(Theme.tertiary)
                }
                .padding(.horizontal, 10)
                .frame(minHeight: 44)
                .background(Theme.surface, in: .rect(cornerRadius: 10))
            }
            .buttonStyle(.plain)
            .accessibilityIdentifier("chat.toolRun.\(startIndex)")

            if expanded {
                VStack(alignment: .leading, spacing: 10) {
                    ForEach(tools) { tool in
                        VStack(alignment: .leading, spacing: 4) {
                            Text(tool.toolLabel ?? "Tool")
                                .font(.caption.monospaced().weight(.semibold))
                                .foregroundStyle(Theme.secondary)
                            if let input = tool.toolInput, !input.isEmpty {
                                ScrollView(.horizontal, showsIndicators: false) {
                                    Text(input)
                                        .font(.caption.monospaced())
                                        .foregroundStyle(Theme.text)
                                        .textSelection(.enabled)
                                }
                            }
                            if let result = tool.toolResult, !result.isEmpty {
                                ScrollView(.horizontal, showsIndicators: false) {
                                    Text(result)
                                        .font(.caption.monospaced())
                                        .foregroundStyle(Theme.tertiary)
                                        .textSelection(.enabled)
                                }
                            }
                        }
                        if tool.id != tools.last?.id {
                            Divider().overlay(Theme.raised)
                        }
                    }
                }
                .padding(10)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(Theme.page, in: .rect(cornerRadius: 10))
            }
        }
    }
}

struct ChatFileCard: View {
    let file: ChatFileRef
    let store: ChatStore
    let onOpen: () -> Void

    @State private var thumbnail: UIImage?

    var body: some View {
        Button(action: onOpen) {
            HStack(spacing: 10) {
                if let thumbnail {
                    Image(uiImage: thumbnail)
                        .resizable()
                        .scaledToFill()
                        .frame(width: 36, height: 36)
                        .clipShape(.rect(cornerRadius: 6))
                } else {
                    Image(systemName: symbol)
                        .font(.subheadline)
                        .foregroundStyle(Theme.accent)
                        .frame(width: 36, height: 36)
                        .background(Theme.page, in: .rect(cornerRadius: 6))
                }
                VStack(alignment: .leading, spacing: 2) {
                    Text(file.name)
                        .font(.caption.weight(.medium))
                        .foregroundStyle(Theme.text)
                        .lineLimit(1)
                    Text(file.available ? kindLabel : "Unavailable")
                        .font(.caption2)
                        .foregroundStyle(Theme.tertiary)
                }
                Spacer(minLength: 0)
                if file.available && file.token != nil {
                    Image(systemName: file.kind == .media ? "play.circle" : "chevron.right")
                        .foregroundStyle(Theme.secondary)
                }
            }
            .padding(8)
            .frame(maxWidth: 280, minHeight: 44, alignment: .leading)
            .background(Theme.raised, in: .rect(cornerRadius: 10))
        }
        .buttonStyle(.plain)
        .disabled(!file.available || file.token == nil)
        .task(id: file.token) {
            guard file.kind == .image, file.available else { return }
            if let data = await store.data(of: file) {
                let decoded = await Self.decodeImage(data)
                if !Task.isCancelled { thumbnail = decoded }
            }
        }
    }

    @concurrent private nonisolated static func decodeImage(_ data: Data) async -> UIImage? {
        UIImage(data: data)?.preparingForDisplay()
    }

    private var symbol: String {
        switch file.kind {
        case .image: "photo"
        case .media: "play.rectangle"
        case .file: "doc"
        }
    }

    private var kindLabel: String {
        switch file.kind {
        case .image: "Image"
        case .media: "Audio / Video"
        case .file: "File"
        }
    }
}
