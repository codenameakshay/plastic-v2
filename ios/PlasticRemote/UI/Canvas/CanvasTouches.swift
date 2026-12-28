import SwiftUI
import UIKit

/// All touches on the picture. One view takes them, so a selected clip's frame cannot hide the picture's own
/// gestures, and a pinch with a twist is one edit.
struct CanvasTouches: UIViewRepresentable {
    let editor: Editor
    let viewer: ViewerModel

    func makeCoordinator() -> Hands { Hands(editor: editor, viewer: viewer) }

    func makeUIView(context: Context) -> UIView {
        let view = UIView()
        context.coordinator.attach(to: view)
        return view
    }

    func updateUIView(_ view: UIView, context: Context) {}

    final class Hands: NSObject, UIGestureRecognizerDelegate {
        private let editor: Editor
        private let viewer: ViewerModel
        private let drag = UIPanGestureRecognizer()
        private let pinch = UIPinchGestureRecognizer()
        private let twist = UIRotationGestureRecognizer()
        private let slide = UIPanGestureRecognizer()

        private enum Hold {
            case move(PlacedBox)
            case scale(PlacedBox)
            case crop(PlacedBox, PlacedBox.CropRect, edge: Int)
            /// Two fingers on the selected clip. `slack` is the part of the twist that did not count yet.
            case clip(PlacedBox, slack: Double?)
            /// The point of the picture that stays under the fingers.
            case view(zoom: Double, point: CGPoint)
        }

        private var hold: Hold?
        private var down = CGPoint.zero
        private var lastTap: (at: CFTimeInterval, point: CGPoint)?
        /// A pinch nearly always turns a little. Below this, it does not turn the clip.
        private static let twistSlack = 10.0

        init(editor: Editor, viewer: ViewerModel) {
            self.editor = editor
            self.viewer = viewer
        }

