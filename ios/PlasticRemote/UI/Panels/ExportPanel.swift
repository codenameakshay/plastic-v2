import SwiftUI

struct ExportPanel: View {
    let editor: Editor
    /// The editor's own store. Without one the panel makes its own and forgets it when it closes.
    var store: ExportStore?

    var body: some View {
        if let store { ExportPages(store: store) }
        else { Once { ExportStore(editor: editor) } content: { ExportPages(store: $0) } }
    }
}

private struct ExportPages: View {
    let store: ExportStore
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        VStack(spacing: 0) {
            Picker("Section", selection: Binding(
                get: { store.showExportsTab },
                set: { store.showExportsTab = $0 }
            )) {
                Text("Export").tag(false)
                Text(store.exports.isEmpty ? "Files" : "Files (\(store.exports.count))").tag(true)
            }
            .pickerStyle(.segmented)
            .padding(.horizontal, 16)
            .padding(.vertical, 8)
            .accessibilityIdentifier("export.tabs")

            if let error = store.error {
                HStack(spacing: 8) {
                    Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(Theme.error)
                    Text(error).font(.caption).foregroundStyle(Theme.error)
                    Spacer()
                }
                .padding(.horizontal, 16)
                .padding(.vertical, 8)
                .background(Theme.error.opacity(0.12))
                .accessibilityIdentifier("export.error")
            }

            if store.showExportsTab {
                ExportLibraryView(store: store)
            } else {
                content
            }
        }
        .background(Theme.page)
        // Runs again after a reconnect, an edit and the end of an export, so nothing here is older than the project.
        .task(id: store.syncKey) { await store.sync() }
        .onAppear { ExportDelivery.shared.watched = store.editor.id }
        .onDisappear {
            ExportDelivery.shared.watched = nil
            store.leave()
        }
    }

    @ViewBuilder
    private var content: some View {
        switch store.phase {
        case .checking:
            ExportCheckingView(store: store)
        case .warnings(let result):
            ExportWarningsView(store: store, result: result)
        case .missing(let missing):
            ExportMissingView(store: store, listed: missing)
        case .job(let id):
            if let outcome = store.outcome(of: id) { ExportOutcomeView(store: store, outcome: outcome) { dismiss() } }
            else { ExportRunningView(store: store, jobID: id) { dismiss() } }
        case .form:
            if let catalogue = store.catalogue {
                ExportFormView(store: store, catalogue: catalogue)
            } else if store.loading {
                ProgressView("Loading export options…").frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                ContentUnavailableView {
                    Label("Could not load export options", systemImage: "exclamationmark.triangle")
                } description: {
                    Text(store.error ?? "Check your connection to your Mac.")
                } actions: {
                    Button("Try again") { Task { await store.sync() } }
                        .buttonStyle(.prominent)
                }
            }
        }
    }
}
