import SwiftUI

/// Screens that open on top of the Captions panel. They stay inside it, so the picture above can be touched.
enum CaptionsPage: String, Hashable, Identifiable {
    case adjust, media, speech
    var id: Self { self }
}

struct CaptionsPanel: View {
    let editor: Editor
    @State private var model = CaptionsModel()

    /// Kept beside the editor, so they survive turning the iPhone.
    private var tab: Tab {
        get { editor.timeline.panelPlace["captions.tab"].flatMap(Tab.init) ?? .transcript }
        nonmutating set { editor.timeline.panelPlace["captions.tab"] = newValue.rawValue }
    }
    private var page: CaptionsPage? {
        get { editor.timeline.panelPlace["captions.page"].flatMap(CaptionsPage.init) }
        nonmutating set { editor.timeline.panelPlace["captions.page"] = newValue?.rawValue }
    }
    private var pageBinding: Binding<CaptionsPage?> { Binding(get: { page }, set: { page = $0 }) }

    private enum Tab: String, CaseIterable, Identifiable {
        case transcript, captions, cleanup
        var id: String { rawValue }
        var title: String {
            switch self {
            case .transcript: "Transcript"
            case .captions: "Style & Words"
            case .cleanup: "Cleanup"
            }
        }
    }

    var body: some View {
        // Not a Group: that would call onDisappear, and cancel the load, each time the content changes.
        ZStack {
            // A short drop keeps what is on screen. Edits wait in a queue until the Mac is back.
            if editor.link.phase != .online, !model.loaded {
                ContentUnavailableView("Offline", systemImage: "wifi.slash",
                                       description: Text("Reconnect to your Mac to edit captions and transcripts."))
            } else if model.loading && !model.loaded {
                ProgressView("Loading captions…")
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else if let problem = model.problem, !model.loaded {
                ContentUnavailableView {
                    Label("Couldn't load captions", systemImage: "exclamationmark.triangle")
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
                    .accessibilityIdentifier("captions.tab")

                    if let job = model.activeJob(editor), job.isRunning || (job.isFailed && model.failure == nil) {
                        JobRow(job: job, store: editor.jobs)
                            .padding(12)
                            .background(Theme.surface, in: .rect(cornerRadius: 12))
                            .padding(.horizontal, 14)
                            .padding(.bottom, 8)
                    }

                    ScrollView {
                        VStack(spacing: 14) {
                            switch tab {
                            case .transcript:
                                TranscriptView(editor: editor, model: model, page: pageBinding)
                            case .captions:
                                if let caption = model.selectedCaption(editor) {
                                    CaptionWordsView(editor: editor, model: model, caption: caption, page: pageBinding)
                                } else {
                                    ContentUnavailableView(
                                        "No caption selected",
                                        systemImage: "captions.bubble",
                                        description: Text("Transcribe speech or tap a caption in the Transcript tab.")
                                    )
                                }
                            case .cleanup:
                                CleanupView(editor: editor, model: model)
                            }
                        }
                        .padding(.horizontal, 14)
                        .padding(.bottom, 20)
                    }
                    if tab == .transcript { CutBar(editor: editor, model: model) }
                }
            }
        }
        .background(Theme.page)
        .foregroundStyle(Theme.text)
        .onAppear {
            if let wanted = editor.timeline.adjustTab.flatMap(Tab.init) {
                tab = wanted
                editor.timeline.adjustTab = nil
            }
            model.reload(editor)
        }
        .onDisappear {
            model.saveText(editor)
            model.cancel()
        }
        .onChange(of: tab) { _, _ in
            model.saveText(editor)
            model.picks = nil
        }
        .onChange(of: editor.doc.revision) { _, _ in model.reload(editor) }
        .onChange(of: model.activeJob(editor)) { _, job in
            if let job { model.handleJobUpdate(editor, job: job) }
        }
        .pages(pageBinding) { page in
            switch page {
            case .adjust: InspectorPanel(editor: editor, insideCaptions: true).navigationTitle("Adjust")
            case .media: MediaPanel(editor: editor).navigationTitle("Media")
            case .speech: SpeechView(editor: editor, model: model)
            }
        }
    }
}
