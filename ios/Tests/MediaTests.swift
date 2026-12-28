import Foundation
import Testing
@testable import PlasticRemote

struct MediaTests {
    @Test func aMissingFileTakesOnlyTheSameFileByItself() {
        let same: JSON = ["id": "b", "name": "clip.mov", "difference": nil], other: JSON = ["id": "a", "name": "clip.mov", "difference": "2.0 s shorter"]
        let found = MissingMatch(["id": "clip", "name": "Clip", "filename": "clip.mov", "matches": [other, same]])
        #expect(found.best == "b" && found.files.count == 2)
        #expect(MissingMatch(["id": "clip", "matches": [other]]).best == nil, "a different file is the user's choice")
        #expect(MissingMatch(["id": "clip"]).name == "clip")
    }

    @Test func aMacFileSaysWhereItIsWithoutEmptyParts() {
        #expect(MacFile(["id": "a", "name": "clip.mov", "folder": "Trip", "kind": "video"]).facts == "Trip")
        #expect(MacFile(["id": "a", "name": "clip.mov", "kind": "audio"]).facts.isEmpty)
        #expect(MacFile(["id": "a", "name": "Trip"]).symbol == "folder")
    }

    @Test func licensedStockMediaKeepsItsAuthor() {
        let archive = StockResult(json: ["url": "https://x/y.jpg", "title": "Jar", "source": "flickr", "credit": "\"Jar\" by Ann (BY 2.0)"])
        #expect(archive.libraryName == "\"Jar\" by Ann (BY 2.0)")
        #expect(StockResult(json: ["url": "https://x/y.jpg", "title": "Jar", "source": "pexels", "credit": "Photo by Bo on Pexels"]).libraryName == "Jar")
    }

    @Test func aMomentShowsItsRange() {
        let moment = InsightSegment(["kind": "speech", "from": 61.9, "to": 125, "text": "Hello", "media": "talk"])
        #expect(moment.rangeLabel == "1:01 – 2:05" && moment.mediaID == "talk")
    }

    @Test func aShotSaysWhatIsInItOrThatNothingIs() {
        #expect(InsightSegment(["kind": "visual", "text": "dog · beach"]).text == "dog, beach")
        #expect(InsightSegment(["kind": "visual", "text": ""]).text == "No confident labels")
        #expect(InsightSegment(["kind": "speech", "text": "one · two"]).text == "one · two")
    }
}
