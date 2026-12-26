import CoreGraphics
import Foundation

/// Where the picture lies on the stage. As on the Mac, a zoom counts from the preview's own pixels, and a
/// picture can be panned only as far as it is larger than the stage.
nonisolated struct PictureFrame: Equatable, Sendable {
    let rect: CGRect
    let raster: CGSize

    init(stage: CGSize, raster: CGSize, zoom: Double?, pan: CGSize) {
        self.raster = raster
        let scale = zoom.map { CGFloat($0) } ?? Self.fit(stage, raster)
        let size = CGSize(width: raster.width * scale, height: raster.height * scale)
        let reach: CGSize = zoom == nil ? .zero : CGSize(width: max(0, size.width - stage.width) / 2, height: max(0, size.height - stage.height) / 2)
        rect = CGRect(x: (stage.width - size.width) / 2 + min(max(pan.width, -reach.width), reach.width),
                      y: (stage.height - size.height) / 2 + min(max(pan.height, -reach.height), reach.height),
                      width: size.width, height: size.height)
    }

    static func fit(_ stage: CGSize, _ raster: CGSize) -> CGFloat {
        min(stage.width / max(raster.width, 1), stage.height / max(raster.height, 1))
    }

    /// Points on the stage for one pixel of the preview.
    var scale: CGFloat { max(rect.width / max(raster.width, 1), 0.001) }

    func toPicture(_ point: CGPoint) -> CGPoint { CGPoint(x: (point.x - rect.minX) / scale, y: (point.y - rect.minY) / scale) }
    func toStage(_ point: CGPoint) -> CGPoint { CGPoint(x: rect.minX + point.x * scale, y: rect.minY + point.y * scale) }
    func toStage(_ box: PlacedBox.BoxRect) -> CGRect {
        let corner = toStage(CGPoint(x: box.cx - box.w / 2, y: box.cy - box.h / 2))
        return CGRect(x: corner.x, y: corner.y, width: CGFloat(box.w) * scale, height: CGFloat(box.h) * scale)
    }

    /// The pan that puts the picture's point `held` under `finger` at `zoom`.
    static func pan(stage: CGSize, raster: CGSize, zoom: CGFloat, holding held: CGPoint, under finger: CGPoint) -> CGSize {
        CGSize(width: finger.x - stage.width / 2 - (held.x - raster.width / 2) * zoom,
               height: finger.y - stage.height / 2 - (held.y - raster.height / 2) * zoom)
    }
}

nonisolated enum Grip: Equatable, Sendable { case move, scale }

