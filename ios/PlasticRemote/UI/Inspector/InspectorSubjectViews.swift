import PhotosUI
import SwiftUI

// MARK: Picking a point

/// Work on the Mac that needs a point in the picture first.
struct PointRequest: Identifiable {
    let id = UUID()
    let method: String
    let params: JSON
    let label: String
    /// The clip to tap on: `title`, and `width` as a part of the canvas width.
    let shown: JSON
}

/// The frame at the playhead, with a box to put on what the Mac should follow.
struct PointPickSheet: View {
    let editor: Editor
    let request: PointRequest
    /// Starts the work. Returns the reason when the Mac refused.
    let start: (JSON) async -> String?
    @Environment(\.dismiss) private var dismiss

    @State private var image: UIImage?
    @State private var frame: Int64 = 0
    @State private var point = CGPoint(x: 0.5, y: 0.5)
    /// The side of the box as a part of the clip's width.
    @State private var size = 0.06
    @State private var problem: String?
    @State private var starting = false

    var body: some View {
        NavigationStack {
            VStack(spacing: 16) {
                Text("Put the box on a spot with detail on \(request.shown["title"].string ?? "the clip"), such as an eye or a logo.")
                    .font(.subheadline)
                    .foregroundStyle(Theme.secondary)
                    .multilineTextAlignment(.center)
                GeometryReader { proxy in
                    let side = max(size * (request.shown["width"].double ?? 1) * proxy.size.width, 6)
                    ZStack {
                        Color.black
                        if let image { Image(uiImage: image).resizable().scaledToFit() } else { ProgressView() }
                        ZStack {
                            Rectangle().stroke(.black, lineWidth: 4)
                            Rectangle().stroke(Theme.accent, lineWidth: 2)
                            Circle().fill(Theme.accent).frame(width: 4, height: 4)
                        }
                        .frame(width: side, height: side)
                        .position(x: point.x * proxy.size.width, y: point.y * proxy.size.height)
                    }
                    .contentShape(.rect)
                    .gesture(DragGesture(minimumDistance: 0).onChanged { drag in
                        point = CGPoint(x: min(max(drag.location.x / max(proxy.size.width, 1), 0), 1), y: min(max(drag.location.y / max(proxy.size.height, 1), 0), 1))
                    })
                }
                .aspectRatio(max(editor.doc.canvas.aspect, 0.2), contentMode: .fit)
                .clipShape(.rect(cornerRadius: 8))
                .accessibilityElement()
                .accessibilityLabel("Picture. The box is at \(Int(point.x * 100)) percent across and \(Int(point.y * 100)) percent down.")
                .accessibilityActions {
                    Button("Move left") { move(-0.05, 0) }
                    Button("Move right") { move(0.05, 0) }
                    Button("Move up") { move(0, -0.05) }
                    Button("Move down") { move(0, 0.05) }
                }
                .accessibilityIdentifier("pick.picture")
                HStack(spacing: 12) {
                    Text("Size").font(.subheadline)
                    Slider(value: $size, in: 0.02...0.3)
                        .tint(Theme.accent)
                        .accessibilityLabel("Size of the box")
                        .accessibilityIdentifier("pick.size")
                }
                if let problem { Text(problem).font(.footnote).foregroundStyle(Theme.error) }
                Button {
                    starting = true
                    Task {
                        problem = await start(["frame": .int(frame), "x": .number(point.x), "y": .number(point.y), "size": .number(size)])
                        starting = false
                        if problem == nil { dismiss() }
                    }
                } label: {
                    Text(starting ? "Starting…" : "Follow this spot").frame(maxWidth: .infinity, minHeight: 32)
                }
                .buttonStyle(.prominent)
                .disabled(starting || image == nil)
                .accessibilityIdentifier("pick.start")
                Spacer(minLength: 0)
            }
            .padding(16)
            .background(Theme.page)
            .foregroundStyle(Theme.text)
            .navigationTitle("Follow a point")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } } }
        }
        .task {
            editor.player.pause()
            frame = editor.player.frame
            image = await SampleArt(link: editor.link).fetchFrameImage(project: editor.id, frame: frame, compare: nil, item: nil)
            if image == nil { problem = "Your Mac could not draw this frame. Close this and try another one." }
        }
    }

    private func move(_ dx: Double, _ dy: Double) {
        point = CGPoint(x: min(max(point.x + dx, 0), 1), y: min(max(point.y + dy, 0), 1))
    }
}

