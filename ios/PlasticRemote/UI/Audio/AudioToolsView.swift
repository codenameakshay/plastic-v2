import SwiftUI

struct AudioToolsView: View {
    let editor: Editor
    @Bindable var model: AudioModel
    @Binding var page: AudioPage?

    @State private var repairPart = false
    @State private var compressReplace = true
    @State private var duckTrackID = ""
    @State private var beatsMediaID = ""
    @State private var beatsClipOnly = false
    @State private var beatsMarkers = true
    @State private var beatsPulse = false

    private var selectedIDs: [String] { Array(editor.selection).sorted() }
    private var primaryItem: Item? { editor.lead.flatMap(editor.doc.item) }
    private var primaryHasSound: Bool { primaryItem?.hasAudio == true }
    private var running: Bool { model.activeJob(editor)?.isRunning == true }
    /// Silence is searched in the selected clips only, so a list for other clips would lead astray.
    private var silenceKey: String { selectedIDs.joined(separator: ",") + editor.doc.revision }
    /// Tracks that can hold music, the likeliest first.
    private var musicTracks: [Track] {
        let sounds = editor.doc.tracks.filter { $0.items.contains(where: \.hasAudio) }
        return sounds.filter { $0.kind == "audio" && $0.name.localizedCaseInsensitiveContains("music") }
            + sounds.filter { $0.kind == "audio" && !$0.name.localizedCaseInsensitiveContains("music") } + sounds.filter { $0.kind != "audio" }
    }
    private var audioTracks: [Track] {
        editor.doc.tracks.filter { $0.kind == "audio" || $0.kind == "video" }
    }

