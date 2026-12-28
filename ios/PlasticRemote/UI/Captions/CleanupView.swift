import SwiftUI

struct CleanupView: View {
    let editor: Editor
    @Bindable var model: CaptionsModel

    @State private var mode = "silences"
    @State private var fillerWords: String?
    @State private var allowHeal = false
    @State private var showFineTune = false
    @State private var showTranscribeSheet = false
    @State private var excludedCuts: Set<Int> = []

    private var fillers: String { fillerWords ?? model.defaultFillers.joined(separator: ", ") }
    private var running: Bool { model.activeJob(editor)?.isRunning == true }
    private var needsTranscript: Bool { mode != "silences" && !model.hasTranscript }
    private var activePreset: CleanupPresetInfo? {
        let id = model.activeCleanupPreset
        return model.cleanupPresets.first { $0.id == id }
    }

    var body: some View {
        VStack(spacing: 14) {
            Picker("Cleanup mode", selection: $mode) {
                Text("Pauses").tag("silences")
                Text("Fillers").tag("fillers")
                Text("Repeats").tag("retakes")
            }
            .pickerStyle(.segmented)
            .onChange(of: mode) { _, _ in
                model.cleanup = nil
                excludedCuts.removeAll()
            }
            .accessibilityIdentifier("cleanup.mode")

            VStack(alignment: .leading, spacing: 12) {
                if needsTranscript {
                    Text(mode == "fillers"
                         ? "To find filler words, transcribe your video first so Plastic knows what is said."
                         : "To find repeated takes, transcribe your video first so Plastic knows what is said.")
                        .font(.subheadline)
                        .foregroundStyle(Theme.secondary)
                    if !model.hasAudioMedia {
                        Text("Add a video or audio clip with speech first.")
                            .font(.caption)
                            .foregroundStyle(Theme.tertiary)
                    }
                    Button {
                        showTranscribeSheet = true
                    } label: {
                        Label("Transcribe", systemImage: "waveform.badge.magnifyingglass")
                            .frame(maxWidth: .infinity, minHeight: 44)
                    }
                    .buttonStyle(.prominent)
                    .disabled(running || !model.hasAudioMedia)
                    .accessibilityIdentifier("cleanup.transcribe")
                } else {
                    if mode == "fillers" {
                        VStack(alignment: .leading, spacing: 6) {
                            Text("Filler words (comma-separated)")
                                .font(.caption)
                                .foregroundStyle(Theme.secondary)
                            TextField("Filler words", text: Binding(get: { fillers }, set: { fillerWords = $0 }), axis: .vertical)
                                .lineLimit(2...4)
                                .textFieldStyle(.field)
                                .autocorrectionDisabled()
                                .textInputAutocapitalization(.never)
                                .accessibilityIdentifier("cleanup.fillers.input")
                            if fillerWords != nil {
                                Button("Use the usual words") { fillerWords = nil }
                                    .font(.caption)
                                    .frame(minHeight: 44)
                                    .accessibilityIdentifier("cleanup.fillers.reset")
                            }
                            Text("The usual words stay where they carry meaning. Words that you add are always cut.")
                                .font(.caption)
                                .foregroundStyle(Theme.tertiary)
                        }
                    } else {
                        presetPicker
                    }

                    HStack(spacing: 10) {
                        Button { run(preview: true) } label: {
                            Text("Preview cuts").frame(maxWidth: .infinity, minHeight: 44)
                        }
                        .buttonStyle(.quiet)
                        .accessibilityIdentifier("cleanup.preview")

                        Button { run(preview: false) } label: {
                            Text("Cut now").frame(maxWidth: .infinity, minHeight: 44)
                        }
                        .buttonStyle(.prominent)
                        .accessibilityIdentifier("cleanup.apply")
                    }
                    .disabled(running)
                }
            }
            .padding(14)
            .background(Theme.surface, in: .rect(cornerRadius: 12))

            if let result = model.cleanup {
                resultCard(result)
            }

            DisclosureGroup("Fine-tune", isExpanded: $showFineTune) {
                VStack(alignment: .leading, spacing: 14) {
                    if mode != "fillers" {
                        plainSlider("silence_db",
                                    title: "How quiet counts as a pause",
                                    help: "Higher values also cut soft breaths and room noise.")
                        plainSlider("min_silence",
                                    title: "Shortest pause to cut",
                                    help: "Pauses shorter than this stay in the video.")
                        plainSlider("pad",
                                    title: "Breathing room around words",
                                    help: "Extra sound kept before and after each cut so words aren't clipped.")
                        Divider().overlay(Theme.raised)
                    }

                    VStack(alignment: .leading, spacing: 6) {
                        Toggle(isOn: $allowHeal) {
                            VStack(alignment: .leading, spacing: 2) {
                                Text("Reconnect pieces from the same take")
                                    .font(.subheadline)
                                Text("Joins back clips that were split unnecessarily.")
                                    .font(.caption)
                                    .foregroundStyle(Theme.tertiary)
                            }
                        }
                        .frame(minHeight: 44)
                        .accessibilityIdentifier("cleanup.allow_heal")

                        Button {
                            model.runSnapJoins(editor, allowHeal: allowHeal)
                        } label: {
                            Text("Fix choppy cuts").frame(maxWidth: .infinity, minHeight: 44)
                        }
                        .buttonStyle(.quiet)
                        .disabled(running)
                        .accessibilityIdentifier("cleanup.snap_joins")
                        Text("Smooths cut edges so words don't sound clipped.")
                            .font(.caption)
                            .foregroundStyle(Theme.tertiary)
                    }
                }
                .padding(.top, 10)
            }
            .font(.subheadline.weight(.semibold))
            .padding(14)
            .background(Theme.surface, in: .rect(cornerRadius: 12))
            .accessibilityIdentifier("cleanup.fine_tune")
        }
        .onChange(of: model.cleanup) { _, _ in excludedCuts.removeAll() }
        .sheet(isPresented: $showTranscribeSheet) { TranscribeSheet(editor: editor, model: model) }
    }

