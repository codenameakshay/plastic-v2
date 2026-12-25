import SwiftUI

/// Screens that open on top of the Audio panel. They stay inside it, so the picture above can be touched.
enum AudioPage: String, Hashable, Identifiable {
    case adjust, automation
    var id: Self { self }
}

struct AudioPanel: View {
    let editor: Editor
    @State private var model = AudioModel()

    /// Kept beside the editor, so they survive turning the iPhone.
    private var tab: Tab {
        get { editor.timeline.panelPlace["audio.tab"].flatMap(Tab.init) ?? .tools }
        nonmutating set { editor.timeline.panelPlace["audio.tab"] = newValue.rawValue }
    }
    private var page: AudioPage? {
        get { editor.timeline.panelPlace["audio.page"].flatMap(AudioPage.init) }
        nonmutating set { editor.timeline.panelPlace["audio.page"] = newValue?.rawValue }
    }
    private var pageBinding: Binding<AudioPage?> { Binding(get: { page }, set: { page = $0 }) }

    private enum Tab: String, CaseIterable, Identifiable {
        case tools, generate
        var id: String { rawValue }
        var title: String {
            switch self {
            case .tools: "Sound Tools"
            case .generate: "Voice, Music & SFX"
            }
        }
    }

    var body: some View {
        // Not a Group: that would call onDisappear, and cancel the load, each time the content changes.
        ZStack {
            // A short drop keeps what is on screen. Edits wait in a queue until the Mac is back.
            if editor.link.phase != .online, !model.loaded {
                ContentUnavailableView("Offline", systemImage: "wifi.slash",
                                       description: Text("Reconnect to your Mac to process or generate audio."))
            } else if !model.loaded && model.problem == nil {
                ProgressView("Loading audio tools…")
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else if let problem = model.problem, !model.loaded {
                ContentUnavailableView {
                    Label("Couldn't load audio tools", systemImage: "exclamationmark.triangle")
                } description: {
                    Text(problem)
                } actions: {
                    Button("Try again") { model.reload(editor) }
                        .buttonStyle(.prominent)
                }
            } else {
                VStack(spacing: 0) {
                    Picker("Section", selection: Binding(get: { tab }, set: { tab = $0 })) {
                        ForEach(Tab.allCases) { item in
                            Text(item.title).tag(item)
                        }
                    }
                    .pickerStyle(.segmented)
                    .padding(.horizontal, 14)
                    .padding(.vertical, 10)
                    .accessibilityIdentifier("audio.tab")

                    if let job = model.activeJob(editor), job.isRunning || job.isFailed || job.isDone {
                        JobRow(job: job, store: editor.jobs)
                            .padding(12)
                            .background(Theme.surface, in: .rect(cornerRadius: 12))
                            .padding(.horizontal, 14)
                            .padding(.bottom, 8)
                    }

                    ScrollView {
                        VStack(spacing: 14) {
                            switch tab {
                            case .tools:
                                AudioToolsView(editor: editor, model: model, page: pageBinding)
                            case .generate:
                                AudioGenerateView(editor: editor, model: model)
                            }
                        }
                        .padding(.horizontal, 14)
                        .padding(.bottom, 20)
                    }
                }
            }
        }
        .background(Theme.page)
        .foregroundStyle(Theme.text)
        .onAppear { model.reload(editor) }
        .onDisappear { model.cancel() }
        // The Mac says which recordings are on the timeline, and that changes with edits.
        .onChange(of: editor.doc.revision) { _, _ in model.reloadSources(editor) }
        .onChange(of: model.activeJob(editor)) { _, job in
            if let job { model.handleJobUpdate(editor, job: job) }
        }
        .pages(pageBinding) { page in
            switch page {
            case .adjust: InspectorPanel(editor: editor).navigationTitle("Adjust")
            case .automation: AutomationView(editor: editor)
            }
        }
    }
}
