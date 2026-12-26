import Foundation
import Testing
@testable import PlasticRemote

struct TroubleTests {
    @Test func theClearestAnswerExplainsTheSilence() {
        #expect(Trouble.judge([.nothing, .nothing], online: true) == .silent)
        #expect(Trouble.judge([.nothing, .denied, .noRoute], online: true) == .localNetworkDenied)
        #expect(Trouble.judge([.nothing, .refused], online: true) == .serviceOff)
        #expect(Trouble.judge([.open, .refused], online: true) == .silent, "something listens, so the service may be on")
        #expect(Trouble.judge([.denied], online: false) == .offline)
    }

    @Test(arguments: [Trouble.offline, .localNetworkDenied, .serviceOff, .silent, .oldMac, .oldPhone])
    func everyTroubleSaysWhatToDo(_ trouble: Trouble) { #expect(!trouble.title.isEmpty && !trouble.steps.isEmpty) }

    @Test func aPairingFromAnOlderVersionStillLoads() throws {
        let mac = PairedMac(name: "Mac", pin: Pin(fingerprint: Data(repeating: 1, count: 32)), port: 1, hosts: ["a"], lastHost: "b")
        var json = try JSON(JSONEncoder().encode(mac))
        json["added"] = nil
        #expect(try JSONDecoder().decode(PairedMac.self, from: json.data).everywhere == ["b", "a"])
        var more = mac
        more.added = ["c"]
        #expect(more.routes("/v1/control").map(\.host) == ["b", "a", "c"])
    }

    @Test func dialerRejectsMalformedHostAndRetryPauseBacksOff() {
        #expect(Dialer.url(("good.local", 47625), "/v1/control", scheme: "wss") != nil)
        #expect(Dialer.url(("fd7a:115c::1", 47625), "/v1/control", scheme: "wss") != nil)
        #expect(Dialer.url(("evil.com/path", 47625), "/v1/control", scheme: "wss") == nil)
        #expect(Dialer.url(("evil.com#frag", 47625), "/v1/control", scheme: "wss") == nil)
        #expect(Dialer.url(("user@evil.com", 47625), "/v1/control", scheme: "wss") == nil)

        #expect(MacLink.retryPause(attempt: 0, mismatch: false, background: false) < 1)
        #expect(MacLink.retryPause(attempt: 10, mismatch: false, background: false) == 8)
        #expect(MacLink.retryPause(attempt: 0, mismatch: true, background: false) == 60)
        #expect(MacLink.retryPause(attempt: 0, mismatch: false, background: true) >= 30)
    }
}

/// Edits made while the Mac is away.
@MainActor struct WaitingEditTests {
    private let id = "test-\(UUID().uuidString)"
    private func file() -> URL { URL.applicationSupportDirectory.appending(path: "edits-\(id).json") }
    private func edit(_ editor: Editor, _ name: String) async {
        let count = editor.waitingEdits
        editor.apply([["op": "rename", "name": .string(name)]], name)
        while editor.waitingEdits == count { await Task.yield() }
    }

    @Test func undoTakesBackWhatTheMacHasNotHeardOfAndRedoBringsItBack() async throws {
        defer { try? FileManager.default.removeItem(at: file()) }
        let editor = Editor(id: id, link: MacLink(mac: nil))
        await edit(editor, "One")
        await edit(editor, "Two")
        #expect(editor.waitingEdits == 2 && editor.canUndo && !editor.canRedo)
        editor.undo()
        #expect(editor.waitingEdits == 1 && editor.canRedo)
        editor.redo()
        while editor.waitingEdits == 1 { await Task.yield() }
        #expect(!editor.canRedo)
        // The first one may already be on its way, so its undo has to go to the Mac too.
        editor.undo()
        editor.undo()
        while editor.waitingEdits == 1 { await Task.yield() }
        #expect(editor.waitingEdits == 2)
    }

    @Test func theyAreStillThereAfterTheAppWasClosed() async throws {
        defer { try? FileManager.default.removeItem(at: file()) }
        let link = MacLink(mac: nil)
        await edit(Editor(id: id, link: link), "One")
        #expect(Editor(id: id, link: link).waitingEdits == 1)
        #expect(Editor.open(id, link: link).waitingEdits == 1)
    }

    @Test func bothHalvesOfASplitHaveTheNamesThatTheMacGivesThem() {
        var doc = Doc(snapshot: ["revision": "a", "frames": 300, "project": ["name": "P", "canvas": ["width": 1920, "height": 1080, "fps": 30], "tracks": [
            ["id": "v", "kind": "video", "items": [["id": "one", "type": "video", "start": 0, "end": 7_056_000_000, "src_in": 0]]],
        ]]])
        doc.guess(["op": "split", "item": "one", "at": 3_528_000_000])
        doc.guess(["op": "split", "item": "one", "at": 1_764_000_000])
        #expect(doc.tracks[0].items.map(\.id) == ["one", "one~3", "one~2"])
    }

