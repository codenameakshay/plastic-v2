import SwiftUI

/// What is said and shown in one file. A moment opens the file right there.
struct MediaInsightsSheet: View {
    let editor: Editor
    let entry: MediaEntry

    @Environment(\.dismiss) private var dismiss
    @State private var segments: [InsightSegment] = []
    @State private var answer: JSON = [:]
    @State private var loaded = false
    @State private var error: String?
    @State private var source: SourceSheetItem?
    @State private var job: String?

    private var current: Job? { editor.jobs.job(job) }
    private var noModel: Bool { answer["whisper_installed"].bool == false && answer["speech_wanted"].bool == true }

    var body: some View {
        NavigationStack {
            List {
                if let current, current.isRunning { JobRow(job: current, store: editor.jobs).listRowBackground(Theme.surface) }
                if let error { problem("Analysis couldn't finish", error) { Task { await analyze() } } }
                ForEach(current?.result["problems"].array ?? [], id: \.self) { item in
                    let kind = item["kind"].string ?? "visual"
                    // Without its model the card below says what to do.
                    if !(kind == "speech" && noModel) {
                        problem(kind == "speech" ? "Speech was not analyzed" : "The picture was not analyzed", item["text"].string ?? "") {
                            Task { await analyze(only: kind) }
                        }
                    }
                }
                if noModel, current?.isRunning != true { model }
                Section {
                    ForEach(segments) { segment in
                        Button { open(segment) } label: { InsightRow(segment: segment) }
                            .listRowBackground(Theme.surface)
                            .accessibilityHint("Opens the file at this moment")
                            .accessibilityIdentifier("insights.segment")
                    }
                }
            }
            .scrollContentBackground(.hidden)
            .background(Theme.page)
            .overlay {
                if !loaded {
                    ProgressView()
                } else if segments.isEmpty, current?.isRunning != true, error == nil, !noModel {
                    ContentUnavailableView {
                        Label("No moments found", systemImage: "text.magnifyingglass")
                    } actions: {
                        Button("Analyze again") { Task { await analyze(again: true) } }.buttonStyle(.bordered)
                            .accessibilityIdentifier("insights.analyze")
                    }
                }
            }
            .navigationTitle(entry.name)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Done") { dismiss() } }
                ToolbarItem(placement: .primaryAction) {
                    Button("Analyze again", systemImage: "arrow.clockwise") { Task { await analyze(again: true) } }
                        .disabled(current?.isRunning == true)
                }
            }
            .sheet(item: $source) { item in
                SourcePlayerSheet(editor: editor, mediaID: item.id, jumpSeconds: item.jumpSeconds).presentationDetents([.large, .medium])
            }
            .task {
                await load()
                if answer["waiting"].bool == true { await analyze() }
            }
            .onChange(of: current?.isRunning) { _, running in
                guard running == false else { return }
                if current?.isFailed == true { error = current?.detail }
                // Also after a failure: one half may have worked. A new speech model starts the speech.
                Task {
                    let hadModel = !noModel
                    await load()
                    if !hadModel, !noModel { await analyze(only: "speech") }
                }
            }
        }
    }

    private func problem(_ title: String, _ text: String, retry: @escaping () -> Void) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            DisclosureGroup(title) { Text(text).font(.caption.monospaced()).foregroundStyle(Theme.secondary).textSelection(.enabled) }
                .font(.subheadline.weight(.medium))
            Button("Try again", action: retry).font(.subheadline).buttonStyle(.borderless).frame(minHeight: 44)
        }
        .listRowBackground(Theme.surface)
    }

    private var model: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text("Local speech model isn't installed").font(.subheadline.weight(.medium))
            Text(answer["whisper_setup"].string ?? "").font(.footnote).foregroundStyle(Theme.secondary).textSelection(.enabled)
            HStack {
                Button("Download model (\(formatBytes(answer["whisper_model_size"].int ?? 0)))") { Task { await downloadModel() } }
                    .buttonStyle(.bordered)
                    .accessibilityIdentifier("insights.model")
                Button("Copy steps") { UIPasteboard.general.string = answer["whisper_setup"].string }.buttonStyle(.borderless)
            }
            .frame(minHeight: 44)
        }
        .listRowBackground(Theme.surface)
    }

    private func open(_ segment: InsightSegment) {
        editor.player.pause()
        source = SourceSheetItem(id: entry.id, jumpSeconds: segment.from)
    }

    private func load() async {
        do {
            answer = try await editor.ask("media.insights_get", ["media": .string(entry.id)])
            segments = (answer["segments"].array ?? []).map(InsightSegment.init)
        } catch { self.error = error.localizedDescription }
        loaded = true
    }

    private func analyze(only: String? = nil, again: Bool = false) async {
        error = nil
        var params: JSON = ["project": .string(editor.id), "media": .string(entry.id), "again": .bool(again)]
        if let only { params["only"] = .string(only) }
        do { job = try await editor.jobs.start("media.insights_analyze", params).id } catch { self.error = error.localizedDescription }
    }

    private func downloadModel() async {
        error = nil
        do { job = try await editor.jobs.start("captions.download_model", ["project": .string(editor.id)]).id } catch { self.error = error.localizedDescription }
    }
}

