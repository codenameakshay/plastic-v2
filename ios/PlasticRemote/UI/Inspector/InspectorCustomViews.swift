import SwiftUI

// MARK: Colour wheels

struct ColorWheelsView: View {
    let editor: Editor
    let model: InspectorModel
    let control: JSON

    var body: some View {
        LazyVGrid(columns: [GridItem(.flexible(), spacing: 12), GridItem(.flexible(), spacing: 12)], spacing: 14) {
            ForEach(control["wheels"].array ?? [], id: \.["id"]) { wheel in
                WheelCell(editor: editor, model: model, wheel: wheel, disabled: control["disabled"].bool ?? false)
            }
        }
    }
}

private struct WheelCell: View {
    let editor: Editor
    let model: InspectorModel
    let wheel: JSON
    let disabled: Bool

    @State private var local: CGPoint?

    private var id: String { wheel["id"].string ?? "" }
    private var label: String { wheel["label"].string ?? "" }
    private var x: Double { local.map { Double($0.x) } ?? (wheel["x"].double ?? 0) }
    private var y: Double { local.map { Double($0.y) } ?? (wheel["y"].double ?? 0) }

    private func commit(_ point: CGPoint) {
        local = point
        Task {
            _ = await model.send(editor, control: id, value: ["x": .number(point.x), "y": .number(point.y)], name: "\(label) wheel")
            if local == point { local = nil }
        }
    }

    private func nudge(_ dx: Double, _ dy: Double) { commit(CGPoint(x: x + dx, y: y + dy)) }

    var body: some View {
        VStack(spacing: 2) {
            HStack {
                Text(label).font(.caption.weight(.semibold))
                Spacer()
                Button("Reset") {
                    model.sendNow(editor, control: id.replacingOccurrences(of: "wheel:", with: "wheel_reset:"), value: true, name: "Reset \(label) wheel")
                }
                .font(.caption)
                .foregroundStyle(Theme.secondary)
                .frame(minWidth: 44, minHeight: 44)
                .contentShape(.rect)
                .buttonStyle(.plain)
                .disabled(disabled)
                .accessibilityLabel("Reset \(label)")
                .accessibilityIdentifier("inspector.\(id).reset")
            }
            GeometryReader { proxy in
                let radius = max(min(proxy.size.width, proxy.size.height) / 2 - 14, 1)
                SwiftUI.Canvas { context, size in
                    let center = CGPoint(x: size.width / 2, y: size.height / 2)
                    func dot(_ x: Double, _ y: Double, _ width: Double) -> Path {
                        Path(ellipseIn: CGRect(x: center.x + x * radius - width / 2, y: center.y + y * radius - width / 2, width: width, height: width))
                    }
                    context.fill(dot(0, 0, radius * 2 + 12), with: .color(Theme.page))
                    context.stroke(dot(0, 0, radius * 2 + 12), with: .color(Theme.raised), lineWidth: 1.5)
                    let colors: [Color] = [
                        Color(hex: 0xd46767), Color(hex: 0xd4b267), Color(hex: 0x72bf74),
                        Color(hex: 0x65b7ce), Color(hex: 0x7788d7), Color(hex: 0xb66bb2),
                    ]
                    for (n, color) in colors.enumerated() {
                        let angle = Double(n) * .pi / 3
                        context.fill(dot(cos(angle), sin(angle), 8), with: .color(color))
                    }
                    context.fill(dot(x, y, 14), with: .color(.white))
                }
                .contentShape(.circle)
                .gesture(
                    DragGesture(minimumDistance: 0)
                        .onChanged { drag in
                            guard !disabled else { return }
                            var dx = (drag.location.x - proxy.size.width / 2) / radius
                            var dy = (drag.location.y - proxy.size.height / 2) / radius
                            let length = hypot(dx, dy)
                            if length > 1 { dx /= length; dy /= length }
                            local = CGPoint(x: dx, y: dy)
                            model.draft(editor, wheel["draft"], [Double(dx), Double(dy)])
                        }
                        .onEnded { _ in if let local { commit(local) } }
                )
            }
            .frame(height: 140)
            .accessibilityElement()
            .accessibilityLabel("\(label) colour wheel")
            .accessibilityValue(String(format: "%.2f across, %.2f down", x, y))
            .accessibilityActions {
                Button("Left") { nudge(-0.05, 0) }
                Button("Right") { nudge(0.05, 0) }
                Button("Up") { nudge(0, -0.05) }
                Button("Down") { nudge(0, 0.05) }
            }
            .accessibilityIdentifier("inspector.\(id)")
        }
        .padding(8)
        .background(Theme.page.opacity(0.6), in: .rect(cornerRadius: 10))
    }
}

// MARK: Curves

struct CurvesView: View {
    let editor: Editor
    let model: InspectorModel
    let control: JSON

    @State private var selectedChannel = "master"
    @State private var selectedIndex: Int?
    /// The points while a finger moves one, and until the Mac has saved them.
    @State private var moved: [[Double]]?
    @State private var movedSamples: [Double]?
    @State private var grabbed: (index: Int?, points: [[Double]])?
    @State private var asking = false

    private var channels: [JSON] { control["channels"].array ?? [] }
    private var disabled: Bool { control["disabled"].bool ?? false }
    private var channel: JSON { channels.first { $0["id"].string == selectedChannel } ?? channels.first ?? .null }
    private var isTone: Bool { channel["tone"].bool ?? true }
    private var lineColor: Color { channel["color"].string.flatMap(Color.init(hexString:)) ?? .white }
    private var saved: [[Double]] {
        (channel["points"].array ?? []).compactMap { point in
            guard let x = point[0].double, let y = point[1].double else { return nil }
            return [x, y]
        }
    }
    private var points: [[Double]] { moved ?? saved }
    private var samples: [Double] { movedSamples ?? (channel["samples"].array ?? []).compactMap(\.double) }

    private func toGraph(_ value: Double) -> Double { isTone ? value : (value + 1) / 2 }
    private func toValue(_ height: Double) -> Double { isTone ? height : height * 2 - 1 }

    /// The Mac draws the curve between the points. One question is open at a time, and the newest points win.
    private func askForSamples() {
        guard !asking, let wanted = moved else { return }
        let requestedChannel = channel["id"].string
        asking = true
        Task {
            let answer = try? await editor.ask("inspector.curve", ["channel": channel["id"], "points": InspectorMath.list(wanted)])
            asking = false
            guard requestedChannel == channel["id"].string, let now = moved else { return }
            if let list = answer?["samples"].array { movedSamples = list.compactMap(\.double) }
            if answer != nil, now != wanted { askForSamples() }
        }
    }

    private func release() { (moved, movedSamples) = (nil, nil) }