/// Moves, sizes and turns a clip's frame by the Mac's rules, so the frame stays on the clip during a drag.
nonisolated extension PlacedBox {
    /// How far a handle reaches: half of a 44 pt target.
    static let reach = 22.0

    func contains(_ point: CGPoint, slack: Double = 0) -> Bool {
        abs(Double(point.x) - rect.cx) <= max(rect.w / 2, slack) && abs(Double(point.y) - rect.cy) <= max(rect.h / 2, slack)
    }

    /// What a finger at `point` on the stage takes hold of. On a small clip the handles reach outwards, so its middle still moves it.
    func grip(at point: CGPoint, in frame: PictureFrame) -> Grip? {
        let box = frame.toStage(rect)
        let (width, height) = (Double(box.width), Double(box.height))
        // How far outside the frame the finger is. Inside, this is negative.
        let x = abs(Double(point.x - box.midX)) - width / 2, y = abs(Double(point.y - box.midY)) - height / 2
        let reach = Self.reach
        if x <= reach, x >= -min(reach, width / 4), y <= reach, y >= -min(reach, height / 4) { return .scale }
        return x <= max(0, reach - width / 2) && y <= max(0, reach - height / 2) ? .move : nil
    }

    /// The first result is the box; the others are the lines it snapped to.
    func moved(x dx: Double, y dy: Double, raster: CGSize, tolerance: Double) -> (PlacedBox, x: Double?, y: Double?) {
        let (x, lineX) = Self.snap(rect.cx + dx, half: rect.w / 2, extent: Double(raster.width), tolerance: tolerance)
        let (y, lineY) = Self.snap(rect.cy + dy, half: rect.h / 2, extent: Double(raster.height), tolerance: tolerance)
        // Positions are saved for a picture 1080 high.
        let design = max(Double(raster.height), 1) / 1080
        var box = self
        box.tx = Self.rounded(tx + (x - rect.cx) / design)
        box.ty = Self.rounded(ty + (y - rect.cy) / design)
        box.shift(x - rect.cx, y - rect.cy)
        return (box, lineX, lineY)
    }

    func scaled(by ratio: Double, within range: ClosedRange<Double>) -> PlacedBox {
        guard scale > 0, ratio.isFinite else { return self }
        var box = self
        box.scale = Self.rounded(min(max(scale * max(ratio, 0.01), range.lowerBound), range.upperBound))
        let real = box.scale / scale
        box.full = BoxRect(cx: pivot.x + (full.cx - pivot.x) * real, cy: pivot.y + (full.cy - pivot.y) * real, w: full.w * real, h: full.h * real)
        box.fitRect()
        return box
    }

    /// A corner dragged from one point of the picture to another. Every corner keeps the shape.
    func scaled(from start: CGPoint, to end: CGPoint, within range: ClosedRange<Double>) -> PlacedBox {
        func distance(_ point: CGPoint) -> Double { hypot(Double(point.x) - full.cx, Double(point.y) - full.cy) }
        return scaled(by: distance(end) / max(distance(start), 1), within: range)
    }

    func turned(by degrees: Double) -> PlacedBox {
        guard degrees.isFinite else { return self }
        var box = self
        box.rotation = Self.rounded(rotation + degrees)
        let angle = (box.rotation - rotation) * .pi / 180
        func turn(_ x: Double, _ y: Double) -> Vector { Vector(x: x * cos(angle) - y * sin(angle), y: x * sin(angle) + y * cos(angle)) }
        let center = turn(full.cx - pivot.x, full.cy - pivot.y)
        box.full.cx = pivot.x + center.x
        box.full.cy = pivot.y + center.y
        box.right = turn(right.x, right.y)
        box.down = turn(down.x, down.y)
        box.fitRect()
        return box
    }

    /// The values that differ from `before`, as one patch.
    func change(from before: PlacedBox) -> JSON? {
        var transform: [String: JSON] = [:]
        if tx != before.tx || ty != before.ty {
            transform["x"] = .number(tx)
            transform["y"] = .number(ty)
        }
        if scale != before.scale { transform["scale"] = .number(scale) }
        if rotation != before.rotation { transform["rotation"] = .number(rotation) }
        return transform.isEmpty ? nil : ["look": ["transform": .object(transform)]]
    }

    // MARK: Crop

    /// The clip's own corners in the picture: top left, top right, bottom right, bottom left. On a flipped clip the first is at the right.
    func corners(_ crop: CropRect) -> [CGPoint] {
        let x = [(crop.left / 100 - 0.5) * full.w, (0.5 - crop.right / 100) * full.w]
        let y = [(crop.top / 100 - 0.5) * full.h, (0.5 - crop.bottom / 100) * full.h]
        return [place(x[0], y[0]), place(x[1], y[0]), place(x[1], y[1]), place(x[0], y[1])].map { CGPoint(x: $0.x, y: $0.y) }
    }

    /// The middle of each side: left, top, right, bottom.
    func edges(_ crop: CropRect) -> [CGPoint] {
        let corners = corners(crop)
        return [3, 0, 1, 2].map { index in
            let (a, b) = (corners[index], corners[(index + 1) % 4])
            return CGPoint(x: (a.x + b.x) / 2, y: (a.y + b.y) / 2)
        }
    }

    /// How much a movement in the picture crops from side `edge`, in percent.
    func cropChange(edge: Int, x: Double, y: Double) -> Double {
        guard (0..<4).contains(edge) else { return 0 }
        let across = (x * right.x + y * right.y) / max(full.w, 1) * 100
        let along = (x * down.x + y * down.y) / max(full.h, 1) * 100
        return [across, along, -across, -along][edge]
    }

    // MARK: Parts

    /// From the clip's own directions, counted from its centre, to the picture.
    private func place(_ x: Double, _ y: Double) -> Vector {
        Vector(x: full.cx + x * right.x + y * down.x, y: full.cy + x * right.y + y * down.y)
    }

    private mutating func shift(_ x: Double, _ y: Double) {
        full.cx += x; full.cy += y
        rect.cx += x; rect.cy += y
        pivot.x += x; pivot.y += y
    }

    /// The upright frame around what the crop leaves.
    private mutating func fitRect() {
        let (w, h) = (full.w * (1 - (crop.left + crop.right) / 100), full.h * (1 - (crop.top + crop.bottom) / 100))
        let center = place(full.w * (crop.left - crop.right) / 200, full.h * (crop.top - crop.bottom) / 200)
        rect = BoxRect(cx: center.x, cy: center.y, w: max(w * abs(right.x) + h * abs(right.y), 1), h: max(w * abs(right.y) + h * abs(right.x), 1))
    }

    private static func snap(_ center: Double, half: Double, extent: Double, tolerance: Double) -> (Double, Double?) {
        for (edge, target) in [(center, extent / 2), (center - half, 0), (center + half, extent)] where abs(edge - target) <= tolerance {
            return (center + target - edge, target)
        }
        return (center, nil)
    }

    private static func rounded(_ value: Double) -> Double { (value * 1000).rounded() / 1000 }
}

