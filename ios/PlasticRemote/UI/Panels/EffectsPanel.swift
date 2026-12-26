import SwiftUI

/// Searchable catalogue of color looks, built-in film effects, shader presets and transitions,
/// with sample pictures rendered on the Mac.
struct EffectsPanel: View {
    let editor: Editor
    @State private var search = ""
    /// Kept beside the editor, so it survives turning the iPhone.
    private var category: EffectCatalog.Category {
        get { editor.timeline.panelPlace["effects.category"].flatMap(EffectCatalog.Category.init) ?? .all }
        nonmutating set { editor.timeline.panelPlace["effects.category"] = newValue.rawValue }
    }

    var body: some View {
        VStack(spacing: 0) {
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 8) {
                    ForEach(EffectCatalog.Category.allCases) { item in
                        Button { category = item } label: {
                            Text(item.label)
                                .font(.subheadline.weight(category == item ? .semibold : .regular))
                                .foregroundStyle(category == item ? Theme.ink : Theme.text)
                                .padding(.horizontal, 12)
                                .frame(minHeight: 34)
                                .background(category == item ? Theme.accent : Theme.surface, in: Capsule())
                                .frame(minHeight: 44)
                                .contentShape(.rect)
                        }
                        .buttonStyle(.tap)
                        .accessibilityAddTraits(category == item ? .isSelected : [])
                        .accessibilityIdentifier("effects.filter.\(item.rawValue)")
                    }
                }
                .padding(.horizontal, 14)
            }
            EffectCatalog(editor: editor, category: category, search: $search)
        }
        .background(Theme.page)
        .searchable(text: $search, prompt: "Search looks, effects, transitions")
        .onAppear {
            guard let wanted = editor.timeline.adjustTab.flatMap(EffectCatalog.Category.init) else { return }
            category = wanted
            editor.timeline.adjustTab = nil
        }
    }
}

/// The effects themselves, also shown inside the Media panel, which has its own search field.
struct EffectCatalog: View {
    enum Category: String, CaseIterable, Identifiable {
        case all, looks, film, shaders, transitions
        var id: String { rawValue }
        var label: String { rawValue.capitalized }
    }

    let editor: Editor
    let category: Category
    /// Leaves transitions out, for a place that shows them on their own.
    var withoutTransitions = false
    @Binding var search: String
    @Environment(ViewerModel.self) private var viewer: ViewerModel?

    @State private var data: JSON = [:]
    @State private var loaded = false
    @State private var error: String?
    @State private var preview: PresetChoice?
    @State private var cuts: [JSON] = []
    /// The cut that the next transition is for. Empty means the one at the playhead.
    @State private var cut = ""
    /// Effect samples show the picture at this frame, so a moving playhead does not draw all of them again.
    @State private var sampleFrame: Int64 = 0

    private func shows(_ wanted: Category) -> Bool { category == wanted || (category == .all && !(wanted == .transitions && withoutTransitions)) }
    private var looks: [JSON] { shows(.looks) ? data["looks"].array ?? [] : [] }
    private var gradeLayer: Bool { shows(.looks) && data["grade_layer"].bool == true }
    private var film: [JSON] { shows(.film) ? data["effects"]["built_ins"].array ?? [] : [] }
    private var shaders: [(group: String, items: [JSON])] {
        guard shows(.shaders) else { return [] }
        // The order of the groups is the Mac's.
        return (data["effects"]["shaders"].array ?? []).reduce(into: []) { groups, effect in
            let group = effect["group"].string ?? "Shaders"
            if let at = groups.firstIndex(where: { $0.group == group }) { groups[at].items.append(effect) } else { groups.append((group, [effect])) }
        }
    }
    private var transitions: [JSON] { shows(.transitions) ? data["transitions"].array ?? [] : [] }
    private var isEmpty: Bool { looks.isEmpty && !gradeLayer && film.isEmpty && shaders.isEmpty && transitions.isEmpty }

