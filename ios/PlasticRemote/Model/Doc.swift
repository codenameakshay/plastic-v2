import Foundation

/// Plastic's exact time unit. Seconds and frames convert to it without drift.
nonisolated enum Flicks {
    static let perSecond: Int64 = 705_600_000
    static func seconds(_ flicks: Int64) -> Double { Double(flicks) / Double(perSecond) }
    static func from(seconds: Double) -> Int64 {
        guard !seconds.isNaN else { return 0 }
        let limit = Double(Int64.max / 2)
        guard seconds.isFinite else { return seconds.sign == .minus ? -(Int64.max / 2) : Int64.max / 2 }
        let scaled = (seconds * Double(perSecond)).rounded()
        guard scaled.isFinite else { return seconds.sign == .minus ? -(Int64.max / 2) : Int64.max / 2 }
        if scaled >= limit { return Int64.max / 2 }
        if scaled <= -limit { return -(Int64.max / 2) }
        return Int64(scaled)
    }
}

nonisolated struct Canvas: Equatable, Sendable {
    var width = 1920.0
    var height = 1080.0
    var fps: Int64 = 30

    var frame: Int64 { max(1, Flicks.perSecond / max(fps, 1)) }
    var aspect: Double { height > 0 ? width / height : 16 / 9 }

    /// The nearest whole frame, also before zero, where integer division rounds the wrong way.
    func onFrame(_ time: Int64) -> Int64 {
        let step = frame
        let units = (Double(time) / Double(step)).rounded()
        let limit = Double(Int64.max / step)
        if !units.isFinite || abs(units) >= limit { return units.sign == .minus ? -limit.rounded(.down).asInt64 * step : limit.rounded(.down).asInt64 * step }
        return Int64(units) * step
    }
    /// The first frame at or after a time, as the Mac counts it.
    func frameNumber(at time: Int64) -> Int64 {
        guard time > 0 else { return 0 }
        let step = frame
        return time / step + (time % step > 0 ? 1 : 0)
    }
    /// The frame here that shows the moment of `frame` in another canvas. A new frame rate keeps the playhead's time.
    func frameNumber(of frame: Int64, in old: Canvas) -> Int64 { old.fps == fps ? frame : frameNumber(at: frame.multipliedReportingOverflow(by: old.frame).partialValue) }
}

private extension Double {
    nonisolated var asInt64: Int64 { Int64(self) }
}

nonisolated struct Item: Identifiable, Equatable, Sendable {
    enum Kind: String, Sendable { case video, audio, image, text, caption, code, adjustment, shader, zoom, other }

    var json: JSON
    private(set) var id: String
    private(set) var kind: Kind

    init(_ json: JSON) {
        self.json = json
        id = json["id"].string ?? ""
        kind = json["type"].string.flatMap(Kind.init) ?? .other
    }

    var start: Int64 { get { json["start"].int ?? 0 } set { json["start"] = .int(newValue) } }
    var end: Int64 { get { json["end"].int ?? 0 } set { json["end"] = .int(newValue) } }
    var duration: Int64 { end - start }
    var media: String? { json["media"].string }
    /// The file that the sound comes from. A cleaned voice has its own.
    var soundMedia: String? { json["audio_source"].string ?? media }
    var hidden: Bool { json["hidden"].bool ?? false }
    var isReversed: Bool { json["speed"]["reverse"].bool ?? false }
    var rate: Double { json["speed"]["rate"].double ?? 1 }
    var colorLabel: String? { json[path: ["unsupported", "colorLabel"]].string }
    var hasAudio: Bool { kind == .audio || (kind == .video && !json["audio"].isNull) }
    var fadeIn: Int64 { (kind == .video ? json[path: ["audio", "fade_in"]] : json[path: ["gain", "fade_in"]]).int ?? 0 }
    var fadeOut: Int64 { (kind == .video ? json[path: ["audio", "fade_out"]] : json[path: ["gain", "fade_out"]]).int ?? 0 }
    var takesTransition: Bool { kind == .video || kind == .image || kind == .code }
    var isMuted: Bool { (kind == .video ? json[path: ["audio", "muted"]] : json[path: ["gain", "muted"]]).bool ?? false }
    var volume: Double { (kind == .video ? json[path: ["audio", "volume"]] : json[path: ["gain", "volume"]]).double ?? 100 }
    var volumeKeyframes: [JSON] { (kind == .video ? json[path: ["audio", "fx", "volumeKeyframes"]] : json[path: ["gain", "fx", "volumeKeyframes"]]).array ?? [] }
    var keyframeLanes: [JSON] { json[path: ["look", "keyframes"]].array ?? [] }
    var isStabilized: Bool {
        let stab = json[path: ["look", "stabilize"]]
        return !stab.isNull && stab != .bool(false)
    }
    var transitionIn: String? { json[path: ["look", "transition_in", "preset"]].string }
    var transitionOut: String? { json[path: ["look", "transition_out", "preset"]].string }
    /// Where the clip stops in its source, for a clip that plays one.
    var sourceEnd: Int64? {
        guard let start = json["src_in"].int else { return nil }
        return json["speed"]["source_end"].int ?? start + Int64(Double(duration) * max(rate, 0.01))
    }
    /// How much longer the clip can get at each end, on the timeline. Nil means that nothing limits it.
    func room(in library: [String: JSON]) -> (before: Int64?, after: Int64?) {
        guard let start = json["src_in"].int, let end = sourceEnd else { return (nil, nil) }
        let rate = max(rate, 0.01)
        let lead = Int64(Double(start) / rate)
        let tail = media.flatMap { library[$0]?["duration"].int }.map { Int64(Double(max(0, $0 - end)) / rate) }
        return isReversed ? (tail ?? 0, lead) : (lead, tail)
    }
    var title: String {
        if kind == .text || kind == .caption, let text = json["text"].string, !text.isEmpty { return text }
        return json["name"].string ?? id
    }
}

