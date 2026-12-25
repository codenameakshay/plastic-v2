import Foundation
import Testing
@testable import PlasticRemote

struct VersionCheckTests {
    @Test func namesTheSideToUpdate() {
        #expect(VersionCheck.mismatch(macProtocol: VersionCheck.protocolVersion) == nil)
        #expect(VersionCheck.mismatch(macProtocol: 0) == nil) // not connected yet
        #expect(VersionCheck.mismatch(macProtocol: VersionCheck.protocolVersion + 1)?.contains("on your iPhone") == true)
    }
}

struct MotionTemplateTests {
    /// The shape of `plastic motion list`.
    private let template = MotionTemplate([
        "id": "function-plot", "defaultDuration": 5,
        "schema": ["type": "object", "properties": [
            "domain": ["type": "array", "default": [-3, 3]],
            "preset": ["type": "string", "default": "sin", "enum": ["sin", "cos"]],
            "tangentPoint": ["type": ["number", "null"], "default": nil, "description": "X coordinate."],
        ]],
    ])

    @Test func readsTheSchema() {
        #expect(template.defaultDuration == 5)
        #expect(template.params.map(\.name) == ["domain", "preset", "tangentPoint"])
        #expect(template.params.map(\.defaultText) == ["[-3,3]", "sin", ""])
        #expect(template.params[1].choices == ["sin", "cos"])
    }

    @Test func givesEachValueItsType() throws {
        let (domain, preset, tangent) = (template.params[0], template.params[1], template.params[2])
        #expect(try domain.value("[0, 2]") == [0, 2])
        #expect(try preset.value("cos") == "cos")
        #expect(try tangent.value("1,5") == .number(1.5))
        #expect(try tangent.value("") == .null)
        #expect(throws: MacLink.MacError.self) { try domain.value("0 to 2") }
        #expect(throws: MacLink.MacError.self) { try tangent.value("left") }
    }
}

struct ClockTests {
    @Test func countsHoursLikeTheMac() {
        #expect(clockText(65.9) == "1:05")
        #expect(clockText(4500) == "1:15:00")
        #expect(clockText(-5) == "0:00")
        #expect(clockText(.nan) == "0:00")
        #expect(clockText(.infinity) == "0:00")
    }
}

struct CrashDraftTests {
    @Test func noDraftIsNil() {
        #expect(CrashDraft(nil) == nil)
        let draft = CrashDraft(["id": "a", "usable": true, "changes": ["Changed: Intro"]])
        #expect(draft?.usable == true && draft?.changes == ["Changed: Intro"])
    }
}

struct ClipFormatTests {
    @Test func anUprightClipIsTall() {
        let upright = CGAffineTransform(a: 0, b: 1, c: -1, d: 0, tx: 1080, ty: 0)
        let format = ClipFormat(size: CGSize(width: 1920, height: 1080), turned: upright, fps: 29.97)
        #expect(format.width == 1080 && format.height == 1920)
        #expect(format.rate(in: [24, 25, 30, 48, 50, 60]) == 30)
    }

    @Test func sizesAreEven() {
        #expect(ClipFormat(width: 1081, height: 607, fps: 30).even == ClipFormat(width: 1080, height: 606, fps: 30))
        #expect(ClipFormat(width: 99, height: 9001, fps: 30).even == ClipFormat(width: 160, height: 7680, fps: 30))
    }
}
