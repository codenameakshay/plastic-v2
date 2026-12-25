import SwiftUI

struct ChatQuestionCard: View {
    let question: ChatQuestion
    let store: ChatStore

    @State private var selected: [Int: Set<Int>] = [:]
    @State private var customText: [Int: String] = [:]
    @State private var usingOther: Set<Int> = []
    @State private var sending = false
    @State private var error: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Label("Waiting for your reply", systemImage: "questionmark.circle.fill")
                .font(.caption.weight(.semibold))
                .foregroundStyle(Theme.warning)

            ForEach(question.prompts) { prompt in
                promptView(prompt)
            }

            if let error {
                Text(error)
                    .font(.caption)
                    .foregroundStyle(Theme.error)
            }

            Button {
                submit()
            } label: {
                Group {
                    if sending { ProgressView().controlSize(.small) } else { Text("Send answer") }
                }
                .font(.subheadline.weight(.semibold))
                .frame(maxWidth: .infinity, minHeight: 44)
            }
            .buttonStyle(.prominent)
            .tint(Theme.accent)
            .foregroundStyle(Theme.ink)
            .disabled(sending)
            .accessibilityIdentifier("chat.question.send")
        }
        .padding(14)
        .background(Theme.raised, in: .rect(cornerRadius: 14))
        .overlay(alignment: .leading) {
            RoundedRectangle(cornerRadius: 2)
                .fill(Theme.warning)
                .frame(width: 3)
                .padding(.vertical, 8)
        }
        .onChange(of: question.id) {
            selected = [:]
            customText = [:]
            usingOther = []
            error = nil
        }
        .accessibilityIdentifier("chat.question.card")
    }

    @ViewBuilder
    private func promptView(_ prompt: ChatPrompt) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            if !prompt.header.isEmpty {
                Text(prompt.header)
                    .font(.caption)
                    .foregroundStyle(Theme.secondary)
            }
            Text(prompt.question)
                .font(.subheadline.weight(.semibold))
                .foregroundStyle(Theme.text)
            if prompt.multiple && !prompt.options.isEmpty {
                Text("Choose one or more")
                    .font(.caption)
                    .foregroundStyle(Theme.tertiary)
            }

            ForEach(prompt.options) { option in
                let isSelected = selected[prompt.index]?.contains(option.index) == true && !usingOther.contains(prompt.index)
                Button {
                    toggle(option: option, in: prompt)
                } label: {
                    HStack(alignment: .top, spacing: 10) {
                        Image(systemName: optionSymbol(multiple: prompt.multiple, selected: isSelected))
                            .foregroundStyle(isSelected ? Theme.accent : Theme.tertiary)
                            .padding(.top, 2)
                        VStack(alignment: .leading, spacing: 2) {
                            Text(option.label)
                                .font(.subheadline.weight(.medium))
                                .foregroundStyle(Theme.text)
                                .multilineTextAlignment(.leading)
                            if !option.description.isEmpty {
                                Text(option.description)
                                    .font(.caption)
                                    .foregroundStyle(Theme.secondary)
                                    .multilineTextAlignment(.leading)
                            }
                        }
                        Spacer(minLength: 0)
                    }
                    .padding(.horizontal, 12)
                    .padding(.vertical, 10)
                    .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
                    .background(isSelected ? Theme.accent.opacity(0.16) : Theme.surface, in: .rect(cornerRadius: 10))
                    .overlay(
                        RoundedRectangle(cornerRadius: 10)
                            .strokeBorder(isSelected ? Theme.accent : Color.clear, lineWidth: 1)
                    )
                }
                .buttonStyle(.plain)
                .accessibilityIdentifier("chat.question.\(prompt.index).option.\(option.index)")
            }

            if prompt.other {
                let showField = prompt.options.isEmpty || usingOther.contains(prompt.index)
                if showField {
                    TextField(
                        prompt.options.isEmpty ? "Enter your answer" : "Other answer",
                        text: Binding(
                            get: { customText[prompt.index] ?? "" },
                            set: { value in
                                customText[prompt.index] = value
                                selected[prompt.index] = []
                                usingOther.insert(prompt.index)
                                error = nil
                            }
                        )
                    )
                    .textFieldStyle(.plain)
                    .padding(.horizontal, 12)
                    .frame(minHeight: 44)
                    .background(Theme.surface, in: .rect(cornerRadius: 10))
                    .overlay(RoundedRectangle(cornerRadius: 10).strokeBorder(Theme.accent, lineWidth: 1))
                    .submitLabel(.done)
                    .accessibilityIdentifier("chat.question.\(prompt.index).other")
                } else {
                    Button {
                        selected[prompt.index] = []
                        usingOther.insert(prompt.index)
                        error = nil
                    } label: {
                        Text("Other…")
                            .font(.subheadline)
                            .foregroundStyle(Theme.secondary)
                            .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
                            .padding(.horizontal, 12)
                            .background(Theme.surface, in: .rect(cornerRadius: 10))
                    }
                    .buttonStyle(.plain)
                    .accessibilityIdentifier("chat.question.\(prompt.index).otherButton")
                }
            }
        }
    }

    private func optionSymbol(multiple: Bool, selected: Bool) -> String {
        if multiple {
            selected ? "checkmark.square.fill" : "square"
        } else {
            selected ? "largecircle.fill.circle" : "circle"
        }
    }

    private func toggle(option: ChatOption, in prompt: ChatPrompt) {
        usingOther.remove(prompt.index)
        var set = selected[prompt.index] ?? []
        if prompt.multiple {
            if set.contains(option.index) { set.remove(option.index) } else { set.insert(option.index) }
        } else {
            set = [option.index]
        }
        selected[prompt.index] = set
        error = nil
    }

    private func submit() {
        var answers: [JSON] = []
        for prompt in question.prompts {
            if usingOther.contains(prompt.index) || prompt.options.isEmpty {
                let text = (customText[prompt.index] ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
                guard !text.isEmpty else {
                    error = "Answer every question before sending."
                    return
                }
                answers.append(["text": .string(text)])
            } else {
                let chosen = (selected[prompt.index] ?? []).sorted()
                guard !chosen.isEmpty else {
                    error = "Answer every question before sending."
                    return
                }
                answers.append(["options": .array(chosen.map { .int(Int64($0)) })])
            }
        }
        sending = true
        error = nil
        Task {
            defer { sending = false }
            do {
                try await store.answer(questionID: question.id, answers: answers)
            } catch {
                self.error = error.localizedDescription
            }
        }
    }
}
