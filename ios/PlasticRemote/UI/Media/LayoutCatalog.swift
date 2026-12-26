import SwiftUI

/// Layouts and camera motion inside the Media panel, with the same diagrams as the Canvas panel.
struct LayoutCatalog: View {
    let editor: Editor
    @Binding var search: String
    @Environment(ViewerModel.self) private var viewer: ViewerModel?
    @State private var layouts: [JSON] = []
    @State private var zoom = false
    @State private var loaded = false
    @State private var error: String?
    @State private var preview: PresetChoice?

    var body: some View {
        VStack(spacing: 0) {
            PresetPreviewCard(editor: editor, choice: $preview)
            ScrollView {
                LazyVGrid(columns: [GridItem(.adaptive(minimum: 108), spacing: 10)], spacing: 10) {
                    if zoom { tile("dynamic-zoom", "Dynamic Zoom", detail: "Camera motion") }
                    ForEach(layouts, id: \.self) { layout in
                        tile(layout["id"].string ?? "", layout["label"].string ?? "Layout", detail: "\(layout["slots"].int ?? 0) slots")
                    }
                }
                .padding(14)
            }
            .overlay {
                if let error {
                    ContentUnavailableView("Couldn't load layouts", systemImage: "exclamationmark.triangle", description: Text(error))
                } else if !loaded {
                    ProgressView()
                } else if layouts.isEmpty && !zoom {
                    ContentUnavailableView {
                        Label("No presets match", systemImage: "crop")
                    } actions: {
                        Button("Clear search") { search = "" }.buttonStyle(.quiet)
                    }
                }
            }
        }
        .background(Theme.page)
        .task(id: search) { await load() }
    }

    private func tile(_ id: String, _ label: String, detail: String) -> some View {
        PresetTile(label: label, detail: detail, sample: viewer?.sampleStore(for: editor.link).layoutSample(project: editor.id, preset: id),
                   identifier: "media.layout.\(id)") {
            editor.applyPreset("edit.media.layout_apply", ["preset": .string(id)], done: "Applied \(label).") { _ in
                // The slots of a layout are in Canvas. Dynamic Zoom has none.
                if id != "dynamic-zoom" { editor.timeline.open(.layout, tab: "slots") }
            }
        } preview: {
            preview = PresetChoice(kind: "layout", id: id, label: label)
        }
        .padding(8)
        .background(Theme.surface, in: .rect(cornerRadius: 12))
    }

    private func load() async {
        do {
            let answer = try await editor.link.ask("media.catalog", ["kind": "layouts", "search": .string(search)], repeats: true)
            guard !Task.isCancelled else { return }
            layouts = answer["layouts"].array ?? []
            zoom = answer["dynamic_zoom"].bool ?? false
            error = nil
        } catch { self.error = error.localizedDescription }
        loaded = true
    }
}
