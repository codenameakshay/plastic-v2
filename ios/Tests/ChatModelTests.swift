import Foundation
import Testing
@testable import PlasticRemote

struct ChatModelTests {
    @Test func splitsMarkdownIntoTextAndCodeBlocks() {
        let source = """
        Here is a cut at 0:12.

        ```json
        {"op": "split"}
        ```

        Done!
        """
        let blocks = ChatMarkdown.blocks(from: source)
        #expect(blocks.count == 3)
        #expect(blocks[0] == .text("Here is a cut at 0:12."))
        #expect(blocks[1] == .code(language: "json", body: "{\"op\": \"split\"}"))
        #expect(blocks[2] == .text("Done!"))
    }

    @Test func parsesTimestampsAndRejectsInvalidOnes() {
        #expect(ChatMarkdown.parseTimestamp("0:12") == 12)
        #expect(ChatMarkdown.parseTimestamp("1:05.5") == 65.5)
        #expect(ChatMarkdown.parseTimestamp("1:02:03") == 3723)
        #expect(ChatMarkdown.parseTimestamp("0:75") == nil)
        #expect(ChatMarkdown.parseTimestamp("12") == nil)
    }

    @Test func linksBareTimestampsButSkipsInlineCode() {
        let attr = ChatMarkdown.attributed("Check 0:12 and `1:23` now.")
        let links = attr.runs.compactMap { run -> URL? in run.link }
        #expect(links.count == 1)
        #expect(links.first?.scheme == "plastic-seek")
        #expect(links.first?.host() == "12.0")
    }

    @Test func groupsAdjacentToolRows() {
        let rows = [
            ChatRow(["index": 0, "kind": "user", "text": "Hi"], fallbackIndex: 0),
            ChatRow(["index": 1, "kind": "tool", "label": "plastic source print", "summary": "Read timeline source", "done": true], fallbackIndex: 1),
            ChatRow(["index": 2, "kind": "tool", "label": "plastic edit", "summary": "Applied an edit", "done": true], fallbackIndex: 2),
            ChatRow(["index": 3, "kind": "assistant", "text": "Done", "provider": "claude"], fallbackIndex: 3),
        ]
        let items = ChatDisplayItem.group(rows)
        #expect(items.count == 3)
        #expect(items[1].toolSummary == "2 tool actions")
        let single = ChatDisplayItem.group([rows[1]])
        #expect(single[0].toolSummary == "Read timeline source")
    }

    @Test func attachmentsKeepTheirRealType() {
        #expect(ChatUpload.kind(of: "IMG_0001.HEIC") == .image)
        #expect(ChatUpload.kind(of: "IMG_0002.MOV") == .media)
        #expect(ChatUpload.kind(of: "take.m4a") == .media)
        #expect(ChatUpload.kind(of: "notes.pdf") == .file)
        #expect(ChatUpload.kind(of: "README") == .file)
    }

    @Test func anUploadGoesOnWhereTheMacStopped() {
        let id = ChatUpload.newID()
        #expect(id.count == 32 && id.allSatisfy { $0.isHexDigit && !$0.isUppercase })
        var upload = ChatUpload(id: id, name: "a+b & c.mov", kind: .media, file: URL(filePath: "/tmp/x"), size: 100)
        #expect(upload.attachment(from: ["received": 40]) == nil)
        upload.sent = 40
        #expect(upload.progress == 0.4)
        #expect(upload.path(project: "p") == "/v1/chat/uploads/\(id)?project=p&name=a%2Bb%20%26%20c.mov&size=100&offset=40")
        let done = upload.attachment(from: ["id": .string(id), "name": "a+b & c.mov", "kind": "media", "token": "t"])
        #expect(done?.source == .upload(id: id))
        #expect(done?.previewToken == "t")
    }

    @Test func aDraftFileOpensBeforeItIsSent() {
        let library = ChatDraftAttachment(id: "media:clip", source: .media(id: "clip"), name: "Clip", kind: .library("video"), previewToken: nil)
        #expect(library.file?.path(project: "p") == "/v1/projects/p/media/clip/file" && library.file?.kind == .media)
        let sent = ChatDraftAttachment(id: "upload:a", source: .upload(id: "a"), name: "a.jpg", kind: .image, previewToken: "t")
        #expect(sent.file?.path(project: "p") == "/v1/chat/files/p/t")
        #expect(ChatDraftAttachment(id: "upload:a", source: .upload(id: "a"), name: "a.jpg", kind: .image, previewToken: nil).file == nil)
    }

    @Test func switchingAnAgentKeepsWhatTheLastCheckFound() {
        let checked = ChatAgentStatus.list([["id": "claude", "installed": true, "signed_in": true], ["id": "codex", "installed": true, "signed_in": false]], known: [])
        let switched = ChatAgentStatus.list([["id": "claude", "installed": true, "enabled": true, "signed_in": nil], ["id": "codex", "installed": true]], known: checked)
        #expect(switched.map(\.signedIn) == [true, false] && switched[0].enabled)
        #expect(switched[1].statusLine.contains("Custom providers"))
        #expect(ChatAgentStatus.list([["id": "claude", "signed_in": false]], known: checked)[0].signedIn == false, "a new check wins")
    }

    @Test func readsTheSizeOfAStreamedFile() {
        #expect(ChatMediaLoader.total("bytes 0-1/2048") == 2048)
        #expect(ChatMediaLoader.total("bytes */x") == nil)
    }
}