        func attach(to view: UIView) {
            view.isMultipleTouchEnabled = true
            let tap = UITapGestureRecognizer(target: self, action: #selector(tapped))
            let press = UILongPressGestureRecognizer(target: self, action: #selector(pressed))
            press.minimumPressDuration = 0.45
            drag.maximumNumberOfTouches = 1
            drag.addTarget(self, action: #selector(dragged))
            slide.minimumNumberOfTouches = 2
            slide.maximumNumberOfTouches = 2
            for gesture in [pinch, twist, slide] as [UIGestureRecognizer] { gesture.addTarget(self, action: #selector(twoFingers)) }
            for gesture in [tap, press, drag, pinch, twist, slide] as [UIGestureRecognizer] {
                gesture.delegate = self
                view.addGestureRecognizer(gesture)
            }
        }

        func gestureRecognizer(_ gesture: UIGestureRecognizer, shouldReceive touch: UITouch) -> Bool {
            if gesture === drag, hold == nil { down = touch.location(in: gesture.view) }
            return true
        }

        func gestureRecognizer(_ gesture: UIGestureRecognizer, shouldRecognizeSimultaneouslyWith other: UIGestureRecognizer) -> Bool {
            let pair = [pinch, twist, slide] as [UIGestureRecognizer]
            return pair.contains(gesture) && pair.contains(other)
        }

        private func frame(_ gesture: UIGestureRecognizer) -> PictureFrame { viewer.picture(in: gesture.view?.bounds.size ?? viewer.stage) }

        /// The selected clip, if it may be changed now.
        private var clip: PlacedBox? {
            guard !viewer.isCropping, viewer.inlineItemID == nil, !editor.macWindow.readOnly, !viewer.isMoving(editor),
                  let box = viewer.selectedBox(editor), box.movable else { return nil }
            return box
        }

        // MARK: One finger

        @objc private func tapped(_ tap: UITapGestureRecognizer) {
            let point = tap.location(in: tap.view)
            let picture = frame(tap), now = CACurrentMediaTime()
            let isSecond = lastTap.map { now - $0.at < 0.35 && hypot($0.point.x - point.x, $0.point.y - point.y) < 30 } ?? false
            lastTap = nil
            if viewer.isCropping { return }
            if viewer.inlineItemID != nil { return viewer.commitInlineText(editor: editor) }
            if viewer.isMoving(editor) { return viewer.stopShuttle(editor) }
            let place = picture.toPicture(point), slack = PlacedBox.reach / Double(picture.scale)
            if isSecond {
                // Text first: a title may lie under another layer.
                if !editor.macWindow.readOnly, let title = viewer.hit(place, slack: slack, where: { $0.isText && !$0.locked }) {
                    viewer.beginInlineEdit(box: title, editor: editor)
                } else if viewer.zoom != nil { viewer.clearZoom() }
                return
            }
            lastTap = (now, point)
            if let hit = viewer.hit(place, slack: slack) { editor.choose(hit.id) }
        }

        @objc private func pressed(_ press: UILongPressGestureRecognizer) {
            guard press.state == .began, let clip, clip.grip(at: press.location(in: press.view), in: frame(press)) != nil else { return }
            UIImpactFeedbackGenerator(style: .medium).impactOccurred()
            viewer.opacityHUD = clip.opacity
        }

        @objc private func dragged(_ drag: UIPanGestureRecognizer) {
            let picture = frame(drag), way = drag.translation(in: drag.view)
            let (x, y) = (Double(way.x / picture.scale), Double(way.y / picture.scale))
            switch drag.state {
            case .began:
                hold = takeHold(picture)
                if case .move = hold { viewer.isHolding = true }
                if case .scale = hold { viewer.isHolding = true }
            case .changed:
                switch hold {
                case .move(let before):
                    let (box, lineX, lineY) = before.moved(x: x, y: y, raster: picture.raster, tolerance: viewer.snapDistance / Double(picture.scale))
                    viewer.guideX = lineX
                    viewer.guideY = lineY
                    show(box, from: before)
                case .scale(let before):
                    guard let range = viewer.scaleRange else { return }
                    let start = picture.toPicture(down)
                    show(before.scaled(from: start, to: CGPoint(x: Double(start.x) + x, y: Double(start.y) + y), within: range), from: before)
                case .crop(let box, let start, let edge):
                    viewer.dragCrop(from: start, edge: edge, delta: box.cropChange(edge: edge, x: x, y: y), editor: editor)
                case .view(let zoom, let point):
                    follow(CGPoint(x: down.x + way.x, y: down.y + way.y), zoom: zoom, point: point)
                case .clip, nil: break
                }
            case .ended: release(saving: true)
            case .cancelled, .failed: release(saving: false)
            default: break
            }
        }

        private func takeHold(_ picture: PictureFrame) -> Hold? {
            if viewer.isCropping {
                guard let box = viewer.box(for: viewer.cropItemID), let crop = viewer.cropCurrent else { return nil }
                let near = box.edges(crop).enumerated().map { edge, point in
                    let handle = picture.toStage(point)
                    return (edge: edge, distance: Double(hypot(handle.x - down.x, handle.y - down.y)))
                }.min { $0.distance < $1.distance }
                if let near, near.distance <= PlacedBox.reach + 6 { return .crop(box, crop, edge: near.edge) }
            } else if let clip, let grip = clip.grip(at: down, in: picture) {
                // The selected clip wins, also under another one.
                return grip == .move ? Hold.move(clip) : Hold.scale(clip)
            } else if !viewer.isMoving(editor), viewer.inlineItemID == nil, viewer.zoom == nil,
                      let hit = viewer.hit(picture.toPicture(down), slack: PlacedBox.reach / Double(picture.scale)), hit.id != editor.lead {
                editor.choose(hit.id)
                if let clip { return .move(clip) }
            }
            return viewer.zoom.map { .view(zoom: $0, point: picture.toPicture(down)) }
        }

        // MARK: Two fingers

        @objc private func twoFingers(_ gesture: UIGestureRecognizer) {
            let states = [pinch.state, twist.state, slide.state]
            guard states.contains(.began) || states.contains(.changed) else {
                return release(saving: !states.contains(.cancelled))
            }
            guard gesture.numberOfTouches >= 2 else { return }
            let picture = frame(gesture), fingers = gesture.location(in: gesture.view)
            if hold == nil {
                // On a zoomed picture, two fingers that move together move the picture, and a pinch still sizes the clip.
                let isSlide = gesture === slide && viewer.zoom != nil
                if let clip, !isSlide {
                    hold = .clip(clip, slack: nil)
                    viewer.isHolding = true
                } else {
                    hold = .view(zoom: viewer.zoom ?? Double(picture.scale), point: picture.toPicture(fingers))
                }
                pinch.scale = 1
                twist.rotation = 0
            }
            switch hold {
            case .clip(let before, var slack):
                guard let range = viewer.scaleRange else { return }
                let turn = Double(twist.rotation) * 180 / .pi
                if slack == nil, abs(turn) > Self.twistSlack { slack = turn > 0 ? Self.twistSlack : -Self.twistSlack }
                hold = .clip(before, slack: slack)
                let sized = before.scaled(by: Double(pinch.scale), within: range)
                show(slack.map { sized.turned(by: turn - $0) } ?? sized, from: before)
            case .view(let zoom, let point):
                follow(fingers, zoom: zoom * Double(pinch.scale), point: point)
            default: break
            }
        }

        // MARK: Results

        private func show(_ box: PlacedBox, from before: PlacedBox) {
            guard viewer.live != box else { return }
            viewer.live = box
            // Back at the start there is no change, and an empty draft shows the saved picture.
            editor.player.draft(box.change(from: before).map { [["op": "patch", "item": .string(box.id), "set": $0]] } ?? [])
        }

        /// Keeps `point` of the picture under the fingers.
        private func follow(_ fingers: CGPoint, zoom: Double, point: CGPoint) {
            let stage = viewer.stage, raster = viewer.raster
            let fit = Double(PictureFrame.fit(stage, raster))
            let next = min(zoom, max(viewer.zooms.max() ?? 1, fit))
            guard next > fit * 1.02 else { return viewer.clearZoom() }
            viewer.zoom = next
            viewer.pan = PictureFrame.pan(stage: stage, raster: raster, zoom: CGFloat(next), holding: point, under: fingers)
        }

        private func release(saving: Bool) {
            defer { hold = nil }
            switch hold {
            case .move(let before), .scale(let before), .clip(let before, _):
                if saving { viewer.commitLive(from: before, editor: editor) } else { viewer.dropLive(editor) }
            case .view:
                // Without this, a pan beyond the edge would first have to come back.
                let picture = viewer.picture(in: viewer.stage)
                if viewer.zoom != nil {
                    viewer.pan = CGSize(width: picture.rect.midX - viewer.stage.width / 2, height: picture.rect.midY - viewer.stage.height / 2)
                }
            case .crop, nil: break
            }
        }
    }
}