    var body: some View {
        VStack(spacing: 14) {
            VoiceRecorderCard(editor: editor)

            // Selected clip actions
            VStack(alignment: .leading, spacing: 10) {
                HStack {
                    Text("Selected clip")
                        .font(.subheadline.weight(.semibold))
                    Spacer()
                    if let item = primaryItem {
                        Text(item.title)
                            .font(.caption)
                            .foregroundStyle(Theme.tertiary)
                            .lineLimit(1)
                    }
                }

                if primaryHasSound, let item = primaryItem {
                    ClipVolumeRow(editor: editor, model: model, item: item)

                    HStack(spacing: 8) {
                        Button {
                            model.muteClips(editor, items: selectedIDs)
                        } label: {
                            Label("Mute / Unmute", systemImage: "speaker.slash")
                                .frame(maxWidth: .infinity, minHeight: 44)
                        }
                        .buttonStyle(.quiet)
                        .accessibilityIdentifier("audio.mute_clips")

                        if item.kind == .video {
                            Button {
                                model.detachAudio(editor, items: selectedIDs)
                            } label: {
                                Label("Detach", systemImage: "rectangle.split.2x1")
                                    .frame(maxWidth: .infinity, minHeight: 44)
                            }
                            .buttonStyle(.quiet)
                            .accessibilityIdentifier("audio.detach")
                        }
                    }

                    Button {
                        page = .adjust
                    } label: {
                        Label("Volume, EQ & effects", systemImage: "slider.horizontal.3")
                            .frame(maxWidth: .infinity, minHeight: 44)
                    }
                    .buttonStyle(.quiet)
                    .accessibilityIdentifier("audio.open_inspector")

                    Button {
                        editor.choose(item.id)
                        page = .automation
                    } label: {
                        Label("Volume over time", systemImage: "diamond")
                            .frame(maxWidth: .infinity, minHeight: 44)
                    }
                    .buttonStyle(.quiet)
                    .accessibilityIdentifier("audio.open_automation")

                    Divider().overlay(Theme.raised)
                    Text("Repair this clip")
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(Theme.secondary)

                    Button {
                        model.runClipJob(editor, method: "sound.clean_voice", itemID: item.id)
                    } label: {
                        Label("Clean voice", systemImage: "sparkles")
                            .frame(maxWidth: .infinity, minHeight: 44)
                    }
                    .buttonStyle(.prominent)
                    .disabled(running)
                    .accessibilityIdentifier("audio.clean_voice")

                    if model.separationReady {
                        HStack(spacing: 8) {
                            Button("Remove music") {
                                model.runClipJob(editor, method: "sound.remove_music", itemID: item.id)
                            }
                            .buttonStyle(.quiet)
                            .frame(maxWidth: .infinity, minHeight: 44)
                            .accessibilityIdentifier("audio.remove_music")

                            Button("Split vocals") {
                                model.runClipJob(editor, method: "sound.split_vocals", itemID: item.id)
                            }
                            .buttonStyle(.quiet)
                            .frame(maxWidth: .infinity, minHeight: 44)
                            .accessibilityIdentifier("audio.split_vocals")
                        }
                        .disabled(running)
                    } else {
                        VStack(alignment: .leading, spacing: 6) {
                            Text("Voice separation isn't installed on your Mac yet (about 2.2 GB).")
                                .font(.caption)
                                .foregroundStyle(Theme.secondary)
                            Button("Install voice separation") {
                                model.installSeparation(editor)
                            }
                            .buttonStyle(.quiet)
                            .frame(maxWidth: .infinity, minHeight: 44)
                            .disabled(running)
                            .accessibilityIdentifier("audio.install_separation")
                        }
                    }

                    repairs(item)

                    Divider().overlay(Theme.raised)
                    LimitSlider(limits: $model.limits, name: "ceiling")
                    Toggle("Use it in every clip of this recording", isOn: $compressReplace)
                        .font(.subheadline)
                    Button {
                        model.compressVoice(editor, itemID: item.id, replace: compressReplace)
                    } label: {
                        Text("Compress voice").frame(maxWidth: .infinity, minHeight: 44)
                    }
                    .buttonStyle(.quiet)
                    .disabled(running)
                    .accessibilityIdentifier("audio.compress")

                    Divider().overlay(Theme.raised)
                    Text("Remove silences")
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(Theme.secondary)
                    LimitSlider(limits: $model.limits, name: "silence_db")
                    LimitSlider(limits: $model.limits, name: "clip_min_silence")
                    LimitSlider(limits: $model.limits, name: "clip_pad_ms")
                    HStack(spacing: 8) {
                        Button { model.removeSilences(editor, items: selectedIDs, preview: true) } label: {
                            Text("Preview").frame(maxWidth: .infinity, minHeight: 44)
                        }
                        .buttonStyle(.quiet)
                        .accessibilityIdentifier("audio.silences.preview")
                        Button { model.removeSilences(editor, items: selectedIDs, preview: false) } label: {
                            Text("Remove").frame(maxWidth: .infinity, minHeight: 44)
                        }
                        .buttonStyle(.prominent)
                        .accessibilityIdentifier("audio.silences.apply")
                    }
                    .disabled(running)
                    if let found = model.silences {
                        Text(String(format: "Found %d silences, %.1f s in all.", Int(found["count"].int ?? 0), found["removed_seconds"].double ?? 0))
                            .font(.caption)
                            .foregroundStyle(Theme.accent)
                            .accessibilityIdentifier("audio.silences.result")
                        CutList(editor: editor, cuts: found["cuts"].array ?? [], tappable: found["applied"].bool != true)
                    }
                } else {
                    Text("Select a clip with sound on the timeline to clean, detach or adjust it.")
                        .font(.caption)
                        .foregroundStyle(Theme.secondary)
                }
            }
            .padding(14)
            .background(Theme.surface, in: .rect(cornerRadius: 12))

            if model.sources.count > 1 {
                MicrophoneSyncCard(editor: editor, model: model)
            }

            // Track mixer (mute, solo & volume)
            if !audioTracks.isEmpty {
                VStack(alignment: .leading, spacing: 10) {
                    Text("Tracks")
                        .font(.subheadline.weight(.semibold))
                    ForEach(Array(audioTracks.enumerated()), id: \.element.id) { index, track in
                        if index > 0 { Divider().overlay(Theme.raised) }
                        TrackMixerRow(editor: editor, model: model, track: track)
                    }
                }
                .padding(14)
                .background(Theme.surface, in: .rect(cornerRadius: 12))
            }

            // Loudness & normalize
            VStack(alignment: .leading, spacing: 10) {
                Text("Loudness & normalize")
                    .font(.subheadline.weight(.semibold))
                LimitSlider(limits: $model.limits, name: "target")
                LimitSlider(limits: $model.limits, name: "ceiling")
                HStack(spacing: 8) {
                    Menu {
                        Button("Whole mix") { model.measureLoudness(editor) }
                        if let range = editor.player.range {
                            Button("Between In and Out") { model.measureLoudness(editor, frames: range) }
                        }
                        if primaryHasSound, let item = primaryItem {
                            Button("Recording of the selected clip") { model.measureLoudness(editor, itemID: item.id) }
                        }
                    } label: {
                        Text("Measure").frame(maxWidth: .infinity, minHeight: 44)
                    }
                    .buttonStyle(.quiet)
                    .accessibilityIdentifier("audio.loudness.measure")
                    Button { model.normalizeMix(editor) } label: {
                        Text("Normalize").frame(maxWidth: .infinity, minHeight: 44)
                    }
                    .buttonStyle(.prominent)
                    .accessibilityIdentifier("audio.loudness.normalize")
                }
                .disabled(running)
                if let res = model.loudnessResult {
                    loudnessReadout(res)
                }
            }
            .padding(14)
            .background(Theme.surface, in: .rect(cornerRadius: 12))

            // Duck music track
            if !musicTracks.isEmpty {
                VStack(alignment: .leading, spacing: 10) {
                    Text("Quieter music under speech")
                        .font(.subheadline.weight(.semibold))
                    Picker("Music track", selection: $duckTrackID) {
                        ForEach(musicTracks) { track in
                            Text(track.name).tag(track.id)
                        }
                    }
                    .pickerStyle(.menu)
                    LimitSlider(limits: $model.limits, name: "duck_amount")
                    DisclosureGroup("Fine-tune") {
                        LimitSlider(limits: $model.limits, name: "duck_threshold")
                        LimitSlider(limits: $model.limits, name: "duck_attack")
                        LimitSlider(limits: $model.limits, name: "duck_release")
                    }
                    .font(.subheadline)
                    HStack(spacing: 8) {
                        Button { model.duckTrack(editor, trackID: duckTrackID, off: false) } label: {
                            Text("Make it quieter").frame(maxWidth: .infinity, minHeight: 44)
                        }
                        .buttonStyle(.prominent)
                        .accessibilityIdentifier("audio.duck.apply")
                        Button { model.duckTrack(editor, trackID: duckTrackID, off: true) } label: {
                            Text("Remove").frame(minHeight: 44)
                        }
                        .buttonStyle(.quiet)
                        .accessibilityIdentifier("audio.duck.off")
                    }
                    .disabled(duckTrackID.isEmpty || running)
                }
                .padding(14)
                .background(Theme.surface, in: .rect(cornerRadius: 12))
            }

            // Beats & markers
            if !model.sources.isEmpty {
                VStack(alignment: .leading, spacing: 10) {
                    Text("Beats & markers")
                        .font(.subheadline.weight(.semibold))
                    Picker("Audio source", selection: $beatsMediaID) {
                        ForEach(model.sources) { Text($0.name).tag($0.id) }
                    }
                    .pickerStyle(.menu)
                    .disabled(beatsClipOnly && primaryHasSound)
                    Toggle("Only the part in the selected clip", isOn: $beatsClipOnly)
                        .disabled(!primaryHasSound)
                        .accessibilityIdentifier("audio.beats.clip_only")
                    LimitSlider(limits: $model.limits, name: "beat_every")
                    Toggle("Add timeline markers", isOn: $beatsMarkers)
                    Toggle("Pulse selected clip", isOn: $beatsPulse)
                        .disabled(primaryItem == nil)
                    if beatsPulse, primaryItem != nil {
                        LimitSlider(limits: $model.limits, name: "pulse")
                    }
                    Button {
                        model.detectBeats(editor, mediaID: beatsMediaID, itemID: beatsClipOnly && primaryHasSound ? primaryItem?.id : nil,
                                          markers: beatsMarkers, pulseItem: beatsPulse ? primaryItem?.id : nil)
                    } label: {
                        Text("Detect beats").frame(maxWidth: .infinity, minHeight: 44)
                    }
                    .buttonStyle(.prominent)
                    .disabled(beatsMediaID.isEmpty || running)
                    .accessibilityIdentifier("audio.beats.detect")

                    if let beats = model.beatsResult {
                        let bpm = beats["bpm"].double ?? 0
                        let count = beats["beats"].array?.count ?? Int(beats["count"].int ?? 0)
                        Text(String(format: "%.1f BPM · %d beats", bpm, count))
                            .font(.caption.monospacedDigit())
                            .foregroundStyle(Theme.accent)
                    }
                }
                .padding(14)
                .background(Theme.surface, in: .rect(cornerRadius: 12))
            }
        }
        .onChange(of: musicTracks.map(\.id), initial: true) { _, ids in
            if !ids.contains(duckTrackID) { duckTrackID = ids.first ?? "" }
        }
        .onChange(of: model.sources, initial: true) { _, sources in
            if !sources.contains(where: { $0.id == beatsMediaID }) { beatsMediaID = sources.first?.id ?? "" }
        }
        .onChange(of: silenceKey) { _, _ in model.silences = nil }
    }

