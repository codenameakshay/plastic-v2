import SwiftUI

/// Finds and reads what is said in the recordings, also in parts that are not in the edit.
struct SpeechView: View {
    let editor: Editor
    let model: CaptionsModel
    @Environment(ViewerModel.self) private var viewer: ViewerModel?
    @State private var phrase = ""
    @State private var hits: JSON?
    @State private var searching = false
    @State private var problem: String?
    @State private var recordings: [Recording] = []
    @State private var reading: Recording?
    @State private var language = "auto"

    private struct Recording: Identifiable, Hashable {
        let id: String
        let name: String
        let words: Int
    }

    var body: some View {
        List {
            if let job = model.activeJob(editor), job.isRunning || job.isFailed {
                JobRow(job: job, store: editor.jobs).listRowBackground(Theme.surface)
            }

            Section {
                HStack {
                    TextField("A few words, in order", text: $phrase)
                        .submitLabel(.search)
                        .onSubmit(find)
                        .autocorrectionDisabled()
                        .textInputAutocapitalization(.never)
                        .accessibilityIdentifier("speech.phrase")
                    if searching { ProgressView().controlSize(.small) }
                    Button("Find", action: find)
                        .buttonStyle(.borderless)
                        .frame(minHeight: 44)
                        .disabled(searching || phrase.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                        .accessibilityIdentifier("speech.find")
                }
                if let problem { Text(problem).font(.footnote).foregroundStyle(Theme.error) }
            } header: {
                Text("Find what was said")
            } footer: {
                Text("Capitals and punctuation do not matter. Only transcribed recordings can be searched.")
            }
            .listRowBackground(Theme.surface)

            if let hits {
                let timeline = hits["timeline"].array ?? [], sources = hits["recordings"].array ?? []
                if timeline.isEmpty && sources.isEmpty {
                    Text("Nobody says that.").foregroundStyle(Theme.secondary).listRowBackground(Theme.surface)
                }
                if !timeline.isEmpty {
                    Section("On the timeline") {
                        ForEach(Array(timeline.enumerated()), id: \.offset) { _, hit in
                            hitRow(hit, detail: nil) {
                                editor.player.seek(editor.frame(at: Flicks.from(seconds: hit["start"].double ?? 0)))
                            }
                        }
                    }
                    .listRowBackground(Theme.surface)
                }
                if !sources.isEmpty {
                    Section("In recordings") {
                        ForEach(Array(sources.enumerated()), id: \.offset) { _, hit in
                            hitRow(hit, detail: hit["name"].string) {
                                guard let media = hit["media"].string else { return }
                                viewer?.sourceSheet = SourceSheetItem(id: media, jumpSeconds: hit["start"].double)
                            }
                        }
                    }
                    .listRowBackground(Theme.surface)
                }
            }

            Section("Recordings") {
                LanguagePicker(codes: model.languages, language: $language)
                ForEach(recordings) { recording in
                    if recording.words > 0 {
                        Button { reading = recording } label: {
                            HStack {
                                LabeledContent(recording.name, value: "\(recording.words) words")
                                Image(systemName: "chevron.right").font(.footnote.weight(.semibold)).foregroundStyle(Theme.tertiary).accessibilityHidden(true)
                            }
                        }
                        .foregroundStyle(Theme.text)
                        .frame(minHeight: 44)
                        .accessibilityIdentifier("speech.read.\(recording.id)")
                    } else {
                        HStack {
                            Text(recording.name).lineLimit(1)
                            Spacer()
                            Button("Transcribe") {
                                model.transcribeRecording(editor, media: recording.id, language: language, again: false)
                            }
                            .buttonStyle(.borderless)
                            .frame(minHeight: 44)
                            .disabled(!model.whisperReady || model.activeJob(editor)?.isRunning == true)
                            .accessibilityIdentifier("speech.transcribe.\(recording.id)")
                        }
                    }
                }
                if !model.whisperReady {
                    Text("Download the speech model in Transcript first.").font(.footnote).foregroundStyle(Theme.secondary)
                }
            }
            .listRowBackground(Theme.surface)
        }
        .scrollContentBackground(.hidden)
        .background(Theme.page)
        .pages($reading) { RecordingTextView(editor: editor, model: model, media: $0.id, name: $0.name, language: language) }
        .navigationTitle("Recordings")
        .navigationBarTitleDisplayMode(.inline)
        .onChange(of: model.activeJob(editor)) { _, job in
            if let job { model.handleJobUpdate(editor, job: job) }
        }
        .task(id: "\(editor.doc.revision)|\(model.activeJob(editor)?.isRunning == true)") { await load() }
    }

    private func hitRow(_ hit: JSON, detail: String?, _ go: @escaping () -> Void) -> some View {
        Button(action: go) {
            VStack(alignment: .leading, spacing: 2) {
                Text(hit["text"].string ?? "").foregroundStyle(Theme.text)
                Text([detail, String(format: "%.2f s", hit["start"].double ?? 0)].compactMap(\.self).joined(separator: " · "))
                    .font(.caption.monospacedDigit())
                    .foregroundStyle(Theme.tertiary)
            }
            .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
    }

    private func load() async {
        guard let answer = try? await editor.ask("transcript.recordings") else { return }
        recordings = (answer["recordings"].array ?? []).compactMap { entry in
            guard let id = entry["id"].string else { return nil }
            return Recording(id: id, name: entry["name"].string ?? id, words: Int(entry["words"].int ?? 0))
        }
        .sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
    }

    private func find() {
        let asked = phrase.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !asked.isEmpty, !searching else { return }
        searching = true
        problem = nil
        Task {
            defer { searching = false }
            do { hits = try await editor.ask("transcript.find", ["phrase": .string(asked)]) }
            catch { (hits, problem) = (nil, error.localizedDescription) }
        }
    }
}

/// The text of one recording on its own clock.
private struct RecordingTextView: View {
    let editor: Editor
    let model: CaptionsModel
    let media: String
    let name: String
    let language: String
    @Environment(ViewerModel.self) private var viewer: ViewerModel?
    @State private var lines: [JSON]?
    @State private var problem: String?
    @State private var subtitles: SubtitleRequest?

    var body: some View {
        List {
            if let problem { Text(problem).foregroundStyle(Theme.error).listRowBackground(Theme.surface) }
            if lines == nil, problem == nil { ProgressView().listRowBackground(Theme.surface) }
            ForEach(Array((lines ?? []).enumerated()), id: \.offset) { _, line in
                Button {
                    viewer?.sourceSheet = SourceSheetItem(id: media, jumpSeconds: line["from"].double)
                } label: {
                    HStack(alignment: .firstTextBaseline) {
                        Text(String(format: "%.1f", line["from"].double ?? 0))
                            .font(.caption.monospacedDigit())
                            .foregroundStyle(Theme.tertiary)
                        Text(line["text"].string ?? "").foregroundStyle(Theme.text)
                    }
                    .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
                    .contentShape(.rect)
                }
                .buttonStyle(.plain)
                .listRowBackground(Theme.surface)
            }
        }
        .scrollContentBackground(.hidden)
        .background(Theme.page)
        .navigationTitle(name)
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            ToolbarItemGroup(placement: .topBarTrailing) {
                Button("Listen again", systemImage: "arrow.clockwise") {
                    model.transcribeRecording(editor, media: media, language: language, again: true)
                }
                .disabled(!model.whisperReady || model.activeJob(editor)?.isRunning == true)
                .accessibilityIdentifier("speech.listen_again")
                Menu("Save as file", systemImage: "square.and.arrow.up") {
                    SubtitleButtons { subtitles = SubtitleRequest(format: $0, media: media) }
                }
                .accessibilityIdentifier("speech.export")
            }
        }
        .sheet(item: $subtitles) { SubtitleSheet(editor: editor, model: model, request: $0) }
        .task(id: model.activeJob(editor)?.isRunning == true) {
            do {
                lines = try await editor.ask("transcript.recording", ["media": .string(media)])["lines"].array ?? []
                problem = nil
            } catch { problem = error.localizedDescription }
        }
    }
}
