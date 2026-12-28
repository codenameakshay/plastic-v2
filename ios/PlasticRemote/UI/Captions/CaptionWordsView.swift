import SwiftUI

struct CaptionWordsView: View {
    let editor: Editor
    @Bindable var model: CaptionsModel
    let caption: CaptionRow
    @Binding var page: CaptionsPage?

    @Environment(ViewerModel.self) private var viewer: ViewerModel?
    @State private var editingWord: WordEditor?
    @State private var showFindReplace = false
    @State private var matte: JSON = .null

    /// The next caption on the same track. Captions of another track can lie between them.
    private var adjacentCaption: CaptionRow? {
        guard let index = model.captions.firstIndex(where: { $0.id == caption.id }) else { return nil }
        return model.captions[(index + 1)...].first { $0.track == caption.track }
    }

    /// Changes when the Mac may have something new to say about the person behind this caption.
    private var matteKey: String {
        guard caption.behindSubject, !editor.player.isPlaying else { return "" }
        return "\(caption.id)|\(editor.player.frame)|\(editor.doc.revision)|\(viewer?.errorState?.id.uuidString ?? "")"
    }

    var body: some View {
        VStack(spacing: 14) {
            // Text editor
            VStack(alignment: .leading, spacing: 10) {
                HStack {
                    Text("Text")
                        .font(.subheadline.weight(.semibold))
                    Spacer()
                    Text(timecode(caption.startFrame, fps: model.fps))
                        .font(.caption.monospacedDigit())
                        .foregroundStyle(Theme.tertiary)
                }

                CaptionTextField(editor: editor, model: model, caption: caption)

                if caption.words.count >= 2 {
                    CaptionSplitAtPlayheadButton(editor: editor, model: model, caption: caption)
                }

                HStack(spacing: 10) {
                    if let next = adjacentCaption {
                        Button {
                            model.mergeCaptions(editor, ids: [caption.id, next.id])
                        } label: {
                            Label("Merge with next", systemImage: "arrow.triangle.merge")
                                .frame(maxWidth: .infinity, minHeight: 44)
                        }
                        .buttonStyle(.quiet)
                        .disabled(caption.locked || next.locked)
                        .accessibilityIdentifier("captions.merge_next")
                    }

                    Button(role: .destructive) {
                        model.deleteCaption(editor, itemID: caption.id)
                    } label: {
                        Label("Delete", systemImage: "trash")
                            .frame(maxWidth: .infinity, minHeight: 44)
                    }
                    .buttonStyle(.quiet)
                    .disabled(caption.locked)
                    .accessibilityIdentifier("captions.delete")
                }
            }
            .padding(14)
            .background(Theme.surface, in: .rect(cornerRadius: 12))

            PresetScopeBar(applyToAll: $model.applyToAll)

            PresetStrip(editor: editor, model: model, caption: caption)

            // Layout & depth controls
            VStack(alignment: .leading, spacing: 12) {
                HStack {
                    Text("Position")
                        .font(.subheadline)
                        .foregroundStyle(Theme.secondary)
                    Spacer()
                    Picker("Position", selection: Binding(
                        get: { caption.position },
                        set: { model.setPosition(editor, itemID: caption.id, position: $0) }
                    )) {
                        ForEach(model.positions, id: \.id) { pos in
                            Text(pos.label).tag(pos.id)
                        }
                    }
                    .pickerStyle(.segmented)
                    .frame(maxWidth: 230)
                    .disabled(caption.locked)
                    .accessibilityIdentifier("captions.position")
                }

                Stepper {
                    HStack {
                        Text("Words per line")
                            .font(.subheadline)
                            .foregroundStyle(Theme.secondary)
                        Spacer()
                        Text("\(caption.wordsPerLine)")
                            .font(.subheadline.monospacedDigit())
                    }
                } onIncrement: {
                    model.stepWordsPerLine(editor, itemID: caption.id, by: 1)
                } onDecrement: {
                    model.stepWordsPerLine(editor, itemID: caption.id, by: -1)
                }
                .disabled(caption.locked)
                .frame(minHeight: 44)
                .accessibilityIdentifier("captions.words_per_line")

                Toggle(isOn: Binding(
                    get: { caption.behindSubject },
                    set: { model.toggleBehindSubject(editor, itemID: caption.id, behind: $0) }
                )) {
                    VStack(alignment: .leading, spacing: 2) {
                        Text("Behind subject")
                            .font(.subheadline)
                        if !caption.hasVideoBelow && !caption.behindSubject {
                            Text("Needs a video clip underneath")
                                .font(.caption)
                                .foregroundStyle(Theme.tertiary)
                        }
                    }
                }
                .disabled(caption.locked || (!caption.hasVideoBelow && !caption.behindSubject))
                .accessibilityIdentifier("captions.behind_subject")

                if let label = matte["label"].string {
                    HStack {
                        if matte["state"].string == "detecting" { ProgressView().controlSize(.small) }
                        Text(label)
                            .font(.caption)
                            .foregroundStyle(matte["state"].string == "failed" ? Theme.error : Theme.secondary)
                            .accessibilityIdentifier("captions.matte")
                        Spacer()
                        if matte["state"].string == "failed" {
                            Button("Retry", action: retryMatte)
                                .buttonStyle(.quiet)
                                .frame(minHeight: 44)
                                .accessibilityIdentifier("captions.matte.retry")
                        }
                    }
                }

                Divider().overlay(Theme.raised)

                CaptionColoursSection(editor: editor, model: model, caption: caption)

                Divider().overlay(Theme.raised)

                HStack(spacing: 10) {
                    Button {
                        editor.choose(caption.id)
                        editor.timeline.adjustTab = "caption_general"
                        page = .adjust
                    } label: {
                        Label("More in Adjust", systemImage: "slider.horizontal.3")
                            .frame(maxWidth: .infinity, minHeight: 44)
                    }
                    .buttonStyle(.quiet)
                    .accessibilityIdentifier("captions.open_inspector")

                    Button {
                        model.copyStyleToAll(editor, itemID: caption.id)
                    } label: {
                        Label("Apply to all", systemImage: "doc.on.doc")
                            .frame(maxWidth: .infinity, minHeight: 44)
                    }
                    .buttonStyle(.quiet)
                    .disabled(caption.locked)
                    .accessibilityIdentifier("captions.style_all")
                }

                HStack(spacing: 10) {
                    Button {
                        showFindReplace.toggle()
                    } label: {
                        Label("Find & replace", systemImage: "magnifyingglass")
                            .frame(maxWidth: .infinity, minHeight: 44)
                    }
                    .buttonStyle(.quiet)
                    .accessibilityIdentifier("captions.find_replace_toggle")

                    Button(role: .destructive) {
                        model.resetStyle(editor, itemID: caption.id)
                    } label: {
                        Label("Reset style", systemImage: "arrow.counterclockwise")
                            .frame(maxWidth: .infinity, minHeight: 44)
                    }
                    .buttonStyle(.quiet)
                    .disabled(caption.locked)
                    .accessibilityIdentifier("captions.reset_style")
                }
            }
            .padding(14)
            .background(Theme.surface, in: .rect(cornerRadius: 12))

            if showFindReplace {
                findReplaceCard
            }

            // Word list with text + timing nudges + split-at-word
            if !caption.words.isEmpty {
                VStack(alignment: .leading, spacing: 8) {
                    Text("Words (\(caption.words.count))")
                        .font(.subheadline.weight(.semibold))

                    ForEach(Array(caption.words.enumerated()), id: \.offset) { index, word in
                        if index > 0 { Divider().overlay(Theme.raised) }
                        wordRow(word, index)
                    }
                }
                .padding(14)
                .background(Theme.surface, in: .rect(cornerRadius: 12))
            }
        }
        // Text that was typed for the last caption belongs to that one.
        .onChange(of: caption.id) { _, _ in model.saveText(editor) }
        .task(id: matteKey) { await watchMatte() }
        .sheet(item: $editingWord) { WordSheet(editor: editor, model: $0) }
    }