    private func drag(_ drag: DragGesture.Value, in size: CGSize) {
        guard !disabled, size.width > 0, size.height > 0 else { return }
        func place(_ point: [Double]) -> CGPoint { CGPoint(x: point[0] * size.width, y: (1 - toGraph(point[1])) * size.height) }
        if grabbed == nil {
            let start = drag.startLocation
            let near = points.indices.map { ($0, hypot(place(points[$0]).x - start.x, place(points[$0]).y - start.y)) }.min { $0.1 < $1.1 }
            grabbed = (near.flatMap { $0.1 < 28 ? $0.0 : nil }, points)
            selectedIndex = grabbed?.index
        }
        guard let grabbed else { return }
        // A touch on a point selects it. Only a movement changes it, and from where it was, so the finger does not have to hit it exactly.
        if grabbed.index != nil, hypot(drag.translation.width, drag.translation.height) < 2, moved == nil { return }
        var at = drag.location
        if let index = grabbed.index {
            let from = place(grabbed.points[index])
            at = CGPoint(x: from.x + drag.translation.width, y: from.y + drag.translation.height)
        }
        let x = min(max(at.x / size.width, 0), 1), y = toValue(min(max(1 - at.y / size.height, 0), 1))
        guard let next = InspectorMath.curve(grabbed.points, moving: grabbed.index, to: x, y, gap: control["gap"].double ?? 0) else { return }
        moved = next.points
        selectedIndex = next.index
        if !channel["edit"].isNull { editor.player.draft([InspectorMath.fill(channel["edit"], points: next.points)]) }
        askForSamples()
    }

    private func save() {
        grabbed = nil
        guard let next = moved else { return }
        Task {
            _ = await model.send(editor, control: "curve_set", value: ["channel": channel["id"], "points": InspectorMath.list(next)], name: curveName)
            if moved == next { release() }
        }
    }

    private func send(_ action: String, _ name: String, _ value: JSON = [:]) {
        model.sendNow(editor, control: action, value: value.merging(["channel": channel["id"]]), name: "\(name) · \(curveName)")
    }

    private var curveName: String { "\(channel["label"].string ?? "") curve" }

    /// The point that the buttons change: the chosen one, or the last.
    private var target: Int { selectedIndex.flatMap { points.indices.contains($0) ? $0 : nil } ?? points.count - 1 }

    /// A step that is too small for a finger on the plot. The Mac's arrow keys move a point as far.
    private func nudge(_ dx: Double, _ dy: Double) {
        guard points.indices.contains(target) else { return }
        let at = points[target]
        let y = dy == 0 ? at[1] : toValue(min(max(toGraph(at[1]) + dy, 0), 1))
        guard let next = InspectorMath.curve(points, moving: target, to: at[0] + dx, y, gap: control["gap"].double ?? 0) else { return }
        selectedIndex = next.index
        moved = next.points
        askForSamples()
        save()
    }

    private func arrow(_ symbol: String, _ name: String, _ dx: Double, _ dy: Double) -> some View {
        Button { nudge(dx, dy) } label: {
            Image(systemName: symbol).frame(width: 44, height: 44).background(Theme.page, in: .rect(cornerRadius: 8))
        }
        .buttonStyle(.plain)
        .disabled(disabled)
        .accessibilityLabel("Move point \(target + 1) \(name)")
        .accessibilityIdentifier("inspector.curve.\(name)")
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 6) {
                    ForEach(channels, id: \.["id"]) { choice in
                        let id = choice["id"].string ?? ""
                        let active = id == channel["id"].string
                        Button {
                            selectedChannel = id
                            selectedIndex = nil
                            release()
                        } label: {
                            Text(choice["label"].string ?? id)
                                .font(.caption.weight(active ? .semibold : .regular))
                                .foregroundStyle(active ? Theme.ink : Theme.text)
                                .padding(.horizontal, 12)
                                .frame(minHeight: 34)
                                .background(active ? Theme.accent : Theme.page, in: .capsule)
                                .frame(minHeight: 44)
                                .contentShape(.rect)
                        }
                        .buttonStyle(.plain)
                        .accessibilityAddTraits(active ? .isSelected : [])
                        .accessibilityIdentifier("inspector.curve.\(id)")
                    }
                }
            }

            GeometryReader { proxy in
                SwiftUI.Canvas { context, size in
                    for part in [0.25, 0.5, 0.75] {
                        var lines = Path()
                        lines.move(to: CGPoint(x: 0, y: size.height * part))
                        lines.addLine(to: CGPoint(x: size.width, y: size.height * part))
                        lines.move(to: CGPoint(x: size.width * part, y: 0))
                        lines.addLine(to: CGPoint(x: size.width * part, y: size.height))
                        context.stroke(lines, with: .color(Theme.raised), lineWidth: 1)
                    }
                    var curve = Path()
                    for (n, height) in samples.enumerated() {
                        let at = CGPoint(x: Double(n) / Double(max(samples.count - 1, 1)) * size.width, y: (1 - min(max(height, 0), 1)) * size.height)
                        if n == 0 { curve.move(to: at) } else { curve.addLine(to: at) }
                    }
                    context.stroke(curve, with: .color(lineColor), lineWidth: 2)
                    for (n, point) in points.enumerated() {
                        let at = CGPoint(x: point[0] * size.width, y: (1 - min(max(toGraph(point[1]), 0), 1)) * size.height)
                        let handle = Path(ellipseIn: CGRect(x: at.x - 9, y: at.y - 9, width: 18, height: 18))
                        context.fill(handle, with: .color(lineColor))
                        if selectedIndex == n { context.stroke(handle, with: .color(.white), lineWidth: 2) }
                        context.draw(Text("\(n + 1)").font(.system(size: 10, weight: .bold)).foregroundStyle(Theme.ink), at: at)
                    }
                }
                .background(Theme.page, in: .rect(cornerRadius: 10))
                .contentShape(.rect)
                .gesture(
                    DragGesture(minimumDistance: 0)
                        .onChanged { drag($0, in: proxy.size) }
                        .onEnded { _ in save() }
                )
            }
            .frame(height: 180)
            .accessibilityElement()
            .accessibilityLabel("\(channel["label"].string ?? "") curve, \(points.count) points")
            .accessibilityIdentifier("inspector.curves.plot")

            if !points.isEmpty {
                HStack(spacing: 6) {
                    Button { selectedIndex = (target + 1) % points.count } label: {
                        VStack(alignment: .leading, spacing: 1) {
                            Text("Point \(target + 1) of \(points.count)").font(.caption.weight(.medium))
                            Text(String(format: "%.2f, %.2f", points[target][0], points[target][1])).font(.caption2.monospacedDigit()).foregroundStyle(Theme.secondary)
                        }
                        .frame(minHeight: 44)
                        .contentShape(.rect)
                    }
                    .buttonStyle(.plain)
                    .accessibilityHint("Chooses the next point")
                    .accessibilityIdentifier("inspector.curve.next")
                    Spacer(minLength: 0)
                    arrow("arrow.left", "left", -0.01, 0)
                    arrow("arrow.right", "right", 0.01, 0)
                    arrow("arrow.down", "down", 0, -0.01)
                    arrow("arrow.up", "up", 0, 0.01)
                }
            }
            HStack {
                Button("Add point") { send("curve_add", "Add point") }
                    .disabled(disabled)
                    .accessibilityIdentifier("inspector.curve.add")
                if !points.isEmpty {
                    Button("Remove point \(target + 1)") {
                        let index = target
                        selectedIndex = nil
                        send("curve_remove", "Remove point", ["index": .int(Int64(index))])
                    }
                    .disabled(disabled || moved != nil)
                    .accessibilityIdentifier("inspector.curve.remove")
                }
                Spacer()
                Button("Clear", role: .destructive) {
                    selectedIndex = nil
                    send("curve_clear", "Clear")
                }
                .disabled(disabled || points.isEmpty)
                .accessibilityIdentifier("inspector.curve.clear")
            }
            .font(.caption)
            .buttonStyle(.bordered)
        }
    }
}

