import Foundation
import Testing
@testable import PlasticRemote

struct UploadTests {
    @Test func onlyACopyInThisAppsInboxIsRemoved() {
        let home = URL(filePath: "/apps/plastic")
        #expect(Uploads.isInboxCopy(URL(filePath: "/apps/plastic/Documents/Inbox/cut.plasticproj"), home: home))
        #expect(Uploads.isInboxCopy(URL(filePath: "/apps/plastic/tmp/app-Inbox/cut.plasticproj"), home: home))
        #expect(!Uploads.isInboxCopy(URL(filePath: "/icloud/Inbox/cut.plasticproj"), home: home), "the user's own folder can have this name")
        #expect(!Uploads.isInboxCopy(URL(filePath: "/apps/plastic/Documents/cut.plasticproj"), home: home))
    }

    @MainActor @Test func aFilmedClipGetsANameAndIsOursToRemove() throws {
        let raw = URL.temporaryDirectory.appending(path: "trim.\(UUID().uuidString).MOV")
        try Data([1]).write(to: raw)
        let file = try #require(Camera.file([.mediaURL: raw], now: Date(timeIntervalSince1970: 0)))
        let folder = file.deletingLastPathComponent()
        defer { try? FileManager.default.removeItem(at: folder) }
        #expect(file.lastPathComponent.wholeMatch(of: /Clip (1970-01-01|1969-12-31) \d\d\.\d\d\.00\.mov/) != nil)
        #expect(Uploads.isInboxCopy(file))
        #expect(!FileManager.default.fileExists(atPath: raw.path()))
        Uploads.removeInboxCopy(file)
        #expect(!FileManager.default.fileExists(atPath: file.path()))
        #expect(!FileManager.default.fileExists(atPath: folder.path()))
    }

    /// The queue on disk may be from the version before project files or music settings.
    @MainActor @Test func anOlderQueueStillLoads() throws {
        let old = #"{"id":"up-1","name":"a.mov","localFile":"source.mov","size":9,"place":true,"partsTotal":1,"receivedParts":[],"state":"paused"}"#
        let item = try JSONDecoder().decode(Uploads.Item.self, from: Data(old.utf8))
        #expect(item.archive == nil)
        #expect(item.music == nil)
        let oldSong = #"{"volume":25,"underSpeech":true}"#
        let song = try JSONDecoder().decode(Uploads.Song.self, from: Data(oldSong.utf8))
        #expect(song == Uploads.Song(volume: 25, underSpeech: true, replace: nil))
    }

    @Test func addressChangeCheckHandlesCaseAndIPv6ZoneIDs() {
        let linkLocal = Dialer.url(("fe80::1%en0", 47625), "/v1/uploads/1/0", scheme: "https")
        let linkLocalTarget = Dialer.url(("fe80::1%en0", 47625), "/", scheme: "https")
        #expect(!Uploads.needsMove(taskURL: linkLocal, targetURL: linkLocalTarget))

        let upper = Dialer.url(("My-Mac.local", 47625), "/v1/uploads/1/0", scheme: "https")
        let lower = Dialer.url(("my-mac.local", 47625), "/", scheme: "https")
        #expect(!Uploads.needsMove(taskURL: upper, targetURL: lower))

        let other = Dialer.url(("100.64.0.2", 47625), "/", scheme: "https")
        #expect(Uploads.needsMove(taskURL: upper, targetURL: other))
        #expect(ExportDownloader.needsMove(taskURL: upper, targetURL: other))
        #expect(!ExportDownloader.needsMove(taskURL: linkLocal, targetURL: linkLocalTarget))
    }

    @Test func missingPhotosMessageExplainsCountAndNextStep() {
        #expect(Uploads.missingMessage(missing: 0, total: 5) == nil)
        #expect(Uploads.missingMessage(missing: 1, total: 1) == "1 item from Photos could not be added before Plastic was paused. Pick it again.")
        #expect(Uploads.missingMessage(missing: 1, total: 4) == "1 item from Photos could not be added before Plastic was paused. Pick it again.")
        #expect(Uploads.missingMessage(missing: 3, total: 5) == "3 of 5 items from Photos could not be added before Plastic was paused. Pick them again.")
    }
}
