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

    /// The queue on disk may be from the version before project files.
    @MainActor @Test func anOlderQueueStillLoads() throws {
        let old = #"{"id":"up-1","name":"a.mov","localFile":"source.mov","size":9,"place":true,"partsTotal":1,"receivedParts":[],"state":"paused"}"#
        #expect(try JSONDecoder().decode(Uploads.Item.self, from: Data(old.utf8)).archive == nil)
    }
}
