import SwiftUI

struct AudioGenerateView: View {
    let editor: Editor
    @Bindable var model: AudioModel

    @State private var script = ""
    @State private var engine = "say"
    @State private var selectedVoice = ""
    @State private var voiceCaptions = true
    @State private var speed = 1.0
    @State private var stability = 0.5
    @State private var style = 0.0

    @State private var musicMood = "calm"
    @State private var musicBpm = ""
    @State private var musicVolume = 25.0

    @State private var sfxKind = "whoosh"
    @State private var sfxDuration = ""
    @State private var sfxVolume = 80.0

    var body: some View {
        VStack(spacing: 14) {
            // Generate Voice
            VStack(alignment: .leading, spacing: 10) {
                Text("Generate narration")
                    .font(.subheadline.weight(.semibold))

                if model.elevenLabsReady {
                    Picker("Engine", selection: $engine) {
                        Text("macOS Voice").tag("say")
                        Text("ElevenLabs").tag("elevenlabs")
                    }
                    .pickerStyle(.segmented)
                    .onChange(of: engine) { _, next in
                        selectedVoice = ""
                        model.loadVoices(editor, engine: next)
                    }
                    .accessibilityIdentifier("audio.voice.engine")
                }

                TextField("Narration script", text: $script, axis: .vertical)
                    .lineLimit(3...6)
                    .padding(10)
                    .background(Theme.raised, in: .rect(cornerRadius: 8))
                    .accessibilityIdentifier("audio.voice.script")

                HStack {
                    Text("Voice")
                        .font(.subheadline)
                        .foregroundStyle(Theme.secondary)
                    Spacer()
                    if model.loadingVoices {
                        ProgressView().controlSize(.small)
                    } else if !model.voices.isEmpty {
                        Picker("Voice", selection: $selectedVoice) {
                            Text("Default").tag("")
                            ForEach(model.voices) { voice in
                                Text(voice.language.isEmpty ? voice.name : "\(voice.name) (\(voice.language))")
                                    .tag(voice.id)
                            }
                        }
                        .pickerStyle(.menu)
                    }
                }

                if engine == "elevenlabs" {
                    sliderRow("Speed", String(format: "%.2f×", speed), $speed, 0.7...1.2, 0.05)
                    sliderRow("Stability", String(format: "%.2f", stability), $stability, 0...1, 0.05)
                    sliderRow("Style", String(format: "%.2f", style), $style, 0...1, 0.05)
                }

                Toggle("Add captions", isOn: $voiceCaptions)

                Button {
                    let at = Flicks.seconds(editor.playhead)
                    model.generateVoice(
                        editor,
                        text: script,
                        engine: engine,
                        voice: selectedVoice.isEmpty ? nil : selectedVoice,
                        at: at,
                        captions: voiceCaptions,
                        speed: speed,
                        stability: stability,
                        style: style
                    )
                } label: {
                    PlayheadButtonLabel(prefix: "Generate at ", editor: editor)
                }
                .buttonStyle(.prominent)
                .disabled(script.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                .frame(maxWidth: .infinity, minHeight: 44)
                .accessibilityIdentifier("audio.voice.generate")
            }
            .padding(14)
            .background(Theme.surface, in: .rect(cornerRadius: 12))

            // Generate Music
            VStack(alignment: .leading, spacing: 10) {
                Text("Generate music bed")
                    .font(.subheadline.weight(.semibold))
                Picker("Mood", selection: $musicMood) {
                    ForEach(model.musicMoods, id: \.self) { mood in
                        Text(mood.capitalized).tag(mood)
                    }
                }
                .pickerStyle(.segmented)
                .accessibilityIdentifier("audio.music.mood")

                HStack {
                    Text("Tempo (BPM, optional)")
                        .font(.subheadline)
                        .foregroundStyle(Theme.secondary)
                    Spacer()
                    TextField("Auto", text: $musicBpm)
                        .keyboardType(.decimalPad)
                        .multilineTextAlignment(.trailing)
                        .frame(width: 80)
                        .textFieldStyle(.roundedBorder)
                }
                sliderRow("Volume", "\(Int(musicVolume))%", $musicVolume, 5...100, 5)
                Button("Add music bed") {
                    let from = Flicks.seconds(editor.playhead)
                    let bpm = Double(musicBpm.trimmingCharacters(in: .whitespaces))
                    model.generateMusic(editor, mood: musicMood, from: from, to: nil, bpm: bpm, volume: Int(musicVolume))
                }
                .buttonStyle(.prominent)
                .disabled(model.musicMoods.isEmpty)
                .frame(maxWidth: .infinity, minHeight: 44)
                .accessibilityIdentifier("audio.music.generate")
            }
            .padding(14)
            .background(Theme.surface, in: .rect(cornerRadius: 12))

            // Generate SFX
            VStack(alignment: .leading, spacing: 10) {
                Text("Generate sound effect")
                    .font(.subheadline.weight(.semibold))
                LazyVGrid(columns: [GridItem(.adaptive(minimum: 90), spacing: 8)], spacing: 8) {
                    ForEach(model.sfxKinds, id: \.self) { kind in
                        Button(kind.capitalized) {
                            sfxKind = kind
                        }
                        .buttonStyle(.bordered)
                        .tint(sfxKind == kind ? Theme.accent : nil)
                        .frame(maxWidth: .infinity, minHeight: 44)
                        .accessibilityIdentifier("audio.sfx.\(kind)")
                    }
                }
                HStack {
                    Text("Duration (s, optional)")
                        .font(.subheadline)
                        .foregroundStyle(Theme.secondary)
                    Spacer()
                    TextField("Natural", text: $sfxDuration)
                        .keyboardType(.decimalPad)
                        .multilineTextAlignment(.trailing)
                        .frame(width: 80)
                        .textFieldStyle(.roundedBorder)
                }
                sliderRow("Volume", "\(Int(sfxVolume))%", $sfxVolume, 5...200, 5)
                Button {
                    let at = Flicks.seconds(editor.playhead)
                    let dur = Double(sfxDuration.trimmingCharacters(in: .whitespaces))
                    model.generateSFX(editor, kind: sfxKind, at: at, duration: dur, volume: Int(sfxVolume))
                } label: {
                    PlayheadButtonLabel(prefix: "Add \(sfxKind) at ", editor: editor)
                }
                .buttonStyle(.prominent)
                .disabled(model.sfxKinds.isEmpty)
                .frame(maxWidth: .infinity, minHeight: 44)
                .accessibilityIdentifier("audio.sfx.generate")
            }
            .padding(14)
            .background(Theme.surface, in: .rect(cornerRadius: 12))
        }
        .onAppear {
            if let first = model.musicMoods.first, !model.musicMoods.contains(musicMood) { musicMood = first }
            if let first = model.sfxKinds.first, !model.sfxKinds.contains(sfxKind) { sfxKind = first }
            if model.voices.isEmpty { model.loadVoices(editor, engine: engine) }
        }
    }

    private func sliderRow(_ label: String, _ valueText: String, _ value: Binding<Double>, _ range: ClosedRange<Double>, _ step: Double) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            HStack {
                Text(label).font(.caption).foregroundStyle(Theme.secondary)
                Spacer()
                Text(valueText).font(.caption.monospacedDigit())
            }
            Slider(value: value, in: range, step: step)
                .frame(minHeight: 36)
        }
    }
}

private struct PlayheadButtonLabel: View {
    let prefix: String
    let editor: Editor

    var body: some View {
        Text("\(prefix)\(timecode(editor.player.frame, fps: editor.doc.canvas.fps))")
    }
}
