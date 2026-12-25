import SwiftUI

/// A preset from a catalogue, as the Mac names it.
struct PresetChoice: Equatable {
    var kind: String
    var id: String
    var label: String
    /// The cut a transition is for. `nil` means the one at the playhead.
    var cut: String?
}

/// The user's own frame with a preset on it, drawn by the Mac. It follows the playhead and the selection.
struct PresetPreviewCard: View {
    let editor: Editor
    @Binding var choice: PresetChoice?

    @State private var picture: UIImage?
    @State private var problem: String?

    private struct Key: Equatable {
        var choice: PresetChoice?
        var frame: Int64
        var selection: Set<String>
        var revision: String
    }

    var body: some View {
        if let choice {
            VStack(alignment: .leading, spacing: 6) {
                HStack {
                    Text("Preview · \(choice.label)").font(.caption.weight(.semibold)).lineLimit(1)
                    Spacer()
                    Button("Close") { self.choice = nil }.font(.caption).frame(minWidth: 44, minHeight: 44)
                        .accessibilityIdentifier("preset.preview.close")
                }
                ZStack {
                    Color.black
                    if let picture { Image(uiImage: picture).resizable().scaledToFit().accessibilityLabel("\(choice.label) on your picture") }
                    if let problem { Text(problem).font(.caption).foregroundStyle(Theme.secondary).multilineTextAlignment(.center).padding(8) }
                    else if picture == nil { ProgressView() }
                }
                .frame(height: 130)
                .clipShape(.rect(cornerRadius: 8))
            }
            .padding(.horizontal, 10).padding(.bottom, 10)
            .background(Theme.surface, in: .rect(cornerRadius: 12))
            .padding(.horizontal, 14).padding(.bottom, 6)
            .accessibilityIdentifier("preset.preview")
            .task(id: Key(choice: choice, frame: editor.player.isPlaying ? -1 : editor.player.frame, selection: editor.selection, revision: editor.doc.revision)) {
                // A scrub passes many frames. Only the one it stops at is worth drawing.
                guard !editor.player.isPlaying else { return }
                try? await Task.sleep(for: .milliseconds(250))
                guard !Task.isCancelled, !editor.player.isPlaying else { return }
                await draw(choice)
            }
        }
    }

    private func draw(_ choice: PresetChoice) async {
        var parts = URLComponents()
        parts.queryItems = [.init(name: "kind", value: choice.kind), .init(name: "id", value: choice.id), .init(name: "at", value: String(editor.playhead)),
                            .init(name: "items", value: editor.selection.sorted().joined(separator: ","))]
        if let lead = editor.lead { parts.queryItems?.append(.init(name: "item", value: lead)) }
        if let cut = choice.cut { parts.queryItems?.append(.init(name: "cut", value: cut)) }
        do {
            guard let web = editor.link.web else { throw MacLink.Offline() }
            let data = try await web.data("/v1/projects/\(editor.id)/preset?\(parts.percentEncodedQuery ?? "")")
            let image = await Self.decodeImage(data)
            guard !Task.isCancelled else { return }
            (picture, problem) = (image, image == nil ? "Your Mac could not draw this preview." : nil)
        } catch {
            guard !Task.isCancelled else { return }
            (picture, problem) = (nil, error.localizedDescription)
        }
    }

    @concurrent private nonisolated static func decodeImage(_ data: Data) async -> UIImage? {
        UIImage(data: data)?.preparingForDisplay()
    }
}

/// One sample in a catalogue. A tap applies it, the eye shows it on the user's own frame.
struct PresetTile: View {
    let label: String
    var detail: String?
    let sample: UIImage?
    let identifier: String
    let apply: () -> Void
    let preview: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Button(action: apply) {
                VStack(alignment: .leading, spacing: 4) {
                    Color.clear.frame(height: 62)
                        .background { if let sample { Image(uiImage: sample).resizable().scaledToFill() } else { Theme.raised } }
                        .clipShape(.rect(cornerRadius: 8))
                    Text(label).font(.caption.weight(.medium)).foregroundStyle(Theme.text).lineLimit(1)
                }
                .contentShape(.rect)
            }
            .accessibilityLabel("Apply \(label)")
            .accessibilityIdentifier(identifier)
            HStack(spacing: 0) {
                Text(detail ?? "").font(.caption2).foregroundStyle(Theme.tertiary).lineLimit(1)
                Spacer(minLength: 0)
                Button("Preview \(label)", systemImage: "eye", action: preview)
                    .labelStyle(.iconOnly).font(.caption).foregroundStyle(Theme.secondary)
                    .frame(width: 44, height: 44)
                    .accessibilityIdentifier("\(identifier).preview")
            }
        }
        .buttonStyle(.borderless)
    }
}