// MARK: Transitions

struct TransitionView: View {
    let editor: Editor
    let model: InspectorModel
    let control: JSON
    @State private var showGrid = false

    private var edge: String { control["edge"].string ?? "in" }
    private var controlId: String { "transition_\(edge)" }
    /// What Project History calls a change here.
    private var name: String { control["label"].string ?? (edge == "in" ? "Transition in" : "Transition out") }
    private var preset: String { control["preset"].string ?? "none" }
    private var disabled: Bool { control["disabled"].bool ?? false }
    private var directional: Bool { control["directional"].bool ?? false }
    private var groups: [JSON] { control["groups"].array ?? [] }

    private var presetLabel: String {
        if preset == "none" { return "None" }
        let items = groups.flatMap { $0["items"].array ?? [] }
        return items.first { isActive($0["id"].string ?? "") }?["label"].string ?? preset
    }

    private func isActive(_ id: String) -> Bool { preset == id || preset.hasPrefix(id + "-") }

    private func stepper(_ symbol: String, _ name: String, _ delta: Int64) -> some View {
        Button { model.sendNow(editor, control: controlId, value: ["action": "cycle", "delta": .int(delta)], name: self.name) } label: {
            Image(systemName: symbol).frame(width: 44, height: 44).background(Theme.page, in: .rect(cornerRadius: 8))
        }
        .buttonStyle(.plain)
        .disabled(disabled)
        .accessibilityLabel(name)
        .accessibilityIdentifier("inspector.\(controlId).\(symbol)")
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            if !control["cut"].isNull {
                HStack(alignment: .top, spacing: 10) {
                    CutStill(editor: editor, model: model, edge: edge, side: "out", title: "Before the cut", cut: control["cut"], name: "outgoing")
                    CutStill(editor: editor, model: model, edge: edge, side: "in", title: "After the cut", cut: control["cut"], name: "incoming")
                }
            }
            HStack {
                Text("Preset").font(.subheadline).foregroundStyle(Theme.secondary)
                Spacer()
                stepper("chevron.left", "Previous transition", -1)
                Text(presetLabel).font(.subheadline.weight(.medium)).frame(minWidth: 96)
                stepper("chevron.right", "Next transition", 1)
            }
            if preset != "none" {
                InspectorNumberRow(editor: editor, model: model, control: control["length"])
            }
            if directional {
                HStack {
                    Text("Direction").font(.subheadline).foregroundStyle(Theme.secondary)
                    Spacer()
                    let dir = control["direction"].string ?? "left"
                    ForEach(control["directions"].array ?? [], id: \.self) { choice in
                        let id = choice["id"].string ?? ""
                        Button(choice["label"].string ?? id) {
                            model.sendNow(editor, control: controlId, value: ["direction": .string(id)], name: "\(name) direction")
                        }
                        .frame(width: 44, height: 44)
                        .background(dir == id ? Theme.accent : Theme.page, in: .rect(cornerRadius: 8))
                        .foregroundStyle(dir == id ? Theme.ink : Theme.text)
                        .buttonStyle(.plain).disabled(disabled)
                        .accessibilityLabel("From the \(id)")
                        .accessibilityIdentifier("inspector.\(controlId).\(id)")
                    }
                }
            }
            if preset != "none" {
                HStack {
                    Text("Easing").font(.subheadline).foregroundStyle(Theme.secondary)
                    Spacer()
                    let ease = control["easing"].string ?? "ease-in-out"
                    let easings = control["easings"].array ?? []
                    Menu(easings.first { $0["id"].string == ease }?["label"].string ?? ease) {
                        ForEach(easings, id: \.self) { choice in
                            Button(choice["label"].string ?? "") { model.sendNow(editor, control: controlId, value: ["easing": choice["id"]], name: "\(name) easing") }
                        }
                    }
                    .frame(minHeight: 44)
                    .disabled(disabled)
                    .accessibilityIdentifier("inspector.\(controlId).easing")
                }
            }
            if !control["cut"].isNull {
                let cut = control["cut"]
                if preset != "none", (cut["count"].int ?? 0) > 1 {
                    Button("Use on all \(cut["count"].int ?? 0) cuts") {
                        model.sendNow(editor, control: controlId, value: ["action": "apply_all"], name: "Use transition on all cuts")
                    }
                    .buttonStyle(.bordered).disabled(disabled)
                }
            }
            DisclosureGroup("Browse transitions", isExpanded: $showGrid) {
                VStack(alignment: .leading, spacing: 10) {
                    ForEach(groups, id: \.self) { group in
                        Text(group["title"].string ?? "").font(.caption.weight(.semibold)).foregroundStyle(Theme.secondary)
                        LazyVGrid(columns: [GridItem(.adaptive(minimum: 88), spacing: 6)], spacing: 6) {
                            ForEach(group["items"].array ?? [], id: \.self) { item in
                                let pid = item["id"].string ?? ""
                                let plabel = item["label"].string ?? pid
                                let active = isActive(pid)
                                Button(plabel) {
                                    model.sendNow(editor, control: controlId, value: ["preset": .string(pid)], name: name)
                                }
                                .font(.caption)
                                .frame(maxWidth: .infinity, minHeight: 44)
                                .background(active ? Theme.accent : Theme.page, in: .rect(cornerRadius: 8))
                                .foregroundStyle(active ? Theme.ink : Theme.text)
                                .buttonStyle(.plain)
                                .disabled(disabled)
                                .accessibilityAddTraits(active ? .isSelected : [])
                            }
                        }
                    }
                }
                .padding(.top, 6)
            }
            .font(.subheadline)
        }
    }
}

/// A picture beside a cut: the last one of the clip before it, or the first one of the clip after it.
private struct CutStill: View {
    let editor: Editor
    let model: InspectorModel
    let edge: String
    let side: String
    let title: String
    let cut: JSON
    let name: String

