import Foundation
import Testing
@testable import PlasticRemote

struct PairingCodeTests {
    @Test func readsTheMacsLink() throws {
        let print = Data(repeating: 7, count: 32)
        let code = try #require(PairingCode("plastic://pair?v=1&f=\(print.base64URL)&t=secret&p=47625&n=My%20Mac&a=192.168.1.4,studio.local,home.example:9000"))
        #expect(code.fingerprint == print && code.name == "My Mac" && code.port == 47625)
        #expect(code.hosts == ["192.168.1.4", "studio.local", "home.example:9000"])
    }

    @Test(arguments: ["", "https://pair?v=1", "plastic://pair?v=2&t=a&p=1&f=aa", "plastic://pair?v=1&t=a&p=1&f=AAAA"])
    func refusesAnythingElse(_ text: String) { #expect(PairingCode(text) == nil) }

    @Test func anAddressCanCarryItsOwnPort() {
        let mac = PairedMac(name: "Mac", pin: Pin(fingerprint: Data(repeating: 1, count: 32)), port: 1, hosts: [])
        #expect(mac.route("10.0.0.2") == ("10.0.0.2", 1))
        #expect(mac.route("home.example:9000") == ("home.example", 9000))
        #expect(mac.route("[2001:db8::1]") == ("2001:db8::1", 1))
        #expect(mac.route("[2001:db8::1]:9000") == ("2001:db8::1", 9000))
    }
}

struct DocTests {
    private func doc() -> Doc {
        Doc(snapshot: ["revision": "a", "frames": 300, "project": ["name": "P", "canvas": ["width": 1920, "height": 1080, "fps": 30], "tracks": [
            ["id": "v", "kind": "video", "items": [["id": "one", "type": "video", "start": 0, "end": 7_056_000_000, "src_in": 0, "look": ["opacity": 1.0, "transform": ["x": 0.0]]]]],
        ]]])
    }

    @Test func aChangeEventUpdatesOnlyWhatItNames() {
        var doc = doc()
        let first = doc.take(["base": "a", "revision": "b", "items": [["track": "v", "item": ["id": "two", "type": "image", "start": 100, "end": 200]]], "removed": []])
        #expect(first)
        #expect(doc.tracks[0].items.map(\.id) == ["one", "two"] && doc.revision == "b")
        let missed = doc.take(["base": "a", "revision": "c"])
        #expect(!missed, "a missed change must be noticed")
        let second = doc.take(["base": "b", "revision": "c", "items": [], "removed": ["one"]])
        #expect(second)
        #expect(doc.tracks[0].items.map(\.id) == ["two"])
    }

    @Test func guessesMatchTheMacsRules() {
        var doc = doc()
        doc.guess(["op": "patch", "item": "one", "set": ["transform": ["x": 40]]])
        #expect(doc.item("one")?.json[path: ["look", "transform", "x"]] == 40)
        #expect(doc.item("one")?.json[path: ["look", "opacity"]].double == 1)
        doc.guess(["op": "trim_start", "item": "one", "start": 705_600_000])
        #expect(doc.item("one")?.json["src_in"] == 705_600_000)
        doc.guess(["op": "split", "item": "one", "at": 1_411_200_000])
        #expect(doc.tracks[0].items.count == 2 && doc.tracks[0].items[1].json["src_in"] == 1_411_200_000)
    }

    @Test func aNewFrameRateKeepsThePlayheadsTime() {
        let slow = Canvas(fps: 30), fast = Canvas(fps: 60), film = Canvas(fps: 24)
        #expect(fast.frameNumber(of: 300, in: slow) == 600 && slow.frameNumber(of: 600, in: fast) == 300)
        #expect(film.frameNumber(of: 1, in: slow) == 1, "the first frame at or after the old time")
        #expect(slow.frameNumber(of: 7, in: slow) == 7)
    }