    private func wordRow(_ word: CaptionWordInfo, _ index: Int) -> some View {
        HStack {
            Button {
                editor.player.seek(editor.frame(at: caption.start + word.start))
            } label: {
                HStack {
                    Text(word.text)
                        .font(.body.weight(.medium))
                        .foregroundStyle(Theme.text)
                    Spacer()
                    Text(String(format: "%.3f – %.3f s", Flicks.seconds(word.start), Flicks.seconds(word.end)))
                        .font(.caption.monospacedDigit())
                        .foregroundStyle(Theme.tertiary)
                }
                .frame(minHeight: 44)
                .contentShape(.rect)
            }
            .buttonStyle(.tap)
            .accessibilityHint("Goes to this word")

            Button("Edit \(word.text)", systemImage: "pencil") {
                model.saveText(editor)
                let edit = WordEditor(caption: caption, index: index)
                edit.seek(editor)
                editingWord = edit
            }
            .labelStyle(.iconOnly)
            .buttonStyle(.tap)
            .frame(width: 44, height: 44)
            .contentShape(.rect)
            .disabled(caption.locked)
            .accessibilityIdentifier("captions.word.edit.\(index)")
        }
    }

    // MARK: The person behind the caption

    private func watchMatte() async {
        matte = .null
        guard !matteKey.isEmpty else { return }
        // Not at every frame of a scrub. The Mac may also need a moment before it knows anything.
        var silent = 0
        while silent < 5 {
            try? await Task.sleep(for: .milliseconds(silent == 0 ? 300 : 1000))
            guard !Task.isCancelled else { return }
            var params: JSON = ["item": .string(caption.id), "frame": .int(editor.player.frame)]
            if let error = viewer?.errorState?.message { params["error"] = .string(error) }
            guard let answer = try? await editor.ask("captions.matte", params), !Task.isCancelled else { return }
            matte = answer
            switch answer["state"].string {
            case nil: silent += 1
            case "detecting": silent = 1
            default: return
            }
        }
    }