struct InsightRow: View {
    let segment: InsightSegment

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack {
                Text(segment.kind == "visual" ? "Picture" : "Speech")
                    .font(.caption2.weight(.semibold))
                    .foregroundStyle(segment.kind == "visual" ? Theme.accent : Theme.waveform)
                if let name = segment.mediaName { Text(name).font(.caption2).foregroundStyle(Theme.tertiary).lineLimit(1) }
                Spacer()
                Text(segment.rangeLabel).font(.caption.monospacedDigit()).foregroundStyle(Theme.tertiary)
            }
            Text(segment.text).font(.subheadline).foregroundStyle(Theme.text).multilineTextAlignment(.leading)
        }
        .frame(minHeight: 44)
        .accessibilityElement(children: .combine)
    }
}

/// Finds a moment in all analyzed files, by what is said or shown.
struct InsightsSearchSheet: View {
    let editor: Editor
    @Environment(\.dismiss) private var dismiss
    @State private var query = ""
    @State private var hits: [InsightSegment] = []
    @State private var total: Int64 = 0
    @State private var analyzed: Int64 = 0
    @State private var loaded = false
    @State private var error: String?
    @State private var source: SourceSheetItem?

    var body: some View {
        NavigationStack {
            List {
                if total > Int64(hits.count) {
                    Text("Showing the first \(hits.count) of \(total) moments.").font(.footnote).foregroundStyle(Theme.tertiary).listRowBackground(Color.clear)
                }
                ForEach(hits) { hit in
                    Button {
                        editor.player.pause()
                        source = SourceSheetItem(id: hit.mediaID ?? "", jumpSeconds: hit.from)
                    } label: { InsightRow(segment: hit) }
                        .listRowBackground(Theme.surface)
                        .accessibilityHint("Opens the file at this moment")
                        .accessibilityIdentifier("insights.hit")
                }
            }
            .scrollContentBackground(.hidden)
            .background(Theme.page)
            .overlay {
                if let error { ContentUnavailableView("Couldn't search", systemImage: "exclamationmark.triangle", description: Text(error)) }
                else if !loaded { ProgressView() }
                else if analyzed == 0 {
                    ContentUnavailableView("Nothing analyzed yet", systemImage: "text.magnifyingglass",
                                           description: Text("Open a file in Media, then Insights & transcript."))
                } else if hits.isEmpty { ContentUnavailableView.search(text: query) }
            }
            .navigationTitle("Find a moment")
            .navigationBarTitleDisplayMode(.inline)
            .searchable(text: $query, prompt: "Words, objects or text in the picture")
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Done") { dismiss() } } }
            .sheet(item: $source) { item in
                SourcePlayerSheet(editor: editor, mediaID: item.id, jumpSeconds: item.jumpSeconds).presentationDetents([.large, .medium])
            }
            .task(id: query) {
                try? await Task.sleep(for: .milliseconds(200))
                guard !Task.isCancelled else { return }
                await search()
            }
        }
    }

    private func search() async {
        do {
            let answer = try await editor.ask("media.insights_search", ["query": .string(query)])
            guard !Task.isCancelled else { return }
            hits = (answer["hits"].array ?? []).map(InsightSegment.init)
            total = answer["total"].int ?? 0
            analyzed = answer["analyzed"].int ?? 0
            error = nil
        } catch { self.error = error.localizedDescription }
        loaded = true
    }
}