    @MainActor @Test func onlyAClipThatAnEditMadeIsSelected() {
        let before = doc()
        var now = before
        _ = now.take(["base": "a", "revision": "b", "items": [["track": "v", "item": ["id": "two", "type": "image", "start": 100, "end": 200]],
                                                              ["track": "v", "item": ["id": "three", "type": "image", "start": 200, "end": 300]]], "removed": []])
        #expect(Editor.made(by: ["selected": "two"], before: before, now: now, selection: []) == ["two"])
        #expect(Editor.made(by: ["selected": "one"], before: before, now: now, selection: []) == nil, "it was only moved")
        #expect(Editor.made(by: ["selected": "two"], before: before, now: now, selection: ["one", "x"]) == nil, "the group stays")
        #expect(Editor.made(by: ["added": ["two", "three"]], before: before, now: now, selection: ["one"]) == ["two", "three"])
        #expect(Editor.made(by: ["selected": nil], before: before, now: now, selection: ["one"]) == nil)
    }

    @MainActor @Test func aSoundJobTellsHowItEnded() {
        func outcome(_ state: JSON, _ result: JSON = nil, detail: JSON = nil, kind: JSON = "sound") -> Editor.Notice? {
            Editor.outcome(of: Job(json: ["id": "j", "kind": kind, "title": "Removing silences", "state": state, "result": result, "detail": detail]))
        }
        #expect(outcome("done", ["preview": false, "count": 0])?.text == "No silences found.")
        #expect(outcome("done", ["action": "Clean voice", "stems": 1])?.text == "Clean voice: done.")
        let failed = outcome("failed", detail: "The file is missing.")
        #expect(failed?.text == "The file is missing." && failed?.isError == true)
        #expect(outcome("done", ["bpm": 120]) == nil && outcome("cancelled") == nil && outcome("failed", kind: "export") == nil)
    }

    @Test func videoUnitsSplitAtBothStartCodes() {
        let stream = Data([0, 0, 0, 1, 9, 16, 0, 0, 1, 0x65, 1, 0, 0, 0, 1, 0x41, 2])
        #expect(VideoUnpacker.units(stream) == [Data([9, 16]), Data([0x65, 1]), Data([0x41, 2])])
    }

    @Test func duplicateTrackIDsAndExtremeTimesDoNotCrash() {
        var doc = Doc(snapshot: ["revision": "a", "frames": 300, "project": ["name": "P", "canvas": ["width": 1920, "height": 1080, "fps": 30], "tracks": [
            ["id": "v", "kind": "video", "items": [["id": "one", "type": "video", "start": 0, "end": 100]]],
            ["id": "v", "kind": "video", "items": [["id": "two", "type": "video", "start": 100, "end": 200]]],
        ]]])
        let taken = doc.take(["base": "a", "revision": "b", "tracks": [["id": "v", "kind": "video"]]])
        #expect(taken)
        #expect(doc.tracks.count == 1)

        #expect(Flicks.from(seconds: .nan) == 0)
        #expect(Flicks.from(seconds: -.infinity) == -(Int64.max / 2))
        #expect(Flicks.from(seconds: 1e20) == Int64.max / 2)

        let extremeCanvas = Canvas(width: 1920, height: 1080, fps: Int64.max)
        #expect(extremeCanvas.frame >= 1)
        #expect(extremeCanvas.frameNumber(at: Int64.max) >= 0)
        #expect(Canvas(width: 1920, height: 1080, fps: 30).frameNumber(at: Int64.max) > 0)
    }

    @Test func heavyProjectRenderingHeartbeatsPreventReconnectLoops() {
        // Still waiting 20s while Mac reports rendering or sends updates must not time out.
        #expect(!Player.stillTimedOut(sinceAsked: .seconds(20), sinceHeard: .seconds(1), macIsBusy: false))
        #expect(!Player.stillTimedOut(sinceAsked: .seconds(20), sinceHeard: .seconds(20), macIsBusy: true))
        #expect(Player.stillTimedOut(sinceAsked: .seconds(13), sinceHeard: .seconds(13), macIsBusy: false))

        // Play start receiving frames slowly or rendering heartbeats must not time out at 6s.
        #expect(!Player.playStartTimedOut(sinceAsked: .seconds(10), sinceHeard: .seconds(2), macIsBusy: false))
        #expect(!Player.playStartTimedOut(sinceAsked: .seconds(10), sinceHeard: .seconds(10), macIsBusy: true))
        #expect(Player.playStartTimedOut(sinceAsked: .seconds(7), sinceHeard: .seconds(7), macIsBusy: false))
    }
}
