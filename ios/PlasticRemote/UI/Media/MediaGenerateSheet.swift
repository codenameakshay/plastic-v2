import PhotosUI
import SwiftUI

struct MediaGenerateSheet: View {
    enum Mode: String, Identifiable, CaseIterable {
        case image, voice, music, sfx
        var id: String { rawValue }
        var label: String {
            switch self {
            case .image: "Image"
            case .voice: "Voice"
            case .music: "Music"
            case .sfx: "SFX"
            }
        }
    }

    let editor: Editor
    let capabilities: MediaCapabilities
    let initialMode: Mode
    /// An image request that failed and is changed here.
    let request: JSON?

    @Environment(\.dismiss) private var dismiss
    @State private var mode: Mode
    // Image
    @State private var prompt = ""
    @State private var aspect = "Project"
    @State private var imageDuration: Int64 = 5
    @State private var referenceMediaID = ""
    /// Where the result goes. An image that is tried again keeps its place.
    @State private var start: Double
    @State private var references: [MediaEntry] = []
    @State private var showPhotos = false
    @State private var pickedPhoto: PhotosPickerItem?
    @State private var uploading: String?
    // Voice
    @State private var script = ""
    @State private var engine = "say"
    @State private var voice = ""
    @State private var voices: [JSON] = []
    @State private var voiceSearch = ""
    @State private var voiceLanguage = ""
    @State private var voiceHint: String?
    @State private var showVoices = false
    @State private var captions = false
    @State private var speed = 1.0
    @State private var stability = 0.5
    @State private var style = 0.0
    // Music
    @State private var mood = "calm"
    @State private var bpm = 110.0
    @State private var musicVolume = 25.0
    @State private var musicLength = 15.0
    // SFX
    @State private var sfxKind = "whoosh"
    @State private var sfxVolume = 80.0

    @State private var busy = false
    @State private var error: String?

    init(editor: Editor, capabilities: MediaCapabilities, initialMode: Mode, request: JSON? = nil) {
        self.editor = editor
        self.capabilities = capabilities
        self.initialMode = initialMode
        self.request = request
        _mode = State(initialValue: initialMode)
        _start = State(initialValue: request?["start"].double ?? Flicks.seconds(editor.playhead))
        _prompt = State(initialValue: request?["prompt"].string ?? "")
        _aspect = State(initialValue: request?["aspect"].string ?? "Project")
        _imageDuration = State(initialValue: request?["duration"].int ?? 5)
        _referenceMediaID = State(initialValue: request?["reference_media"].string ?? "")
    }

    private var availableModes: [Mode] {
        var list: [Mode] = []
        if capabilities.generateImage { list.append(.image) }
        if capabilities.generateVoiceSay || capabilities.generateVoiceElevenlabs { list.append(.voice) }
        if capabilities.generateMusic { list.append(.music) }
        if capabilities.generateSfx { list.append(.sfx) }
        return list
    }

