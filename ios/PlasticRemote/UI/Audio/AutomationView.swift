import Observation
import SwiftUI

/// A key of a clip's volume or filter. Times count from the start of the clip.
nonisolated struct AutomationKey: Equatable, Sendable {
    var time: Int64
    var value: Double
}

/// One curve as the Mac describes it. The line between two keys is straight on this scale, as the Mac plays it.
nonisolated struct AutomationLane: Identifiable, Equatable, Sendable {
    let id: String
    let label: String
    let unit: String
    let low: Double
    let high: Double
    let isLog: Bool
    /// The value without keys.
    let rest: Double
    var keys: [AutomationKey]

    init?(_ json: JSON) {
        guard let id = json["id"].string,
              let low = json["min"].double, let high = json["max"].double,
              low.isFinite, high.isFinite, low < high else { return nil }
        self.id = id
        self.low = low
        self.high = high
        label = json["label"].string ?? id
        unit = json["unit"].string ?? ""
        isLog = json["log"].bool == true && low > 0
        rest = json["rest"].double ?? high
        keys = (json["keys"].array ?? []).map { AutomationKey(time: $0["time"].int ?? 0, value: $0["value"].double ?? 0) }
    }

    /// 0 at the bottom of the curve, 1 at the top.
    func height(_ value: Double) -> Double {
        let value = min(max(value, low), high)
        return isLog ? log(value / low) / log(high / low) : (value - low) / (high - low)
    }

    func value(atHeight height: Double) -> Double {
        let height = min(max(height, 0), 1)
        let value = isLog ? low * pow(high / low, height) : low + (high - low) * height
        return min(max(value.rounded(), low), high)
    }

    /// The height of the line at a time in the clip.
    func height(at time: Int64) -> Double {
        guard let first = keys.first, let last = keys.last else { return height(rest) }
        if time <= first.time { return height(first.value) }
        guard let next = keys.firstIndex(where: { $0.time >= time }) else { return height(last.value) }
        let (a, b) = (keys[next - 1], keys[next])
        guard b.time > a.time else { return height(b.value) }
        return height(a.value) + (height(b.value) - height(a.value)) * Double(time - a.time) / Double(b.time - a.time)
    }

    /// The key that a time stands on, if it is less than half a frame away.
    func key(at time: Int64, frame: Int64) -> Int? {
        let half = max(0, frame) / 2
        let odd = max(0, frame) % 2
        return keys.firstIndex {
            let (diff, overflow) = $0.time.subtractingReportingOverflow(time)
            guard !overflow, diff != .min else { return false }
            let dist = abs(diff)
            return dist < half || (dist == half && odd == 1 && dist * 2 < frame)
        }
    }

    func text(_ value: Double) -> String {
        guard value.isFinite else { return "0 \(unit)" }
        let clamped = min(max(value.rounded(), Double(Int.min / 2)), Double(Int.max / 2))
        return "\(Int(clamped)) \(unit)"
    }
}

@Observable
final class AutomationModel {
    private(set) var item: String?
    private(set) var lanes: [AutomationLane] = []
    private(set) var length: Int64 = 0
    private(set) var frame: Int64 = 1
    private(set) var locked = false
    private(set) var muted = false
    private(set) var problem: String?
    private(set) var busy = false
    var laneID = "volume"

    var lane: AutomationLane? { lanes.first { $0.id == laneID } ?? lanes.first }

    func load(_ editor: Editor) async {
        guard let lead = editor.lead else {
            (item, lanes, problem) = (nil, [], "Select a clip with sound.")
            return
        }
        do {
            let answer = try await editor.ask("sound.automation", ["item": .string(lead)])
            guard !Task.isCancelled, !busy else { return }
            item = lead
            locked = answer["locked"].bool ?? false
            take(answer)
        } catch {
            guard !Task.isCancelled else { return }
            (item, lanes, problem) = (nil, [], error.localizedDescription)
        }
    }

    private func take(_ answer: JSON) {
        lanes = (answer["lanes"].array ?? []).compactMap(AutomationLane.init)
        length = max(1, answer["length"].int ?? 1)
        frame = max(1, answer["frame"].int ?? 1)
        muted = answer["muted"].bool ?? false
        problem = nil
    }