    /// Repairs that go to the recording itself, and so to every clip of it.
    private func repairs(_ item: Item) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("Repair the whole recording")
                .font(.caption.weight(.semibold))
                .foregroundStyle(Theme.secondary)
            ForEach(model.repairs) { repair in
                Button {
                    model.repair(editor, repair, itemID: item.id, part: repairPart)
                } label: {
                    Text(repair.label).frame(maxWidth: .infinity, minHeight: 44)
                }
                .buttonStyle(.quiet)
                .disabled(running || (repair.needsSeparation && !model.separationReady) || (repairPart && !repair.part))
                .accessibilityIdentifier("audio.repair.\(repair.id)")
            }
            Toggle("Only the part in this clip", isOn: $repairPart)
                .font(.subheadline)
                .accessibilityIdentifier("audio.repair.part")
            Text(repairPart ? "Makes a new file of that part in Media. Your clips stay as they are."
                 : "Changes every clip that uses this recording. Remove echo puts the result on a track of its own.")
                .font(.caption)
                .foregroundStyle(Theme.tertiary)
        }
    }

    @ViewBuilder
    private func loudnessReadout(_ res: JSON) -> some View {
        let info = res["after"].isNull ? res : res["after"]
        if let message = res["message"].string { Text(message).font(.caption).foregroundStyle(Theme.secondary) }
        let lufs = info["integrated_lufs"].double
        let tp = info["true_peak_dbtp"].double
        let lra = info["range_lu"].double
        HStack(spacing: 12) {
            if let lufs { Text(String(format: "%.1f LUFS", lufs)).font(.caption.monospacedDigit()) }
            if let tp { Text(String(format: "%.1f dBTP", tp)).font(.caption.monospacedDigit()) }
            if let lra { Text(String(format: "LRA %.1f", lra)).font(.caption.monospacedDigit()) }
        }
        .foregroundStyle(Theme.accent)
    }
}