    var body: some View {
        NavigationStack {
            Form {
                if availableModes.count > 1 {
                    Section {
                        Picker("Generate", selection: $mode) {
                            ForEach(availableModes) { m in Text(m.label).tag(m) }
                        }
                        .pickerStyle(.segmented)
                    }
                    .listRowBackground(Color.clear)
                }

                switch mode {
                case .image: imageFields
                case .voice: voiceFields
                case .music: musicFields
                case .sfx: sfxFields
                }

                Section {
                    LabeledContent("Starts at", value: timecode(Int64((start * Double(editor.doc.canvas.fps)).rounded()), fps: editor.doc.canvas.fps))
                    Button("Use the playhead") { start = Flicks.seconds(editor.playhead) }.frame(minHeight: 44)
                }
                .listRowBackground(Theme.surface)

                if let error {
                    Section {
                        Text(error).font(.footnote).foregroundStyle(Theme.error)
                    }
                    .listRowBackground(Theme.surface)
                }
            }
            .scrollContentBackground(.hidden)
            .background(Theme.page)
            .navigationTitle("Generate")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } }
                ToolbarItem(placement: .confirmationAction) {
                    Button(busy ? "Starting…" : "Create") { Task { await create() } }
                        .disabled(busy || !canSubmit)
                        .accessibilityIdentifier("generate.submit")
                }
            }
            .onAppear {
                if let first = capabilities.imageAspects.first, !capabilities.imageAspects.contains(aspect) {
                    aspect = first
                }
                if let first = capabilities.imageDurations.first, !capabilities.imageDurations.contains(imageDuration) {
                    imageDuration = capabilities.imageDurations.contains(5) ? 5 : first
                }
                if let first = capabilities.sfxKinds.first, !capabilities.sfxKinds.contains(sfxKind) {
                    sfxKind = first
                }
                if let first = capabilities.musicMoods.first, !capabilities.musicMoods.contains(mood) {
                    mood = first
                }
                if !availableModes.contains(mode), let first = availableModes.first {
                    mode = first
                }
            }
            .task(id: "\(mode.rawValue)|\(engine)") {
                if mode == .voice, !showVoices { await loadVoices() }
                if mode == .image { await loadReferences() }
            }
            .photosPicker(isPresented: $showPhotos, selection: $pickedPhoto, matching: .images, preferredItemEncoding: .current)
            .onChange(of: pickedPhoto) { _, photo in
                guard let photo else { return }
                pickedPhoto = nil
                Task { uploading = await Uploads.shared.enqueue(photos: [photo], projectID: editor.id).first }
            }
            .onChange(of: Uploads.shared.lastFinished?.seq) { _, _ in
                guard let result = Uploads.shared.lastFinished?.result, let uploading, result["id"].string == uploading else { return }
                self.uploading = nil
                Task {
                    await loadReferences()
                    referenceMediaID = result["media_id"].string ?? ""
                }
            }
            .onChange(of: Uploads.shared.items) { _, items in
                guard let uploading else { return }
                let item = items.first { $0.id == uploading }
                if item == nil || item?.state == .failed {
                    self.uploading = nil
                    if let message = item?.error { error = message }
                }
            }
            .navigationDestination(isPresented: $showVoices) {
                VoiceList(editor: editor, engine: engine, voices: voices, hint: voiceHint, search: $voiceSearch, language: $voiceLanguage, chosen: $voice) {
                    await loadVoices()
                }
            }
        }
    }

    @ViewBuilder private var imageFields: some View {
        Section("Prompt") {
            TextEditor(text: $prompt)
                .frame(minHeight: 110)
                .accessibilityIdentifier("generate.imagePrompt")
        }
        .listRowBackground(Theme.surface)

        Section("Settings") {
            if !capabilities.imageAspects.isEmpty {
                Picker("Frame shape", selection: $aspect) {
                    ForEach(capabilities.imageAspects, id: \.self) { Text($0).tag($0) }
                }
            }
            if !capabilities.imageDurations.isEmpty {
                Picker("Duration", selection: $imageDuration) {
                    ForEach(capabilities.imageDurations, id: \.self) { Text("\($0) s").tag($0) }
                }
                .pickerStyle(.segmented)
            }
            if !references.isEmpty {
                Picker("Reference image", selection: $referenceMediaID) {
                    Text("None").tag("")
                    ForEach(references) { item in Text(item.name).tag(item.id) }
                }
                .accessibilityIdentifier("generate.reference")
            }
            if let item = Uploads.shared.items.first(where: { $0.id == uploading }) {
                LabeledContent("Reference photo", value: item.statusText)
            } else {
                Button("Use a photo as reference", systemImage: "photo.badge.plus") { showPhotos = true }
                    .frame(minHeight: 44)
                    .accessibilityIdentifier("generate.referencePhoto")
            }
        }
        .listRowBackground(Theme.surface)
    }

    @ViewBuilder private var voiceFields: some View {
        Section("Script") {
            TextEditor(text: $script)
                .frame(minHeight: 110)
                .accessibilityIdentifier("generate.voiceScript")
        }
        .listRowBackground(Theme.surface)

        Section("Voice") {
            if capabilities.generateVoiceElevenlabs {
                Picker("Engine", selection: $engine) {
                    Text("System").tag("say")
                    Text("ElevenLabs").tag("elevenlabs")
                }
                .pickerStyle(.segmented)
                .onChange(of: engine) { (voice, voiceSearch, voiceLanguage) = ("", "", "") }
            }
            Button { showVoices = true } label: {
                LabeledContent("Voice", value: voice.isEmpty ? "Default" : voices.first { Voice.id($0) == voice }?["name"].string ?? voice)
            }
            .frame(minHeight: 44)
            .accessibilityHint("Lists voices that you can hear first")
            .accessibilityIdentifier("generate.voice")
            Toggle("Add captions", isOn: $captions)
            if engine == "elevenlabs" {
                LabeledContent("Speed", value: String(format: "%.2f×", speed))
                Slider(value: $speed, in: 0.7...1.2)
                LabeledContent("Stability", value: String(format: "%.0f%%", stability * 100))
                Slider(value: $stability, in: 0...1)
                LabeledContent("Style", value: String(format: "%.0f%%", style * 100))
                Slider(value: $style, in: 0...1)
            }
        }
        .listRowBackground(Theme.surface)
    }

    @ViewBuilder private var musicFields: some View {
        Section("Music bed") {
            Picker("Mood", selection: $mood) {
                ForEach(capabilities.musicMoods, id: \.self) { Text($0.capitalized).tag($0) }
            }
            .pickerStyle(.segmented)
            LabeledContent("Length", value: "\(Int(musicLength)) s")
            Slider(value: $musicLength, in: 5...120, step: 5)
            LabeledContent("Tempo", value: "\(Int(bpm)) BPM")
            Slider(value: $bpm, in: 60...180, step: 2)
            LabeledContent("Volume", value: "\(Int(musicVolume))%")
            Slider(value: $musicVolume, in: 5...100, step: 5)
        }
        .listRowBackground(Theme.surface)
    }

    @ViewBuilder private var sfxFields: some View {
        Section("Sound effect") {
            Picker("Kind", selection: $sfxKind) {
                ForEach(capabilities.sfxKinds, id: \.self) { Text($0.capitalized).tag($0) }
            }
            LabeledContent("Volume", value: "\(Int(sfxVolume))%")
            Slider(value: $sfxVolume, in: 10...150, step: 5)
        }
        .listRowBackground(Theme.surface)
    }

    private var canSubmit: Bool {
        switch mode {
        case .image: !prompt.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty && uploading == nil
        case .voice: !script.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
        case .music: !capabilities.musicMoods.isEmpty
        case .sfx: !capabilities.sfxKinds.isEmpty
        }
    }

    private func loadVoices() async {
        do {
            let reply = try await editor.link.ask("media.voices", ["engine": .string(engine), "search": .string(voiceSearch), "language": .string(voiceLanguage)])
            guard !Task.isCancelled else { return }
            voices = reply["voices"].array ?? []
            voiceHint = engine == "say" ? reply["hint"].string : nil
            error = nil
        } catch {
            if !Task.isCancelled { self.error = error.localizedDescription }
        }
    }

    private func loadReferences() async {
        // Every image of the project, whatever the Media panel shows now.
        guard let reply = try? await editor.ask("media.list", ["filter": "graphics"]) else { return }
        references = (reply["media"].array ?? []).map(MediaEntry.init).filter { $0.isImage && $0.exists }
        if !referenceMediaID.isEmpty, !references.contains(where: { $0.id == referenceMediaID }) { referenceMediaID = "" }
    }

    private func create() async {
        busy = true
        error = nil
        let at = start
        do {
            switch mode {
            case .image:
                var params: JSON = [
                    "project": .string(editor.id),
                    "prompt": .string(prompt.trimmingCharacters(in: .whitespacesAndNewlines)),
                    "start": .number(at),
                    "duration": .int(imageDuration),
                    "aspect": .string(aspect),
                ]
                if !referenceMediaID.isEmpty { params["reference_media"] = .string(referenceMediaID) }
                let job = try await editor.jobs.start("media.generate_image", params)
                MediaWork.shared.remember(params, for: job.id)
            case .voice:
                var params: JSON = [
                    "project": .string(editor.id),
                    "text": .string(script.trimmingCharacters(in: .whitespacesAndNewlines)),
                    "at": .number(at),
                    "engine": .string(engine),
                    "captions": .bool(captions),
                ]
                if !voice.isEmpty { params["voice"] = .string(voice) }
                if engine == "elevenlabs" {
                    params["speed"] = .number(speed)
                    params["stability"] = .number(stability)
                    params["style"] = .number(style)
                }
                _ = try await editor.jobs.start("media.generate_voice", params)
            case .music:
                _ = try await editor.jobs.start("media.generate_music", [
                    "project": .string(editor.id),
                    "mood": .string(mood),
                    "from": .number(at),
                    "to": .number(at + musicLength),
                    "bpm": .number(bpm),
                    "volume": .int(Int64(musicVolume)),
                ])
            case .sfx:
                _ = try await editor.jobs.start("media.generate_sfx", [
                    "project": .string(editor.id),
                    "kind": .string(sfxKind),
                    "at": .number(at),
                    "volume": .int(Int64(sfxVolume)),
                ])
            }
            dismiss()
        } catch {
            self.error = error.localizedDescription
            busy = false
        }
    }
}