    var body: some View {
        let key = cut[name + "_key"].string
        VStack(alignment: .leading, spacing: 3) {
            Text(title).font(.caption2).foregroundStyle(Theme.tertiary)
            Text(cut[name].string ?? "").font(.caption).foregroundStyle(Theme.secondary).lineLimit(1)
            if let key {
                ZStack {
                    RoundedRectangle(cornerRadius: 6).fill(Theme.page)
                    if let image = model.still(key) { Image(uiImage: image).resizable().scaledToFit() }
                }
                .frame(height: 72)
                .clipShape(.rect(cornerRadius: 6))
                .task(id: key) { await model.loadStill(editor, edge: edge, side: side, key: key) }
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .accessibilityElement(children: .combine)
    }
}

// MARK: Speed

struct SpeedView: View {
    let editor: Editor
    let model: InspectorModel
    let control: JSON
    /// Stays for the next clip, as in the window. Zero means that the Mac's own length is still in use.
    @AppStorage("inspector.freezeHold") private var savedHold = 0.0

    private var hold: JSON {
        var hold = control["hold"]
        if savedHold > 0 {
            hold["value"] = .number(savedHold)
            hold["display"] = .string(String(format: "%.2f s", savedHold))
        }
        return hold
    }

    private func choice(_ item: JSON, active: Bool, _ action: String, _ value: JSON) -> some View {
        Button(item["label"].string ?? "") { model.sendNow(editor, control: action, value: value, name: "Speed \(item["label"].string ?? "")") }
            .font(.caption.weight(.medium))
            .frame(maxWidth: .infinity, minHeight: 44)
            .background(active ? Theme.accent : Theme.page, in: .rect(cornerRadius: 8))
            .foregroundStyle(active ? Theme.ink : Theme.text)
            .buttonStyle(.plain)
            .disabled(control["disabled"].bool ?? false)
            .accessibilityAddTraits(active ? .isSelected : [])
            .accessibilityIdentifier("inspector.speed.\(item["id"].string ?? "")")
    }

    var body: some View {
        let rate = control["rate"].double ?? 1
        let ramp = control["ramp"].bool ?? false
        let disabled = control["disabled"].bool ?? false
        let inside = control["inside"].bool ?? false

        VStack(alignment: .leading, spacing: 10) {
            LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 6), count: 3), spacing: 6) {
                ForEach(control["presets"].array ?? [], id: \.self) { preset in
                    choice(preset, active: !ramp && abs((preset["rate"].double ?? 0) - rate) < 0.001, "speed_rate", preset["rate"])
                }
            }
            InspectorNumberRow(editor: editor, model: model, control: control["number"])
            InspectorNote(control: control)
            Text("Ramps").font(.caption.weight(.semibold)).foregroundStyle(Theme.secondary)
            LazyVGrid(columns: [GridItem(.flexible()), GridItem(.flexible())], spacing: 6) {
                ForEach(control["ramps"].array ?? [], id: \.self) { choice($0, active: false, "speed_ramp", $0["index"]) }
            }
            if let info = control["ramp_info"].string {
                Text(info).font(.caption).foregroundStyle(Theme.tertiary)
            }
            ForEach(control["points"].array ?? [], id: \.["id"]) { point in
                if point["kind"].string == "number" {
                    InspectorNumberRow(editor: editor, model: model, control: point)
                } else {
                    InspectorActionRow(control: point) { model.sendNow(editor, control: point["id"].string ?? "", value: true, name: point["label"].string ?? "Speed point") }
                }
            }
            HStack {
                Button("Add speed point at playhead") { model.sendNow(editor, control: "speed_key_add", value: true, name: "Add speed point") }
                    .disabled(disabled || !inside)
                    .accessibilityIdentifier("inspector.speed.addPoint")
                if ramp {
                    Spacer()
                    Button("Clear ramp") { model.sendNow(editor, control: "speed_clear_ramp", value: true, name: "Clear ramp") }
                        .disabled(disabled)
                        .accessibilityIdentifier("inspector.speed.clearRamp")
                }
            }
            .font(.caption)
            .buttonStyle(.bordered)
            if control["show_interpolation"].bool == true {
                InspectorChoiceRow(editor: editor, model: model, control: [
                    "id": "speed_interpolation", "kind": "choice", "label": "Interpolate",
                    "value": control["interpolation"], "options": control["interpolations"],
                    "style": "segmented", "disabled": .bool(disabled),
                ])
            }
            Divider().overlay(Theme.raised)
            InspectorNumberRow(editor: editor, model: model, control: hold, keep: { savedHold = $0 })
            Button("Freeze frame at playhead") {
                model.sendNow(editor, control: "speed_freeze", value: hold["value"], name: "Freeze frame")
            }
            .frame(maxWidth: .infinity, minHeight: 44)
            .buttonStyle(.bordered)
            .disabled(disabled || !inside)
            .accessibilityIdentifier("inspector.speed.freeze")
        }
    }
}

// MARK: Motion Presets & Title Animation

struct MotionPresetsView: View {
    let editor: Editor
    let model: InspectorModel
    let control: JSON

    var body: some View {
        let disabled = control["disabled"].bool ?? false
        let presets = control["presets"].array ?? []
        LazyVGrid(columns: [GridItem(.flexible()), GridItem(.flexible())], spacing: 8) {
            ForEach(presets, id: \.self) { preset in
                let id = preset["id"].string ?? ""
                Button {
                    model.sendNow(editor, control: "motion_preset", value: .string(id), name: preset["label"].string ?? "Motion preset")
                } label: {
                    VStack(alignment: .leading, spacing: 2) {
                        Text(preset["label"].string ?? id).font(.subheadline.weight(.medium))
                        Text(preset["detail"].string ?? "").font(.caption2).foregroundStyle(Theme.tertiary).lineLimit(1)
                    }
                    .frame(maxWidth: .infinity, minHeight: 48, alignment: .leading)
                    .padding(.horizontal, 10)
                    .background(Theme.page, in: .rect(cornerRadius: 10))
                }
                .buttonStyle(.plain)
                .disabled(disabled)
            }
        }
    }
}

struct TitleAnimationView: View {
    let editor: Editor
    let model: InspectorModel
    let control: JSON
    @State private var edge = "in"