// MARK: Matching a look

struct MatchLookRow: View {
    let editor: Editor
    let model: InspectorModel
    let control: JSON
    @State private var open = false

    var body: some View {
        InspectorActionRow(control: control, busy: model.jobs(editor).contains(where: \.isRunning)) { open = true }
            .sheet(isPresented: $open) {
                Once { ArtStore(link: editor.link) } content: { art in
                    MatchLookSheet(editor: editor, model: model, control: control, art: art)
                }
            }
    }
}

/// Picks a picture from the project, or adds one from Photos, and how strongly to follow it.
private struct MatchLookSheet: View {
    let editor: Editor
    let model: InspectorModel
    let control: JSON
    let art: ArtStore
    @Environment(\.dismiss) private var dismiss
    @State private var strength: Double?
    @State private var chosen: String?
    @State private var problem: String?
    @State private var showPhotos = false
    @State private var photos: [PhotosPickerItem] = []

    var body: some View {
        let limits = control["strength"]
        let amount = strength ?? limits["value"].double ?? 1
        NavigationStack {
            List {
                Section {
                    ForEach(control["media"].array ?? [], id: \.["id"]) { media in
                        let id = media["id"].string ?? ""
                        Button { chosen = id } label: {
                            HStack(spacing: 12) {
                                ZStack {
                                    RoundedRectangle(cornerRadius: 6).fill(Theme.raised)
                                    if let poster = art.mediaPoster(project: editor.id, media: id) { Image(uiImage: poster).resizable().scaledToFill() }
                                }
                                .frame(width: 72, height: 44)
                                .clipShape(.rect(cornerRadius: 6))
                                Text(media["name"].string ?? id).font(.subheadline).lineLimit(2)
                                Spacer(minLength: 0)
                                if chosen == id { Image(systemName: "checkmark").foregroundStyle(Theme.accent) }
                            }
                            .contentShape(.rect)
                        }
                        .buttonStyle(.plain)
                        .accessibilityAddTraits(chosen == id ? .isSelected : [])
                        .accessibilityIdentifier("match.media.\(id)")
                    }
                    Button("Add from Photos…", systemImage: "photo.on.rectangle") { showPhotos = true }
                        .accessibilityIdentifier("match.photos")
                } footer: {
                    Text("The colour sliders move toward the look of this picture. You can change them afterwards.")
                }
                Section("Strength") {
                    HStack {
                        Slider(value: Binding(get: { amount }, set: { strength = $0 }), in: (limits["min"].double ?? 0)...(limits["max"].double ?? 1))
                            .accessibilityLabel("Strength")
                            .accessibilityIdentifier("match.strength")
                        Text("\(Int((amount * 100).rounded()))%").monospacedDigit().frame(minWidth: 48, alignment: .trailing)
                    }
                }
                if let problem { Text(problem).font(.footnote).foregroundStyle(Theme.error) }
            }
            .navigationTitle("Match a picture")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Match") {
                        guard let chosen else { return }
                        Task {
                            problem = await model.start(editor, "subject.match_look", ["media": .string(chosen), "strength": .number(amount)])
                            if problem == nil { dismiss() }
                        }
                    }
                    .disabled(chosen == nil)
                    .accessibilityIdentifier("match.start")
                }
            }
            .photosPicker(isPresented: $showPhotos, selection: $photos, maxSelectionCount: 1, matching: .images, preferredItemEncoding: .current)
            .onChange(of: photos) { _, picked in
                guard !picked.isEmpty else { return }
                photos = []
                problem = nil
                Task {
                    let added = await Uploads.shared.enqueue(photos: picked, projectID: editor.id)
                    if added.isEmpty { problem = "Photos could not hand over this picture." }
                }
            }
        }
    }
}