    /// The Mac forgets a failed mask and draws again when it gets the project anew, which a draft makes it do.
    private func retryMatte() {
        viewer?.errorState = nil
        editor.player.draft([["op": "patch", "item": .string(caption.id), "set": [:]]])
        Task {
            try? await Task.sleep(for: .milliseconds(400))
            editor.player.draft([])
        }
    }

    private var findReplaceCard: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("Find & replace in all captions")
                .font(.subheadline.weight(.semibold))
            TextField("Find", text: $model.findText)
                .textFieldStyle(.field)
                .autocorrectionDisabled()
                .textInputAutocapitalization(.never)
                .onChange(of: model.findText) { _, _ in model.previewFindReplace(editor) }
                .accessibilityIdentifier("captions.find.input")
            TextField("Replace with", text: $model.replaceText)
                .textFieldStyle(.field)
                .autocorrectionDisabled()
                .textInputAutocapitalization(.never)
                .accessibilityIdentifier("captions.replace.input")
            HStack {
                Toggle("Match case", isOn: $model.caseSensitive)
                    .toggleStyle(.button)
                    .frame(minHeight: 44)
                    .onChange(of: model.caseSensitive) { _, _ in model.previewFindReplace(editor) }
                Toggle("Whole word", isOn: $model.wholeWord)
                    .toggleStyle(.button)
                    .frame(minHeight: 44)
                    .onChange(of: model.wholeWord) { _, _ in model.previewFindReplace(editor) }
                Spacer()
                if let m = model.findPreviewCount, let c = model.findPreviewCaptions {
                    Text("\(m) in \(c)")
                        .font(.caption.monospacedDigit())
                        .foregroundStyle(Theme.tertiary)
                }
            }
            Button("Replace all") {
                model.runFindReplace(editor)
            }
            .buttonStyle(.prominent)
            .disabled(model.findText.isEmpty || model.findPreviewCount == 0)
            .frame(maxWidth: .infinity, minHeight: 44)
            .accessibilityIdentifier("captions.replace.apply")
        }
        .padding(14)
        .background(Theme.surface, in: .rect(cornerRadius: 12))
    }
}

/// A caption's text. Typing shows on the picture at once. Leaving the text saves it, Cancel does not.
struct CaptionTextField: View {
    let editor: Editor
    let model: CaptionsModel
    let caption: CaptionRow
    @FocusState private var focused: Bool

