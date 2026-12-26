import Foundation
import Testing
@testable import PlasticRemote

/// The same project and the same answers as in magnet.rs.
struct MagnetTests {
    private let s = Flicks.perSecond

    private var doc: Doc {
        func clip(_ id: String, _ at: Int64) -> JSON {
            ["id": .string(id), "name": .string(id), "type": "video", "media": "m", "src_in": .int(2 * s), "start": .int(at * s), "end": .int((at + 4) * s)]
        }
        func caption(_ id: String, _ at: Int64) -> JSON {
            ["id": .string(id), "type": "caption", "text": .string(id), "start": .int((at + 1) * s), "end": .int((at + 2) * s)]
        }
        return Doc(snapshot: ["revision": "r", "project": [
            "canvas": ["width": 64, "height": 64, "fps": 30, "sample_rate": 48000],
            "media": ["m": ["type": "video", "duration": .int(20 * s)]],
            "tracks": [
                ["id": "cap", "name": "Captions", "kind": "caption", "items": [caption("c1", 0), caption("c2", 4), caption("c3", 8)]],
                ["id": "v", "name": "Video", "kind": "video", "items": [clip("a", 0), clip("b", 4), clip("c", 8)]],
                ["id": "mu", "name": "Music", "kind": "audio", "items": [
                    ["id": "song", "type": "audio", "media": "song", "start": 0, "end": .int(12 * s)]]],
            ],
        ]])
    }

    private func after(_ ops: [JSON]) -> (String) -> [Int64]? {
        var next = doc
        for op in ops { next.guess(op) }
        return { id in next.item(id).map { [$0.start / s, $0.end / s] } }
    }

    @Test func aClipGoesBetweenOthersWithItsCaption() {
        let at = after(Magnet.move("c", before: "b", in: doc))
        #expect(at("a") == [0, 4] && at("c") == [4, 8] && at("b") == [8, 12])
        #expect(at("c3") == [5, 6] && at("c2") == [9, 10] && at("song") == [0, 12])
        let last = after(Magnet.move("a", before: nil, in: doc))
        #expect(last("b") == [0, 4] && last("a") == [8, 12] && last("c1") == [9, 10])
        #expect(Magnet.move("b", before: "c", in: doc).isEmpty, "it is there already")
        #expect(Magnet.neighbour(of: "a", at: 5 * s, in: doc) == "b")
        #expect(Magnet.neighbour(of: "a", at: 7 * s, in: doc) == "c")
        #expect(Magnet.neighbour(of: "a", at: 11 * s, in: doc) == nil)
        #expect(Magnet.step("b", later: false, in: doc) == ("a", true) && Magnet.step("b", later: true, in: doc) == (nil, true))
        #expect(!Magnet.step("a", later: false, in: doc).possible && !Magnet.step("c", later: true, in: doc).possible)
    }

    @Test func aDeletedOrShorterClipLeavesNoGap() {
        let deleted = after(Magnet.delete(["b"], in: doc))
        #expect(deleted("c") == [4, 8] && deleted("c3") == [5, 6] && deleted("c2") == nil && deleted("song") == [0, 8])
        let two = after(Magnet.delete(["a", "b"], in: doc))
        #expect(two("c") == [0, 4] && two("song") == [0, 4])
        let end = after(Magnet.trim("a", start: false, to: 3 * s, in: doc))
        #expect(end("a") == [0, 3] && end("b") == [3, 7] && end("c2") == [4, 5])
        let start = after(Magnet.trim("b", start: true, to: 5 * s, in: doc))
        #expect(start("b") == [4, 7] && start("c") == [7, 11] && start("c3") == [8, 9])
    }

    @Test func aLongerClipMakesRoomAsFarAsItsFootageGoes() {
        let end = after(Magnet.trim("a", start: false, to: 6 * s, in: doc))
        #expect(end("a") == [0, 6] && end("b") == [6, 10] && end("c2") == [7, 8] && end("song") == [0, 12])
        let front = after(Magnet.trim("b", start: true, to: 0, in: doc))
        #expect(front("a") == [0, 4] && front("b") == [4, 10] && front("c") == [10, 14])
    }

    @Test func theFirstClipDoesNotCarryTheNarrationAway() {
        var next = doc
        next.tracks.append(Track(json: ["id": "vo", "name": "Voice", "kind": "audio"], items: [
            Item(["id": "told", "type": "audio", "media": "vo", "start": 0, "end": .int(10 * s)]), Item(["id": "more", "type": "audio", "media": "vo", "start": .int(10 * s), "end": .int(12 * s)]),
        ]))
        next.tracks.append(Track(json: ["id": "fx", "name": "FX", "kind": "audio"], items: [Item(["id": "hit", "type": "audio", "media": "vo", "start": .int(5 * s), "end": .int(6 * s)])]))
        for op in Magnet.move("a", before: nil, in: next) { next.guess(op) }
        #expect(next.item("told")?.start == 0 && next.item("more")?.start == 10 * s && next.item("hit")?.start == s)
    }