// MARK: Reshaping

struct ReframeView: View {
    let editor: Editor
    let model: InspectorModel
    let control: JSON
    @State private var shape = ""
    @State private var follow = false
    @State private var copy = false

    var body: some View {
        let shapes = (control["options"].array ?? []).compactMap(\.string)
        let wanted = shapes.contains(shape) ? shape : shapes.first ?? ""
        VStack(alignment: .leading, spacing: 10) {
            Picker("Shape", selection: Binding(get: { wanted }, set: { shape = $0 })) {
                ForEach(shapes, id: \.self) { Text($0).tag($0) }
            }
            .pickerStyle(.segmented)
            .accessibilityIdentifier("reframe.shape")
            Toggle("Follow the subject", isOn: $follow).tint(Theme.accent).frame(minHeight: 44)
                .accessibilityIdentifier("reframe.follow")
            Toggle("Keep this video and make a copy", isOn: $copy).tint(Theme.accent).frame(minHeight: 44)
                .accessibilityIdentifier("reframe.copy")
            InspectorNote(control: control)
            Button { Task { await model.start(editor, "subject.reframe", ["aspect": .string(wanted), "follow": .bool(follow), "copy": .bool(copy)]) } } label: {
                Text(copy ? "Make a \(wanted) copy" : "Change to \(wanted)").frame(maxWidth: .infinity, minHeight: 32)
            }
            .buttonStyle(.prominent)
            .disabled(wanted.isEmpty || control["disabled"].bool == true || model.jobs(editor).contains(where: \.isRunning))
            .accessibilityIdentifier("reframe.start")
        }
        .font(.subheadline)
    }
}

// MARK: More shader presets

/// Presets that another program on the Mac documents. They are read only when someone asks for them.
struct ReferencePresetsRow: View {
    let editor: Editor
    let model: InspectorModel
    let control: JSON
    @State private var open = false

    var body: some View {
        InspectorActionRow(control: control) { open = true }
            .sheet(isPresented: $open) { ReferencePresetsSheet(editor: editor, model: model) }
    }
}

private struct ReferencePresetsSheet: View {
    let editor: Editor
    let model: InspectorModel
    @Environment(\.dismiss) private var dismiss
    @State private var presets: [JSON]?
    @State private var problem: String?
    @State private var query = ""

    var body: some View {
        NavigationStack {
            List((presets ?? []).filter { query.isEmpty || ($0["name"].string ?? "").localizedStandardContains(query) }, id: \.["id"]) { preset in
                Button {
                    Task {
                        problem = await model.send(editor, control: "shader_reference", value: preset["id"], name: "Shader preset")
                        if problem == nil { dismiss() }
                    }
                } label: {
                    VStack(alignment: .leading, spacing: 2) {
                        Text(preset["name"].string ?? "")
                        Text(preset["group"].string ?? "").font(.caption).foregroundStyle(Theme.tertiary)
                    }
                    .frame(minHeight: 44)
                }
                .tint(Theme.text)
            }
            .searchable(text: $query, prompt: "Search presets")
            .overlay {
                if let problem { ContentUnavailableView("No presets", systemImage: "wand.and.stars", description: Text(problem)) }
                else if presets == nil { ProgressView("Loading presets…") }
            }
            .navigationTitle("Shader presets")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Done") { dismiss() } } }
        }
        .task {
            do { presets = try await editor.ask("inspector.presets", ["kind": "shader_reference"])["presets"].array ?? [] }
            catch { problem = error.localizedDescription }
        }
    }
}
