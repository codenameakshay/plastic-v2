import CoreGraphics
import Testing
@testable import PlasticRemote

struct CanvasMathTests {
    private let raster = CGSize(width: 960, height: 540)

    /// A 400 × 200 clip at the middle of the picture, as the Mac describes it.
    private func box(right: [Double] = [1, 0], down: [Double] = [0, 1], pivot: [Double] = [480, 270], crop: JSON = [:]) throws -> PlacedBox {
        try #require(PlacedBox([
            "id": "a", "movable": true,
            "full": ["cx": 480, "cy": 270, "w": 400, "h": 200], "rect": ["cx": 480, "cy": 270, "w": 400, "h": 200],
            "pivot": .array(pivot.map(JSON.number)), "axes": [.array(right.map(JSON.number)), .array(down.map(JSON.number))],
            "transform": ["x": 0, "y": 0, "scale": 1, "rotation": 0], "crop": crop,
        ]))
    }

    private func near(_ a: Double, _ b: Double) -> Bool { abs(a - b) < 0.01 }

    @Test func aZoomCountsFromThePreviewsPixels() {
        let stage = CGSize(width: 393, height: 360)
        let fit = PictureFrame(stage: stage, raster: raster, zoom: nil, pan: CGSize(width: 50, height: 50))
        #expect(near(fit.rect.width, 393) && near(fit.rect.midX, 196.5) && near(fit.rect.midY, 180), "Fit does not pan")
        let full = PictureFrame(stage: stage, raster: raster, zoom: 1, pan: CGSize(width: 5000, height: 0))
        #expect(full.rect.width == 960 && near(full.rect.minX, 0), "A pan stops at the picture's edge")
        let point = CGPoint(x: 100, y: 200)
        let there = full.toStage(full.toPicture(point))
        #expect(near(there.x, 100) && near(there.y, 200))
    }

    @Test func aPinchKeepsThePointUnderTheFingers() {
        let stage = CGSize(width: 400, height: 300), held = CGPoint(x: 500, y: 250), finger = CGPoint(x: 210, y: 140)
        let pan = PictureFrame.pan(stage: stage, raster: raster, zoom: 2, holding: held, under: finger)
        let shown = PictureFrame(stage: stage, raster: raster, zoom: 2, pan: pan).toStage(held)
        #expect(near(shown.x, finger.x) && near(shown.y, finger.y))
    }

    @Test func aMoveSnapsToTheMiddleAndTheEdges() throws {
        let box = try box()
        let (middle, x, y) = box.moved(x: 4, y: -30, raster: raster, tolerance: 6)
        #expect(middle.tx == 0 && x == 480 && y == nil)
        #expect(middle.ty == -60, "Positions count in a picture 1080 high")
        let (edge, left, _) = box.moved(x: -278, y: 0, raster: raster, tolerance: 6)
        #expect(edge.rect.cx == 200 && left == 0)
        let change: JSON = ["look": ["transform": ["x": .number(-560), "y": .number(0)]]]
        #expect(edge.change(from: box) == change)
        #expect(box.change(from: box) == nil)
    }

    @Test func aCornerDragStartsWhereTheFingerIsAndStaysInRange() throws {
        let box = try box(), start = CGPoint(x: 670, y: 365)
        #expect(box.scaled(from: start, to: start, within: 0.05...10).scale == 1)
        let twice = box.scaled(from: start, to: CGPoint(x: 860, y: 460), within: 0.05...10)
        #expect(twice.scale == 2 && near(twice.rect.w, 800) && near(twice.rect.cx, 480))
        #expect(box.scaled(by: 100, within: 0.05...10).scale == 10)
        #expect(box.scaled(by: 0, within: 0.05...10).scale == 0.05)
    }

    @Test func scalingAndTurningKeepThePivot() throws {
        let box = try box(pivot: [280, 170])
        let twice = box.scaled(by: 2, within: 0.05...10)
        #expect(near(twice.full.cx, 680) && near(twice.full.cy, 370))
        let turned = box.turned(by: 90)
        #expect(near(turned.full.cx, 180) && near(turned.full.cy, 370) && turned.rotation == 90)
        #expect(near(turned.rect.w, 200) && near(turned.rect.h, 400))
    }

    @Test func cropHandlesFollowAFlipAndATurn() throws {
        // The Mac's own case: turned by 90 degrees and flipped.
        let box = try box(right: [0, -1], down: [-1, 0])
        let edges = box.edges(.init(left: 10, top: 0, right: 0, bottom: 0))
        #expect(near(edges[0].x, 480) && near(edges[0].y, 430), "The clip's left side is at the bottom")
        #expect(near(box.cropChange(edge: 0, x: 0, y: -40), 10), "Moving it up crops the left side")
        #expect(near(box.cropChange(edge: 2, x: 0, y: -40), -10))
        let flipped = try self.box(right: [-1, 0])
        #expect(near(flipped.edges(.init(left: 0, top: 0, right: 0, bottom: 0))[0].x, 680))
        #expect(near(flipped.cropChange(edge: 0, x: -40, y: 0), 10))
    }

    @Test func theMiddleOfASmallClipMovesIt() throws {
        let frame = PictureFrame(stage: raster, raster: raster, zoom: nil, pan: .zero)
        var box = try box()
        #expect(box.grip(at: CGPoint(x: 480, y: 270), in: frame) == .move)
        #expect(box.grip(at: CGPoint(x: 285, y: 175), in: frame) == .scale)
        #expect(box.grip(at: CGPoint(x: 250, y: 270), in: frame) == nil)
        box.rect = .init(cx: 480, cy: 270, w: 20, h: 10)
        #expect(box.grip(at: CGPoint(x: 480, y: 270), in: frame) == .move)
        #expect(box.grip(at: CGPoint(x: 495, y: 280), in: frame) == .scale)
    }

    @Test func metersFollowTheMacsRules() throws {
        let scale = try #require(Meters.Scale(["floor": .number(-60), "fall": 20, "hold": 1.5, "warn": .number(-12), "hot": .number(-3)]))
        var meters = Meters()
        meters.step([1, 0.5], time: 0, scale: scale)
        #expect(meters.left.clipped && !meters.right.clipped && near(meters.right.level, -6.02))
        meters.step([0, 0], time: 2, scale: scale)
        #expect(near(meters.left.level, -40) && near(meters.left.peak, -10), "The peak holds for 1.5 seconds, then falls")
        meters.rest()
        #expect(meters.left.clipped && scale.part(meters.left.level) == 0)
        #expect(near(scale.part(-12), 0.8))
        #expect(scale.ticks.isEmpty, "an older Mac sends no scale")
    }

    @Test func metersFallAfterTheSoundStops() throws {
        let scale = try #require(Meters.Scale(["floor": .number(-60), "fall": 20, "hold": 1.5, "warn": .number(-12), "hot": .number(-3), "ticks": [0, .number(-6)]]))
        #expect(scale.ticks == [0, -6])
        var meters = Meters()
        #expect(meters.isSilent(scale))
        meters.step([1, 1], time: 0, scale: scale)
        meters.step(.zero, time: 1, scale: scale)
        #expect(!meters.isSilent(scale) && near(meters.left.level, -20), "it sinks instead of going out")
        for _ in 0..<5 { meters.step(.zero, time: 1, scale: scale) }
        #expect(meters.isSilent(scale) && meters.left.clipped)
    }

    @Test func aFastPlayAsksForHalfThePictures() {
        #expect(!Player.halvesRate(kbps: 2500, rate: 1, fps: 60), "normal speed shows every frame")
        #expect(!Player.halvesRate(kbps: 2500, rate: 2, fps: 30))
        #expect(Player.halvesRate(kbps: 2500, rate: 1.25, fps: 50) && Player.halvesRate(kbps: 2500, rate: 2, fps: 60))
        #expect(Player.halvesRate(kbps: 1200, rate: 1, fps: 30), "a slow network")
    }

    @MainActor @Test func sourceMarksBelongToOneFile() {
        func doc(_ path: String) -> Doc { Doc(snapshot: ["project": ["media": ["m": ["name": "M", "path": .string(path)]]]]) }
        var book = SourceMarkBook()
        book.set(SourceMarks(start: 1, end: 2), of: "m", in: doc("a.mov"))
        #expect(book.marks(of: "m", in: doc("a.mov")) == SourceMarks(start: 1, end: 2))
        #expect(book.marks(of: "m", in: doc("b.mov")) == SourceMarks(), "relinked")
        #expect(book.marks(of: "other", in: doc("a.mov")) == SourceMarks())
    }

    @Test func invalidGeometryInputsStayFinite() throws {
        let box = try box()
        let (moved, _, _) = box.moved(x: 10, y: 10, raster: .zero, tolerance: 0)
        #expect(moved.tx.isFinite && moved.ty.isFinite)
        #expect(box.turned(by: .nan) == box)
        #expect(box.cropChange(edge: 99, x: 10, y: 10) == 0)
    }
}