    @Test func waitingUndoClearsCanUndoAndDiscardAllClearsDisk() async {
        defer { try? FileManager.default.removeItem(at: file()) }
        let editor = Editor(id: id, link: MacLink(mac: nil))
        await edit(editor, "One")
        #expect(editor.canUndo)
        // Undo of the single pending edit queues edit.undo; net pending edits drop to zero.
        editor.undo()
        while editor.waitingEdits == 1 { await Task.yield() }
        #expect(!editor.canUndo)

        Editor.discardAll()
        #expect(!FileManager.default.fileExists(atPath: file().path(percentEncoded: false)))
    }

    @Test func reopenedEditorKeepsSavingAndIsNotDuplicatedByDeliver() async {
        defer { Editor.discardAll(); try? FileManager.default.removeItem(at: file()) }
        let link = MacLink(mac: nil)
        let editor = Editor.open(id, link: link)
        await edit(editor, "One")
        // Closing twice must not mark the same editor handedOver.
        editor.close()
        editor.close()
        #expect(Editor.delivering[id] === editor)

        editor.appear()
        #expect(Editor.delivering[id] == nil)
        // Background delivery must skip a project that is open on screen.
        Editor.deliver(link: link)
        #expect(Editor.delivering[id] == nil)

        await edit(editor, "Two")
        #expect(editor.waitingEdits == 2)
        #expect(Editor(id: id, link: link, background: true).waitingEdits == 2)
    }

    @Test func panelSheetGuardIgnoresStaleDismissAcrossRotation() {
        let sheetGuard = PanelSheetGuard()
        let portraitShift = sheetGuard.update(beside: nil)
        #expect(sheetGuard.acceptsDismiss(shift: portraitShift))

        // Turning to landscape hands the panel to Beside; stale portrait setter must not close it.
        let landscapeShift = sheetGuard.update(beside: .media)
        #expect(!sheetGuard.acceptsDismiss(shift: portraitShift))
        #expect(!sheetGuard.acceptsDismiss(shift: landscapeShift))

        // Turning back to portrait still ignores a late dismissal from the pre-rotation sheet.
        let backToPortrait = sheetGuard.update(beside: nil)
        #expect(!sheetGuard.acceptsDismiss(shift: portraitShift))
        #expect(sheetGuard.acceptsDismiss(shift: backToPortrait))
    }

    @Test func chatSendFingerprintDistinguishesAttachmentsAndClearDraftForgetsOp() {
        let a = ChatStore.sendFingerprint(text: "", attachments: ["upload:1"])
        let b = ChatStore.sendFingerprint(text: "", attachments: ["upload:2"])
        #expect(a != b)

        let editor = Editor(id: id, link: MacLink(mac: nil))
        let store = ChatStore.of(editor)
        let key = "chat-op-\(id)"
        defer { UserDefaults.standard.removeObject(forKey: key); UserDefaults.standard.removeObject(forKey: "chat-draft-\(id)") }
        UserDefaults.standard.set(["op-1", ChatStore.sendFingerprint(text: "Hi", attachments: [])], forKey: key)
        store.draft = "Hi"
        store.clearDraft()
        #expect(UserDefaults.standard.stringArray(forKey: key) == nil)
    }
}

struct MoveCutTests {
    private let doc = Doc(snapshot: ["revision": "a", "frames": 300, "project": ["name": "P", "canvas": ["width": 1920, "height": 1080, "fps": 30], "tracks": [
        ["id": "v", "kind": "video", "items": [
            ["id": "a", "type": "video", "start": 0, "end": 100], ["id": "b", "type": "video", "start": 100, "end": 200],
            ["id": "c", "type": "video", "start": 250, "end": 300],
        ]],
    ]]])

    @MainActor @Test func theCutNextToThePlayheadMovesAndAGapIsNoCut() {
        func cut(_ item: String, _ at: Int64) -> [String]? { TimelineStore.cutToMove(item, in: doc, playhead: at).map { [$0.left.id, $0.right.id] } }
        #expect(cut("a", 96) == ["a", "b"] && cut("b", 96) == ["a", "b"] && cut("b", 104) == ["a", "b"])
        #expect(cut("a", 100) == nil, "it is there already")
        #expect(cut("c", 240) == nil && cut("a", 230) == nil)
    }

