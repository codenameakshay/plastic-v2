import PhotosUI
import SwiftUI
import UniformTypeIdentifiers

struct TranscriptView: View {
    let editor: Editor
    @Bindable var model: CaptionsModel
    @Binding var page: CaptionsPage?

    private var selectingRange: Bool { model.picks != nil }
    @State private var showTranscribeSheet = false
    @State private var subtitles: SubtitleRequest?
    @State private var relinking: String?
    @State private var showFind = false
    @State private var showRelinkFiles = false
    @State private var showRelinkPhotos = false
    @State private var relinkPhoto: PhotosPickerItem?

    private var activeCaptionID: String? {
        let now = editor.playhead
        return model.captions.first(where: { $0.start <= now && now < $0.end })?.id
    }

    var body: some View {
        VStack(spacing: 12) {
            // Search & action bar
            HStack(spacing: 8) {
                HStack {
                    Image(systemName: "magnifyingglass")
                        .foregroundStyle(Theme.tertiary)
                    TextField("Search transcript", text: $model.search)
                        .autocorrectionDisabled()
                        .textInputAutocapitalization(.never)
                        .accessibilityIdentifier("transcript.search")
                    if !model.search.isEmpty {
                        Button("Clear", systemImage: "xmark.circle.fill") {
                            model.search = ""
                        }
                        .labelStyle(.iconOnly)
                        .buttonStyle(.tap)
                        .foregroundStyle(Theme.tertiary)
                        .accessibilityIdentifier("transcript.search.clear")
                    }
                }
                .padding(.horizontal, 10)
                .frame(minHeight: 40)
                .background(Theme.surface, in: .rect(cornerRadius: 10))

                Button("Search all recordings", systemImage: "text.magnifyingglass") { page = .speech }
                    .labelStyle(.iconOnly)
                    .frame(width: 44, height: 44)
                    .background(Theme.surface, in: .rect(cornerRadius: 10))
                    .disabled(!model.hasAudioMedia)
                    .accessibilityIdentifier("transcript.speech")

                Menu {
                    if !model.captions.isEmpty {
                        Section("Captions") { exportButtons("captions") }
                    }
                    if model.hasTranscript {
                        Section("Everything that is said") { exportButtons("speech") }
                    }
                } label: {
                    Image(systemName: "square.and.arrow.up")
                        .frame(width: 44, height: 44)
                        .background(Theme.surface, in: .rect(cornerRadius: 10))
                }
                .disabled(model.captions.isEmpty && !model.hasTranscript)
                .accessibilityLabel("Export transcript")
                .accessibilityIdentifier("transcript.export")
            }

            // A relinked file on its way to the Mac.
            UploadQueueBar(uploads: .shared, projectID: editor.id)

            // Recovery card if transcription failed or speech model missing
            if let failure = model.failure {
                errorCard(failure)
            } else if !model.whisperReady {
                modelMissingCard
            }

            // Controls bar
            HStack(spacing: 8) {
                // The next thing to do is the filled one: first the words, then the cut.
                if model.captions.isEmpty {
                    transcribeButton("Transcribe").buttonStyle(.prominent)
                } else {
                    transcribeButton("Transcribe again").buttonStyle(.quiet)
                    let cut = Button {
                        model.picks = selectingRange ? nil : []
                    } label: {
                        Label(selectingRange ? "Done" : "Cut words", systemImage: selectingRange ? "checkmark" : "scissors")
                            .frame(maxWidth: .infinity, minHeight: 44)
                    }
                    .accessibilityIdentifier("transcript.select_range")
                    if selectingRange { cut.buttonStyle(.quiet) } else { cut.buttonStyle(.prominent) }
                }
            }

            // Empty / list state
            if !model.hasMedia {
                ContentUnavailableView {
                    Label("No audio to transcribe", systemImage: "waveform")
                } description: {
                    Text("Add video or audio first.")
                } actions: {
                    Button("Import media") { page = .media }
                        .buttonStyle(.prominent)
                        .accessibilityIdentifier("transcript.import")
                }
            } else if !model.search.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                let matches = model.searchMatches
                if matches.isEmpty {
                    ContentUnavailableView(
                        "No matching captions",
                        systemImage: "magnifyingglass",
                        description: Text("Try fewer words or check the spelling.")
                    )
                } else {
                    LazyVStack(alignment: .leading, spacing: 8) {
                        Text("\(matches.count) match\(matches.count == 1 ? "" : "es")")
                            .font(.caption.weight(.medium))
                            .foregroundStyle(Theme.secondary)
                        ForEach(Array(matches.enumerated()), id: \.element.id) { index, match in
                            Button {
                                editor.choose(match.firstCaptionID)
                                editor.player.pause()
                                editor.player.seek(editor.frame(at: match.seekTime))
                            } label: {
                                VStack(alignment: .leading, spacing: 4) {
                                    HStack {
                                        Text(timecode(editor.frame(at: match.seekTime), fps: model.fps))
                                            .font(.caption.monospacedDigit())
                                            .foregroundStyle(Theme.accent)
                                        if match.captionIDs.count > 1 {
                                            Text("\(match.captionIDs.count) captions")
                                                .font(.caption2.weight(.medium))
                                                .foregroundStyle(Theme.tertiary)
                                        }
                                        Spacer()
                                    }
                                    Text(match.snippet)
                                        .font(.body)
                                        .foregroundStyle(Theme.text)
                                        .multilineTextAlignment(.leading)
                                }
                                .padding(12)
                                .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
                                .background(Theme.surface, in: .rect(cornerRadius: 10))
                                .contentShape(.rect)
                            }
                            .buttonStyle(.tap)
                            .accessibilityIdentifier("transcript.match.\(index)")
                        }
                    }
                }
            } else if model.captions.isEmpty {
                ContentUnavailableView(
                    "No captions yet",
                    systemImage: "captions.bubble",
                    description: Text("Tap Transcribe to turn speech into timed captions.")
                )
            } else {
                ScrollViewReader { proxy in
                    LazyVStack(alignment: .leading, spacing: 8) {
                        ForEach(model.filteredCaptions) { caption in
                            transcriptRow(caption, isActive: caption.id == activeCaptionID)
                                .id(caption.id)
                        }
                    }
                    .onChange(of: activeCaptionID) { _, id in
                        guard let id, !editor.player.isPlaying || model.search.isEmpty else { return }
                        withAnimation(.easeInOut(duration: 0.2)) {
                            proxy.scrollTo(id, anchor: .center)
                        }
                    }
                }
            }
        }
        .sheet(isPresented: $showTranscribeSheet) { TranscribeSheet(editor: editor, model: model) }
        .sheet(item: $subtitles) { SubtitleSheet(editor: editor, model: model, request: $0) }
        .fileImporter(isPresented: $showRelinkFiles, allowedContentTypes: [.movie, .video, .image, .audio]) { result in
            guard let media = relinking, case .success(let url) = result else { return }
            do {
                _ = try Uploads.shared.enqueue(fileURL: url, projectID: editor.id, relinkMediaID: media)
            } catch {
                editor.notice = Editor.Notice(text: error.localizedDescription, isError: true)
            }
        }
        .sheet(isPresented: $showFind) { FindMissingSheet(editor: editor) }
        .photosPicker(isPresented: $showRelinkPhotos, selection: $relinkPhoto, matching: .any(of: [.videos, .images]), preferredItemEncoding: .current)
        .onChange(of: relinkPhoto) { _, photo in
            guard let photo, let media = relinking else { return }
            relinkPhoto = nil
            Task { _ = await Uploads.shared.enqueue(photos: [photo], projectID: editor.id, relinkMediaID: media) }
        }
    }

    private func exportButtons(_ source: String) -> some View {
        SubtitleButtons { subtitles = SubtitleRequest(format: $0, source: source) }
    }

    private func transcribeButton(_ title: String) -> some View {
        Button {
            showTranscribeSheet = true
        } label: {
            Label(title, systemImage: "waveform.badge.magnifyingglass").frame(maxWidth: .infinity, minHeight: 44)
        }
        .disabled(!model.hasAudioMedia)
        .accessibilityIdentifier("transcript.transcribe")
    }

    private func transcriptRow(_ caption: CaptionRow, isActive: Bool) -> some View {
        let span = CaptionsModel.span(of: model.picks ?? [])
        let inRange = span.map { caption.start >= $0.first.start && caption.end <= $0.last.end } ?? false
        return VStack(alignment: .leading, spacing: 6) {
            HStack {
                Text(timecode(caption.startFrame, fps: model.fps))
                    .font(.caption.monospacedDigit())
                    .foregroundStyle(isActive ? Theme.accent : Theme.tertiary)
                if caption.locked {
                    Image(systemName: "lock.fill")
                        .font(.caption2)
                        .foregroundStyle(Theme.tertiary)
                }
                Spacer()
                if selectingRange {
                    Image(systemName: inRange ? "checkmark.circle.fill" : "circle")
                        .foregroundStyle(inRange ? Theme.accent : Theme.tertiary)
                } else if !caption.locked {
                    Button("Edit text", systemImage: "pencil") {
                        editor.choose(caption.id)
                        editor.player.seek(caption.startFrame)
                        model.editText(editor, caption)
                    }
                    .frame(width: 44, height: 44)
                    .accessibilityIdentifier("transcript.edit.\(caption.id)")
                    Button("Delete caption", systemImage: "trash", role: .destructive) {
                        model.deleteCaption(editor, itemID: caption.id)
                    }
                    .frame(width: 44, height: 44)
                    .accessibilityIdentifier("transcript.delete.\(caption.id)")
                }
            }
            .labelStyle(.iconOnly)
            .buttonStyle(.borderless)

            if model.textDraft?.id == caption.id {
                CaptionTextField(editor: editor, model: model, caption: caption)
            } else if caption.words.isEmpty {
                Text(caption.text)
                    .font(.body)
                    .foregroundStyle(Theme.text)
            } else {
                FlowWords(words: caption.words, captionStart: caption.start, playhead: editor.playhead,
                          marked: span.map { $0.first.start..<$0.last.end }) { word in
                    if selectingRange {
                        model.pick(.init(caption: caption.id, start: caption.start + word.start, end: caption.start + word.end))
                    } else {
                        editor.choose(caption.id)
                        editor.player.pause()
                        editor.player.seek(editor.frame(at: caption.start + word.start))
                    }
                }
            }
        }
        .padding(12)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(inRange ? Theme.accent.opacity(0.18) : (isActive ? Theme.raised : Theme.surface), in: .rect(cornerRadius: 10))
        .overlay {
            RoundedRectangle(cornerRadius: 10)
                .strokeBorder(isActive ? Theme.accent.opacity(0.7) : .clear, lineWidth: 1)
        }
        .contentShape(.rect)
        .onTapGesture {
            if selectingRange {
                model.pick(.init(caption: caption.id, start: caption.start, end: caption.end))
            } else {
                editor.choose(caption.id)
                editor.player.pause()
                editor.player.seek(caption.startFrame)
            }
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("transcript.row.\(caption.id)")
    }

    private var modelMissingCard: some View {
        VStack(alignment: .leading, spacing: 8) {
            Label("Speech model needed", systemImage: "arrow.down.circle")
                .font(.subheadline.weight(.semibold))
            Text("Your Mac transcribes by itself. It needs a speech model for that.")
                .font(.caption)
                .foregroundStyle(Theme.secondary)
            downloadButton
        }
        .padding(12)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Theme.surface, in: .rect(cornerRadius: 12))
    }

    private var downloadButton: some View {
        Button("Download model (\(model.whisperModelSize / 1_000_000) MB)") {
            model.startModelDownload(editor)
        }
        .buttonStyle(.prominent)
        .frame(minHeight: 44)
        .disabled(model.activeJob(editor)?.isRunning == true)
        .accessibilityIdentifier("transcript.download_model")
    }

    private func title(_ kind: String) -> String {
        switch kind {
        case "model": "Speech model not installed"
        case "download": "The download did not finish"
        case "media": "Source media missing"
        default: "Transcription failed"
        }
    }

    private func errorCard(_ failure: CaptionsModel.Failure) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            Label(title(failure.kind), systemImage: "exclamationmark.triangle.fill")
            .font(.subheadline.weight(.semibold))
            .foregroundStyle(Theme.error)

            // Without the model nothing else helps, whatever failed last.
            if !model.whisperReady {
                downloadButton
            } else if failure.kind == "media" {
                ForEach(model.missingMedia, id: \.id) { media in
                    HStack {
                        Text(media.name).font(.caption).lineLimit(1)
                        Spacer()
                        Menu("Relink") {
                            Button("Find on your Mac", systemImage: "magnifyingglass") { showFind = true }
                            Button("From Photos", systemImage: "photo.on.rectangle") { relinking = media.id; showRelinkPhotos = true }
                            Button("From Files", systemImage: "folder") { relinking = media.id; showRelinkFiles = true }
                        }
                        .buttonStyle(.quiet)
                        .frame(minHeight: 44)
                        .accessibilityIdentifier("transcript.relink.\(media.id)")
                    }
                }
            } else {
                Button("Try again") { showTranscribeSheet = true }
                    .buttonStyle(.quiet)
                    .frame(minHeight: 44)
                    .accessibilityIdentifier("transcript.retry")
            }

            DisclosureGroup("Details", isExpanded: $model.showErrorDetails) {
                Text(failure.detail)
                    .font(.caption.monospaced())
                    .foregroundStyle(Theme.secondary)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.top, 4)
            }
            .font(.caption)
        }
        .padding(12)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Theme.surface, in: .rect(cornerRadius: 12))
    }
}