nonisolated struct Track: Identifiable, Equatable, Sendable {
    /// The track's own fields, without items.
    var json: JSON
    var items: [Item]

    var id: String { json["id"].string ?? "" }
    var name: String { json["name"].string ?? id }
    var kind: String { json["kind"].string ?? "" }
    var visible: Bool { json["visible"].bool ?? true }
    var muted: Bool { json["muted"].bool ?? false }
    var locked: Bool { json["locked"].bool ?? false }
    var solo: Bool { json["solo"].bool ?? false }

    /// What the track holds, as a symbol. Titles, pictures and graphics share the video tracks.
    var symbol: String {
        switch kind {
        case "audio": "waveform"
        case "caption": "captions.bubble"
        case "adjustment", "layout": "camera.filters"
        default:
            switch items.first?.kind {
            case .text: "textformat"
            case .image: "photo"
            case .code: "sparkles"
            case .shader: "wand.and.stars"
            default: "film"
            }
        }
    }

    /// The empty time around `at`, up to the next clip. The space after the last clip is not a gap.
    func gap(at: Int64) -> (start: Int64, end: Int64)? {
        guard !locked, at >= 0 else { return nil }
        var left: Int64 = 0
        var right: Int64?
        for item in items {
            if item.start <= at, at < item.end { return nil }
            if item.end <= at { left = max(left, item.end) }
            else if item.start > at { right = min(right ?? item.start, item.start) }
        }
        guard let right, right - left >= Flicks.perSecond / 100 else { return nil }
        return (left, right)
    }
}

