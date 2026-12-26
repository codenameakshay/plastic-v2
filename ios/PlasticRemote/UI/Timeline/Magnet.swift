import Foundation

/// Edits with "Close gaps" on: the main video stays in one piece, and captions and titles move with it. Music plays on.
/// This is what the phone shows until the Mac answers. The Mac decides by the same rules, in magnet.rs.
nonisolated enum Magnet {
    static func isPicture(_ item: Item) -> Bool { item.kind == .video || item.kind == .image || item.kind == .code }

    /// Nothing else would show where this clip is, so taking it out leaves a gap.
    static func isMain(_ id: String, in doc: Doc) -> Bool {
        guard let place = doc.place(of: id), doc.tracks[place.track].kind == "video", !doc.tracks[place.track].locked else { return false }
        let item = doc.tracks[place.track].items[place.item]
        return isPicture(item) && !doc.tracks[(place.track + 1)...].contains { track in
            track.kind == "video" && track.visible
                && track.items.contains { isPicture($0) && !$0.hidden && $0.start < item.end && item.start < $0.end }
        }
    }

    private static func isMusic(_ item: Item, on track: Track) -> Bool {
        track.kind == "audio" && ["music", "bgm", "bed"].contains { word in
            (track.name + " " + track.id).lowercased().split { !$0.isLetter && !$0.isNumber }.contains { $0 == word }
        }
    }

    /// A silent picture over the video goes on over a cut, like music under it.
    private static func playsOver(_ item: Item, in doc: Doc) -> Bool {
        isPicture(item) && (!item.hasAudio || item.isMuted) && !item.isReversed && !isMain(item.id, in: doc)
    }

    private static func shift(_ doc: Doc, _ to: (Int64) -> Int64) -> [JSON] {
        doc.tracks.filter { !$0.locked }.flatMap { track in
            track.items.filter { !isMusic($0, on: track) && to($0.start) != $0.start }
                .map { ["op": "move", "item": .string($0.id), "start": .int(to($0.start))] }
        }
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
        return shift(doc) { time in
            if item.start <= time, time < item.end { dest + time - item.start }
            else if target <= time, time < item.start { time + length }
            else if item.end <= time, time < target { time - length }
            else { time }
        }
    }

    private static func cut(_ from: Int64, _ to: Int64, in doc: Doc, keeping id: String? = nil) -> [JSON] {
        let gone = doc.tracks.filter { !$0.locked }.flatMap(\.items).filter { $0.id != id && from <= $0.start && $0.end <= to }.map(\.id)
        let music: [JSON] = doc.tracks.filter { !$0.locked }.flatMap { track in
            track.items.filter { (isMusic($0, on: track) || playsOver($0, in: doc)) && $0.id != id && !gone.contains($0.id) && $0.start < to && $0.end > from }
                .map { ["op": "trim_end", "item": .string($0.id), "end": .int($0.end - (min(to, $0.end) - from))] }
        }
        let moves = shift(doc) { $0 >= to ? $0 - (to - from) : $0 }.filter { move in move["item"].string.map { !gone.contains($0) } ?? false }
        return gone.map { ["op": "delete", "item": .string($0)] } + music + moves
    }

    static func delete(_ ids: [String], in doc: Doc) -> [JSON] {
        var next = doc, ops: [JSON] = []
        for item in ids.compactMap(doc.item).sorted(by: { $0.start > $1.start }) {
            let step = cut(item.start, item.end, in: next)
            for op in step { next.guess(op) }
            ops += step
        }
        return ops
    }

    static func trim(_ id: String, start: Bool, to: Int64, in doc: Doc) -> [JSON] {
        guard let item = doc.item(id) else { return [] }
        let edge: (String, Int64) -> JSON = { ["op": .string($0), "item": .string(id), ($0 == "trim_start" ? "start" : "end"): .int($1)] }
        if start ? to > item.start : to < item.end {
            let at = start ? min(to, item.end - doc.canvas.frame) : max(to, item.start + doc.canvas.frame)
            return start
                ? [edge("trim_start", at), ["op": "move", "item": .string(id), "start": .int(item.start)]] + cut(item.start, at, in: doc, keeping: id)
                : [edge("trim_end", at)] + cut(at, item.end, in: doc, keeping: id)
        }
        let room = item.room(in: doc.media), most = start ? room.before : room.after
        let gained = min(start ? item.start - to : to - item.end, most ?? .max)
        guard gained > 0 else { return [] }
        let from = start ? item.start : item.end
        return shift(doc) { $0 >= from ? $0 + gained : $0 } + [start ? edge("trim_start", item.start) : edge("trim_end", item.end + gained)]
    }
}