/// Two level meters in dBFS. The Mac sends the numbers of the rules.
nonisolated struct Meters: Equatable, Sendable {
    struct Scale: Equatable, Sendable {
        let floor: Double
        let fall: Double
        let hold: Double
        let warn: Double
        let hot: Double
        /// The levels with a line. An older Mac sends none.
        let ticks: [Double]

        init?(_ json: JSON) {
            guard let floor = json["floor"].double, floor < 0, let fall = json["fall"].double, let hold = json["hold"].double,
                  let warn = json["warn"].double, let hot = json["hot"].double else { return nil }
            self.floor = floor
            self.fall = fall
            self.hold = hold
            self.warn = warn
            self.hot = hot
            ticks = (json["ticks"].array ?? []).compactMap(\.double)
        }

        /// 0 at the floor, 1 at full scale.
        func part(_ level: Double) -> Double { min(max(1 - level / floor, 0), 1) }
    }

    struct Channel: Equatable, Sendable {
        var level = -Double.infinity
        var peak = -Double.infinity
        var clipped = false
        fileprivate var age = 0.0

        fileprivate mutating func step(_ amplitude: Double, _ time: Double, _ scale: Scale) {
            let input = amplitude > 0 ? max(20 * log10(amplitude), scale.floor) : scale.floor
            level = max(level - scale.fall * time, input)
            if input >= peak { (peak, age) = (input, 0) } else {
                age += time
                peak = max(peak - scale.fall * min(max(age - scale.hold, 0), time), level)
            }
            if amplitude >= 1 { clipped = true }
        }
    }

    var left = Channel()
    var right = Channel()

    mutating func step(_ amplitude: SIMD2<Float>, time: Double, scale: Scale) {
        left.step(Double(amplitude.x), time, scale)
        right.step(Double(amplitude.y), time, scale)
    }

    /// Nothing is left to fall.
    func isSilent(_ scale: Scale) -> Bool { [left, right].allSatisfy { $0.level <= scale.floor && $0.peak <= scale.floor } }

    /// Silence. The clip lights stay on until the next play or a tap.
    mutating func rest() {
        let clipped = (left.clipped, right.clipped)
        self = Meters()
        (left.clipped, right.clipped) = clipped
    }
}
