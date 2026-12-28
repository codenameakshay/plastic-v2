import SwiftUI
import UIKit

/// A text box for code and lists. The system's own editor turns quotes and dashes into typographic ones, and then nothing compiles.
/// Undo, Redo and Tab are above the keyboard, because the iPhone keyboard has none of them.
struct CodeEditor: UIViewRepresentable {
    @Binding var text: String
    let label: String
    let identifier: String
    var minHeight: CGFloat = 44
    var monospaced = true
    /// For a value of one line: Return calls this instead of adding a line.
    var onReturn: (() -> Void)?

    func makeCoordinator() -> Coordinator { Coordinator(self) }

    func makeUIView(context: Context) -> UITextView {
        let view = UITextView()
        view.delegate = context.coordinator
        view.smartQuotesType = .no
        view.smartDashesType = .no
        view.smartInsertDeleteType = .no
        view.autocorrectionType = .no
        view.autocapitalizationType = .none
        view.spellCheckingType = .no
        view.inlinePredictionType = .no
        view.returnKeyType = onReturn == nil ? .default : .done
        let size = UIFont.preferredFont(forTextStyle: .footnote).pointSize
        let font = monospaced ? UIFont.monospacedSystemFont(ofSize: size, weight: .regular) : .systemFont(ofSize: size)
        view.font = UIFontMetrics(forTextStyle: .footnote).scaledFont(for: font)
        view.adjustsFontForContentSizeCategory = true
        view.backgroundColor = .clear
        view.textColor = UIColor(Theme.text)
        view.accessibilityLabel = label
        view.accessibilityIdentifier = identifier
        view.inputAccessoryView = bar(for: view)
        view.text = text
        return view
    }

    func updateUIView(_ view: UITextView, context: Context) {
        context.coordinator.editor = self
        view.isEditable = context.environment.isEnabled
        // Setting the text forgets what Undo knows and moves the cursor, so only a change from elsewhere does it.
        if view.text != text { view.text = text }
    }

    /// As high as the text, up to a limit. Longer code scrolls inside the box.
    func sizeThatFits(_ proposal: ProposedViewSize, uiView: UITextView, context: Context) -> CGSize? {
        guard let width = proposal.width, width.isFinite, width > 0 else { return nil }
        let text = uiView.sizeThatFits(CGSize(width: width, height: .greatestFiniteMagnitude)).height
        return CGSize(width: width, height: min(max(text, minHeight), 320))
    }

    private func bar(for view: UITextView) -> UIToolbar {
        func button(_ title: String, _ symbol: String, _ name: String, action: @escaping (UITextView) -> Void) -> UIBarButtonItem {
            let item = UIBarButtonItem(primaryAction: UIAction(title: title, image: UIImage(systemName: symbol)) { [weak view] _ in
                if let view { action(view) }
            })
            item.accessibilityLabel = title
            item.accessibilityIdentifier = "code.\(name)"
            return item
        }
        let bar = UIToolbar(frame: CGRect(x: 0, y: 0, width: 320, height: 44))
        bar.items = [
            button("Undo", "arrow.uturn.backward", "undo") { $0.undoManager?.undo() },
            button("Redo", "arrow.uturn.forward", "redo") { $0.undoManager?.redo() },
            button("Tab", "arrow.right.to.line", "tab") { $0.insertText("  ") },
            .flexibleSpace(),
            button("Hide keyboard", "keyboard.chevron.compact.down", "hide") { $0.resignFirstResponder() },
        ]
        bar.sizeToFit()
        return bar
    }

    final class Coordinator: NSObject, UITextViewDelegate {
        var editor: CodeEditor

        init(_ editor: CodeEditor) { self.editor = editor }

        func textViewDidChange(_ view: UITextView) { editor.text = view.text }

        func textView(_ view: UITextView, shouldChangeTextIn range: NSRange, replacementText text: String) -> Bool {
            guard text == "\n", let onReturn = editor.onReturn else { return true }
            onReturn()
            return false
        }
    }
}
