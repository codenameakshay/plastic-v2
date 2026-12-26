import SwiftUI

/// Starts with a prompt and then picks the project, like the Mac's dashboard.
struct ChatStartSheet: View {
    let link: MacLink
    let projects: [ProjectCard]
    let onOpen: (ProjectCard, String) -> Void
    @Environment(\.dismiss) private var dismiss

    @State private var presets: [ChatPromptItem] = []
    @State private var prompt = ""
    @State private var error: String?

    var body: some View {
        NavigationStack {
            List {
                Section("Edit prompt") {
                    TextField("Choose an example or write an edit prompt.", text: $prompt, axis: .vertical)
                        .lineLimit(3...8)
                        .accessibilityIdentifier("chat.start.prompt")
                    if !presets.isEmpty {
                        Menu("Examples") {
                            ForEach(presets) { preset in Button(preset.label) { prompt = preset.prompt } }
                        }
                        .frame(minHeight: 44)
                        .accessibilityIdentifier("chat.start.examples")
                    }
                    if let error { Text(error).font(.caption).foregroundStyle(Theme.error) }
                }
                .listRowBackground(Theme.surface)
                Section("Open with this prompt") {
                    ForEach(projects) { project in
                        Button {
                            onOpen(project, prompt)
                            dismiss()
                        } label: {
                            Text(project.name).foregroundStyle(Theme.text).frame(minHeight: 44)
                        }
                        .accessibilityIdentifier("chat.start.project.\(project.id)")
                    }
                }
                .listRowBackground(Theme.surface)
            }
            .listStyle(.insetGrouped)
            .scrollContentBackground(.hidden)
            .background(Theme.page)
            .navigationTitle("Start with a prompt")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } }
            }
            .task {
                do {
                    let reply = try await link.ask("chat.presets", repeats: true)
                    presets = (reply["presets"].array ?? []).enumerated().map { ChatPromptItem($1, fallbackID: "preset-\($0)") }
                } catch {
                    self.error = error.localizedDescription
                }
            }
        }
    }
}
