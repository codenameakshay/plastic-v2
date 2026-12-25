import SwiftUI

/// The files of the next message: those on the Mac, and those still on their way.
struct ChatAttachmentStrip: View {
    let store: ChatStore
    let onOpen: (ChatFileRef) -> Void

    var body: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 8) {
                ForEach(store.attachments) { item in
                    chip(name: item.name, picture: picture(item), kind: item.kind, open: item.file) {
                        Button("Remove \(item.name)", systemImage: "xmark.circle.fill") { store.removeAttachment(item) }
                            .foregroundStyle(Theme.tertiary)
                            .accessibilityIdentifier("chat.attachment.remove.\(item.id)")
                    }
                }
                ForEach(store.uploads) { upload in
                    chip(name: upload.name, picture: store.thumbnails[upload.attachmentID], kind: upload.kind, note: upload.error ?? "\(Int(upload.progress * 100)) %", failed: upload.error != nil) {
                        if upload.error == nil {
                            ProgressView(value: upload.progress)
                                .progressViewStyle(.circular)
                                .accessibilityLabel("Sending \(upload.name)")
                        } else {
                            Button("Send \(upload.name) again", systemImage: "arrow.clockwise.circle.fill") { store.retryUpload(upload.id) }
                                .foregroundStyle(Theme.accent)
                                .accessibilityIdentifier("chat.upload.retry")
                        }
                        Button("Remove \(upload.name)", systemImage: "xmark.circle.fill") { store.removeUpload(upload.id) }
                            .foregroundStyle(Theme.tertiary)
                            .accessibilityIdentifier("chat.upload.remove")
                    }
                }
            }
        }
    }

    private func picture(_ item: ChatDraftAttachment) -> UIImage? {
        if case .media(let id) = item.source { return store.art.mediaPoster(project: store.editor.id, media: id) }
        return store.thumbnails[item.id]
    }

    private func chip(
        name: String, picture: UIImage?, kind: ChatFileRef.Kind, open file: ChatFileRef? = nil, note: String? = nil, failed: Bool = false,
        @ViewBuilder buttons: () -> some View
    ) -> some View {
        HStack(spacing: 8) {
            Button { if let file { onOpen(file) } } label: {
                HStack(spacing: 8) {
                    if let picture {
                        Image(uiImage: picture)
                            .resizable()
                            .scaledToFill()
                            .frame(width: 36, height: 36)
                            .clipShape(.rect(cornerRadius: 6))
                            .accessibilityHidden(true)
                    } else {
                        Image(systemName: kind == .image ? "photo" : kind == .media ? "film" : "doc")
                            .foregroundStyle(Theme.accent)
                            .frame(width: 36, height: 36)
                            .accessibilityHidden(true)
                    }
                    VStack(alignment: .leading, spacing: 2) {
                        Text(name).font(.caption).foregroundStyle(Theme.text).lineLimit(1)
                        if let note { Text(note).font(.caption2).foregroundStyle(failed ? Theme.error : Theme.tertiary).lineLimit(2) }
                    }
                    .frame(maxWidth: 170, alignment: .leading)
                }
                .frame(minHeight: 44)
                .contentShape(.rect)
            }
            .buttonStyle(.plain)
            // A file on its way can't be opened yet.
            .allowsHitTesting(file != nil)
            .accessibilityHint(file == nil ? "" : "Opens it")
            .accessibilityIdentifier("chat.attachment.open")
            HStack(spacing: 0) { buttons().frame(minWidth: 44, minHeight: 44) }
                .labelStyle(.iconOnly)
                .buttonStyle(.borderless)
        }
        .padding(.leading, 6)
        .background(Theme.raised, in: .rect(cornerRadius: 10))
    }
}
