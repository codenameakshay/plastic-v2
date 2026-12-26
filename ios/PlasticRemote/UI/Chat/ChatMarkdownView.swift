import SwiftUI

struct ChatMarkdownView: View {
    let text: String
    let onTimestamp: (Double) -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            ForEach(Array(ChatMarkdown.blocks(from: text).enumerated()), id: \.offset) { _, block in
                switch block {
                case .text(let chunk):
                    Text(ChatMarkdown.attributed(chunk))
                        .font(.body)
                        .foregroundStyle(Theme.text)
                        .tint(Theme.accent)
                        .textSelection(.enabled)
                        .environment(\.openURL, OpenURLAction { url in
                            guard url.scheme == "plastic-seek",
                                  let seconds = Double(url.host() ?? "") else {
                                return .systemAction
                            }
                            onTimestamp(seconds)
                            return .handled
                        })
                case .code(let language, let body):
                    VStack(alignment: .leading, spacing: 0) {
                        if let language, !language.isEmpty {
                            Text(language)
                                .font(.caption2.weight(.medium))
                                .foregroundStyle(Theme.tertiary)
                                .padding(.horizontal, 12)
                                .padding(.top, 8)
                        }
                        ScrollView(.horizontal, showsIndicators: true) {
                            Text(body)
                                .font(.callout.monospaced())
                                .foregroundStyle(Theme.text)
                                .textSelection(.enabled)
                                .padding(.horizontal, 12)
                                .padding(.vertical, 10)
                        }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .background(Theme.page, in: .rect(cornerRadius: 10))
                    .overlay(RoundedRectangle(cornerRadius: 10).strokeBorder(Theme.raised, lineWidth: 1))
                }
            }
        }
    }
}