    var body: some View {
        let disabled = control["disabled"].bool ?? false
        let state = control[edge]
        let preset = state["preset"].string ?? "none"
        let groups = control["groups"].array ?? []
        let cid = edge == "in" ? "title_animation_in" : "title_animation_out"

        VStack(alignment: .leading, spacing: 10) {
            Picker("Edge", selection: $edge) {
                Text("Entrance").tag("in")
                Text("Exit").tag("out")
            }
            .pickerStyle(.segmented)

            ForEach(groups, id: \.self) { group in
                Text(group["title"].string ?? "").font(.caption.weight(.semibold)).foregroundStyle(Theme.secondary)
                LazyVGrid(columns: [GridItem(.adaptive(minimum: 84), spacing: 6)], spacing: 6) {
                    ForEach(group["items"].array ?? [], id: \.self) { item in
                        let pid = item["id"].string ?? ""
                        let active = pid == preset
                        Button(item["label"].string ?? pid) {
                            model.sendNow(editor, control: cid, value: ["preset": .string(pid)], name: edge == "in" ? "Title entrance" : "Title exit")
                        }
                        .font(.caption)
                        .frame(maxWidth: .infinity, minHeight: 44)
                        .background(active ? Theme.accent : Theme.page, in: .rect(cornerRadius: 8))
                        .foregroundStyle(active ? Theme.ink : Theme.text)
                        .buttonStyle(.plain).disabled(disabled)
                    }
                }
            }

            if preset != "none" {
                let easing = state["easing"].string ?? "ease-in-out"
                ForEach(state["timing"].array ?? [], id: \.["id"]) { InspectorNumberRow(editor: editor, model: model, control: $0) }
                HStack {
                    Text("Easing").font(.caption).foregroundStyle(Theme.secondary)
                    Spacer()
                    let easings = control["easings"].array ?? []
                    let easingLabel = easings.first { $0["id"].string == easing }?["label"].string ?? easing
                    Menu(easingLabel) {
                        ForEach(easings, id: \.self) { e in
                            let eid = e["id"].string ?? ""
                            Button(e["label"].string ?? eid) {
                                model.sendNow(editor, control: cid, value: ["easing": .string(eid)], name: edge == "in" ? "Entrance easing" : "Exit easing")
                            }
                        }
                    }
                    .disabled(disabled)
                }
            }
        }
    }
}

// MARK: Stabilize Report

struct StabilizeReportView: View {
    let control: JSON

    var body: some View {
        let status = control["status"].string ?? "not_analysed"
        let statusLabel = control["status_label"].string ?? ""
        let zoom = control["chosen_zoom"].string ?? "—"
        let rows = control["rows"].array ?? []
        VStack(alignment: .leading, spacing: 6) {
            HStack {
                Text("Analysis").font(.subheadline).foregroundStyle(Theme.secondary)
                Spacer()
                Text(statusLabel)
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(status == "analysed" ? Theme.waveform : Theme.warning)
            }
            HStack {
                Text("Chosen zoom").font(.caption).foregroundStyle(Theme.tertiary)
                Spacer()
                Text(zoom).font(.caption.monospacedDigit())
            }
            if !rows.isEmpty {
                HStack {
                    Text("Jitter").foregroundStyle(Theme.tertiary)
                    Spacer()
                    Text("Before").foregroundStyle(Theme.tertiary).frame(width: 66, alignment: .trailing)
                    Text("After").foregroundStyle(Theme.tertiary).frame(width: 80, alignment: .trailing)
                }
                .font(.caption2)
                ForEach(rows, id: \.self) { row in
                    HStack {
                        Text(row["label"].string ?? "").font(.caption2).foregroundStyle(Theme.tertiary)
                        Spacer()
                        Text(row["before"].string ?? "").font(.caption2.monospacedDigit()).foregroundStyle(Theme.secondary).frame(width: 66, alignment: .trailing)
                        Image(systemName: "arrow.right").font(.system(size: 9)).foregroundStyle(Theme.tertiary)
                        Text(row["after"].string ?? "").font(.caption2.monospacedDigit()).frame(width: 66, alignment: .trailing)
                    }
                }
            }
        }
        .padding(10)
        .background(Theme.page, in: .rect(cornerRadius: 10))
    }
}

// MARK: Keyframes

struct KeyframesView: View {
    let editor: Editor
    let model: InspectorModel
    let control: JSON

    @State private var editingKey: KeyTarget?
    @State private var editValue = ""
    @State private var bezierText = "0.25,0.1,0.25,1.0"

    @State private var valueProblem: String?

    private struct KeyTarget: Identifiable {
        let id = UUID()
        let property: String
        let label: String
        var time: Int64
        let value: Double
        let ease: String
        let duration: Int64
        let fps: Int64
    }