    /// The Mac checks that a moved or deleted key is still the one shown here.
    func edit(_ editor: Editor, _ params: JSON) async {
        guard let item, let lane, !busy else { return }
        busy = true
        let answer = try? await editor.perform("edit.sound.automation", params.merging(["item": .string(item), "lane": .string(lane.id)]))
        busy = false
        if let fresh = answer?["automation"], !fresh.isNull { take(fresh) } else { await load(editor) }
    }
}

/// Volume and filter over the length of a clip, with keys to drag.
struct AutomationView: View {
    let editor: Editor
    @State private var model = AutomationModel()
    /// The key under the finger. `from` is the time it had, so the Mac can tell when another key took its place.
    @State private var drag: (index: Int, from: Int64, key: AutomationKey)?
    @State private var sliding: Double?
    @State private var confirmClear = false

    private var item: Item? { model.item.flatMap(editor.doc.item) }
    /// The playhead inside the clip, or nil when it is elsewhere.
    private var now: Int64? {
        guard let item, editor.playhead >= item.start, editor.playhead <= item.end else { return nil }
        return editor.playhead - item.start
    }

    var body: some View {
        VStack(spacing: 0) {
            if let lane = model.lane, let item {
                if model.lanes.count > 1 {
                    Picker("Curve", selection: $model.laneID) {
                        ForEach(model.lanes) { Text($0.label).tag($0.id) }
                    }
                    .pickerStyle(.segmented)
                    .padding(.horizontal, 14)
                    .padding(.vertical, 8)
                    .accessibilityIdentifier("automation.lane")
                }
                // Not in the list, where a drag would scroll.
                graph(lane, item)
                    .frame(height: 120)
                    .padding(.horizontal, 24)
                    .padding(.vertical, 12)
                controls(lane, item)
            } else {
                ContentUnavailableView("Volume over time", systemImage: "waveform", description: Text(model.problem ?? "Loading…"))
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(Theme.page)
        .foregroundStyle(Theme.text)
        .navigationTitle("Volume over time")
        .navigationBarTitleDisplayMode(.inline)
        .task(id: "\(editor.lead ?? "")|\(editor.doc.revision)") { await model.load(editor) }
    }

    // MARK: Curve

    /// The curve with the key that is being dragged where the finger is.
    private func shown(_ lane: AutomationLane) -> AutomationLane {
        guard let drag, lane.keys.indices.contains(drag.index) else { return lane }
        var lane = lane
        lane.keys[drag.index] = drag.key
        return lane
    }

    private func graph(_ saved: AutomationLane, _ item: Item) -> some View {
        let lane = shown(saved), length = Double(max(model.length, 1))
        return GeometryReader { space in
            let size = space.size
            let point = { (time: Int64, height: Double) in
                CGPoint(x: size.width * CGFloat(Double(time) / length), y: size.height * CGFloat(1 - height))
            }
            ZStack {
                RoundedRectangle(cornerRadius: 8).fill(Theme.surface)
                wave(item, size)
                Path { path in
                    path.move(to: point(0, lane.height(at: 0)))
                    for key in lane.keys { path.addLine(to: point(key.time, lane.height(key.value))) }
                    path.addLine(to: point(model.length, lane.height(at: model.length)))
                }
                .stroke(Theme.accent, lineWidth: 2)
                if let now {
                    Rectangle().fill(Theme.text).frame(width: 1).position(x: point(now, 0).x, y: size.height / 2)
                }
            }
            .contentShape(.rect)
            .onTapGesture { seek(item, to: time(at: $0.x, in: size)) }
            .accessibilityHidden(true)

            ForEach(Array(lane.keys.enumerated()), id: \.offset) { index, key in
                Circle()
                    .fill(drag?.index == index ? Theme.text : Theme.accent)
                    .frame(width: 16, height: 16)
                    .frame(width: 44, height: 44)
                    .contentShape(.circle)
                    .onTapGesture { seek(item, to: key.time) }
                    .highPriorityGesture(
                        DragGesture(minimumDistance: 3, coordinateSpace: .named("curve"))
                            .onChanged { move(saved, index, to: $0.location, in: size) }
                            .onEnded { _ in drop() }
                    )
                    .position(point(key.time, lane.height(key.value)))
                    // The list below has the same keys, for VoiceOver.
                    .accessibilityHidden(true)
            }
        }
        .coordinateSpace(.named("curve"))
    }

    private func time(at x: CGFloat, in size: CGSize) -> Int64 {
        let part = min(max(Double(x) / max(Double(size.width), 1), 0), 1)
        return Int64(Double(model.length) * part)
    }

    /// A key cannot pass its neighbours, so the picture is what the Mac will save.
    private func move(_ lane: AutomationLane, _ index: Int, to place: CGPoint, in size: CGSize) {
        guard !model.locked, !model.busy, lane.keys.indices.contains(index) else { return }
        let low = index > 0 ? lane.keys[index - 1].time + model.frame : 0
        let high = index + 1 < lane.keys.count ? lane.keys[index + 1].time - model.frame : model.length
        let start = lane.keys[index].time
        let target = low <= high ? min(max(time(at: place.x, in: size), low), high) : start
        let height = 1 - Double(place.y) / max(Double(size.height), 1)
        let from = drag?.index == index ? drag?.from ?? start : start
        drag = (index: index, from: from, key: AutomationKey(time: target, value: lane.value(atHeight: height)))
    }

    private func drop() {
        guard let moved = drag else { return }
        Task {
            await model.edit(editor, [
                "action": "move", "index": .int(Int64(moved.index)), "from": .int(moved.from),
                "at": .int(moved.key.time), "value": .number(moved.key.value),
            ])
            drag = nil
        }
    }

    /// How loud the recording is, to see where a key belongs.
    private func wave(_ item: Item, _ size: CGSize) -> some View {
        let _ = editor.art.revision // Draws again when more of the wave has arrived.
        return SwiftUI.Canvas { context, _ in
            guard let media = item.json["audio_source"].string ?? item.media, item.json["speed"]["reverse"].bool != true else { return }
            let bars = 90, from = Flicks.seconds(item.json["src_in"].int ?? 0), span = Flicks.seconds(item.duration) * item.rate / Double(bars)
            let width = size.width / CGFloat(bars)
            for bar in 0..<bars {
                let at = from + Double(bar) * span
                let tall = CGFloat(editor.art.level(media, from: at, to: at + span) ?? 0) * size.height
                let rect = CGRect(x: width * CGFloat(bar), y: size.height - tall, width: max(1, width - 1), height: tall)
                context.fill(Path(rect), with: .color(Theme.waveform.opacity(0.3)))
            }
        }
    }

    private func seek(_ item: Item, to time: Int64) {
        editor.player.seek(editor.frame(at: item.start + time))
    }

    // MARK: Controls

    private func controls(_ lane: AutomationLane, _ item: Item) -> some View {
        let here = now.flatMap { lane.key(at: $0, frame: model.frame) }
        return List {
            if model.locked { Text("The track is locked. Unlock it to change the curve.").foregroundStyle(Theme.warning).listRowBackground(Theme.surface) }
            if model.muted { Text("This clip is muted.").foregroundStyle(Theme.warning).listRowBackground(Theme.surface) }

            Section {
                if let now {
                    let height = sliding ?? lane.height(at: now)
                    VStack(alignment: .leading) {
                        HStack {
                            Text(lane.label)
                            Spacer()
                            Text(lane.text(lane.value(atHeight: height))).monospacedDigit()
                        }
                        .accessibilityHidden(true)
                        Slider(value: Binding(get: { height }, set: { sliding = $0 }), in: 0...1) { editing in
                            if editing { editor.player.pause() }
                            guard !editing, let height = sliding else { return }
                            setKey(at: now, value: lane.value(atHeight: height))
                        }
                        .accessibilityLabel("\(lane.label) at the playhead")
                        .accessibilityValue(lane.text(lane.value(atHeight: height)))
                        .accessibilityIdentifier("automation.value")
                    }
                } else {
                    Text("Move the playhead over the clip to set a key.").foregroundStyle(Theme.secondary)
                }
                HStack(spacing: 0) {
                    Button("Previous key", systemImage: "backward.end") { step(lane, item, forward: false) }
                        .disabled(!lane.keys.contains { $0.time + model.frame / 2 < playTime(item) })
                        .frame(width: 44, height: 44)
                            .accessibilityIdentifier("automation.previous")
                    Spacer()
                    if let here {
                        Button("Delete key", systemImage: "trash", role: .destructive) { deleteKey(lane, here) }
                            .frame(width: 44, height: 44)
                            .accessibilityIdentifier("automation.delete")
                    } else {
                        Button("Add key", systemImage: "plus.circle") {
                            if let now { setKey(at: now, value: lane.value(atHeight: lane.height(at: now))) }
                        }
                        .disabled(now == nil)
                        .frame(width: 44, height: 44)
                            .accessibilityIdentifier("automation.add")
                    }
                    Spacer()
                    Button("Next key", systemImage: "forward.end") { step(lane, item, forward: true) }
                        .disabled(!lane.keys.contains { $0.time - model.frame / 2 > playTime(item) })
                        .frame(width: 44, height: 44)
                            .accessibilityIdentifier("automation.next")
                }
                .buttonStyle(.borderless)
                .labelStyle(.iconOnly)
                .font(.title3)
                .frame(minHeight: 44)
            } footer: {
                Text(lane.keys.isEmpty ? "The first key holds its value over the whole clip. Add a second one to make it change."
                     : "Moving the slider sets a key at the playhead. Drag a key on the curve to move it.")
            }
            .disabled(model.locked || model.busy)
            .listRowBackground(Theme.surface)

            if !lane.keys.isEmpty {
                Section("Keys") {
                    ForEach(Array(lane.keys.enumerated()), id: \.offset) { index, key in
                        HStack {
                            Button { seek(item, to: key.time) } label: {
                                HStack {
                                    Text(String(format: "%.2f s", Flicks.seconds(key.time))).monospacedDigit()
                                    Spacer()
                                    Text(lane.text(key.value)).monospacedDigit()
                                }
                                .foregroundStyle(index == here ? Theme.accent : Theme.text)
                                .frame(minHeight: 44)
                                .contentShape(.rect)
                            }
                            .accessibilityHint("Goes to this key")
                            .accessibilityIdentifier("automation.key.\(index)")
                            Button("Delete key at \(String(format: "%.2f", Flicks.seconds(key.time))) seconds", systemImage: "trash", role: .destructive) {
                                deleteKey(lane, index)
                            }
                            .labelStyle(.iconOnly)
                            .frame(width: 44, height: 44)
                            .disabled(model.locked || model.busy)
                        }
                        .buttonStyle(.borderless)
                    }
                    Button("Remove all keys", role: .destructive) { confirmClear = true }
                        .frame(minHeight: 44)
                        .disabled(model.locked || model.busy)
                        .accessibilityIdentifier("automation.clear")
                        .confirmationDialog("Remove all keys?", isPresented: $confirmClear, titleVisibility: .visible) {
                            Button("Remove all keys", role: .destructive) { Task { await model.edit(editor, ["action": "clear"]) } }
                        } message: {
                            Text("The clip goes back to \(lane.text(lane.rest)).")
                        }
                }
                .listRowBackground(Theme.surface)
            }
        }
        .scrollContentBackground(.hidden)
    }

    private func playTime(_ item: Item) -> Int64 { editor.playhead - item.start }

    private func setKey(at time: Int64, value: Double) {
        Task {
            await model.edit(editor, ["action": "set", "at": .int(time), "value": .number(value)])
            sliding = nil
        }
    }

    private func deleteKey(_ lane: AutomationLane, _ index: Int) {
        guard lane.keys.indices.contains(index) else { return }
        Task { await model.edit(editor, ["action": "delete", "index": .int(Int64(index)), "from": .int(lane.keys[index].time)]) }
    }

    private func step(_ lane: AutomationLane, _ item: Item, forward: Bool) {
        let at = playTime(item), half = model.frame / 2
        let key = forward ? lane.keys.first { $0.time - half > at } : lane.keys.last { $0.time + half < at }
        if let key { seek(item, to: key.time) }
    }
}