    private var presetPicker: some View {
        VStack(alignment: .leading, spacing: 8) {
            Picker("Cut strength", selection: Binding(
                get: { model.activeCleanupPreset ?? "" },
                set: { id in
                    if let preset = model.cleanupPresets.first(where: { $0.id == id }) {
                        model.applyCleanupPreset(preset)
                    }
                }
            )) {
                ForEach(model.cleanupPresets) { preset in
                    Text(preset.label).tag(preset.id)
                }
            }
            .pickerStyle(.segmented)
            .accessibilityIdentifier("cleanup.preset")

            Text(activePreset?.description ?? "Custom settings chosen in Fine-tune.")
                .font(.caption)
                .foregroundStyle(Theme.secondary)
        }
    }

    @ViewBuilder
    private func plainSlider(_ name: String, title: String, help: String) -> some View {
        if let limit = model.limits.all[name] {
            let text = limit.text(model.limits.value(name))
            VStack(alignment: .leading, spacing: 2) {
                HStack {
                    Text(title).font(.subheadline).foregroundStyle(Theme.text)
                    Spacer()
                    Text(text).font(.caption.monospacedDigit()).foregroundStyle(Theme.secondary)
                }
                .accessibilityHidden(true)
                Slider(value: Binding(get: { model.limits.value(name) }, set: { model.limits.chosen[name] = $0 }),
                       in: limit.range, step: limit.step)
                    .frame(minHeight: 44)
                    .accessibilityLabel(title)
                    .accessibilityValue(text)
                    .accessibilityIdentifier("limit.\(name)")
                Text(help)
                    .font(.caption)
                    .foregroundStyle(Theme.tertiary)
            }
        }
    }

    private func run(preview: Bool) {
        model.runCleanup(editor, mode: mode, preview: preview, words: mode == "fillers" ? fillers : "")
    }

