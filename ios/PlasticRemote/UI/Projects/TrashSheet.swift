import SwiftUI

struct TrashSheet: View {
    let link: MacLink
    let onChanged: () -> Void

    @Environment(\.dismiss) private var dismiss
    @State private var items: [TrashedProject] = []
    @State private var loaded = false
    @State private var error: String?
    @State private var confirmEmpty = false

    var body: some View {
        NavigationStack {
            List {
                if let error, !items.isEmpty { Text(error).font(.footnote).foregroundStyle(Theme.error).listRowBackground(Theme.surface) }
                ForEach(items) { item in
                    HStack(spacing: 12) {
                        VStack(alignment: .leading, spacing: 3) {
                            Text(item.name).font(.headline).lineLimit(1)
                            HStack(spacing: 8) {
                                if let deleted = item.deletedAt {
                                    Text(deleted, format: .relative(presentation: .named))
                                }
                                if let duration = item.duration {
                                    Text(clockText(duration))
                                }
                                if let size = item.sizeText { Text(size) }
                            }
                            .font(.caption)
                            .foregroundStyle(Theme.tertiary)
                        }
                        Spacer(minLength: 0)
                        Button("Restore") { Task { await restore(item) } }
                            .buttonStyle(.prominent)
                            .frame(minHeight: 44)
                            .accessibilityIdentifier("trash.restore.\(item.id)")
                    }
                    .listRowBackground(Theme.surface)
                    .swipeActions(edge: .trailing) {
                        Button("Delete", role: .destructive) { Task { await remove(item) } }
                    }
                }
            }
            .scrollContentBackground(.hidden)
            .background(Theme.page)
            .overlay {
                if let error, items.isEmpty {
                    ContentUnavailableView("Can't load Trash", systemImage: "exclamationmark.triangle", description: Text(error))
                } else if !loaded {
                    ProgressView()
                } else if items.isEmpty {
                    ContentUnavailableView("Trash is empty", systemImage: "trash")
                }
            }
            .navigationTitle("Deleted Projects")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Done") { dismiss() } }
                if !items.isEmpty {
                    ToolbarItem(placement: .destructiveAction) {
                        Button("Empty") { confirmEmpty = true }
                            .foregroundStyle(Theme.error)
                            .accessibilityIdentifier("trash.empty")
                    }
                }
            }
            .confirmationDialog("Delete all projects in Trash forever?", isPresented: $confirmEmpty, titleVisibility: .visible) {
                Button("Empty Trash", role: .destructive) { Task { await emptyAll() } }
                Button("Cancel", role: .cancel) {}
            } message: {
                Text("Linked original media files outside those bundles stay on your Mac.")
            }
            .task { await load() }
        }
    }

    private func load() async {
        do {
            items = (try await link.ask("library.trash", repeats: true)["trash"].array ?? []).map(TrashedProject.init)
            error = nil
            loaded = true
        } catch {
            self.error = error.localizedDescription
            loaded = true
        }
    }

    private func restore(_ item: TrashedProject) async {
        do {
            _ = try await link.ask("library.restore", ["trash_id": .string(item.id)])
            items.removeAll { $0.id == item.id }
            onChanged()
        } catch {
            self.error = error.localizedDescription
        }
    }

    private func remove(_ item: TrashedProject) async {
        do {
            _ = try await link.ask("library.empty_trash", ["trash_id": .string(item.id)])
            items.removeAll { $0.id == item.id }
            onChanged()
        } catch {
            self.error = error.localizedDescription
        }
    }

    private func emptyAll() async {
        do {
            _ = try await link.ask("library.empty_trash")
            items = []
            onChanged()
        } catch {
            self.error = error.localizedDescription
        }
    }
}