    var body: some View {
        VStack(spacing: 0) {
            PresetPreviewCard(editor: editor, choice: $preview)
            List {
                // An effect that was just added is the selected clip.
                if shows(.shaders) || shows(.film), editor.primary?.kind == .shader {
                    Section {
                        Button("Change the selected effect", systemImage: "wand.and.stars") { editor.timeline.open(.inspector, tab: "source") }
                            .frame(minHeight: 44)
                            .listRowBackground(Theme.surface)
                            .accessibilityIdentifier("effects.openShader")
                    }
                }
                if gradeLayer {
                    Section {
                        Button("Add color grade layer", systemImage: "slider.horizontal.3") {
                            editor.applyPreset("edit.media.grade_layer", [:], done: "Added a color grade layer.") { _ in
                                editor.timeline.open(.inspector, tab: "colour")
                            }
                        }
                        .frame(minHeight: 44)
                        .listRowBackground(Theme.surface)
                        .accessibilityIdentifier("effects.addGradeLayer")
                    }
                }
                if !looks.isEmpty { grid("Color looks", looks, tile: lookTile) }
                if !film.isEmpty { grid("Film and texture", film, tile: effectTile) }
                ForEach(shaders, id: \.group) { group in grid(group.group, group.items, tile: effectTile) }
                if !transitions.isEmpty {
                    Section {
                        Picker("Cut", selection: $cut) {
                            Text("At the playhead").tag("")
                            ForEach(cuts, id: \.self) { item in
                                Text(cutLabel(item)).tag(item["id"].string ?? "")
                            }
                        }
                        .frame(minHeight: 44)
                        .listRowBackground(Theme.surface)
                        .accessibilityIdentifier("effects.cut")
                    } footer: {
                        if cuts.isEmpty { Text("A transition needs two clips that touch.") }
                    }
                }
                ForEach(transitions, id: \.self) { group in
                    grid(group["group"].string ?? "Transitions", group["items"].array ?? [], tile: transitionTile)
                }
            }
            .scrollContentBackground(.hidden)
            .overlay {
                if let error {
                    ContentUnavailableView("Couldn't load effects", systemImage: "exclamationmark.triangle", description: Text(error))
                } else if !loaded {
                    ProgressView()
                } else if isEmpty {
                    ContentUnavailableView {
                        Label(category == .transitions ? "No transitions match" : "No effects match", systemImage: "camera.filters")
                    } actions: {
                        Button("Clear search") { search = "" }.buttonStyle(.quiet)
                    }
                }
            }
        }
        .background(Theme.page)
        .foregroundStyle(Theme.text)
        .onAppear { sampleFrame = editor.player.frame }
        .task(id: search) { await load() }
        .task(id: editor.doc.revision) { await loadCuts() }
        .onChange(of: cut) { _, id in
            preview?.cut = id.isEmpty ? nil : id
            if let at = cuts.first(where: { $0["id"].string == id })?["at"].int { editor.player.seek(at / max(editor.doc.canvas.frame, 1)) }
        }
    }

    private func grid(_ title: String, _ items: [JSON], tile: @escaping (JSON) -> PresetTile) -> some View {
        Section(title) {
            LazyVGrid(columns: [GridItem(.adaptive(minimum: 108), spacing: 10)], spacing: 6) {
                ForEach(items, id: \.self) { tile($0) }
            }
            .padding(.vertical, 4)
            .listRowBackground(Theme.surface)
        }
    }

    private func lookTile(_ look: JSON) -> PresetTile {
        let id = look["id"].string ?? "", label = look["label"].string ?? id
        return PresetTile(label: label, sample: viewer?.sampleStore(for: editor.link).lookSample(project: editor.id, look: id),
                          identifier: "effects.look.\(id)") {
            editor.applyPreset("edit.media.look_apply", ["look": .string(id), "items": .array(editor.selection.sorted().map(JSON.string))], done: "Applied \(label).")
        } preview: {
            preview = PresetChoice(kind: "look", id: id, label: label)
        }
    }

    private func effectTile(_ effect: JSON) -> PresetTile {
        let id = effect["id"].string ?? "", label = effect["label"].string ?? id
        return PresetTile(label: label, sample: viewer?.sampleStore(for: editor.link).effectSample(project: editor.id, kind: id, frame: sampleFrame),
                          identifier: "effects.item.\(id)") {
            editor.applyPreset("edit.media.effect_apply", ["kind": .string(id), "selected": editor.lead.map(JSON.string) ?? .null], done: "Added \(label).")
        } preview: {
            preview = PresetChoice(kind: "effect", id: id, label: label)
        }
    }

    private func transitionTile(_ item: JSON) -> PresetTile {
        let id = item["id"].string ?? "", label = item["label"].string ?? id
        return PresetTile(label: label, sample: viewer?.sampleStore(for: editor.link).transitionSample(project: editor.id, preset: id),
                          identifier: "effects.transition.\(id)") {
            var params: JSON = ["preset": .string(id)]
            if !cut.isEmpty { params["cut"] = .string(cut) } else if let lead = editor.lead { params["selected"] = .string(lead) }
            editor.applyPreset("edit.media.transition_apply", params, done: "Applied \(label).")
        } preview: {
            preview = PresetChoice(kind: "transition", id: id, label: label, cut: cut.isEmpty ? nil : cut)
        }
    }

    private func cutLabel(_ item: JSON) -> String {
        let frame = (item["at"].int ?? 0) / max(editor.doc.canvas.frame, 1)
        return "\(timecode(frame, fps: editor.doc.canvas.fps)) · \(item["from"].string ?? "") → \(item["to"].string ?? "")"
    }

    private func load() async {
        do {
            let answer = try await editor.link.ask("media.catalog", ["kind": "all", "search": .string(search)], repeats: true)
            guard !Task.isCancelled else { return }
            data = answer
            error = nil
        } catch { self.error = error.localizedDescription }
        loaded = true
    }

    private func loadCuts() async {
        guard !withoutTransitions, let answer = try? await editor.ask("media.cuts") else { return }
        cuts = answer["cuts"].array ?? []
        if !cuts.contains(where: { $0["id"].string == cut }) { cut = "" }
    }
}