    /// A proposal, or what was just cut. The times of a finished cut are gone from the timeline, so they lead nowhere.
    private func resultCard(_ result: JSON) -> some View {
        let applied = result["applied"].bool == true
        let resultMode = result["mode"].string ?? mode
        let cuts = result["cuts"].array ?? []
        let retakes = result["retake_choices"].array ?? []
        let kept = (result["kept"].array ?? []) + (result["kept_context"].array ?? [])
        let previewRevision = result["revision"].string
        // An older Mac can only cut all of them.
        let canPickPauses = !applied && resultMode == "silences" && !cuts.isEmpty && previewRevision != nil
        let stale = previewRevision.map { $0 != editor.doc.revision } ?? false
        let chosenCount = cuts.indices.filter { !excludedCuts.contains($0) }.count
        let chosenSeconds = cuts.enumerated().reduce(0.0) { total, pair in
            guard !excludedCuts.contains(pair.offset) else { return total }
            let from = pair.element["from"].double ?? 0
            let to = pair.element["to"].double ?? 0
            return total + max(0, to - from)
        }
        return VStack(alignment: .leading, spacing: 8) {
            HStack {
                Text(applied ? "Removed" : "Preview")
                    .font(.subheadline.weight(.semibold))
                Spacer()
                if canPickPauses {
                    Text(String(format: "%d of %d · %.1f s", chosenCount, cuts.count, chosenSeconds))
                        .font(.caption.monospacedDigit())
                        .foregroundStyle(Theme.accent)
                } else {
                    Text(String(format: applied ? "%.1f s removed" : "%.1f s to remove", result["removed_seconds"].double ?? 0))
                        .font(.caption.monospacedDigit())
                        .foregroundStyle(Theme.accent)
                }
            }
            if cuts.isEmpty && retakes.isEmpty {
                Text(applied ? "There was nothing to remove." : "Nothing to remove with these settings.")
                    .font(.caption)
                    .foregroundStyle(Theme.secondary)
            }
            if canPickPauses {
                if stale {
                    Text("The project changed since this preview. Preview again to cut selected pauses.")
                        .font(.caption)
                        .foregroundStyle(Theme.warning)
                }
                CutList(editor: editor, cuts: cuts, tappable: true, excluded: $excludedCuts, selectable: true)
                if let rev = previewRevision {
                    Button {
                        model.cutSelectedPauses(editor, revision: rev, cuts: cuts, excluded: excludedCuts)
                    } label: {
                        Text("Cut selected (\(chosenCount))")
                            .frame(maxWidth: .infinity, minHeight: 44)
                    }
                    .buttonStyle(.prominent)
                    // A second tap would only be refused, because the first one changes the project.
                    .disabled(running || stale || chosenCount == 0 || editor.waitingEdits > 0)
                    .accessibilityIdentifier("cleanup.cut_selected")
                }
            } else {
                CutList(editor: editor, cuts: cuts, tappable: !applied)
            }
            if !retakes.isEmpty {
                Text("Repeats found: \(retakes.count)")
                    .font(.caption.weight(.medium))
                    .foregroundStyle(Theme.secondary)
            }
            if !kept.isEmpty {
                Divider().overlay(Theme.raised)
                Text("Left in, because they may carry meaning or have no clean place to cut")
                    .font(.caption.weight(.medium))
                    .foregroundStyle(Theme.secondary)
                CutList(editor: editor, cuts: kept, tappable: !applied)
            }
        }
        .padding(14)
        .background(Theme.surface, in: .rect(cornerRadius: 12))
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("cleanup.result")
    }
}

/// Parts of the timeline that a job found, in seconds. A tap goes there, so each one can be judged first.
struct CutList: View {
    let editor: Editor
    let cuts: [JSON]
    var tappable = true
    var excluded: Binding<Set<Int>>? = nil
    var selectable = false
    @State private var showAll = false

    var body: some View {
        ForEach(Array(cuts.prefix(showAll ? cuts.count : 20).enumerated()), id: \.offset) { index, cut in
            let from = cut["from"].double ?? 0
            let isExcluded = excluded?.wrappedValue.contains(index) ?? false
            HStack(spacing: 8) {
                if selectable, let excluded {
                    Button {
                        if !excluded.wrappedValue.insert(index).inserted {
                            excluded.wrappedValue.remove(index)
                        }
                    } label: {
                        Image(systemName: isExcluded ? "circle" : "checkmark.circle.fill")
                            .foregroundStyle(isExcluded ? Theme.tertiary : Theme.accent)
                            .frame(width: 44, height: 44)
                            .contentShape(.rect)
                    }
                    .buttonStyle(.tap)
                    .accessibilityLabel(isExcluded ? "Include cut" : "Skip cut")
                    .accessibilityIdentifier("cleanup.cut.toggle.\(index)")
                }
                Button {
                    editor.player.seek(editor.frame(at: Flicks.from(seconds: from)))
                } label: {
                    HStack {
                        Text(String(format: "%.2f – %.2f s", from, cut["to"].double ?? 0))
                            .font(.caption.monospacedDigit())
                            .foregroundStyle(isExcluded ? Theme.tertiary : Theme.text)
                            .strikethrough(isExcluded)
                        Spacer()
                        Text(cut["text"].string ?? cut["reason"].string ?? "")
                            .font(.caption)
                            .foregroundStyle(Theme.tertiary)
                            .lineLimit(1)
                    }
                    .frame(minHeight: tappable ? 44 : 24)
                    .contentShape(.rect)
                }
                .buttonStyle(.tap)
                .disabled(!tappable)
            }
        }
        if cuts.count > 20, !showAll {
            Button("Show all \(cuts.count)") { showAll = true }
                .font(.caption)
                .frame(minHeight: 44)
        }
    }
}