/// Stays under the list while words are chosen for a cut.
struct CutBar: View {
    let editor: Editor
    let model: CaptionsModel

    var body: some View {
        if let picks = model.picks {
            HStack(spacing: 10) {
                if let span = CaptionsModel.span(of: picks) {
                    Text(String(format: "%.1f s", Flicks.seconds(span.last.end - span.first.start))).font(.subheadline.weight(.semibold).monospacedDigit())
                    Text(picks.count == 1 ? "Tap the last word" : "").font(.caption).foregroundStyle(Theme.secondary)
                    Spacer(minLength: 0)
                    Button { model.cutPicks(editor) } label: { Label("Cut", systemImage: "scissors").fixedSize() }
                        .buttonStyle(.prominent)
                        .tint(Theme.error)
                        .disabled(editor.macWindow.readOnly || span.last.end <= span.first.start)
                        .accessibilityIdentifier("transcript.cut_range")
                } else {
                    Text("Tap the first word to cut, then the last one.").font(.subheadline)
                    Spacer(minLength: 0)
                }
                Button("Cancel") { model.picks = nil }.buttonStyle(.quiet).accessibilityIdentifier("transcript.cut_cancel")
            }
            .frame(minHeight: 48)
            .padding(.horizontal, 14)
            .padding(.vertical, 6)
            .background(Theme.raised)
            .accessibilityElement(children: .contain)
        }
    }
}