    var body: some View {
        let disabled = control["disabled"].bool ?? false
        let duration = control["duration"].int ?? 0
        let fps = max(control["fps"].int ?? 30, 1)
        let properties = control["properties"].array ?? []
        let named = control["named_easings"].array ?? []

        VStack(alignment: .leading, spacing: 12) {
            HStack {
                jump("Previous key", "backward.end", to: control["previous"].int)
                Spacer()
                jump("Next key", "forward.end", to: control["next"].int)
            }
            .buttonStyle(.bordered)
            if control["has_clipboard"].bool == true {
                // The keys go back to the property that they came from, so one button for all rows names it.
                let copied = control["clipboard_property"].string ?? model.data?["copy_state"]["clipboard_property"].string
                let name = copied.map { "Paste \($0) keys at playhead" } ?? "Paste keys at playhead"
                Button(name, systemImage: "doc.on.clipboard") {
                    model.sendNow(editor, control: "key_paste", value: true, name: copied.map { "Paste \($0) keys" } ?? "Paste keys")
                }
                .font(.caption)
                .buttonStyle(.bordered)
                .frame(minHeight: 44)
                .disabled(disabled)
                .accessibilityIdentifier("inspector.key.paste")
            }
            ForEach(properties, id: \.["id"]) { prop in
                let propId = prop["id"].string ?? ""
                let label = prop["label"].string ?? propId
                let loopMode = prop["loop"].string ?? "off"
                let keys = prop["keys"].array ?? []

                VStack(alignment: .leading, spacing: 6) {
                    HStack(spacing: 8) {
                        Text(label).font(.subheadline.weight(.medium))
                        Spacer()
                        Button {
                            model.sendNow(editor, control: "key_add", value: ["property": .string(propId)], name: "Add \(label) keyframe")
                        } label: {
                            Label("Add", systemImage: "plus")
                                .font(.caption.weight(.medium))
                                .padding(.horizontal, 10)
                                .frame(minHeight: 34)
                                .background(Theme.raised, in: .capsule)
                                .frame(minHeight: 44)
                                .contentShape(.rect)
                        }
                        .buttonStyle(.plain).disabled(disabled)
                        .accessibilityLabel("Add \(label) keyframe")
                        .accessibilityIdentifier("inspector.key.add.\(propId)")

                        if !keys.isEmpty {
                            let curve = prop["curve"].string
                            Menu {
                                ForEach(named, id: \.self) { choice in
                                    Button {
                                        model.sendNow(editor, control: "key_curve", value: ["property": .string(propId), "ease": choice["id"]], name: "\(label) curve")
                                    } label: {
                                        if choice["id"].string == curve { Label(choice["label"].string ?? "", systemImage: "checkmark") }
                                        else { Text(choice["label"].string ?? "") }
                                    }
                                }
                            } label: {
                                Text(curveName(curve, named)).font(.caption).lineLimit(1).frame(minHeight: 44).contentShape(.rect)
                            }
                            .disabled(disabled)
                            .accessibilityLabel("Curve of every \(label) key: \(curveName(curve, named))")
                            .accessibilityIdentifier("inspector.key.curve.\(propId)")
                            Menu {
                                Button("Copy keys") { model.copyKeyframes(editor, property: propId) }
                                Divider()
                                ForEach([("off", "Loop off"), ("repeat", "Repeat"), ("ping_pong", "Ping-pong")], id: \.0) { mode, title in
                                    Button {
                                        model.sendNow(editor, control: "key_loop", value: ["property": .string(propId), "loop": .string(mode)], name: "\(label) loop")
                                    } label: {
                                        if loopMode == mode { Label(title, systemImage: "checkmark") } else { Text(title) }
                                    }
                                }
                            } label: {
                                Image(systemName: "ellipsis.circle")
                                    .frame(width: 44, height: 44)
                            }
                            .disabled(disabled)
                            .accessibilityLabel("More for \(label)")
                            .accessibilityIdentifier("inspector.key.more.\(propId)")
                        }
                    }

                    if !keys.isEmpty {
                        KeyframeSparkline(keys: keys, duration: duration)
                            .frame(height: 36)
                        ScrollView(.horizontal, showsIndicators: false) {
                            HStack(spacing: 6) {
                                ForEach(keys, id: \.self) { k in
                                    let t = k["time"].int ?? 0
                                    let secs = k["secs"].double ?? 0
                                    let val = k["value"].double ?? 0
                                    let ease = k["ease"].string ?? "linear"
                                    Button {
                                        editValue = String(format: "%.3f", val)
                                        bezierText = ease.hasPrefix("cubic-bezier(")
                                            ? String(ease.dropFirst("cubic-bezier(".count).dropLast())
                                            : "0.25,0.1,0.25,1.0"
                                        valueProblem = nil
                                        editingKey = KeyTarget(property: propId, label: label, time: t, value: val, ease: ease, duration: duration, fps: fps)
                                    } label: {
                                        VStack(alignment: .leading, spacing: 1) {
                                            Text(String(format: "%.2fs", secs)).font(.caption2.monospacedDigit()).foregroundStyle(Theme.tertiary)
                                            Text(String(format: "%.2f", val)).font(.caption.monospacedDigit())
                                        }
                                        .padding(.horizontal, 9)
                                        .frame(minHeight: 44)
                                        .background(Theme.page, in: .rect(cornerRadius: 8))
                                    }
                                    .buttonStyle(.plain)
                                    .disabled(disabled)
                                }
                            }
                        }
                    }
                }
                .padding(.vertical, 4)
            }
        }
        .sheet(item: $editingKey) { target in
            NavigationStack {
                Form {
                    Section("Value") {
                        TextField("Value", text: $editValue).keyboardType(.numbersAndPunctuation)
                        Button("Save value") {
                            if let v = InspectorMath.number(editValue, unit: "") {
                                model.sendNow(editor, control: "key_set", value: [
                                    "property": .string(target.property),
                                    "time": .int(editingKey?.time ?? target.time),
                                    "value": .number(v),
                                ], name: "\(target.label) keyframe")
                                editingKey = nil
                            } else { valueProblem = "\(target.label) needs a number." }
                        }
                        if let valueProblem { Text(valueProblem).font(.caption).foregroundStyle(Theme.error) }
                    }
                    Section("Timing") {
                        HStack {
                            nudge("−1 frame", -1)
                            Spacer()
                            Text(String(format: "%.2f s", Flicks.seconds(editingKey?.time ?? target.time))).monospacedDigit()
                            Spacer()
                            nudge("+1 frame", 1)
                        }
                        .buttonStyle(.borderless)
                    }
                    Section("Easing") {
                        ForEach(named, id: \.self) { e in
                            let eid = e["id"].string ?? ""
                            Button {
                                model.sendNow(editor, control: "key_curve", value: [
                                    "property": .string(target.property),
                                    "time": .int(editingKey?.time ?? target.time),
                                    "ease": .string(eid),
                                ], name: "\(target.label) keyframe curve")
                                editingKey = nil
                            } label: {
                                if eid == target.ease { Label(e["label"].string ?? eid, systemImage: "checkmark") } else { Text(e["label"].string ?? eid) }
                            }
                            .accessibilityAddTraits(eid == target.ease ? .isSelected : [])
                            .accessibilityIdentifier("inspector.key.ease.\(eid)")
                        }
                        HStack {
                            // A curve of its own shows here. The named ones have their tick above.
                            if target.ease.hasPrefix("cubic-bezier(") { Image(systemName: "checkmark").foregroundStyle(Theme.accent).accessibilityLabel("Present curve") }
                            TextField("x1,y1,x2,y2", text: $bezierText).font(.body.monospaced())
                            Button("Bezier") {
                                model.sendNow(editor, control: "key_curve", value: [
                                    "property": .string(target.property),
                                    "time": .int(editingKey?.time ?? target.time),
                                    "ease": .string("cubic-bezier(\(bezierText.trimmingCharacters(in: .whitespaces)))"),
                                ], name: "\(target.label) keyframe curve")
                                editingKey = nil
                            }
                            .buttonStyle(.borderless)
                            .frame(minHeight: 44)
                        }
                    }
                    Section {
                        Button("Delete keyframe", role: .destructive) {
                            model.sendNow(editor, control: "key_delete", value: [
                                "property": .string(target.property),
                                "time": .int(editingKey?.time ?? target.time),
                            ], name: "Delete \(target.label) keyframe")
                            editingKey = nil
                        }
                    }
                }
                .navigationTitle(target.label)
                .navigationBarTitleDisplayMode(.inline)
                .toolbar {
                    ToolbarItem(placement: .cancellationAction) { Button("Done") { editingKey = nil } }
                }
            }
            .presentationDetents([.medium, .large])
        }
    }

    private func jump(_ name: String, _ symbol: String, to frame: Int64?) -> some View {
        Button { if let frame { editor.player.seek(frame) } } label: {
            Label(name, systemImage: symbol).font(.caption).frame(minHeight: 44)
        }
        .disabled(frame == nil)
        .accessibilityIdentifier("inspector.key.\(symbol)")
    }

    private func curveName(_ curve: String?, _ named: [JSON]) -> String {
        guard let curve else { return "Mixed" }
        return named.first { $0["id"].string == curve }?["label"].string ?? "Custom"
    }

