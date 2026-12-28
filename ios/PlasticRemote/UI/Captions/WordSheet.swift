import SwiftUI

/// One caption's words while a sheet edits them. Each edit names the word as it is shown here, and the Mac
/// refuses it when that word has changed.
@Observable
final class WordEditor: Identifiable {
    let caption: String
    private(set) var words: [CaptionWordInfo]
    private(set) var index: Int
    /// Edits that the Mac has not answered yet. They go one at a time, because each builds on the last answer.
    private(set) var queue: [JSON] = []

    init(caption: CaptionRow, index: Int) {
        self.caption = caption.id
        words = caption.words
        self.index = index
    }

    var word: CaptionWordInfo? { words.indices.contains(index) ? words[index] : nil }
    var hasNext: Bool { index + 1 < words.count }
    var busy: Bool { !queue.isEmpty }

    /// Frame steps that are on their way, so quick taps show at once.
    func frames(_ action: String) -> Int64 {
        queue.filter { $0["action"].string == action }.compactMap { $0["frames"].int }.reduce(0, +)
    }

    func go(_ editor: Editor, to next: Int) {
        guard words.indices.contains(next) else { return }
        index = next
        seek(editor)
    }

    func seek(_ editor: Editor) {
        guard let word, let item = editor.doc.item(caption) else { return }
        editor.player.seek(editor.frame(at: item.start + word.start))
    }

    func rename(_ editor: Editor, _ text: String) { add(editor, ["action": "text", "text": .string(text)]) }
    func nudge(_ editor: Editor, _ action: String, by frames: Int64) { add(editor, ["action": .string(action), "frames": .int(frames)]) }
    func setTime(_ editor: Editor, _ action: String, seconds: String) { add(editor, ["action": .string(action), "seconds": .string(seconds)]) }
    func split(_ editor: Editor) { add(editor, ["action": "split"]) }

    func joinNext(_ editor: Editor) {
        if hasNext { add(editor, ["action": "merge", "next": words[index + 1].json]) }
    }

    /// Takes the words from a change that came from elsewhere.
    func follow(_ json: JSON) {
        guard !busy, let fresh = json.array?.map(CaptionWordInfo.init) else { return }
        show(fresh)
    }

    private func show(_ fresh: [CaptionWordInfo]) {
        words = fresh
        index = min(index, max(0, fresh.count - 1))
    }

    private func add(_ editor: Editor, _ edit: JSON) {
        // The first edit is on its way. Steps that still wait behind it become one.
        if queue.count > 1, let last = queue.last, last["action"] == edit["action"], let before = last["frames"].int, let more = edit["frames"].int {
            queue[queue.count - 1]["frames"] = .int(before + more)
            return
        }
        queue.append(edit.merging(["index": .int(Int64(index))]))
        if queue.count == 1 { send(editor) }
    }

    private func send(_ editor: Editor) {
        guard let edit = queue.first else { return }
        guard let at = edit["index"].int.map({ Int($0) }), words.indices.contains(at) else { queue = []; return }
        let params = edit.merging(["item": .string(caption), "word": words[at].json])
        Task {
            let answer = try? await editor.perform("edit.captions.word", params)
            guard let fresh = answer?["words"].array?.map(CaptionWordInfo.init) else {
                // Refused, or offline. The edits behind it were meant for a word that may be another one now.
                queue = []
                follow(editor.doc.item(caption)?.json["words"] ?? .null)
                return
            }
            queue.removeFirst()
            show(fresh)
            send(editor)
        }
    }
}

struct WordSheet: View {
    let editor: Editor
    let model: WordEditor
    @State private var text = ""
    @Environment(\.dismiss) private var dismiss

    private var trimmed: String { text.trimmingCharacters(in: .whitespacesAndNewlines) }
    private var unsaved: Bool {
        guard let word = model.word, !trimmed.isEmpty else { return false }
        return trimmed != word.text.trimmingCharacters(in: .whitespacesAndNewlines)
    }

