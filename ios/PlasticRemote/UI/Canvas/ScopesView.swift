import SwiftUI

/// The Mac's video scope, beside the picture, so it stays in view while a panel changes the colour.
struct ScopesView: View {
    let editor: Editor
    @Bindable var viewer: ViewerModel
    @State private var image: UIImage?
    @State private var problem: String?
    @State private var isAsking = false
    @State private var askAgain = false

    private var shown: String {
        "\(viewer.scopeKind.rawValue)|\(editor.doc.revision)|\(viewer.compareMode?.rawValue ?? "")|\(viewer.compareItem ?? "")"
    }

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 0) {
                Menu {
                    Picker("Scope", selection: $viewer.scopeKind) {
                        ForEach(ScopeKind.allCases) { kind in Text(kind.label).tag(kind) }
                    }
                } label: {
                    HStack(spacing: 4) {
                        Text(viewer.scopeKind.label).font(.caption.weight(.semibold)).lineLimit(1)
                        Image(systemName: "chevron.up.chevron.down").font(.caption2)
                    }
                    .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
                    .contentShape(.rect)
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Scope: \(viewer.scopeKind.label)")
                .accessibilityIdentifier("scopes.picker")
                Button("Close scopes", systemImage: "xmark") { viewer.showScopes = false }
                    .labelStyle(.iconOnly)
                    .font(.caption)
                    .frame(width: 44, height: 44)
                    .contentShape(.rect)
                    .buttonStyle(.tap)
                    .accessibilityIdentifier("scopes.close")
            }
            .padding(.leading, 10)

            ZStack {
                Color.black
                if let image {
                    Image(uiImage: image).resizable().scaledToFit()
                } else if let problem {
                    Text(problem).font(.caption2).foregroundStyle(Theme.tertiary).multilineTextAlignment(.center).padding(8)
                } else {
                    ProgressView()
                }
            }
            .frame(maxHeight: .infinity)
            .accessibilityElement(children: .combine)
            .accessibilityLabel("\(viewer.scopeKind.label) plot")
            .accessibilityIdentifier("scopes.plot")
        }
        .background(Theme.surface)
        .foregroundStyle(Theme.text)
        .onChange(of: shown, initial: true) { refresh() }
        // A new picture came: another frame, an edit, or an edit that is not finished yet.
        .onChange(of: editor.player.still) { refresh() }
        .task(id: editor.player.isPlaying) {
            while editor.player.isPlaying, !Task.isCancelled {
                refresh()
                try? await Task.sleep(for: .milliseconds(100))
            }
        }
    }

    /// One question is open at a time, and the last one shows the newest picture.
    private func refresh() {
        askAgain = isAsking
        guard !isAsking else { return }
        isAsking = true
        Task {
            repeat {
                askAgain = false
                let next = await viewer.sampleStore(for: editor.link).fetchScope(
                    project: editor.id, frame: editor.player.frame, draft: editor.player.isDrafting,
                    kind: viewer.scopeKind, compare: viewer.compareMode, item: viewer.compareItem
                )
                // Without a new plot the last one stays, instead of a flicker.
                if let next { image = next } else if image == nil { problem = "No scope for this frame." }
            } while askAgain
            isAsking = false
        }
    }
}
