import SwiftUI

/// Footage that is already on the Mac: its media folders and drives. Nothing is uploaded.
struct MacFilesSheet: View {
    let editor: Editor
    @State var places: Bool
    @State private var ticked: [MacFile] = []
    @State private var path: [MacFile] = []
    @State private var error: String?
    @State private var busy = false
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack(path: $path) {
            MacFolder(editor: editor, folder: nil, ticked: $ticked, dismiss: { dismiss() })
                .navigationDestination(for: MacFile.self) { MacFolder(editor: editor, folder: $0, ticked: $ticked, dismiss: { dismiss() }) }
        }
        .safeAreaInset(edge: .bottom) {
            if !ticked.isEmpty {
                VStack(spacing: 6) {
                    if let error { Text(error).font(.footnote).foregroundStyle(Theme.error) }
                    Toggle("Add at the playhead", isOn: $places).font(.subheadline).frame(minHeight: 44)
                        .accessibilityIdentifier("mac.place")
                    Button(ticked.count == 1 ? "Add 1 file" : "Add \(ticked.count) files") { Task { await add() } }
                        .buttonStyle(.prominent).controlSize(.large).disabled(busy)
                        .accessibilityIdentifier("mac.add")
                }
                .padding(.horizontal, 16).padding(.vertical, 8)
                .background(Theme.surface)
            }
        }
    }

    private func add() async {
        busy = true
        defer { busy = false }
        do {
            _ = try await editor.jobs.start("media.import_from_mac", [
                "project": .string(editor.id), "files": .array(ticked.map { .string($0.id) }), "place": .bool(places), "at": .int(editor.playhead),
            ])
            dismiss()
        } catch { self.error = error.localizedDescription }
    }
}

/// Picks one folder on the Mac to search in.
struct MacFolderPicker: View {
    let editor: Editor
    var action = "Search in"
    let choose: (MacFile) -> Void
    @State private var path: [MacFile] = []
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack(path: $path) {
            MacFolder(editor: editor, folder: nil, ticked: nil, dismiss: { dismiss() })
                .navigationDestination(for: MacFile.self) { folder in
                    MacFolder(editor: editor, folder: folder, ticked: nil, dismiss: { dismiss() })
                        .safeAreaInset(edge: .bottom) {
                            Button("\(action) \(folder.name)") {
                                choose(folder)
                                dismiss()
                            }
                            .buttonStyle(.prominent).controlSize(.large).padding(8)
                            .accessibilityIdentifier("mac.chooseFolder")
                        }
                }
        }
    }
}

/// Picks one file on the Mac. A tap on it is the choice.
struct MacFilePicker: View {
    let editor: Editor
    /// `lut` lists `.cube` files instead of media.
    var kind: String?
    let choose: (MacFile) -> Void
    @State private var path: [MacFile] = []
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack(path: $path) {
            folder(nil).navigationDestination(for: MacFile.self) { folder($0) }
        }
    }

    private func folder(_ folder: MacFile?) -> some View {
        MacFolder(editor: editor, folder: folder, ticked: nil, dismiss: { dismiss() }, kind: kind) { file in
            choose(file)
            dismiss()
        }
    }
}

private struct MacFolder: View {
    let editor: Editor
    /// `nil` shows the places to start from.
    let folder: MacFile?
    /// `nil` shows folders only, unless `pick` takes a file.
    let ticked: Binding<[MacFile]>?
    let dismiss: () -> Void
    /// What to list instead of media.
    var kind: String?
    /// Takes the file that was tapped. Without it, files have ticks.
    var pick: ((MacFile) -> Void)?
    @State private var folders: [MacFile] = []
    @State private var files: [MacFile] = []
    @State private var more = false
    @State private var loaded = false
    @State private var error: String?
    @State private var search = ""

    private func shown(_ list: [MacFile]) -> [MacFile] { search.isEmpty ? list : list.filter { $0.name.localizedStandardContains(search) } }

    var body: some View {
        List {
            ForEach(shown(folders)) { item in
                NavigationLink(value: item) { Label(item.name, systemImage: "folder").frame(minHeight: 44) }
                    .accessibilityIdentifier("mac.folder.\(item.name)")
            }
            .listRowBackground(Theme.surface)
            if !foldersOnly {
                ForEach(shown(files)) { file in
                    let on = ticked?.wrappedValue.contains(file) == true
                    Button {
                        if let pick { pick(file) }
                        else if on { ticked?.wrappedValue.removeAll { $0 == file } } else { ticked?.wrappedValue.append(file) }
                    } label: {
                        HStack(spacing: 12) {
                            Image(systemName: kind == "lut" ? "camera.filters" : file.symbol).foregroundStyle(Theme.tertiary).frame(width: 24)
                            VStack(alignment: .leading, spacing: 2) {
                                Text(file.name).foregroundStyle(Theme.text).lineLimit(2)
                                Text([file.bytes.map(formatBytes), file.modified?.formatted(date: .abbreviated, time: .shortened)].compactMap { $0 }.joined(separator: " · "))
                                    .font(.caption).foregroundStyle(Theme.tertiary)
                            }
                            Spacer(minLength: 0)
                            if ticked != nil { Image(systemName: on ? "checkmark.circle.fill" : "circle").foregroundStyle(on ? Theme.accent : Theme.tertiary) }
                        }
                        .frame(minHeight: 44)
                    }
                    .accessibilityAddTraits(on ? .isSelected : [])
                    .accessibilityIdentifier("mac.file.\(file.name)")
                }
                .listRowBackground(Theme.surface)
            }
            if more { Text("This folder holds more than is shown. Search by name on your Mac, or open a smaller folder.").font(.footnote).foregroundStyle(Theme.tertiary).listRowBackground(Color.clear) }
        }
        .scrollContentBackground(.hidden)
        .background(Theme.page)
        .overlay {
            if let error { ContentUnavailableView("Couldn't open this folder", systemImage: "folder", description: Text(error)) }
            else if !loaded { ProgressView() }
            else if folders.isEmpty && (foldersOnly || files.isEmpty) {
                ContentUnavailableView(foldersOnly ? "No folders inside" : kind == "lut" ? "No .cube files in this folder" : "No media in this folder", systemImage: "folder")
            }
        }
        .navigationTitle(folder?.name ?? "On your Mac")
        .navigationBarTitleDisplayMode(.inline)
        .searchable(text: $search, prompt: "Search this folder")
        .toolbar { ToolbarItem(placement: .topBarTrailing) { Button("Close", action: dismiss) } }
        .task { await load() }
    }

    private var foldersOnly: Bool { ticked == nil && pick == nil }

    private func load() async {
        do {
            var params: JSON = [:]
            if let folder { params["folder"] = .string(folder.id) }
            if let kind { params["kind"] = .string(kind) }
            let answer = try await editor.link.ask("media.mac_files", params, repeats: true)
            folders = (answer["folders"].array ?? []).map(MacFile.init)
            files = (answer["files"].array ?? []).map(MacFile.init)
            more = answer["more"].bool ?? false
            error = nil
        } catch { self.error = error.localizedDescription }
        loaded = true
    }
}