    var body: some View {
        NavigationStack {
            List {
                if let word = model.word {
                    Section("Text") {
                        TextField("Word", text: $text)
                            .submitLabel(.done)
                            .onSubmit(save)
                            .accessibilityIdentifier("word.text")
                        Button("Save text", action: save)
                            .buttonStyle(.prominent)
                            .disabled(!unsaved)
                            .frame(minHeight: 44)
                            .accessibilityIdentifier("word.save")
                    }
                    .listRowBackground(Theme.surface)

                    Section {
                        timeRow("Start", "start", word.start)
                        timeRow("End", "end", word.end)
                    } header: {
                        Text("Timing")
                    } footer: {
                        Text("Seconds from the start of the caption. The arrows move one frame. A word stops at its neighbours.")
                    }
                    .listRowBackground(Theme.surface)

                    Section {
                        Button("Split word", systemImage: "scissors") { model.split(editor) }
                            .frame(minHeight: 44)
                            .disabled(model.busy || word.text.count < 2)
                            .accessibilityIdentifier("word.split")
                        Button("Join with next word", systemImage: "arrow.triangle.merge") { model.joinNext(editor) }
                            .frame(minHeight: 44)
                            .disabled(model.busy || !model.hasNext)
                            .accessibilityIdentifier("word.join")
                        Button("Start a new caption here", systemImage: "square.split.2x1") {
                            editor.run("edit.captions.split", [
                                "item": .string(model.caption), "word_index": .int(Int64(model.index)), "word": word.json,
                            ]) { _ in dismiss() }
                        }
                        .frame(minHeight: 44)
                        .disabled(model.busy || model.index == 0 || unsaved)
                        .accessibilityIdentifier("word.split_caption")
                    }
                    .listRowBackground(Theme.surface)
                } else {
                    ContentUnavailableView("This word is gone", systemImage: "captions.bubble",
                                           description: Text("The caption changed in the meantime."))
                }
            }
            .scrollContentBackground(.hidden)
            .background(Theme.page)
            .navigationTitle("Word \(model.index + 1) of \(model.words.count)")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItemGroup(placement: .topBarLeading) {
                    Button("Previous word", systemImage: "chevron.left") { save(); model.go(editor, to: model.index - 1) }
                        .disabled(model.busy || model.index == 0)
                        .accessibilityIdentifier("word.previous")
                    Button("Next word", systemImage: "chevron.right") { save(); model.go(editor, to: model.index + 1) }
                        .disabled(model.busy || !model.hasNext)
                        .accessibilityIdentifier("word.next")
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Done") { dismiss() }
                        .accessibilityIdentifier("word.done")
                }
            }
        }
        .onChange(of: model.word?.text, initial: true) { _, now in text = now ?? "" }
        .onChange(of: model.index) { _, _ in text = model.word?.text ?? "" }
        .onChange(of: editor.doc.item(model.caption)?.json["words"] ?? .null) { _, now in model.follow(now) }
        // Leaving saves, as in the text of a caption.
        .onDisappear(perform: save)
        .presentationDetents([.medium, .large])
        .presentationBackgroundInteraction(.enabled(upThrough: .medium))
    }

    private func save() { if unsaved { model.rename(editor, trimmed) } }

    private func timeRow(_ label: String, _ action: String, _ time: Int64) -> some View {
        WordTimeRow(label: label, seconds: Flicks.seconds(time + model.frames(action) * editor.doc.canvas.frame)) { frames in
            model.nudge(editor, action, by: frames)
        } submit: { seconds in
            model.setTime(editor, action, seconds: seconds)
        }
    }
}

/// A time with frame steps and a field to type in.
private struct WordTimeRow: View {
    let label: String
    let seconds: Double
    let nudge: (Int64) -> Void
    let submit: (String) -> Void
    @State private var typed = ""
    @FocusState private var focused: Bool

    private var text: String { String(format: "%.3f", seconds) }

    @Environment(\.dynamicTypeSize) private var textSize

    var body: some View {
        // Very large text needs the whole width for the number.
        let layout = textSize.isAccessibilitySize ? AnyLayout(VStackLayout(alignment: .leading, spacing: 8)) : AnyLayout(HStackLayout(spacing: 8))
        layout {
            Text(label)
            if !textSize.isAccessibilitySize { Spacer() }
            HStack(spacing: 8) { controls }
        }
        .buttonStyle(.borderless)
        .onChange(of: seconds, initial: true) { _, _ in if !focused { typed = text } }
        .onChange(of: focused) { _, now in if !now { commit() } }
        .onDisappear { commit() }
    }

    @ViewBuilder private var controls: some View {
            Button("\(label) one frame earlier", systemImage: "chevron.left") { nudge(-1) }
                .labelStyle(.iconOnly)
                .frame(width: 44, height: 44)
                .accessibilityIdentifier("word.\(label.lowercased()).earlier")
            TextField("Seconds", text: $typed)
                .keyboardType(.numbersAndPunctuation)
                .submitLabel(.done)
                .multilineTextAlignment(.center)
                .font(.body.monospacedDigit())
                .frame(minWidth: 96, maxWidth: textSize.isAccessibilitySize ? .infinity : 96, minHeight: 44)
                .background(Theme.raised, in: .rect(cornerRadius: 8))
                .focused($focused)
                .accessibilityLabel("\(label) in seconds")
                .accessibilityIdentifier("word.\(label.lowercased()).seconds")
            Button("\(label) one frame later", systemImage: "chevron.right") { nudge(1) }
                .labelStyle(.iconOnly)
                .frame(width: 44, height: 44)
                .accessibilityIdentifier("word.\(label.lowercased()).later")
    }

    private func commit() {
        guard typed != text else { return }
        // Some keyboards write a comma. The Mac reads a point.
        submit(typed.replacingOccurrences(of: ",", with: "."))
        typed = text
    }
}