private struct ClipVolumeRow: View {
    let editor: Editor
    let model: AudioModel
    let item: Item

    @State private var value = 100.0
    @State private var editing = false

    private var locked: Bool { editor.doc.track(of: item.id)?.locked == true }

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            HStack {
                Text("Volume")
                    .font(.caption)
                    .foregroundStyle(Theme.secondary)
                Spacer()
                Text("\(Int(value.rounded()))%")
                    .font(.caption.monospacedDigit())
                    .foregroundStyle(Theme.text)
            }
            .accessibilityHidden(true)

            Slider(value: $value, in: 0...max(1, model.maxVolume), step: 1) { isEditing in
                editing = isEditing
                if !isEditing {
                    editor.player.endDraft()
                    model.applyClipVolume(editor, item: item, volume: value)
                }
            }
            .frame(minHeight: 44)
            .disabled(locked || !item.volumeKeyframes.isEmpty)
            .accessibilityLabel("Clip volume")
            .accessibilityValue("\(Int(value.rounded())) percent")
            .accessibilityIdentifier("audio.clip.volume")
            .onChange(of: value) { _, next in
                guard editing else { return }
                editor.player.draft([AudioModel.clipVolumeOp(item: item, volume: next, maxVolume: model.maxVolume)])
            }
            .onChange(of: item.volume, initial: true) { _, next in
                if !editing { value = next }
            }