    private var editing: Bool { model.textDraft?.id == caption.id }

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            TextField("Caption text", text: Binding(
                get: { model.text(of: caption) },
                set: { model.setText(editor, caption, $0) }
            ), axis: .vertical)
                .lineLimit(2...5)
                .padding(10)
                .background(Theme.raised, in: .rect(cornerRadius: 8))
                .focused($focused)
                .disabled(caption.locked)
                .accessibilityIdentifier("captions.text_field")
            if editing {
                HStack(spacing: 10) {
                    Button("Save text") {
                        focused = false
                        model.saveText(editor, asked: true)
                    }
                    .buttonStyle(.prominent)
                    .disabled(model.text(of: caption).trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                    .accessibilityIdentifier("captions.text_save")
                    Button("Cancel", role: .cancel) {
                        focused = false
                        model.cancelText(editor)
                    }
                    .buttonStyle(.quiet)
                    .accessibilityIdentifier("captions.text_cancel")
                }
                .frame(minHeight: 44)
            }
        }
    }
}

private struct CaptionSplitAtPlayheadButton: View {
    let editor: Editor
    let model: CaptionsModel
    let caption: CaptionRow

    var body: some View {
        Button {
            model.splitCaption(editor, itemID: caption.id, at: editor.playhead)
        } label: {
            Label("Split at playhead", systemImage: "square.split.2x1")
                .frame(maxWidth: .infinity, minHeight: 44)
        }
        .buttonStyle(.quiet)
        .disabled(caption.locked || editor.playhead <= caption.start || editor.playhead >= caption.end)
        .accessibilityIdentifier("captions.split_playhead")
    }
}

private struct PresetScopeBar: View {
    @Binding var applyToAll: Bool

    var body: some View {
        HStack {
            Text("Apply changes to")
                .font(.subheadline.weight(.medium))
                .foregroundStyle(Theme.secondary)
            Spacer()
            Picker("Scope", selection: $applyToAll) {
                Text("This one").tag(false)
                Text("All captions").tag(true)
            }
            .pickerStyle(.segmented)
            .frame(maxWidth: 200)
            .accessibilityIdentifier("captions.preset.scope")
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 10)
        .background(Theme.surface, in: .rect(cornerRadius: 12))
    }
}

private struct CaptionColoursSection: View {
    let editor: Editor
    let model: CaptionsModel
    let caption: CaptionRow

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text("Style & colours")
                .font(.caption.weight(.semibold))
                .foregroundStyle(Theme.secondary)
            colorRow("Text colour", hex: caption.textColor, fallback: .white, includeAlpha: false, clearable: true, id: "text")
            colorRow("Spoken word colour", hex: caption.highlight, fallback: .yellow, includeAlpha: false, clearable: false, id: "spoken")
            colorRow("Background colour", hex: caption.backgroundColor, fallback: .black.opacity(0.6), includeAlpha: true, clearable: true, id: "background")
        }
    }

    private func colorRow(_ title: String, hex: String?, fallback: Color, includeAlpha: Bool, clearable: Bool, id: String) -> some View {
        HStack(spacing: 10) {
            ColorPicker(title, selection: Binding(
                get: { CaptionsModel.color(fromHex: hex) ?? fallback },
                set: { model.setColor(editor, itemID: caption.id, target: id, hex: CaptionsModel.hexString(from: $0, includeAlpha: includeAlpha)) }
            ), supportsOpacity: includeAlpha)
            .font(.subheadline)
            .frame(minHeight: 44)
            .disabled(caption.locked)
            .accessibilityIdentifier("captions.color.\(id)")

            if clearable, hex != nil {
                Button("Clear") {
                    model.setColor(editor, itemID: caption.id, target: id, hex: "")
                }
                .buttonStyle(.quiet)
                .frame(minHeight: 44)
                .disabled(caption.locked)
                .accessibilityIdentifier("captions.color.\(id).clear")
            }
        }
    }
}

extension Editor {
    /// The first frame at or after a time, so that going to a word does not stop before it.
    func frame(at time: Int64) -> Int64 {
        doc.canvas.frameNumber(at: time)
    }
}