/// What to listen for, and where the captions go.
struct TranscribeSheet: View {
    let editor: Editor
    let model: CaptionsModel
    @State private var language = "auto"
    @State private var wordsPerLine = 6
    @State private var preset = ""
    @State private var makeCaptions = true
    @State private var newTrack = false
    @State private var listenAgain = false
    @Environment(\.dismiss) private var dismiss

    private var blocked: Bool { makeCaptions && !newTrack && model.captionTrackLocked }

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    LanguagePicker(codes: model.languages, language: $language)
                    if model.hasTranscript {
                        Toggle("Listen again", isOn: language == "auto" ? $listenAgain : .constant(true))
                            .disabled(language != "auto")
                            .accessibilityIdentifier("transcript.listen_again")
                    }
                } footer: {
                    if model.hasTranscript {
                        Text("Without listening again, your Mac makes new captions from the words that it already heard. A chosen language always listens again.")
                    }
                }
                Section {
                    Toggle("Make captions", isOn: $makeCaptions)
                        .accessibilityIdentifier("transcript.make_captions")
                    if makeCaptions {
                        Stepper("Words per line: \(wordsPerLine)", value: $wordsPerLine, in: 1...model.maxWordsPerLine)
                        Picker("Preset", selection: $preset) {
                            ForEach(model.presets) { Text($0.label).tag($0.id) }
                        }
                        if !model.captions.isEmpty {
                            Toggle("Keep the captions there are", isOn: $newTrack)
                                .accessibilityIdentifier("transcript.new_track")
                        }
                    }
                } footer: {
                    if blocked {
                        Text("The caption track is locked. Unlock it, or keep its captions.")
                    } else if !makeCaptions {
                        Text("Saves only the words. Search and filler removal use them.")
                    } else if !model.captions.isEmpty {
                        Text(newTrack ? "The new captions go on a track of their own." : "This replaces the captions on your first caption track. Undo brings them back.")
                    }
                }
            }
            .navigationTitle("Transcribe")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { dismiss() }
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Start") {
                        model.startTranscribe(editor, words: wordsPerLine, preset: preset, language: language, captions: makeCaptions,
                                              newTrack: newTrack, listenAgain: listenAgain)
                        dismiss()
                    }
                    .disabled(blocked)
                    .accessibilityIdentifier("transcript.transcribe.confirm")
                }
            }
        }
        .onAppear {
            preset = model.defaultPreset
            wordsPerLine = model.defaultWordsPerLine
        }
        .presentationDetents([.medium, .large])
    }
}