            if !item.volumeKeyframes.isEmpty {
                Text("Volume keys control this clip over time.")
                    .font(.caption)
                    .foregroundStyle(Theme.tertiary)
            }
        }
    }
}

private struct TrackMixerRow: View {
    let editor: Editor
    let model: AudioModel
    let track: Track

    @State private var value = 100.0
    @State private var editing = false
    @State private var snapshot: [AudioModel.VolumeSnapshot] = []
    @State private var startBase = 100.0

    private var state: AudioModel.TrackVolumeState { AudioModel.trackVolumeState(of: track) }
    private var hasSound: Bool { !state.snapshot.isEmpty || state.keyedCount > 0 }

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack(spacing: 8) {
                Image(systemName: track.kind == "audio" ? "waveform" : "film")
                    .foregroundStyle(Theme.tertiary)
                Text(track.name)
                    .font(.subheadline)
                    .lineLimit(1)
                Spacer()
                Button(track.muted ? "Muted" : "Mute") {
                    model.setTrackMuted(editor, trackID: track.id, muted: !track.muted)
                }
                .buttonStyle(.quiet)
                .tint(track.muted ? Theme.error : nil)
                .frame(minHeight: 44)
                .accessibilityIdentifier("audio.track.mute.\(track.id)")

                Button("Solo") {
                    model.setTrackSolo(editor, trackID: track.id, solo: !track.solo)
                }
                .buttonStyle(.quiet)
                .tint(track.solo ? Theme.warning : nil)
                .frame(minHeight: 44)
                .accessibilityIdentifier("audio.track.solo.\(track.id)")
            }

            if hasSound {
                HStack(spacing: 10) {
                    Slider(value: $value, in: 0...max(1, model.maxVolume), step: 1) { isEditing in
                        editing = isEditing
                        if isEditing {
                            let now = state
                            snapshot = now.snapshot
                            startBase = now.current
                        } else {
                            editor.player.endDraft()
                            model.applyTrackVolume(editor, snapshot: snapshot, base: startBase, target: value)
                        }
                    }
                    .frame(minHeight: 44)
                    .disabled(track.locked || state.snapshot.isEmpty)
                    .accessibilityLabel("\(track.name) volume")
                    .accessibilityValue("\(Int(value.rounded())) percent")
                    .accessibilityIdentifier("audio.track.volume.\(track.id)")
                    .onChange(of: value) { _, next in
                        guard editing, !snapshot.isEmpty else { return }
                        let ops = AudioModel.trackVolumeOps(snapshot: snapshot, base: startBase, target: next, maxVolume: model.maxVolume)
                        editor.player.draft(ops)
                    }
                    .onChange(of: state.current, initial: true) { _, next in
                        if !editing { value = next }
                    }

                    Text("\(Int(value.rounded()))%")
                        .font(.caption.monospacedDigit())
                        .foregroundStyle(state.snapshot.isEmpty ? Theme.tertiary : Theme.text)
                        .frame(width: 44, alignment: .trailing)
                }

                if state.keyedCount > 0 {
                    Text(state.snapshot.isEmpty
                         ? "Volume keys set every clip on this track."
                         : state.keyedCount == 1
                         ? "1 clip with volume keys left unchanged."
                         : "\(state.keyedCount) clips with volume keys left unchanged.")
                        .font(.caption)
                        .foregroundStyle(Theme.tertiary)
                }
            }
        }
    }
}
