import Foundation

/// Edits with "Close gaps" on: the main video stays in one piece, and captions and titles move with it. Music plays on.
/// This is what the phone shows until the Mac answers. The Mac decides by the same rules, in magnet.rs.
nonisolated enum Magnet {
    static func isPicture(_ item: Item) -> Bool { item.kind == .video || item.kind == .image || item.kind == .code }

    /// Nothing else would show where this clip is, so taking it out leaves a gap.
    static func isMain(_ id: String, in doc: Doc) -> Bool {
        guard let place = doc.place(of: id), doc.tracks[place.track].kind == "video", !doc.tracks[place.track].locked else { return false }
        let item = doc.tracks[place.track].items[place.item]
        return isPicture(item) && !isCovered(item, on: place.track, in: doc)
    }

    /// True when lifting this clip onto an overlay track will actually place it over what follows it.
    static func canLift(_ id: String, in doc: Doc) -> Bool {
        guard isMain(id, in: doc), let place = doc.place(of: id) else { return false }
        let track = doc.tracks[place.track], item = track.items[place.item]
        guard track.visible else { return false }
        return track.items.contains { $0.id != id && isPicture($0) && !$0.hidden && $0.start >= item.end && $0.start < saturatingAdd(item.end, item.duration) }
    }

    private static func isCovered(_ item: Item, on row: Int, in doc: Doc) -> Bool {
        doc.tracks[(row + 1)...].contains { track in
            track.kind == "video" && track.visible
                && track.items.contains { isPicture($0) && !$0.hidden && $0.start < item.end && item.start < $0.end }
        }
    }

    private static func hasRole(_ names: [String], _ roles: [String]) -> Bool {
        names.contains { name in
            name.lowercased().split { !$0.isLetter && !$0.isNumber }.contains { word in
                roles.contains(String(word))
            }
        }
    }

    private static func isBoundMatte(_ item: Item) -> Bool {
        !item.json[path: ["look", "matte_binding"]].isNull && !item.json[path: ["look", "matte"]].isNull
    }

    private static func isConstantSpeed(_ item: Item) -> Bool {
        item.json[path: ["speed", "ramp"]].isNull
    }

    private static func isMusic(_ item: Item, on track: Track, in doc: Doc) -> Bool {
        guard item.kind == .audio, track.kind == "audio" else { return false }
        let mediaId = item.media ?? ""
        let mediaName = doc.media[mediaId]?["name"].string ?? ""
        return hasRole([track.id, track.name], ["music", "bgm", "bed"])
            && !hasRole([item.json["name"].string ?? "", mediaId, mediaName], ["voice", "voiceover", "dialogue", "dialog", "narration", "speech", "sfx"])
            && item.json[path: ["unsupported", "voiceoverText"]].isNull
    }

    private static func playsOn(_ item: Item, on track: Track, in doc: Doc) -> Bool {
        isMusic(item, on: track, in: doc)
            && item.volumeKeyframes.isEmpty
            && item.json[path: ["gain", "fx", "lowPassKeyframes"]].isNull
            && !item.isReversed
            && isConstantSpeed(item)
    }

    /// A title or a silent picture over the video goes on over a cut, like music under it.
    private static func playsOver(_ item: Item, on row: Int, in doc: Doc) -> Bool {
        doc.tracks[row].kind == "video" && item.kind == .text || doc.tracks[row].kind == "video" && isPicture(item)
            && (!item.hasAudio || item.isMuted) && !item.isReversed && isConstantSpeed(item)
            && isCovered(item, on: row, in: doc)
    }

    private static func saturatingAdd(_ a: Int64, _ b: Int64) -> Int64 {
        let (sum, overflow) = a.addingReportingOverflow(b)
        return overflow ? (b >= 0 ? .max : .min) : sum
    }

    /// Narration: the voices of a track where one runs over a place that the edit touches. Nothing of it goes away or moves.
    private static func narration(_ doc: Doc, _ places: [Int64]) -> Set<String> {
        let slack = Flicks.perSecond / 10
        return Set(doc.tracks.filter { $0.kind == "audio" }.flatMap { track -> [String] in
            let voices = track.items.filter { !isMusic($0, on: track, in: doc) }
            let runs = voices.contains { item in places.contains { saturatingAdd(item.start, slack) < $0 && saturatingAdd($0, slack) < item.end } }
            return runs ? voices.map(\.id) : []
        })
    }

    private static func isFragment(_ id: String, of base: String, beforeIds: Set<String>) -> Bool {
        if id == base { return true }
        guard !beforeIds.contains(id), id.hasPrefix("\(base)~") else { return false }
        let suffix = id.dropFirst(base.count + 1)
        return !suffix.isEmpty && suffix.unicodeScalars.allSatisfy { $0.value >= 0x30 && $0.value <= 0x39 }
    }

    private static func tailOf(_ base: String, in doc: Doc, beforeIds: Set<String>) -> (track: Int, item: Item)? {
        var best: (track: Int, item: Item)?
        for (row, track) in doc.tracks.enumerated() {
            for item in track.items where isFragment(item.id, of: base, beforeIds: beforeIds) {
                if best == nil || item.end > best!.item.end { best = (row, item) }
            }
        }
        return best
    }

    /// A transition belongs to two clips that touch. Where they no longer do, each half would be a fade to black.
    private static func partTransitions(before: Doc, after: Doc) -> [JSON] {
        let beforeIds = Set(before.tracks.flatMap(\.items).map(\.id))
        var ops: [JSON] = []
        var cleared: Set<String> = []
        for track in before.tracks where track.kind == "video" {
            for left in track.items where !isBoundMatte(left) && left.transitionOut != nil {
                for right in track.items where right.id != left.id && !isBoundMatte(right)
                    && left.end == right.start && right.transitionIn != nil
                {
                    let leftAfter = tailOf(left.id, in: after, beforeIds: beforeIds)
                    let rightAfter = after.place(of: right.id).map { (track: $0.track, item: after.tracks[$0.track].items[$0.item]) }
                    if let la = leftAfter, let ra = rightAfter, la.track == ra.track, la.item.end == ra.item.start { continue }
                    if let la = leftAfter, !after.tracks[la.track].locked, cleared.insert("\(la.item.id):out").inserted {
                        ops.append(["op": "patch", "item": .string(la.item.id), "set": JSON.nested(["look", "transition_out"], .null)])
                    }
                    if let ra = rightAfter, !after.tracks[ra.track].locked, cleared.insert("\(ra.item.id):in").inserted {
                        ops.append(["op": "patch", "item": .string(ra.item.id), "set": JSON.nested(["look", "transition_in"], .null)])
                    }
                }
            }
        }
        return ops
    }

    private static func withPartedTransitions(before: Doc, ops: [JSON]) -> [JSON] {
        guard !ops.isEmpty else { return [] }
        var after = before
        for op in ops { after.guess(op) }
        return ops + partTransitions(before: before, after: after)
    }

    private static func shift(_ doc: Doc, at places: [Int64], _ to: (Int64) -> Int64) -> [JSON] {
        let narration = narration(doc, places)
        let items: [JSON] = doc.tracks.filter { !$0.locked }.flatMap { track in
            track.items.filter { !isMusic($0, on: track, in: doc) && !isBoundMatte($0) && !narration.contains($0.id) && to($0.start) != $0.start }
                .map { ["op": "move", "item": .string($0.id), "start": .int(max(0, to($0.start)))] }
        }
        let markers: [JSON] = doc.markers.compactMap { marker in
            guard let at = marker["at"].int else { return nil }
            let next = max(0, to(at))
            guard next != at else { return nil }
            var updated = marker
            updated["at"] = .int(next)
            return ["op": "marker", "marker": updated]
        }
        return items + markers
    }

    /// The other clips of the main video on the same track, in order.
    private static func others(_ id: String, in doc: Doc) -> [Item] {
        guard let place = doc.place(of: id) else { return [] }
        return doc.tracks[place.track].items.filter { isPicture($0) && $0.id != id }
    }

    /// The clip that this one goes before when a finger lets go at `time`. Nil at the end.
    static func neighbour(of id: String, at time: Int64, in doc: Doc) -> String? {
        others(id, in: doc).first { time < $0.start + $0.duration / 2 }?.id
    }

    /// One place earlier or later. Nil when it is the first or last already.
    static func step(_ id: String, later: Bool, in doc: Doc) -> (before: String?, possible: Bool) {
        guard let item = doc.item(id) else { return (nil, false) }
        let others = others(id, in: doc)
        let next = others.firstIndex { $0.start >= item.start } ?? others.count
        if later { return (others.indices.contains(next + 1) ? others[next + 1].id : nil, next < others.count) }
        return (next > 0 ? others[next - 1].id : nil, next > 0)
    }

    static func move(_ id: String, before: String?, in doc: Doc) -> [JSON] {
        guard let item = doc.item(id) else { return [] }
        let others = others(id, in: doc)
        guard let target = before.map({ other in others.first { $0.id == other }?.start }) ?? max(item.end, others.map(\.end).max() ?? 0),
              target < item.start || target > item.end else { return [] }
        let length = item.duration, dest = target < item.start ? target : target - length
        let ops = shift(doc, at: [item.start, item.end, target]) { time in
            if item.start <= time, time < item.end { dest + time - item.start }
            else if target <= time, time < item.start { time + length }
            else if item.end <= time, time < target { time - length }
            else { time }
        }
        return withPartedTransitions(before: doc, ops: ops)
    }

    private static func cut(_ from: Int64, _ to: Int64, in doc: Doc, keeping id: String? = nil, untouched: Set<String>? = nil) -> [JSON] {
        guard from < to else { return [] }
        let span = to - from
        func map(_ t: Int64) -> Int64 { t < from ? t : (t < to ? from : t - span) }
        var usedIds = Set(doc.tracks.flatMap(\.items).map(\.id))
        var ops: [JSON] = []
        let voices = untouched ?? narration(doc, [from, to])
        for (row, track) in doc.tracks.enumerated() where !track.locked {
            for item in track.items where item.id != id && !isBoundMatte(item) && !voices.contains(item.id) {
                if playsOn(item, on: track, in: doc) || playsOver(item, on: row, in: doc) {
                    let s = map(item.start), e = map(item.end)
                    if s >= e {
                        ops.append(["op": "delete", "item": .string(item.id)])
                    } else {
                        let newLen = e - s
                        if newLen < item.duration {
                            ops.append(["op": "trim_end", "item": .string(item.id), "end": .int(item.start + newLen)])
                        }
                        if s != item.start {
                            ops.append(["op": "move", "item": .string(item.id), "start": .int(s)])
                        }
                    }
                } else if from <= item.start, item.end <= to {
                    ops.append(["op": "delete", "item": .string(item.id)])
                } else if item.start >= to {
                    ops.append(["op": "move", "item": .string(item.id), "start": .int(item.start - span)])
                } else if item.end <= from {
                    continue
                } else if item.start < from, item.end <= to {
                    ops.append(["op": "trim_end", "item": .string(item.id), "end": .int(from)])
                } else if item.start >= from, item.end > to {
                    ops.append(["op": "trim_start", "item": .string(item.id), "start": .int(to)])
                    ops.append(["op": "move", "item": .string(item.id), "start": .int(from)])
                } else if item.start < from, item.end > to {
                    let rightId = (2...).lazy.map { "\(item.id)~\($0)" }.first { usedIds.insert($0).inserted } ?? "\(item.id)~2"
                    ops.append(["op": "split", "item": .string(item.id), "at": .int(to)])
                    ops.append(["op": "trim_end", "item": .string(item.id), "end": .int(from)])
                    ops.append(["op": "move", "item": .string(rightId), "start": .int(from)])
                }
            }
        }
        for marker in doc.markers {
            guard let at = marker["at"].int else { continue }
            let next = map(at)
            guard next != at else { continue }
            var updated = marker
            updated["at"] = .int(next)
            ops.append(["op": "marker", "marker": updated])
        }
        return ops
    }

    static func delete(_ ids: [String], in doc: Doc) -> [JSON] {
        let sorted = ids.compactMap(doc.item).filter { $0.end > $0.start }.map { ($0.start, $0.end) }.sorted { $0.0 < $1.0 }
        var merged: [(Int64, Int64)] = []
        for range in sorted {
            if let last = merged.last, range.0 <= last.1 { merged[merged.count - 1].1 = max(last.1, range.1) }
            else { merged.append(range) }
        }
        let voices = narration(doc, merged.flatMap { [$0.0, $0.1] })
        var next = doc, ops: [JSON] = []
        for (from, to) in merged.reversed() {
            let step = cut(from, to, in: next, untouched: voices)
            for op in step { next.guess(op) }
            ops += step
        }
        guard !ops.isEmpty else { return [] }
        return ops + partTransitions(before: doc, after: next)
    }

    static func trim(_ id: String, start: Bool, to: Int64, in doc: Doc) -> [JSON] {
        guard let item = doc.item(id) else { return [] }
        let edge: (String, Int64) -> JSON = { ["op": .string($0), "item": .string(id), ($0 == "trim_start" ? "start" : "end"): .int($1)] }
        if start ? to > item.start : to < item.end {
            let at = start ? min(to, item.end - doc.canvas.frame) : max(to, item.start + doc.canvas.frame)
            guard start ? at > item.start : at < item.end else { return [] }
            let ops = start
                ? [edge("trim_start", at), ["op": "move", "item": .string(id), "start": .int(item.start)]] + cut(item.start, at, in: doc, keeping: id)
                : [edge("trim_end", at)] + cut(at, item.end, in: doc, keeping: id)
            return withPartedTransitions(before: doc, ops: ops)
        }
        let room = item.room(in: doc.media), most = start ? room.before : room.after
        let gained = min(start ? item.start - to : to - item.end, most ?? .max)
        guard gained > 0 else { return [] }
        let from = start ? item.start : item.end
        let ops = shift(doc, at: [from]) { $0 >= from ? $0 + gained : $0 } + [start ? edge("trim_start", item.start) : edge("trim_end", item.end + gained)]
        return withPartedTransitions(before: doc, ops: ops)
    }
}