    /// Moves the open key and follows it, so several taps move it on.
    private func nudge(_ name: String, _ frames: Int64) -> some View {
        Button(name) {
            guard let key = editingKey else { return }
            let time = min(max(key.time + frames * (Flicks.perSecond / key.fps), 0), key.duration)
            guard time != key.time else { return }
            editingKey?.time = time
            Task {
                let problem = await model.send(editor, control: "key_set", value: [
                    "property": .string(key.property), "time": .int(key.time), "new_time": .int(time),
                ], name: "Move \(key.label) keyframe")
                if problem != nil, editingKey?.id == key.id { editingKey?.time = key.time }
            }
        }
        .frame(minHeight: 44)
        .accessibilityIdentifier("inspector.key.nudge\(frames)")
    }
}

private struct KeyframeSparkline: View {
    let keys: [JSON]
    let duration: Int64

    var body: some View {
        SwiftUI.Canvas { context, size in
            let pts: [(Double, Double)] = keys.compactMap { k in
                guard let t = k["time"].int, let v = k["value"].double else { return nil }
                return (duration > 0 ? Double(t) / Double(duration) : 0, v)
            }
            guard !pts.isEmpty else { return }
            let lo = pts.map(\.1).min() ?? 0
            let hi = pts.map(\.1).max() ?? 1
            let span = max(hi - lo, 0.0001)
            var path = Path()
            for (i, pt) in pts.enumerated() {
                let p = CGPoint(x: 6 + pt.0 * (size.width - 12), y: size.height - 6 - ((pt.1 - lo) / span) * (size.height - 12))
                if i == 0 { path.move(to: p) } else { path.addLine(to: p) }
            }
            context.stroke(path, with: .color(Theme.accent), lineWidth: 1.5)
            for pt in pts {
                let p = CGPoint(x: 6 + pt.0 * (size.width - 12), y: size.height - 6 - ((pt.1 - lo) / span) * (size.height - 12))
                context.fill(Path(ellipseIn: CGRect(x: p.x - 4, y: p.y - 4, width: 8, height: 8)), with: .color(Theme.accent))
            }
        }
        .background(Theme.page, in: .rect(cornerRadius: 8))
    }
}

// MARK: Shaders & Graphics

struct ShaderPointView: View {
    let editor: Editor
    let model: InspectorModel
    let control: JSON
    @State private var local: CGPoint?

    var body: some View {
        let id = control["id"].string ?? ""
        let label = control["label"].string ?? ""
        let minX = control["min_x"].double ?? 0, maxX = control["max_x"].double ?? 1
        let minY = control["min_y"].double ?? 0, maxY = control["max_y"].double ?? 1
        let disabled = control["disabled"].bool ?? false
        let x = local.map { Double($0.x) } ?? (control["x"].double ?? 0.5)
        let y = local.map { Double($0.y) } ?? (control["y"].double ?? 0.5)

        VStack(alignment: .leading, spacing: 6) {
            HStack {
                Text(label).font(.subheadline)
                Spacer()
                Text(String(format: "%.2f, %.2f", x, y)).font(.caption.monospacedDigit()).foregroundStyle(Theme.secondary)
            }
            GeometryReader { proxy in
                let w = proxy.size.width, h = proxy.size.height
                SwiftUI.Canvas { context, _ in
                    let nx = maxX > minX ? (x - minX) / (maxX - minX) : 0.5
                    let ny = maxY > minY ? (y - minY) / (maxY - minY) : 0.5
                    var middle = Path()
                    middle.move(to: CGPoint(x: w / 2, y: 0))
                    middle.addLine(to: CGPoint(x: w / 2, y: h))
                    middle.move(to: CGPoint(x: 0, y: h / 2))
                    middle.addLine(to: CGPoint(x: w, y: h / 2))
                    context.stroke(middle, with: .color(Theme.raised), lineWidth: 1)
                    context.fill(Path(ellipseIn: CGRect(x: nx * w - 8, y: (1 - ny) * h - 8, width: 16, height: 16)),
                                 with: .color(Theme.accent))
                }
                .background(Theme.page, in: .rect(cornerRadius: 10))
                .gesture(
                    DragGesture(minimumDistance: 0)
                        .onChanged { drag in
                            guard !disabled else { return }
                            let nx = min(max(drag.location.x / max(w, 1), 0), 1)
                            let ny = min(max(1 - drag.location.y / max(h, 1), 0), 1)
                            let point = CGPoint(x: minX + nx * (maxX - minX), y: minY + ny * (maxY - minY))
                            local = point
                            model.draft(editor, control["draft"], [Double(point.x), Double(point.y)])
                        }
                        .onEnded { _ in
                            guard let point = local else { return }
                            Task {
                                _ = await model.send(editor, control: id, value: ["x": .number(point.x), "y": .number(point.y)], name: label)
                                if local == point { local = nil }
                            }
                        }
                )
            }
            .frame(height: 120)
            .accessibilityElement()
            .accessibilityLabel(label)
            .accessibilityValue(String(format: "%.2f across, %.2f up", x, y))
            .accessibilityIdentifier("inspector.\(id)")
        }
    }
}

struct CodeSourceView: View {
    let editor: Editor
    let model: InspectorModel
    let control: JSON

    @State private var error: String?
    @State private var saving = false

    var body: some View {
        let id = control["id"].string ?? ""
        let source = control["value"].string ?? ""
        let disabled = control["disabled"].bool ?? false
        let key = "\(model.clip)/\(id)"
        let draft = model.drafts[key]

        VStack(alignment: .leading, spacing: 8) {
            if control["shared"].bool == true {
                Text("Shared graphic: edits update every clip using it.")
                    .font(.caption).foregroundStyle(Theme.warning)
            }
            CodeEditor(text: Binding(
                get: { model.drafts[key]?.text ?? source },
                set: { text in
                    let base = model.drafts[key]?.base ?? source
                    model.drafts[key] = text == base ? nil : .init(base: base, text: text)
                }
            ), label: control["label"].string ?? "Source", identifier: "inspector.\(id)", minHeight: 180)
            .padding(8)
            .background(Theme.page, in: .rect(cornerRadius: 10))
            .disabled(disabled || saving)
            if let error {
                Text(error)
                    .font(.caption)
                    .foregroundStyle(Theme.error)
                    .textSelection(.enabled)
            }
            HStack {
                Button("Revert") { model.drafts[key] = nil; error = nil }
                    .buttonStyle(.bordered)
                    .disabled(draft == nil || saving)
                    .accessibilityIdentifier("inspector.\(id).revert")
                Spacer()
                Button(saving ? "Checking…" : "Apply") {
                    guard let draft else { return }
                    saving = true
                    error = nil
                    Task {
                        error = await model.sendText(editor, control: id, value: ["base": .string(draft.base), "source": .string(draft.text)], draft: key, name: control["label"].string ?? "Source")
                        saving = false
                    }
                }
                .buttonStyle(.prominent)
                .disabled(disabled || saving || draft == nil)
                .accessibilityIdentifier("inspector.\(id).apply")
            }
        }
    }
}

struct TemplateParamsView: View {
    let editor: Editor
    let model: InspectorModel
    let control: JSON

    @State private var problems: [String: String] = [:]