/// The project as the phone draws it.
nonisolated struct Doc: Equatable, Sendable {
    var name = ""
    var canvas = Canvas()
    var tracks: [Track] = []
    var media: [String: JSON] = [:]
    var markers: [JSON] = []
    var revision = ""
    var canUndo = false
    var canRedo = false
    var frames: Int64 = 0

    init() {}

    init(snapshot: JSON) {
        let project = snapshot["project"]
        name = project["name"].string ?? ""
        media = project["media"].object ?? [:]
        markers = project["markers"].array ?? []
        tracks = (project["tracks"].array ?? []).map { track in
            var fields = track
            fields["items"] = []
            return Track(json: fields, items: (track["items"].array ?? []).map(Item.init))
        }
        read(canvas: project["canvas"])
        read(status: snapshot)
    }

    private mutating func read(canvas json: JSON) {
        canvas = Canvas(width: json["width"].double ?? 1920, height: json["height"].double ?? 1080, fps: json["fps"].int ?? 30)
    }

    mutating func read(status: JSON) {
        revision = status["revision"].string ?? revision
        canUndo = status["can_undo"].bool ?? canUndo
        canRedo = status["can_redo"].bool ?? canRedo
        frames = status["frames"].int ?? frames
    }

    /// Takes in a change event. False means the phone missed one and must load the project again.
    mutating func take(_ change: JSON) -> Bool {
        guard change["base"].string == revision else { return false }
        var gone = Set((change["removed"].array ?? []).compactMap(\.string))
        var added: [String: [Item]] = [:]
        for entry in change["items"].array ?? [] {
            let item = Item(entry["item"])
            gone.insert(item.id)
            added[entry["track"].string ?? "", default: []].append(item)
        }
        if let fresh = change["tracks"].array {
            let items = Dictionary(tracks.map { ($0.id, $0.items) }, uniquingKeysWith: { first, _ in first })
            tracks = fresh.map { Track(json: $0, items: items[$0["id"].string ?? ""] ?? []) }
        }
        for index in tracks.indices {
            let new = added[tracks[index].id] ?? []
            guard !new.isEmpty || tracks[index].items.contains(where: { gone.contains($0.id) }) else { continue }
            tracks[index].items.removeAll { gone.contains($0.id) }
            tracks[index].items.append(contentsOf: new)
            tracks[index].sort()
        }
        for (id, value) in change["media"].object ?? [:] { media[id] = value }
        for id in change["media_removed"].array ?? [] { media[id.string ?? ""] = nil }
        if let markers = change["markers"].array { self.markers = markers }
        if let name = change["name"].string { self.name = name }
        if !change["canvas"].isNull { read(canvas: change["canvas"]) }
        read(status: change)
        return true
    }

    // MARK: Reading

    func item(_ id: String) -> Item? { place(of: id).map { tracks[$0.track].items[$0.item] } }
    func track(of item: String) -> Track? { place(of: item).map { tracks[$0.track] } }

    func place(of id: String) -> (track: Int, item: Int)? {
        for (index, track) in tracks.enumerated() {
            if let item = track.items.firstIndex(where: { $0.id == id }) { return (index, item) }
        }
        return nil
    }

    var end: Int64 { tracks.lazy.flatMap(\.items).map(\.end).max() ?? 0 }

    // MARK: Guessing an edit's result

    /// Shows an edit before the Mac answers. The Mac's own result replaces it, so an edit that this does
    /// not know simply appears a moment later.
    mutating func guess(_ op: JSON) {
        switch op["op"].string {
        case "batch": for op in op["ops"].array ?? [] { guess(op) }
        case "patch": change(op["item"]) { $0.json = Item.patched($0.json, op["set"]) }
        case "move":
            guard let id = op["item"].string, let place = place(of: id), let start = op["start"].int else { return }
            var item = tracks[place.track].items.remove(at: place.item)
            let length = item.duration
            item.start = max(0, start)
            item.end = item.start + length
            let target = op["to_track"].string.flatMap { id in tracks.firstIndex { $0.id == id } } ?? place.track
            tracks[target].items.append(item)
            tracks[target].sort()
        case "trim_start":
            let shortest = canvas.frame, library = media
            change(op["item"]) { item in
                guard let start = op["start"].int else { return }
                let earliest = item.room(in: library).before.map { max(0, item.start - $0) } ?? 0
                let new = min(max(earliest, start), item.end - shortest)
                let shift = Int64(Double(new - item.start) * item.rate)
                if item.isReversed, let end = item.sourceEnd {
                    item.json["speed"]["source_end"] = .int(end - shift)
                } else if let source = item.json["src_in"].int {
                    item.json["src_in"] = .int(max(0, source + shift))
                }
                item.start = new
            }
        case "trim_end":
            let shortest = canvas.frame, library = media
            change(op["item"]) { item in
                guard let end = op["end"].int else { return }
                let latest = item.room(in: library).after.map { item.end + $0 } ?? .max
                let new = min(max(item.start + shortest, end), latest)
                let shift = Int64(Double(new - item.end) * item.rate)
                if item.isReversed, let source = item.json["src_in"].int {
                    item.json["src_in"] = .int(max(0, source - shift))
                } else if let end = item.json["speed"]["source_end"].int {
                    item.json["speed"]["source_end"] = .int(end + shift)
                }
                item.end = new
            }
        case "delete":
            if let place = op["item"].string.flatMap(place(of:)) { tracks[place.track].items.remove(at: place.item) }
        case "split":
            guard let place = op["item"].string.flatMap(place(of:)), let at = op["at"].int else { return }
            var left = tracks[place.track].items[place.item]
            guard at > left.start, at < left.end else { return }
            var right = left
            left.end = at
            right.start = at
            // The name that the Mac gives it, so an edit of this half that is made before the Mac answers finds it.
            right.json["id"] = .string((2...).lazy.map { "\(left.id)~\($0)" }.first { item($0) == nil } ?? "")
            if let source = right.json["src_in"].int { right.json["src_in"] = .int(source + Int64(Double(at - left.start) * left.rate)) }
            tracks[place.track].items.replaceSubrange(place.item...place.item, with: [left, Item(right.json)])
        case "set_track":
            guard let index = tracks.firstIndex(where: { $0.id == op["track"].string }) else { return }
            for key in ["name", "visible", "muted", "locked", "solo"] where !op[key].isNull { tracks[index].json[key] = op[key] }
            if let to = op["index"].int { tracks.insert(tracks.remove(at: index), at: min(max(0, Int(to)), tracks.count)) }
        case "marker":
            markers.removeAll { $0["id"] == op["marker"]["id"] }
            markers.append(op["marker"])
        case "remove_marker": markers.removeAll { $0["id"] == op["id"] }
        case "add_track":
            guard let id = op["id"].string, !tracks.contains(where: { $0.id == id }) else { return }
            var fields = op
            fields["items"] = []
            let index = op["index"].int.map { min(max(0, Int($0)), tracks.count) } ?? tracks.count
            tracks.insert(Track(json: fields, items: []), at: index)
        case "insert":
            guard let trackId = op["track"].string, let index = tracks.firstIndex(where: { $0.id == trackId }) else { return }
            var raw = op["item"]
            if (raw["id"].string ?? "").isEmpty { raw["id"] = .string("pending-\(UUID().uuidString)") }
            tracks[index].items.append(Item(raw))
            tracks[index].sort()
        case "ripple_delete":
            let rawRanges = (op["ranges"].array ?? []).compactMap { pair -> (Int64, Int64)? in
                guard let arr = pair.array, arr.count == 2, let s = arr[0].int, let e = arr[1].int, e > s else { return nil }
                return (s, e)
            }.sorted { $0.0 < $1.0 }
            var merged: [(Int64, Int64)] = []
            for range in rawRanges {
                if let last = merged.last, range.0 <= last.1 { merged[merged.count - 1].1 = max(last.1, range.1) }
                else { merged.append(range) }
            }
            for (start, end) in merged.reversed() {
                let len = end - start
                for index in tracks.indices {
                    if tracks[index].locked { continue }
                    tracks[index].items.removeAll { $0.start >= start && $0.end <= end }
                    for i in tracks[index].items.indices {
                        if tracks[index].items[i].start >= end {
                            tracks[index].items[i].start -= len
                            tracks[index].items[i].end -= len
                        } else if tracks[index].items[i].start < start && tracks[index].items[i].end > end {
                            tracks[index].items[i].end -= len
                        } else if tracks[index].items[i].start < start && tracks[index].items[i].end > start {
                            tracks[index].items[i].end = max(tracks[index].items[i].start + canvas.frame, start)
                        } else if tracks[index].items[i].start >= start && tracks[index].items[i].start < end {
                            tracks[index].items[i].end = max(start + canvas.frame, tracks[index].items[i].end - len)
                            tracks[index].items[i].start = start
                        }
                    }
                    tracks[index].sort()
                }
            }
        default: break
        }
    }

    private mutating func change(_ id: JSON, _ edit: (inout Item) -> Void) {
        guard let place = id.string.flatMap(place(of:)) else { return }
        edit(&tracks[place.track].items[place.item])
        tracks[place.track].sort()
    }
}

extension Track {
    fileprivate nonisolated mutating func sort() { items.sort { ($0.start, $0.id) < ($1.start, $1.id) } }
}

extension Item {
    /// The Mac keeps a clip's transform inside `look`, but accepts it at the top level too.
    fileprivate nonisolated static func patched(_ json: JSON, _ set: JSON) -> JSON {
        var set = set
        if !json["look"].isNull, !set["transform"].isNull, case .object(var fields) = set {
            fields["look"] = (fields["look"] ?? [:]).merging(["transform": fields.removeValue(forKey: "transform") ?? [:]])
            set = .object(fields)
        }
        return json.merging(set)
    }
}