    @MainActor @Test func aSplitWithoutASelectionCutsTheClipUnderThePlayhead() {
        #expect(TimelineStore.clipToSplit(in: doc, at: 150) == "b")
        #expect(TimelineStore.clipToSplit(in: doc, at: 100) == nil && TimelineStore.clipToSplit(in: doc, at: 220) == nil)
    }

    @MainActor @Test func overlappingItemOnSameTrackDoesNotHideTouchingCut() {
        let overlapped = Doc(snapshot: ["revision": "a", "frames": 300, "project": ["name": "P", "canvas": ["width": 1920, "height": 1080, "fps": 30], "tracks": [
            ["id": "v", "kind": "video", "items": [
                ["id": "a", "type": "video", "start": 0, "end": 100],
                ["id": "x", "type": "video", "start": 50, "end": 80],
                ["id": "b", "type": "video", "start": 100, "end": 200],
            ]],
        ]]])
        #expect(TimelineStore.cutToMove("b", in: overlapped, playhead: 110).map { [$0.left.id, $0.right.id] } == ["a", "b"])
        #expect(TimelineStore.cutToMove("a", in: overlapped, playhead: 90).map { [$0.left.id, $0.right.id] } == ["a", "b"])
    }
}

struct ProjectCacheTests {
    private func makeRoots() -> (cache: URL, posters: URL) {
        let base = FileManager.default.temporaryDirectory.appending(path: "plastic-cache-test-\(UUID().uuidString)", directoryHint: .isDirectory)
        return (base.appending(path: "cache", directoryHint: .isDirectory), base.appending(path: "posters", directoryHint: .isDirectory))
    }

    @Test func libraryAndSnapshotsPersistAreBoundedTo20AndClearDeletesPosters() throws {
        let roots = makeRoots()
        defer { try? FileManager.default.removeItem(at: roots.cache.deletingLastPathComponent()) }
        try FileManager.default.createDirectory(at: roots.posters, withIntermediateDirectories: true)
        let poster = roots.posters.appending(path: "proj_a_1")
        try Data([1, 2, 3]).write(to: poster)

        let list: JSON = ["projects": [["id": "p1", "name": "Demo"]]]
        ProjectCache.saveLibrary(list, macID: "mac-a", root: roots.cache)
        #expect(ProjectCache.loadLibrary(macID: "mac-a", root: roots.cache)?["projects"][0]["id"] == "p1")
        #expect(ProjectCache.loadLibrary(macID: "mac-b", root: roots.cache) == nil)

        for i in 1...25 {
            ProjectCache.saveSnapshot(Data("{\"i\":\(i)}".utf8), for: "proj/\(i)", macID: "mac-a", now: Double(i), root: roots.cache)
        }
        let ids = ProjectCache.cachedProjectIDs(macID: "mac-a", root: roots.cache)
        #expect(ids.count == ProjectCache.maxDocuments)
        #expect(!ids.contains("proj/1") && !ids.contains("proj/5"))
        #expect(ids.contains("proj/6") && ids.contains("proj/25"))
        #expect(ProjectCache.loadSnapshot(for: "proj/25", macID: "mac-a", root: roots.cache) == Data("{\"i\":25}".utf8))

        // Touching keeps a project ahead of older ones on the next eviction.
        ProjectCache.touchSnapshot(for: "proj/6", macID: "mac-a", now: 100, root: roots.cache)
        ProjectCache.saveSnapshot(Data("{\"i\":26}".utf8), for: "proj/26", macID: "mac-a", now: 26, root: roots.cache)
        let afterTouch = ProjectCache.cachedProjectIDs(macID: "mac-a", root: roots.cache)
        #expect(afterTouch.contains("proj/6") && !afterTouch.contains("proj/7"))

        ProjectCache.clear(root: roots.cache, posterRoot: roots.posters)
        #expect(ProjectCache.loadLibrary(macID: "mac-a", root: roots.cache) == nil)
        #expect(ProjectCache.cachedProjectIDs(macID: "mac-a", root: roots.cache).isEmpty)
        #expect(!FileManager.default.fileExists(atPath: poster.path(percentEncoded: false)))
    }

