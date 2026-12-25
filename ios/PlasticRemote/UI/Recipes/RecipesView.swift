import SwiftUI

nonisolated struct RecipeSummary: Identifiable, Equatable, Sendable {
    let json: JSON
    var id: String { json["id"].string ?? "" }
    var name: String { json["name"].string ?? id }
    var kind: String { json["kind"].string ?? "edit" }
    var kindLabel: String { json["kind_label"].string ?? "Edit template" }
    var group: String { json["group"].string ?? "Edit templates" }
    var inputCount: Int { Int(json["input_count"].int ?? 0) }
    var formatLabel: String { json["format_label"].string ?? kindLabel }
    var fixed: Bool { json["fixed"].bool ?? false }
    var palette: [UInt32] {
        let colors = (json["palette"].array ?? []).compactMap { $0.int.map { UInt32(truncatingIfNeeded: $0) } }
        return colors.count == 4 ? colors : [0x222530, 0x3c5468, 0x53958a, 0xc3ab79]
    }
}

struct RecipesView: View {
    let link: MacLink
    let projects: [ProjectCard]
    let onOpenProject: (ProjectCard, String) -> Void

    @Environment(\.dismiss) private var dismiss
    @State private var recipes: [RecipeSummary] = []
    @State private var search = ""
    @State private var kind = "all"
    @State private var length = "any"
    @State private var aspect = "any"
    @State private var loaded = false
    @State private var error: String?

    private let kinds = [("all", "All"), ("edit", "Edits"), ("grade", "Grades"), ("scene", "Scenes")]
    private let columns = [GridItem(.adaptive(minimum: 160), spacing: 12)]

    private var hasFilters: Bool {
        !search.isEmpty || kind != "all" || length != "any" || aspect != "any"
    }

    private var grouped: [(group: String, items: [RecipeSummary])] {
        var order: [String] = []
        var map: [String: [RecipeSummary]] = [:]
        for recipe in recipes {
            if map[recipe.group] == nil { order.append(recipe.group) }
            map[recipe.group, default: []].append(recipe)
        }
        return order.map { ($0, map[$0] ?? []) }
    }

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 16) {
                    ScrollView(.horizontal, showsIndicators: false) {
                        HStack(spacing: 8) {
                            ForEach(kinds, id: \.0) { value, label in
                                Button(label) { kind = value }
                                    .buttonStyle(.borderedProminent)
                                    .tint(kind == value ? Theme.accent : Theme.raised)
                                    .foregroundStyle(kind == value ? Theme.ink : Theme.text)
                                    .frame(minHeight: 44)
                                    .accessibilityIdentifier("recipes.kind.\(value)")
                            }
                            Menu {
                                Picker("Length", selection: $length) {
                                    Text("Any length").tag("any")
                                    Text("18.4 seconds").tag("fixed")
                                    Text("Flexible").tag("flexible")
                                }
                            } label: {
                                Label(length == "any" ? "Length" : (length == "fixed" ? "18.4 s" : "Flexible"), systemImage: "clock")
                                    .font(.subheadline)
                                    .padding(.horizontal, 12).frame(minHeight: 44)
                                    .background(Theme.surface, in: RoundedRectangle(cornerRadius: 10))
                            }
                            .accessibilityIdentifier("recipes.length")

                            Menu {
                                Picker("Aspect", selection: $aspect) {
                                    Text("Any aspect").tag("any")
                                    Text("4:3").tag("fixed")
                                    Text("Flexible").tag("flexible")
                                }
                            } label: {
                                Label(aspect == "any" ? "Aspect" : (aspect == "fixed" ? "4:3" : "Flexible"), systemImage: "aspectratio")
                                    .font(.subheadline)
                                    .padding(.horizontal, 12).frame(minHeight: 44)
                                    .background(Theme.surface, in: RoundedRectangle(cornerRadius: 10))
                            }
                            .accessibilityIdentifier("recipes.aspect")
                        }
                        .padding(.horizontal, 16)
                    }

                    ForEach(grouped, id: \.group) { section in
                        VStack(alignment: .leading, spacing: 10) {
                            Text(section.group)
                                .font(.headline)
                                .padding(.horizontal, 16)
                            LazyVGrid(columns: columns, spacing: 12) {
                                ForEach(section.items) { recipe in
                                    NavigationLink {
                                        RecipeDetailView(link: link, recipe: recipe, projects: projects) { project, prompt in
                                            dismiss()
                                            onOpenProject(project, prompt)
                                        }
                                    } label: {
                                        RecipeCard(recipe: recipe)
                                    }
                                    .buttonStyle(.plain)
                                    .accessibilityIdentifier("recipes.card.\(recipe.id)")
                                }
                            }
                            .padding(.horizontal, 16)
                        }
                    }
                }
                .padding(.vertical, 12)
            }
            .background(Theme.page)
            .searchable(text: $search, prompt: "Search recipes")
            .overlay {
                if !loaded {
                    ProgressView("Loading recipes…")
                } else if let error, recipes.isEmpty {
                    ContentUnavailableView("Couldn't load recipes", systemImage: "sparkles.rectangle.stack", description: Text(error))
                } else if recipes.isEmpty {
                    ContentUnavailableView {
                        Label("No recipes found", systemImage: "magnifyingglass")
                    } description: {
                        Text("Try another search or clear the filters.")
                    } actions: {
                        if hasFilters {
                            Button("Clear filters") {
                                search = ""
                                kind = "all"
                                length = "any"
                                aspect = "any"
                            }
                            .accessibilityIdentifier("recipes.clear")
                        }
                    }
                }
            }
            .navigationTitle("Recipes")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Done") { dismiss() } }
            }
            .task(id: "\(search)|\(kind)|\(length)|\(aspect)") {
                await load()
            }
        }
    }

    private func load() async {
        do {
            var params: JSON = [
                "kind": .string(kind),
                "length": .string(length),
                "aspect": .string(aspect),
            ]
            if !search.trimmingCharacters(in: .whitespaces).isEmpty {
                params["query"] = .string(search)
            }
            let reply = try await link.ask("recipes.list", params, repeats: true)
            recipes = (reply["recipes"].array ?? []).map(RecipeSummary.init)
            error = nil
            loaded = true
        } catch {
            self.error = error.localizedDescription
            loaded = true
        }
    }
}