private enum Voice {
    /// What the Mac's voice command takes: an ID for ElevenLabs, a name for this Mac's own voices.
    static func id(_ voice: JSON) -> String { voice["voice_id"].string ?? voice["name"].string ?? "" }
    static func language(_ voice: JSON) -> String { voice["language"].string ?? voice[path: ["labels", "language"]].string ?? "" }
}

/// Voices to hear and choose from.
private struct VoiceList: View {
    let editor: Editor
    let engine: String
    let voices: [JSON]
    let hint: String?
    @Binding var search: String
    @Binding var language: String
    @Binding var chosen: String
    let load: () async -> Void
    @State private var samples = SamplePlayer()
    @State private var saver = MediaSaver()
    /// The voice whose sample is on its way from the Mac.
    @State private var fetching: String?
    /// Languages seen so far, so choosing one does not empty the list of the others.
    @State private var languages: Set<String> = []
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        List {
            if let problem = samples.problem { Text(problem).font(.footnote).foregroundStyle(Theme.error).listRowBackground(Theme.surface) }
            row(name: "Default", detail: "", id: "", sample: nil)
            ForEach(voices, id: \.self) { voice in
                let id = Voice.id(voice)
                row(name: voice["name"].string ?? id,
                    detail: [Voice.language(voice), voice["quality"].string ?? "", voice["description"].string ?? ""].filter { !$0.isEmpty }.joined(separator: " · "),
                    id: id, sample: { play(id, voice) })
            }
            if let hint { Text(hint).font(.footnote).foregroundStyle(Theme.tertiary).listRowBackground(Color.clear) }
        }
        .scrollContentBackground(.hidden)
        .background(Theme.page)
        .navigationTitle("Voice")
        .searchable(text: $search, prompt: "Search voices")
        .toolbar {
            ToolbarItem(placement: .primaryAction) {
                Picker("Language", selection: $language) {
                    Text("All languages").tag("")
                    ForEach(languages.sorted(), id: \.self) { code in
                        Text(Locale.current.localizedString(forIdentifier: code) ?? code).tag(code)
                    }
                }
                .accessibilityIdentifier("voice.language")
            }
        }
        .task(id: "\(search)|\(language)") {
            try? await Task.sleep(for: .milliseconds(300))
            if !Task.isCancelled { await load() }
        }
        .onChange(of: voices, initial: true) { languages.formUnion(voices.map(Voice.language).filter { !$0.isEmpty }) }
        .onChange(of: saver.state) { _, state in
            guard let id = fetching else { return }
            if case .ready(let file) = state { fetching = nil; samples.toggle(id, file) }
            if case .failed(let message) = state {
                fetching = nil
                editor.notice = Editor.Notice(text: message, isError: true)
            }
        }
        .onDisappear {
            samples.stop()
            saver.cancel()
        }
    }

    private func row(name: String, detail: String, id: String, sample: (() -> Void)?) -> some View {
        HStack(spacing: 12) {
            if let sample {
                Button(samples.playing == id ? "Stop" : "Hear \(name)", systemImage: samples.playing == id ? "stop.circle.fill" : "play.circle.fill", action: sample)
                    .labelStyle(.iconOnly).font(.title2).frame(width: 44, height: 44)
                    .opacity(fetching == id ? 0.4 : 1)
                    .accessibilityIdentifier("voice.play")
            }
            Button {
                chosen = id
                dismiss()
            } label: {
                HStack {
                    VStack(alignment: .leading, spacing: 2) {
                        Text(name).foregroundStyle(Theme.text)
                        if !detail.isEmpty { Text(detail).font(.caption).foregroundStyle(Theme.tertiary).lineLimit(1) }
                    }
                    Spacer()
                    if chosen == id { Image(systemName: "checkmark").foregroundStyle(Theme.accent) }
                }
                .frame(minHeight: 44)
                .contentShape(.rect)
            }
            .accessibilityAddTraits(chosen == id ? .isSelected : [])
        }
        .buttonStyle(.borderless)
        .listRowBackground(Theme.surface)
    }

    private func play(_ id: String, _ voice: JSON) {
        editor.player.pause()
        if samples.playing == id { samples.stop(); return }
        if let url = voice["preview_url"].string.flatMap(URL.init(string:)) { samples.toggle(id, url); return }
        samples.stop()
        fetching = id
        let name = id.addingPercentEncoding(withAllowedCharacters: .alphanumerics) ?? id
        saver.start(editor.link.web, path: "/v1/voices/\(name)/sample", name: "voice.m4a")
    }
}