    @Test func aProjectThatIsGoneFromTheMacAndWhatADamagedIndexForgotAreDeleted() async throws {
        let root = makeRoots().cache
        defer { try? FileManager.default.removeItem(at: root.deletingLastPathComponent()) }
        for id in ["kept", "gone"] { ProjectCache.saveSnapshot(Data(#"{"project":{"name":"P"}}"#.utf8), for: id, macID: "m", root: root) }
        ProjectCache.saveLibrary(["projects": [["id": "kept"]]], macID: "m", root: root)
        #expect(ProjectCache.loadSnapshot(for: "gone", macID: "m", root: root) == nil)
        #expect(ProjectCache.cachedProjectIDs(macID: "m", root: root) == ["kept"])

        let docs = try #require(FileManager.default.enumerator(at: root, includingPropertiesForKeys: nil)?.compactMap { $0 as? URL }.first { $0.lastPathComponent == "docs" })
        try Data("{".utf8).write(to: docs.appending(path: "index.json"))
        ProjectCache.saveSnapshot(Data("{}".utf8), for: "new", macID: "m", root: root)
        #expect(try FileManager.default.contentsOfDirectory(atPath: docs.path(percentEncoded: false)).count == 2, "the new one and the index")
        // Half a file, or JSON that is no project, does not open as an empty one.
        #expect(await ProjectCache.snapshot(for: "new", macID: "m", root: root) == nil)
        ProjectCache.saveSnapshot(Data(#"{"project":{"na"#.utf8), for: "new", macID: "m", root: root)
        #expect(await ProjectCache.snapshot(for: "new", macID: "m", root: root) == nil)
    }

    @Test func forgettingTheMacWaitsForWhatIsStillBeingWritten() {
        let roots = makeRoots()
        ProjectCache.later {
            Thread.sleep(forTimeInterval: 0.05)
            ProjectCache.saveSnapshot(Data("{}".utf8), for: "p", macID: "m", root: roots.cache)
        }
        ProjectCache.clear(root: roots.cache, posterRoot: roots.posters)
        #expect(!FileManager.default.fileExists(atPath: roots.cache.path(percentEncoded: false)))
    }

    @Test func theCopyHasTheEditsMadeSinceAndKeepsWhatThePhoneDoesNotKnow() {
        let old: JSON = ["revision": "a", "frames": 30, "project": ["name": "P", "future": 7, "canvas": ["width": 64, "height": 64, "fps": 30, "sample_rate": 48000], "tracks": []]]
        var now = Doc(snapshot: old)
        let taken = now.take(["base": "a", "revision": "b", "frames": 60, "name": "Q"])
        #expect(taken)
        let copy = Editor.snapshot(of: now, over: old)
        #expect(Doc(snapshot: copy) == now)
        #expect(copy["project"]["future"] == 7 && copy["project"]["canvas"]["sample_rate"] == 48000)
    }

    @Test func aProjectOnScreenKeepsLoadingAfterANetworkErrorAndNotAfterARefusal() {
        let slow = Editor.TooSlow(errorDescription: "Slow"), refused = MacLink.MacError(errorDescription: "Gone")
        #expect(Editor.keepsLoading(loaded: true, online: true, after: slow))
        #expect(Editor.keepsLoading(loaded: true, online: true, after: URLError(.timedOut)))
        #expect(!Editor.keepsLoading(loaded: true, online: true, after: refused))
        #expect(!Editor.keepsLoading(loaded: false, online: true, after: slow) && !Editor.keepsLoading(loaded: true, online: false, after: slow))
    }

    @MainActor @Test func openTimeoutFailsInsteadOfHangingAndAllowsFastAnswers() async throws {
        let fast = try await Editor.withTimeout(.seconds(2), message: "Too slow") { "ok" }
        #expect(fast == "ok")

        var caught: String?
        do {
            _ = try await Editor.withTimeout(.milliseconds(20), message: "Timed out") {
                try await Task.sleep(for: .seconds(5))
                return "never"
            }
        } catch {
            caught = error.localizedDescription
        }
        #expect(caught == "Timed out")
    }

    @MainActor @Test func autoOpenDoesNotPushSecondEditorOverOpenOne() {
        #expect(LibraryView.shouldAutoOpen(pathIsEmpty: true, waitingID: "p1", finishedID: "p1"))
        #expect(!LibraryView.shouldAutoOpen(pathIsEmpty: false, waitingID: "p1", finishedID: "p1"))
        #expect(!LibraryView.shouldAutoOpen(pathIsEmpty: true, waitingID: "p1", finishedID: "p2"))
        #expect(!LibraryView.shouldAutoOpen(pathIsEmpty: true, waitingID: nil, finishedID: "p1"))
    }

    @MainActor @Test func pairingMessagesPointToSettingsNotTerminal() {
        #expect(PairView.unrecognizedQRMessage.contains("Settings › iPhone"))
        #expect(!PairView.unrecognizedQRMessage.contains("plastic remote"))
        #expect(PairView.invalidLinkMessage.contains("Settings › iPhone"))
        #expect(!PairView.invalidLinkMessage.contains("plastic remote"))
    }
}