private struct RecipeCard: View {
    let recipe: RecipeSummary

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            RecipeThumbnail(recipe: recipe)
                .frame(height: 68)
                .clipShape(RoundedRectangle(cornerRadius: 8))
            Text(recipe.name)
                .font(.subheadline.weight(.semibold))
                .foregroundStyle(Theme.text)
                .lineLimit(1)
            Text("\(recipe.formatLabel) · \(recipe.inputCount) \(recipe.inputCount == 1 ? "input" : "inputs")")
                .font(.caption)
                .foregroundStyle(Theme.tertiary)
                .lineLimit(1)
        }
        .padding(10)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Theme.surface, in: RoundedRectangle(cornerRadius: 12))
    }
}

struct RecipeThumbnail: View {
    let recipe: RecipeSummary

    var body: some View {
        let colors = recipe.palette.map(Color.init(hex:))
        ZStack(alignment: .bottomLeading) {
            if recipe.kind == "edit" {
                VStack(spacing: 3) {
                    ForEach(0..<3, id: \.self) { row in
                        HStack(spacing: 3) {
                            let widths: [CGFloat] = row == 0 ? [2, 1, 3] : (row == 1 ? [1, 3, 2] : [3, 2, 1])
                            ForEach(0..<3, id: \.self) { col in
                                RoundedRectangle(cornerRadius: 2)
                                    .fill(colors[min(row + 1, 3)])
                                    .frame(maxWidth: .infinity)
                                    .layoutPriority(Double(widths[col]))
                            }
                        }
                    }
                }
                .padding(6)
                .background(colors[0])
            } else {
                HStack(spacing: 0) {
                    ForEach(0..<4, id: \.self) { i in
                        colors[i]
                    }
                }
            }
            Image(systemName: recipe.kind == "grade" ? "camera.filters" : (recipe.kind == "scene" ? "photo" : "film"))
                .font(.system(size: 11, weight: .semibold))
                .foregroundStyle(.white)
                .frame(width: 22, height: 22)
                .background(.black.opacity(0.6), in: RoundedRectangle(cornerRadius: 5))
                .padding(6)
        }
    }
}