/// The file types that subtitles can have, as rows of a menu.
struct SubtitleButtons: View {
    let choose: (String) -> Void

    var body: some View {
        Button("SRT") { choose("srt") }
        Button("WebVTT") { choose("vtt") }
        Button("Plain text") { choose("txt") }
    }
}

/// Subtitles as a file to share, with the length of a line to choose.
struct SubtitleSheet: View {
    let editor: Editor
    let model: CaptionsModel
    let request: SubtitleRequest
    @State private var words: Int
    @State private var file: SubtitleFile?
    @State private var problem: String?
    @Environment(\.dismiss) private var dismiss

    init(editor: Editor, model: CaptionsModel, request: SubtitleRequest) {
        self.editor = editor
        self.model = model
        self.request = request
        _words = State(initialValue: model.defaultWordsPerLine)
    }

    var body: some View {
        NavigationStack {
            ScrollView {
                if let problem {
                    ContentUnavailableView("Couldn't make the file", systemImage: "exclamationmark.triangle", description: Text(problem))
                } else if let file {
                    // Lines are drawn as they scroll in, so a long film opens at once.
                    LazyVStack(alignment: .leading, spacing: 0) {
                        ForEach(Array(file.text.components(separatedBy: "\n").enumerated()), id: \.offset) { _, line in
                            Text(line.isEmpty ? " " : line)
                        }
                    }
                    .font(.system(.caption, design: .monospaced))
                    .padding()
                } else {
                    ProgressView().padding(40)
                }
            }
            .frame(maxWidth: .infinity)
            .background(Theme.page)
            .safeAreaInset(edge: .bottom) {
                Stepper("Words per line: \(words)", value: $words, in: 1...model.maxWordsPerLine)
                    .padding()
                    .background(Theme.surface)
                    .accessibilityIdentifier("transcript.export.words")
            }
            .navigationTitle(file?.name ?? "Subtitles")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Done") { dismiss() }
                }
                ToolbarItem(placement: .primaryAction) {
                    if let file {
                        ShareLink(item: file.url)
                            .accessibilityIdentifier("transcript.export.share")
                    }
                }
            }
        }
        .task(id: words) {
            do {
                let made = try await model.makeSubtitles(editor, request, words: words)
                guard !Task.isCancelled else { return }
                (file, problem) = (made, nil)
            } catch {
                if !Task.isCancelled { problem = error.localizedDescription }
            }
        }
        .presentationDetents([.medium, .large])
    }
}