    /// The base travels as the Mac's own text, because a number such as 6.0 does not survive a trip through the phone.
    private func apply(_ name: String, _ text: String, base: String, draft key: String) {
        Task {
            problems[name] = await model.sendText(editor, control: "template_param",
                                                  value: ["key": .string(name), "text": .string(text), "base": .string(base)], draft: key, name: name)
        }
    }

    var body: some View {
        let disabled = control["disabled"].bool ?? false

        VStack(alignment: .leading, spacing: 10) {
            Text(control["label"].string ?? "").font(.footnote.weight(.medium)).foregroundStyle(Theme.secondary)
            ForEach(control["fields"].array ?? [], id: \.["key"]) { field in
                let name = field["key"].string ?? ""
                let text = field["text"].string ?? ""
                let base = field["base"].string ?? ""
                let multiline = field["multiline"].bool ?? false
                let key = "\(model.clip)/template/\(name)"
                VStack(alignment: .leading, spacing: 4) {
                    Text(name).font(.subheadline.weight(.medium))
                    if let description = field["description"].string, !description.isEmpty {
                        Text(description).font(.caption).foregroundStyle(Theme.tertiary)
                    }
                    if let options = field["options"].array {
                        Picker(name, selection: Binding(get: { text }, set: { apply(name, $0, base: base, draft: key) })) {
                            ForEach(options.compactMap(\.string), id: \.self) { Text($0 == "true" ? "On" : $0 == "false" ? "Off" : $0).tag($0) }
                        }
                        .labelsHidden()
                        .disabled(disabled)
                        .frame(minHeight: 44)
                        .accessibilityIdentifier("inspector.template.\(name)")
                    } else if let draft = model.drafts[key] {
                        CodeEditor(text: Binding(get: { model.drafts[key]?.text ?? text }, set: { if model.drafts[key] != nil { model.drafts[key]?.text = $0 } }),
                                   label: name, identifier: "inspector.template.\(name)", minHeight: multiline ? 110 : 44, monospaced: multiline,
                                   onReturn: multiline ? nil : {
                                       if let now = model.drafts[key] { apply(name, now.text, base: now.base, draft: key) }
                                   })
                            .padding(6)
                            .background(Theme.page, in: .rect(cornerRadius: 8))
                        HStack {
                            Button("Cancel") { model.drafts[key] = nil; problems[name] = nil }.buttonStyle(.bordered)
                                .accessibilityIdentifier("inspector.template.\(name).cancel")
                            Spacer()
                            Button("Apply") { apply(name, draft.text, base: draft.base, draft: key) }
                                .buttonStyle(.prominent)
                                .accessibilityIdentifier("inspector.template.\(name).apply")
                        }
                    } else {
                        Button {
                            model.drafts[key] = .init(base: base, text: text)
                            problems[name] = nil
                        } label: {
                            HStack {
                                Text(field["summary"].string ?? text).font(.footnote).lineLimit(2)
                                Spacer()
                                Image(systemName: "pencil").font(.caption).foregroundStyle(Theme.accent)
                            }
                            .padding(10)
                            .frame(minHeight: 44)
                            .background(Theme.page, in: .rect(cornerRadius: 8))
                            .contentShape(.rect)
                        }
                        .buttonStyle(.plain)
                        .disabled(disabled)
                        .accessibilityHint("Edit")
                        .accessibilityIdentifier("inspector.template.\(name)")
                    }
                    if let problem = problems[name] { Text(problem).font(.caption).foregroundStyle(Theme.error) }
                }
            }
        }
    }
}

struct GraphicAssetsView: View {
    let editor: Editor
    let model: InspectorModel
    let control: JSON

    @State private var name = "camera"
    @State private var chosenMedia = ""

    var body: some View {
        let disabled = control["disabled"].bool ?? false
        let assets = control["assets"].array ?? []
        let media = control["library_media"].array ?? []

        VStack(alignment: .leading, spacing: 10) {
            ForEach(assets, id: \.self) { asset in
                let aname = asset["name"].string ?? ""
                let mname = asset["media_name"].string ?? ""
                let offset = asset["offset"].double ?? 0
                let looping = asset["looping"].bool ?? false
                VStack(alignment: .leading, spacing: 6) {
                    Text("assets.\(aname) ← \(mname) · in \(String(format: "%.2f", offset))s")
                        .font(.caption.monospacedDigit())
                    HStack(spacing: 8) {
                        Button("in −") {
                            model.sendNow(editor, control: "graphic_asset_action", value: ["name": .string(aname), "action": 0], name: "\(aname) start")
                        }.buttonStyle(.bordered).frame(minHeight: 44).disabled(disabled)
                        Button("in +") {
                            model.sendNow(editor, control: "graphic_asset_action", value: ["name": .string(aname), "action": 1], name: "\(aname) start")
                        }.buttonStyle(.bordered).frame(minHeight: 44).disabled(disabled)
                        Button(looping ? "Loop: On" : "Loop: Off") {
                            model.sendNow(editor, control: "graphic_asset_action", value: ["name": .string(aname), "action": 2], name: "\(aname) loop")
                        }.buttonStyle(.bordered).frame(minHeight: 44).disabled(disabled)
                        Spacer()
                        Button(role: .destructive) {
                            model.sendNow(editor, control: "graphic_asset_remove", value: ["name": .string(aname)], name: "Remove \(aname)")
                        } label: { Image(systemName: "trash").frame(minWidth: 44, minHeight: 44) }
                        .buttonStyle(.borderless)
                        .disabled(disabled)
                        .accessibilityLabel("Remove \(aname)")
                        .accessibilityIdentifier("inspector.asset.\(aname).remove")
                    }
                    .font(.caption)
                }
                .padding(8)
                .background(Theme.page, in: .rect(cornerRadius: 8))
            }
            if !media.isEmpty && !disabled {
                Divider().overlay(Theme.raised)
                HStack(spacing: 8) {
                    TextField("Asset name", text: $name)
                        .autocorrectionDisabled()
                        .textInputAutocapitalization(.never)
                        .padding(8)
                        .background(Theme.page, in: .rect(cornerRadius: 8))
                    Picker("Media", selection: $chosenMedia) {
                        ForEach(media, id: \.self) { m in
                            Text(m["name"].string ?? "").tag(m["id"].string ?? "")
                        }
                    }
                    .labelsHidden()
                    Button("Bind") {
                        let target = chosenMedia.isEmpty ? (media.first?["id"].string ?? "") : chosenMedia
                        model.sendNow(editor, control: "graphic_asset_bind", value: ["name": .string(name), "media": .string(target)], name: "Bind \(name)")
                    }
                    .buttonStyle(.prominent)
                    .accessibilityIdentifier("inspector.asset.bind")
                }
            }
        }
        .onAppear { if chosenMedia.isEmpty { chosenMedia = media.first?["id"].string ?? "" } }
    }
}
