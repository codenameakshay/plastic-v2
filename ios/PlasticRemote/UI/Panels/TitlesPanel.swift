import SwiftUI

/// Searchable catalogue of title presets with sample cards rendered on the Mac.
struct TitlesPanel: View {
    let editor: Editor
    @State private var search = ""

    var body: some View {
        TitleCatalog(editor: editor, search: $search)
            .searchable(text: $search, prompt: "Search titles")
    }
}

/// The titles themselves, also shown inside the Media panel, which has its own search field.
struct TitleCatalog: View {
    let editor: Editor
    @Binding var search: String
    @Environment(ViewerModel.self) private var viewer: ViewerModel?
    @State private var titles: [JSON] = []
    @State private var loaded = false
    @State private var error: String?
    @State private var preview: PresetChoice?

    var body: some View {
        VStack(spacing: 0) {
            PresetPreviewCard(editor: editor, choice: $preview)
            ScrollView {
                if let error {
                    ContentUnavailableView("Couldn't load titles", systemImage: "exclamationmark.triangle", description: Text(error))
                        .padding(.top, 40)
                } else if !loaded {
                    ProgressView().padding(.top, 40)
                } else if titles.isEmpty {
                    ContentUnavailableView {
                        Label("No styles match", systemImage: "textformat")
                    } actions: {
                        Button("Clear search") { search = "" }.buttonStyle(.quiet)
                    }
                    .padding(.top, 40)
                } else {
                    LazyVGrid(columns: [GridItem(.adaptive(minimum: 150), spacing: 12)], spacing: 12) {
                        ForEach(titles, id: \.self) { title in
                            let name = title["name"].string ?? "Title"
                            PresetTile(label: name, detail: title["family"].string,
                                       sample: viewer?.sampleStore(for: editor.link).titleSample(project: editor.id, preset: name),
                                       identifier: "titles.preset.\(name)") {
                                editor.applyPreset("edit.media.title_add", ["preset": .string(name)], done: "Added \(name).") { answer in
                                    // A new title says "Title", so the next thing to do is always to type.
                                    editor.timeline.wantedText = answer["selected"].string
                                }
                            } preview: {
                                preview = PresetChoice(kind: "title", id: name, label: name)
                            }
                            .padding(8)
                            .background(Theme.surface, in: .rect(cornerRadius: 12))
                        }
                    }
                    .padding(14)
                }
            }
        }
        .background(Theme.page)
        .foregroundStyle(Theme.text)
        .task(id: search) { await load() }
    }

    private func load() async {
        do {
            let answer = try await editor.link.ask("media.catalog", ["kind": "titles", "search": .string(search)], repeats: true)
            guard !Task.isCancelled else { return }
            titles = answer["titles"].array ?? []
            error = nil
        } catch { self.error = error.localizedDescription }
        loaded = true
    }
}