private struct FlowWords: View {
    let words: [CaptionWordInfo]
    let captionStart: Int64
    let playhead: Int64
    /// What a cut would take.
    var marked: Range<Int64>?
    let onTap: (CaptionWordInfo) -> Void

    var body: some View {
        WordWrapLayout(spacing: 4, lineSpacing: 4) {
            ForEach(Array(words.enumerated()), id: \.offset) { _, word in
                let active = playhead >= captionStart + word.start && playhead < captionStart + word.end
                let goes = marked.map { range in
                    let start = captionStart + word.start, end = captionStart + word.end
                    return start == end
                        ? (start >= range.lowerBound && start < range.upperBound)
                        : (range.lowerBound <= start && end <= range.upperBound)
                } ?? false
                Button {
                    onTap(word)
                } label: {
                    Text(word.text)
                        .font(.body)
                        .strikethrough(goes)
                        .foregroundStyle(goes ? Theme.text : active ? Theme.ink : Theme.text)
                        .padding(.horizontal, active || goes ? 4 : 1)
                        .padding(.vertical, 1)
                        .background(goes ? Theme.error.opacity(0.45) : active ? Theme.accent : .clear, in: .rect(cornerRadius: 4))
                        // Words are short, and a finger is not.
                        .contentShape(.rect.inset(by: -4))
                }
                .buttonStyle(.tap)
                .accessibilityAddTraits(goes ? .isSelected : [])
            }
        }
    }
}

private struct WordWrapLayout: Layout {
    var spacing: CGFloat = 4
    var lineSpacing: CGFloat = 4

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let maxW = proposal.width ?? .infinity
        var x: CGFloat = 0
        var y: CGFloat = 0
        var rowH: CGFloat = 0
        for sub in subviews {
            let size = sub.sizeThatFits(.unspecified)
            if x + size.width > maxW, x > 0 {
                x = 0
                y += rowH + lineSpacing
                rowH = 0
            }
            x += size.width + spacing
            rowH = max(rowH, size.height)
        }
        return CGSize(width: maxW.isFinite ? maxW : x, height: y + rowH)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        var x = bounds.minX
        var y = bounds.minY
        var rowH: CGFloat = 0
        for sub in subviews {
            let size = sub.sizeThatFits(.unspecified)
            if x + size.width > bounds.maxX, x > bounds.minX {
                x = bounds.minX
                y += rowH + lineSpacing
                rowH = 0
            }
            sub.place(at: CGPoint(x: x, y: y), proposal: ProposedViewSize(size))
            x += size.width + spacing
            rowH = max(rowH, size.height)
        }
    }
}