    @Test func aSilentPictureOverTheVideoPlaysOnOverACut() {
        var next = doc
        next.tracks.insert(Track(json: ["id": "o", "name": "Overlay", "kind": "video"], items: [Item(["id": "over", "type": "image", "start": .int(3 * s), "end": .int(9 * s)])]), at: 1)
        for op in Magnet.delete(["b"], in: next) { next.guess(op) }
        #expect(next.item("over").map { [$0.start / s, $0.end / s] } == [3, 5])
        var titled = doc
        titled.tracks.insert(Track(json: ["id": "t", "name": "Titles", "kind": "video"], items: [Item(["id": "title", "type": "text", "start": .int(3 * s), "end": .int(9 * s)])]), at: 0)
        for op in Magnet.delete(["b"], in: titled) { titled.guess(op) }
        #expect(titled.item("title").map { [$0.start / s, $0.end / s] } == [3, 5] && titled.item("title~2") == nil)
    }

    @Test func aClipOverTheVideoIsNotTheMainVideo() {
        var next = doc
        next.tracks.insert(Track(json: ["id": "o", "name": "Overlay", "kind": "video"], items: [Item(["id": "over", "type": "image", "start": .int(s), "end": .int(2 * s)])]), at: 1)
        #expect(!Magnet.isMain("over", in: next) && Magnet.isMain("a", in: next) && !Magnet.isMain("song", in: next))
    }

    @Test func cutParityForMusicVoiceoverTitlesOverlaysMarkersAndBoundMattes() {
        var next = doc
        next.markers = [["id": "m1", "name": "mid", "at": .int(9 * s)]]
        next.tracks.insert(Track(json: ["id": "t", "name": "Titles", "kind": "video"], items: [
            Item(["id": "title", "type": "text", "text": "Hi", "start": .int(2 * s), "end": .int(6 * s)]),
        ]), at: 0)
        next.tracks.insert(Track(json: ["id": "o", "name": "Overlay", "kind": "video"], items: [
            Item(["id": "inside_over", "type": "image", "start": .int(6 * s), "end": .int(10 * s)]),
            Item(["id": "rev_over", "type": "video", "media": "m", "src_in": 0, "start": .int(2 * s), "end": .int(10 * s), "speed": ["rate": 1, "reverse": true]]),
        ]), at: 1)
        next.tracks.insert(Track(json: ["id": "cutout", "name": "Cutout", "kind": "video"], items: [
            Item(["id": "matte", "type": "video", "media": "m", "src_in": 0, "start": .int(8 * s), "end": .int(12 * s),
                  "look": ["matte": ["media": "m"], "matte_binding": ["clip": "c", "from": 0, "to": .int(4 * s)]]]),
        ]), at: 1)
        next.tracks.append(Track(json: ["id": "vo", "name": "Voice", "kind": "audio"], items: [
            Item(["id": "voice", "type": "audio", "media": "vo", "src_in": 0, "start": .int(2 * s), "end": .int(10 * s)]),
        ]))
        // Add a second music clip starting after the cut, and a voice clip placed on the Music track.
        let musicRow = next.tracks.firstIndex { $0.id == "mu" }!
        next.tracks[musicRow].items[0].end = 8 * s
        next.tracks[musicRow].items.append(Item(["id": "song2", "name": "song2", "type": "audio", "media": "song", "start": .int(8 * s), "end": .int(12 * s)]))
        next.tracks[musicRow].items.append(Item(["id": "narration", "name": "Voiceover", "type": "audio", "media": "vo", "src_in": 0, "start": .int(2 * s), "end": .int(10 * s)]))

        for op in Magnet.delete(["b"], in: next) { next.guess(op) }
        func span(_ id: String) -> [Int64]? { next.item(id).map { [$0.start / s, $0.end / s] } }
        #expect(span("title") == [2, 4], "title ending inside the cut is trimmed")
        #expect(span("inside_over") == [4, 6], "overlay starting inside the cut moves to cut start and keeps remaining length")
        #expect(span("rev_over") == [2, 4] && span("rev_over~2") == [4, 6], "reversed overlay is split instead of playing on")
        #expect(span("matte") == [8, 12], "bound matte stays out of cut")
        #expect(span("voice") == [2, 10] && span("narration") == [2, 10], "narration that runs on beyond the clip stays whole")
        #expect(span("song") == [0, 4] && span("song2") == [4, 8], "second music clip shifts earlier with the cut")
        #expect(next.markers.first?["at"].int == 5 * s, "marker shifts with the cut")
    }

    @Test func overlappingDeletesMarkersOnMoveCanLiftAndOlderMacMeta() {
        var next = doc
        next.markers = [["id": "m1", "name": "third", "at": .int(9 * s)]]
        for op in Magnet.move("c", before: "b", in: next) { next.guess(op) }
        #expect(next.markers.first?["at"].int == 5 * s, "marker moves with its clip on reorder")

        // Overlapping clips deleted together merge their ranges instead of double-cutting.
        var overlap = doc
        overlap.tracks[1].items[0].end = 5 * s
        overlap.tracks[1].items[1].start = 3 * s
        for op in Magnet.delete(["a", "b"], in: overlap) { overlap.guess(op) }
        #expect(overlap.item("c").map { [$0.start / s, $0.end / s] } == [0, 4])

        // Only clips with another clip following them can be lifted over what follows.
        #expect(Magnet.canLift("a", in: doc) && Magnet.canLift("b", in: doc) && !Magnet.canLift("c", in: doc))

        // Older Mac omits close_gaps from timeline.meta; newer Mac includes it.
        let store = TimelineStore()
        store.closesGaps = true
        store.applyMeta([:])
        #expect(!store.macClosesGaps && !store.canCloseGaps)
        store.applyMeta(["close_gaps": true])
        #expect(store.macClosesGaps && store.canCloseGaps)
    }
}
