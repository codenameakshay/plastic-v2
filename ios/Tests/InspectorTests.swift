import Foundation
import Testing
@testable import PlasticRemote

struct InspectorTests {
    @Test func openEditsFollowTheControl() {
        let open: JSON = ["op": "patch", "item": "a", "set": ["look": ["opacity": ["$": [0, 1]], "count": ["#": [0.2, 1]], "name": "x"]]]
        let filled = InspectorMath.fill(open, [0.4])
        #expect(filled["set"]["look"]["opacity"] == .number(0.4))
        #expect(filled["set"]["look"]["name"] == "x")
        #expect(InspectorMath.fill(open, [3])["set"]["look"]["count"] == .int(3))
        let wheel: JSON = ["r": ["$": [0.1, 0.5, 0]], "g": ["$": [0.1, -0.25, 0.5]]]
        let turned = InspectorMath.fill(wheel, [1, 0.5])
        #expect(turned["r"].double == 0.6)
        #expect(turned["g"].double == 0.1)
    }

    @Test func curvePointsGoWhereTheMacLeftRoom() {
        let open: JSON = ["set": ["look": ["color": ["curves": ["red": "$points"]]]]]
        let filled = InspectorMath.fill(open, points: [[0.25, 0.5]])
        #expect(filled[path: ["set", "look", "color", "curves", "red"]] == [[0.25, 0.5]])
    }

    @Test(arguments: [("22 px", "px", 22.0), ("22px", "px", 22), ("1,5", "s", 1.5), (" -3 ", "", -3), ("50%", "%", 50), ("0.5 S", "s", 0.5)])
    func typedNumbersTakeUnitsAndCommas(text: String, unit: String, value: Double) {
        #expect(InspectorMath.number(text, unit: unit) == value)
    }

    @Test func typedTextIsNotANumber() {
        for text in ["", "px", "1.2.3", "nan", "inf", "12 cm"] { #expect(InspectorMath.number(text, unit: "px") == nil, "\(text)") }
    }

    @Test func aSliderReachesFineValuesAndItsEnds() {
        let near = InspectorMath.value(at: 0.4031, min: 0, max: 1, grid: 0.001, log: false)
        #expect(abs(near - 0.403) < 1e-9)
        #expect(InspectorMath.value(at: 1, min: 0.05, max: 10, grid: 0.001, log: true) == 10)
        #expect(InspectorMath.value(at: 0.5, min: 3, max: 7, grid: 1, log: false) == 5)
        for value in [0.05, 1, 10] {
            let fraction = InspectorMath.fraction(of: value, min: 0.05, max: 10, log: true)
            #expect(abs(InspectorMath.value(at: fraction, min: 0.05, max: 10, grid: 0.001, log: true) - value) < 0.001)
        }
    }

    /// One title's shadow has the largest number there is as its limit.
    @Test(arguments: [5.0, 1, -20, 300, 12.5, 0, -0.25])
    func aRangeWithoutEndKeepsTheValue(value: Double) {
        let limit = 3.4028234663852886e38
        #expect(abs(InspectorMath.snap(value, min: -limit, max: limit, grid: 0.001) - value) < 1e-9)
        #expect(InspectorMath.snap(value + 0.0004, min: -limit, max: limit, grid: 1) == value.rounded())
    }

    @Test func aRangeStillCountsFromItsStart() {
        #expect(InspectorMath.snap(4, min: 1, max: 10, grid: 2) == 5, "1, 3, 5 …")
        #expect(InspectorMath.snap(-99, min: -50, max: 50, grid: 0.001) == -50)
        #expect(InspectorMath.snap(1e39, min: -3.4e38, max: 3.4e38, grid: 0.001) == 3.4e38)
    }

    @Test(arguments: [(1.0, 0), (5, 0), (0.1, 1), (0.05, 2), (0.01, 2), (0.001, 3), (0.0005, 4), (0, 2)])
    func aStepCanBeSeen(step: Double, decimals: Int) {
        #expect(InspectorMath.decimals(step: step) == decimals)
    }

    @Test func aColourKeepsItsOpacity() {
        #expect(InspectorMath.alpha(ofHex: "#00000080") == 128)
        #expect(InspectorMath.alpha(ofHex: "#FFEA80") == 255)
        #expect(InspectorMath.channels(ofHex: "#FF0033") == [1, 0, 0.2, 1])
        #expect(InspectorMath.channels(ofHex: "#00FF0033") == [0, 1, 0, 0.2])
    }

    @Test func curvePointsNeverPassEachOther() throws {
        let points = [[0.2, 0.3], [0.6, 0.7]]
        let moved = try #require(InspectorMath.curve(points, moving: 0, to: 0.9, 0.5, gap: 0.005))
        #expect(moved.index == 0)
        #expect(abs(moved.points[0][0] - 0.595) < 1e-9)
        let added = try #require(InspectorMath.curve(points, moving: nil, to: 0.4, 0.5, gap: 0.005))
        #expect(added.index == 1)
        #expect(added.points.count == 3)
        #expect(InspectorMath.curve(points, moving: nil, to: 0.601, 0.1, gap: 0.005) == nil)
        #expect(InspectorMath.curve(points, moving: 5, to: 0.1, 0.1, gap: 0.005) == nil)
    }

    @Test func aFileIsCutBetweenCharacters() {
        let text = String(repeating: "é0.5\n", count: 50)
        for size in [4, 7, 64, 10_000] {
            let pieces = InspectorMath.pieces(of: Data(text.utf8), size: size)
            #expect(pieces.joined() == text)
            #expect(pieces.allSatisfy { $0.utf8.count <= size && !$0.contains("\u{FFFD}") })
        }
        #expect(InspectorMath.pieces(of: Data(), size: 4).isEmpty)
    }
}
