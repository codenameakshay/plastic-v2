import SwiftUI

struct CleanupView: View {
    let editor: Editor
    @Bindable var model: CaptionsModel

    @State private var mode = "silences"
    @State private var fillerWords: String?
    @State private var allowHeal = false

    private var fillers: String { fillerWords ?? model.defaultFillers.joined(separator: ", ") }
    private var running: Bool { model.activeJob(editor)?.isRunning == true }

    var body: some View {
        VStack(spacing: 14) {
            Picker("Cleanup mode", selection: $mode) {
                Text("Silences").tag("silences")
                Text("Fillers").tag("fillers")
                Text("Retakes").tag("retakes")
            }
            .pickerStyle(.segmented)
            .onChange(of: mode) { _, _ in model.cleanup = nil }
            .accessibilityIdentifier("cleanup.mode")

            VStack(alignment: .leading, spacing: 12) {
                if mode == "fillers" {
                    VStack(alignment: .leading, spacing: 6) {
                        Text("Filler words (comma-separated)")
                            .font(.caption)
                            .foregroundStyle(Theme.secondary)
                        TextField("Filler words", text: Binding(get: { fillers }, set: { fillerWords = $0 }), axis: .vertical)
                            .lineLimit(2...4)
                            .textFieldStyle(.roundedBorder)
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
                    LimitSlider(limits: $model.limits, name: "silence_db")
                    LimitSlider(limits: $model.limits, name: "min_silence")
                    LimitSlider(limits: $model.limits, name: "pad")
                }
                if mode != "silences", !model.hasTranscript {
                    Text("Transcribe first. This needs to know what is said.")
                        .font(.caption)
                        .foregroundStyle(Theme.warning)
                }

                HStack(spacing: 10) {
                    Button { run(preview: true) } label: {
                        Text("Preview cuts").frame(maxWidth: .infinity, minHeight: 44)
                    }
                    .buttonStyle(.bordered)
                    .accessibilityIdentifier("cleanup.preview")

                    Button { run(preview: false) } label: {
                        Text("Cut now").frame(maxWidth: .infinity, minHeight: 44)
                    }
                    .buttonStyle(.prominent)
                    .accessibilityIdentifier("cleanup.apply")
                }
                .disabled(running)
            }
            .padding(14)
            .background(Theme.surface, in: .rect(cornerRadius: 12))

            if let result = model.cleanup {
                resultCard(result)
            }

            VStack(alignment: .leading, spacing: 10) {
                Text("Repair existing joins")
                    .font(.subheadline.weight(.semibold))
                Text("Restores clipped words at cut boundaries.")
                    .font(.caption)
                    .foregroundStyle(Theme.secondary)
                Toggle("Allow rejoining clips", isOn: $allowHeal)
                Button {
                    model.runSnapJoins(editor, allowHeal: allowHeal)
                } label: {
                    Text("Snap joins").frame(maxWidth: .infinity, minHeight: 44)
                }
                .buttonStyle(.bordered)
                .disabled(running)
                .accessibilityIdentifier("cleanup.snap_joins")
            }
            .padding(14)
            .background(Theme.surface, in: .rect(cornerRadius: 12))
        }
    }

    private func run(preview: Bool) {
        model.runCleanup(editor, mode: mode, preview: preview, words: mode == "fillers" ? fillers : "")
    }

    /// A proposal, or what was just cut. The times of a finished cut are gone from the timeline, so they lead nowhere.
    private func resultCard(_ result: JSON) -> some View {
        let applied = result["applied"].bool == true
        let cuts = result["cuts"].array ?? []
        let retakes = result["retake_choices"].array ?? []
        let kept = (result["kept"].array ?? []) + (result["kept_context"].array ?? [])
        return VStack(alignment: .leading, spacing: 4) {
            HStack {
                Text(applied ? "Removed" : "Preview")
                    .font(.subheadline.weight(.semibold))
                Spacer()
                Text(String(format: applied ? "%.1f s removed" : "%.1f s to remove", result["removed_seconds"].double ?? 0))
                    .font(.caption.monospacedDigit())
                    .foregroundStyle(Theme.accent)
            }
            if cuts.isEmpty && retakes.isEmpty {
                Text(applied ? "There was nothing to remove." : "Nothing to remove with these settings.")
                    .font(.caption)
                    .foregroundStyle(Theme.secondary)
            }
            CutList(editor: editor, cuts: cuts, tappable: !applied)
            if !retakes.isEmpty {
                Text("Retakes found: \(retakes.count)")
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
    @State private var showAll = false

    var body: some View {
        ForEach(Array(cuts.prefix(showAll ? cuts.count : 20).enumerated()), id: \.offset) { _, cut in
            let from = cut["from"].double ?? 0
            Button {
                editor.player.seek(editor.frame(at: Flicks.from(seconds: from)))
            } label: {
                HStack {
                    Text(String(format: "%.2f – %.2f s", from, cut["to"].double ?? 0))
                        .font(.caption.monospacedDigit())
                        .foregroundStyle(Theme.text)
                    Spacer()
                    Text(cut["text"].string ?? cut["reason"].string ?? "")
                        .font(.caption)
                        .foregroundStyle(Theme.tertiary)
                        .lineLimit(1)
                }
                .frame(minHeight: tappable ? 44 : 24)
                .contentShape(.rect)
            }
            .buttonStyle(.plain)
            .disabled(!tappable)
        }
        if cuts.count > 20, !showAll {
            Button("Show all \(cuts.count)") { showAll = true }
                .font(.caption)
                .frame(minHeight: 44)
        }
    }
}
