import UIKit

/// High-speed CoreGraphics renderer: draws ONLY pre-culled visible clips, sticky headers, ruler, fades and keyframes.
final class TimelineArt: UIView {
    var pictures: ClipArt?
    var doc = Doc()
    var visibleClips: [VisibleClip] = []
    var rowTops: [Double] = []
    var keyLanes: [KeyLaneRow] = []
    var selection: Set<String> = []
    var leadItem: String?
    var labelColors: [String: UIColor] = [:]
    var scale: CGFloat = 60
    var offset = CGPoint.zero
    var headerWidth: CGFloat = TimelineSurface.collapsedHeader
    var rowHeight: CGFloat = CGFloat(TimelineTrackSize.medium.rowHeight)
    var headersExpanded = false
    var trackSize: TimelineTrackSize = .medium
    var expandedKeyTracks: Set<String> = []
    var selectedGap: SelectedGap?
    var selectedKey: SelectedKey?
    var markIn: Int64?
    var markOut: Int64?
    var keyLabels: [String: String] = [:]
    var missingMedia: Set<String> = []
    var pendingClips: Set<String> = []
    var effectNames: [String: [String]] = [:]
    var ramps: [String: [Double]] = [:]
    var contentHeight: CGFloat = 0
    var playhead: Int64 = 0
    var playheadX: CGFloat = 0

    // The drag that goes on now.
    var dragBadge: String?
    var badgeTime: Int64?
    /// The edge or cut that moves.
    var cutTime: Int64?
    /// The point that it snapped to.
    var snapTime: Int64?
    /// Where a moving clip came from.
    var ghost: (row: Int, start: Int64, end: Int64)?
    /// From and to in time, then top and bottom in the scrolled content.
    var box: (from: Int64, to: Int64, top: CGFloat, bottom: CGFloat)?

    private var symbols: [String: UIImage] = [:]

    private var middle: CGFloat { headerWidth + (bounds.width - headerWidth) / 2 }
    private func x(_ time: Int64) -> CGFloat { CGFloat(Flicks.seconds(time)) * scale + middle - offset.x }

    private func rowTop(_ index: Int) -> CGFloat {
        (rowTops.indices.contains(index) ? CGFloat(rowTops[index]) : TimelineSurface.ruler + CGFloat(index) * rowHeight) - offset.y
    }

    private func symbol(_ name: String, size: CGFloat, color: UIColor, at point: CGPoint) {
        let key = "\(name)|\(size)|\(color.hash)"
        if symbols[key] == nil {
            symbols[key] = UIImage(systemName: name, withConfiguration: UIImage.SymbolConfiguration(pointSize: size, weight: .semibold))?
                .withTintColor(color, renderingMode: .alwaysOriginal)
        }
        symbols[key]?.draw(at: point)
    }

    private func line(at time: Int64, color: UIColor, _ context: CGContext) {
        color.setFill()
        context.fill(CGRect(x: x(time) - 0.75, y: TimelineSurface.ruler, width: 1.5, height: bounds.height - TimelineSurface.ruler))
    }

    override func draw(_ rect: CGRect) {
        guard let context = UIGraphicsGetCurrentContext() else { return }
        UIColor(Theme.page).setFill()
        context.fill(bounds)

        let ruler = TimelineSurface.ruler
        let laneBounds = CGRect(x: headerWidth, y: ruler, width: bounds.width - headerWidth, height: bounds.height - ruler)

        // 1. Track lane backgrounds
        for index in doc.tracks.indices {
            let top = (rowTops.indices.contains(index) ? CGFloat(rowTops[index]) : ruler + CGFloat(index) * rowHeight) - offset.y
            let lane = CGRect(x: headerWidth, y: top, width: bounds.width - headerWidth, height: rowHeight - 3)
            guard lane.maxY > ruler, lane.minY < bounds.height else { continue }
            UIColor(Theme.track).setFill()
            context.fill(lane)
        }

        // 2. Selected gap highlight
        if let gap = selectedGap, let row = doc.tracks.firstIndex(where: { $0.id == gap.trackId }) {
            let left = max(headerWidth, x(gap.start)), right = min(bounds.width, x(gap.end))
            if right - left > 4 {
                let box = CGRect(x: left, y: rowTop(row) + 1, width: right - left, height: rowHeight - 5)
                UIColor(Theme.accent).withAlphaComponent(0.18).setFill()
                context.fill(box)
                UIColor(Theme.accent).setStroke()
                let border = UIBezierPath(roundedRect: box, cornerRadius: 4)
                border.lineWidth = 1.5
                border.stroke()
            }
            if let button = TimelineLayoutEngine.gapButton(left: Double(x(gap.start)), right: Double(x(gap.end)), laneLeft: Double(headerWidth),
                                                           laneRight: Double(bounds.width), top: Double(rowTop(row)), rowHeight: Double(rowHeight)) {
                UIColor(Theme.accent).setFill()
                UIBezierPath(roundedRect: button.frame, cornerRadius: 12).fill()
                if button.named {
                    let attrs: [NSAttributedString.Key: Any] = [.font: UIFont.systemFont(ofSize: 11, weight: .semibold), .foregroundColor: UIColor(Theme.ink)]
                    let size = ("Delete gap" as NSString).size(withAttributes: attrs)
                    ("Delete gap" as NSString).draw(at: CGPoint(x: button.frame.midX - size.width / 2, y: button.frame.midY - size.height / 2), withAttributes: attrs)
                } else {
                    symbol("xmark", size: 11, color: UIColor(Theme.ink), at: CGPoint(x: button.frame.midX - 6, y: button.frame.midY - 6.5))
                }
            }
        }

        // 3. Visible clips only (clipped to lane region so nothing bleeds under headers)
        context.saveGState()
        context.clip(to: laneBounds)
        for entry in visibleClips {
            guard doc.tracks.indices.contains(entry.trackIndex) else { continue }
            let track = doc.tracks[entry.trackIndex]
            guard track.items.indices.contains(entry.itemIndex) else { continue }
            let item = track.items[entry.itemIndex]
            let box = CGRect(x: entry.x, y: entry.y, width: entry.width, height: entry.height)
            drawClip(item, in: box, dim: item.hidden || !track.visible, locked: track.locked, context)
        }
        drawCuts(context)
        drawReadingCaptions(context)

        // 4. Expanded keyframe lanes
        for lane in keyLanes {
            let y = lane.top - offset.y
            guard y + lane.height > ruler, y < bounds.height else { continue }
            let bg = CGRect(x: headerWidth, y: y, width: bounds.width - headerWidth, height: lane.height - 2)
            UIColor(Theme.surface).withAlphaComponent(0.75).setFill()
            context.fill(bg)
            guard let item = doc.item(lane.itemId) else { continue }
            for key in lane.keyframes {
                guard let localTime = key["time"].int else { continue }
                let kx = x(item.start + localTime)
                guard kx >= headerWidth - 10, kx <= bounds.width + 10 else { continue }
                let isSelected = selectedKey == SelectedKey(itemId: lane.itemId, property: lane.property, time: localTime)
                let path = UIBezierPath()
                let cy = bg.midY
                let r: CGFloat = isSelected ? 6 : 4.5
                path.move(to: CGPoint(x: kx, y: cy - r))
                path.addLine(to: CGPoint(x: kx + r, y: cy))
                path.addLine(to: CGPoint(x: kx, y: cy + r))
                path.addLine(to: CGPoint(x: kx - r, y: cy))
                path.close()
                (isSelected ? UIColor(Theme.accent) : UIColor.white).setFill()
                path.fill()
            }
        }

        // 5. In/Out shaded band
        var range: CGRect?
        if markIn != nil || markOut != nil {
            let fps = max(doc.canvas.fps, 1)
            let start = Flicks.from(seconds: Double(markIn ?? 0) / Double(fps))
            // The Out frame itself is part of the range.
            let end = Flicks.from(seconds: Double(markOut.map { $0 + 1 } ?? max(doc.frames, 1)) / Double(fps))
            let lx = max(headerWidth, x(start)), rx = min(bounds.width, x(end))
            if rx > lx {
                UIColor(Theme.accent).withAlphaComponent(0.1).setFill()
                context.fill(CGRect(x: lx, y: ruler, width: rx - lx, height: bounds.height - ruler))
                range = CGRect(x: lx, y: 0, width: rx - lx, height: ruler)
            }
        }

        // 6. What a drag moves: where it came from, where it goes, and what it met
        if let ghost {
            UIColor(Theme.secondary).withAlphaComponent(0.7).setStroke()
            let path = UIBezierPath(roundedRect: CGRect(x: x(ghost.start), y: rowTop(ghost.row) + 1, width: max(2, x(ghost.end) - x(ghost.start)), height: rowHeight - 5), cornerRadius: 7)
            path.setLineDash([4, 3], count: 2, phase: 0)
            path.stroke()
        }
        if let box {
            let frame = CGRect(x: x(box.from), y: box.top - offset.y, width: x(box.to) - x(box.from), height: box.bottom - box.top)
            UIColor(Theme.accent).withAlphaComponent(0.15).setFill()
            context.fill(frame)
            UIColor(Theme.accent).setStroke()
            UIBezierPath(rect: frame).stroke()
        }
        if let cutTime { line(at: cutTime, color: UIColor(Theme.accent), context) }
        if let snapTime { line(at: snapTime, color: UIColor(Theme.warning), context) }
        context.restoreGState()

        // 7. Ruler
        drawRuler(range, context)

        // 8. Sticky track headers column (drawn last so clips never overlap it)
        drawHeaders(context)

        // 9. Playhead
        if playheadX >= headerWidth, playheadX <= bounds.width {
            UIColor.white.setFill()
            context.fill(CGRect(x: playheadX - 0.75, y: 0, width: 1.5, height: bounds.height))
            UIBezierPath(roundedRect: CGRect(x: playheadX - 5, y: 0, width: 10, height: 6), cornerRadius: 3).fill()
        }

        // 10. More tracks above or below
        let lanes = bounds.height - ruler, hidden = contentHeight - bounds.height
        if hidden > 1, lanes > 0 {
            let height = max(18, lanes * lanes / (lanes + hidden))
            let top = ruler + (lanes - height) * min(max(offset.y / hidden, 0), 1)
            UIColor.white.withAlphaComponent(0.25).setFill()
            UIBezierPath(roundedRect: CGRect(x: bounds.width - 5, y: top, width: 3, height: height), cornerRadius: 1.5).fill()
        }

        // 11. Drag feedback on the ruler, over the edge that moves
        if let dragBadge {
            let attrs: [NSAttributedString.Key: Any] = [.font: UIFont.monospacedDigitSystemFont(ofSize: 11, weight: .semibold), .foregroundColor: UIColor(Theme.ink)]
            let size = (dragBadge as NSString).size(withAttributes: attrs)
            let width = size.width + 16
            let left = min(max(headerWidth + 2, (badgeTime.map(x) ?? playheadX) - width / 2), max(headerWidth + 2, bounds.width - width - 2))
            let pill = CGRect(x: left, y: 3, width: width, height: 20)
            UIColor(snapTime == nil ? Theme.accent : Theme.warning).setFill()
            UIBezierPath(roundedRect: pill, cornerRadius: 10).fill()
            (dragBadge as NSString).draw(at: CGPoint(x: pill.minX + 8, y: pill.midY - size.height / 2), withAttributes: attrs)
        }
    }

    /// A dot on each cut between two clips that touch, when both are wide enough to trim.
    private func drawCuts(_ context: CGContext) {
        for (left, right) in zip(visibleClips, visibleClips.dropFirst()) where left.trackIndex == right.trackIndex && right.itemIndex == left.itemIndex + 1 {
            let track = doc.tracks[left.trackIndex]
            guard !track.locked, left.width >= 15, right.width >= 15,
                  track.items[left.itemIndex].end == track.items[right.itemIndex].start else { continue }
            // Wide enough to tap, it is a button for a transition.
            let cut = (track.items[left.itemIndex], track.items[right.itemIndex])
            let side: CGFloat = cut.0.takesTransition && cut.1.takesTransition && left.width >= 60 && right.width >= 60 ? 16 : 8
            let dot = UIBezierPath(ovalIn: CGRect(x: right.x - side / 2 - 0.5, y: right.y + (right.height - side) / 2, width: side, height: side))
            UIColor(Theme.page).setFill()
            dot.fill()
            UIColor.white.withAlphaComponent(side > 8 ? 0.8 : 0.45).setStroke()
            dot.stroke()
            guard side > 8 else { continue }
            let plus = UIBezierPath(), middle = CGPoint(x: right.x - 0.5, y: right.y + right.height / 2)
            plus.move(to: CGPoint(x: middle.x - 4, y: middle.y)); plus.addLine(to: CGPoint(x: middle.x + 4, y: middle.y))
            plus.move(to: CGPoint(x: middle.x, y: middle.y - 4)); plus.addLine(to: CGPoint(x: middle.x, y: middle.y + 4))
            plus.lineWidth = 1.5
            plus.stroke()
        }
    }

    /// Captions are often too narrow to read. The one under the playhead shows its text beside it.
    private func drawReadingCaptions(_ context: CGContext) {
        for entry in visibleClips where entry.width <= 26 {
            let item = doc.tracks[entry.trackIndex].items[entry.itemIndex]
            guard item.kind == .caption, item.start <= playhead, playhead < item.end else { continue }
            let attrs: [NSAttributedString.Key: Any] = [.font: UIFont.systemFont(ofSize: 11, weight: .medium), .foregroundColor: UIColor.white]
            let width = min((item.title as NSString).size(withAttributes: attrs).width + 12, 224, bounds.width - headerWidth - 12)
            let box = CGRect(x: min(entry.x + entry.width + 6, bounds.width - width - 6), y: entry.y + 1, width: width, height: min(20, entry.height))
            Theme.clip(.caption).setFill()
            UIBezierPath(roundedRect: box, cornerRadius: 4).fill()
            (item.title as NSString).draw(with: CGRect(x: box.minX + 6, y: box.minY + 3, width: width - 10, height: 15),
                                          options: [.usesLineFragmentOrigin, .truncatesLastVisibleLine], attributes: attrs, context: nil)
        }
    }

    private func drawClip(_ item: Item, in box: CGRect, dim: Bool, locked: Bool, _ context: CGContext) {
        let chosen = selection.contains(item.id)
        let isLead = leadItem == item.id || (chosen && selection.count == 1)
        let pending = pendingClips.contains(item.id)
        let missing = !pending && [item.media, item.soundMedia].contains { $0.map(missingMedia.contains) == true }
        let shape = UIBezierPath(roundedRect: box, cornerRadius: min(7, box.width / 2))
        (missing ? UIColor(hex: 0x8f3434) : Theme.clip(item.kind)).withAlphaComponent(dim && !pending ? 0.35 : 1).setFill()
        shape.fill()

        if box.width > 12, !missing, !pending {
            context.saveGState()
            shape.addClip()
            drawPictures(item, in: box, dim: dim, context)
            context.restoreGState()
        }

        // Colour label strip along top edge
        if let labelColor = item.colorLabel.flatMap({ labelColors[$0] }) {
            context.saveGState()
            shape.addClip()
            labelColor.setFill()
            context.fill(CGRect(x: box.minX, y: box.minY, width: box.width, height: 4))
            context.restoreGState()
        }

        // Audio fade ramps
        if item.hasAudio, box.width > 12 {
            context.saveGState()
            shape.addClip()
            if item.fadeIn > 0 {
                let fw = min(box.width, CGFloat(Flicks.seconds(item.fadeIn)) * scale)
                let ramp = UIBezierPath()
                ramp.move(to: CGPoint(x: box.minX, y: box.minY))
                ramp.addLine(to: CGPoint(x: box.minX + fw, y: box.minY))
                ramp.addLine(to: CGPoint(x: box.minX, y: box.maxY))
                ramp.close()
                UIColor.black.withAlphaComponent(0.35).setFill()
                ramp.fill()
            }
            if item.fadeOut > 0 {
                let fw = min(box.width, CGFloat(Flicks.seconds(item.fadeOut)) * scale)
                let ramp = UIBezierPath()
                ramp.move(to: CGPoint(x: box.maxX, y: box.minY))
                ramp.addLine(to: CGPoint(x: box.maxX - fw, y: box.minY))
                ramp.addLine(to: CGPoint(x: box.maxX, y: box.maxY))
                ramp.close()
                UIColor.black.withAlphaComponent(0.35).setFill()
                ramp.fill()
            }
            context.restoreGState()
        }

        // Keyframe ticks along bottom edge
        if !item.keyframeLanes.isEmpty, box.width > 18 {
            context.saveGState()
            shape.addClip()
            UIColor(Theme.warning).setFill()
            for lane in item.keyframeLanes {
                for key in lane["keyframes"].array ?? [] {
                    guard let t = key["time"].int else { continue }
                    let kx = box.minX + CGFloat(Flicks.seconds(t)) * scale
                    if kx >= box.minX && kx <= box.maxX {
                        context.fill(CGRect(x: kx - 1, y: box.maxY - 5, width: 2, height: 4))
                    }
                }
            }
            context.restoreGState()
        }

        // Clip title + badges
        if box.width > 26 {
            context.saveGState()
            shape.addClip()
            let left = max(box.minX, headerWidth) + 7
            let prefix = pending ? "Pending · " : missing ? "Missing · " : item.isMuted ? "Muted · " : item.hidden ? "Hidden · " : ""
            let text = prefix + item.title
            let attrs: [NSAttributedString.Key: Any] = [.font: UIFont.systemFont(ofSize: 11, weight: .semibold), .foregroundColor: UIColor.white.withAlphaComponent(dim ? 0.55 : 0.95)]
            (text as NSString).draw(with: CGRect(x: left, y: box.minY + 6, width: max(0, box.maxX - left - 6), height: 15),
                                    options: [.usesLineFragmentOrigin, .truncatesLastVisibleLine], attributes: attrs, context: nil)
            if box.width > 40 {
                var at = left
                if item.isStabilized { at += drawBadge("STAB", at: CGPoint(x: at, y: box.maxY - 16), context) + 3 }
                // Both need room. A narrow clip keeps only the first.
                if effectNames[item.id] != nil, !item.isStabilized || box.width > 72 { _ = drawBadge("FX", at: CGPoint(x: at, y: box.maxY - 16), context) }
            }
            context.restoreGState()
        }

        guard chosen else { return }
        UIColor.white.setStroke()
        shape.lineWidth = isLead ? 2 : 1.5
        shape.stroke()

        guard isLead, !locked else { return }
        UIColor.white.setFill()
        for edge in [box.minX - 13, box.maxX + 1] {
            UIBezierPath(roundedRect: CGRect(x: edge, y: box.minY, width: 12, height: box.height), cornerRadius: 4).fill()
        }
        UIColor.black.withAlphaComponent(0.55).setFill()
        for edge in [box.minX - 8, box.maxX + 6] { context.fill(CGRect(x: edge, y: box.midY - 7, width: 2, height: 14)) }

        // Draggable corner fade handles
        if item.hasAudio, box.width >= 48 {
            let knobs = TimelineLayoutEngine.fadeKnobs(left: box.minX, right: box.maxX, fadeIn: CGFloat(Flicks.seconds(item.fadeIn)) * scale,
                                                       fadeOut: CGFloat(Flicks.seconds(item.fadeOut)) * scale)
            UIColor.white.setFill()
            UIColor.black.withAlphaComponent(0.6).setStroke()
            for hx in [knobs.incoming, knobs.outgoing] {
                let knob = UIBezierPath(ovalIn: CGRect(x: hx - 5, y: box.minY + 3, width: 10, height: 10))
                knob.fill()
                knob.lineWidth = 1
                knob.stroke()
            }
        }
    }

    /// The source's own pictures and sound under the clip's name, only for the part on screen.
    private func drawPictures(_ item: Item, in box: CGRect, dim: Bool, _ context: CGContext) {
        guard let pictures, let media = item.media else { return }
        let left = max(box.minX, headerWidth), right = min(box.maxX, bounds.width)
        guard left < right else { return }
        let rate = max(item.rate, 0.01), source = Flicks.seconds(item.json["src_in"].int ?? 0)
        let last = Flicks.seconds(item.sourceEnd ?? 0), duration = max(Flicks.seconds(item.duration), 0.001), ramp = ramps[item.id] ?? []
        let length = Flicks.seconds(doc.media[media]?["duration"].int ?? 0)
        /// Seconds into the source at a point on screen.
        func moment(_ at: CGFloat) -> Double {
            let into = Double((at - box.minX) / scale)
            if ramp.count > 1 {
                let step = min(max(into / duration, 0), 1) * Double(ramp.count - 1), low = min(Int(step), ramp.count - 2)
                return ramp[low] + (ramp[low + 1] - ramp[low]) * (step - Double(low))
            }
            return item.isReversed ? last - into * rate : source + into * rate
        }
        let isPicture = item.kind == .video || item.kind == .image
        if isPicture {
            let width = box.height * 16 / 9
            let step = ClipArt.step(secondsPerTile: Double(width / scale) * rate)
            var at = box.minX + ((left - box.minX) / width).rounded(.down) * width
            while at < right {
                if let tile = pictures.tile(media, at: max(0, moment(at + width / 2)), step: step, length: item.kind == .image ? 0 : length) {
                    tile.draw(in: CGRect(x: at, y: box.minY, width: width, height: box.height), blendMode: .normal, alpha: dim ? 0.35 : 1)
                }
                at += width
            }
            // Keeps the white name readable on a bright picture.
            UIColor.black.withAlphaComponent(0.45).setFill()
            context.fill(CGRect(x: left, y: box.minY, width: right - left, height: 22))
        }
        guard item.hasAudio, !item.isMuted, let sound = item.soundMedia else { return }
        let tall = isPicture ? box.height * 0.32 : box.height * 0.6
        UIColor(Theme.waveform).withAlphaComponent(dim ? 0.35 : isPicture ? 0.85 : 0.9).setFill()
        var at = left - left.truncatingRemainder(dividingBy: 3)
        while at < right {
            let a = moment(at), b = moment(at + 3)
            if let level = pictures.level(sound, from: min(a, b), to: max(a, b)) {
                let height = max(1, CGFloat(min(level, 1)) * tall)
                context.fill(CGRect(x: at, y: box.maxY - height - 2, width: 2, height: height))
            }
            at += 3
        }
    }

    /// Draws a badge and returns its width.
    private func drawBadge(_ text: String, at origin: CGPoint, _ context: CGContext) -> CGFloat {
        let attrs: [NSAttributedString.Key: Any] = [.font: UIFont.systemFont(ofSize: 8.5, weight: .bold), .foregroundColor: UIColor.white]
        let size = (text as NSString).size(withAttributes: attrs)
        let box = CGRect(x: origin.x, y: origin.y, width: size.width + 6, height: 12)
        UIColor.black.withAlphaComponent(0.45).setFill()
        UIBezierPath(roundedRect: box, cornerRadius: 3).fill()
        (text as NSString).draw(at: CGPoint(x: box.minX + 3, y: box.minY + 1), withAttributes: attrs)
        return box.width
    }

    private func drawRuler(_ range: CGRect?, _ context: CGContext) {
        UIColor(Theme.page).setFill()
        context.fill(CGRect(x: headerWidth, y: 0, width: bounds.width - headerWidth, height: TimelineSurface.ruler))
        if let range {
            UIColor(Theme.accent).withAlphaComponent(0.28).setFill()
            context.fill(range)
        }
        let step = TimelineRuler.step(for: Double(scale))
        let firstVisible = max(0, (Double((offset.x - (middle - headerWidth)) / scale) / step).rounded(.down) * step)
        var second = firstVisible
        let attrs: [NSAttributedString.Key: Any] = [.font: UIFont.monospacedDigitSystemFont(ofSize: 10, weight: .regular), .foregroundColor: UIColor(Theme.tertiary)]
        context.saveGState()
        context.clip(to: CGRect(x: headerWidth, y: 0, width: bounds.width - headerWidth, height: TimelineSurface.ruler))
        while true {
            let at = CGFloat(second) * scale + middle - offset.x
            if at > bounds.width { break }
            if at >= headerWidth - 40 {
                (TimelineRuler.label(second, step: step) as NSString).draw(at: CGPoint(x: at + 3, y: 6), withAttributes: attrs)
                UIColor(Theme.raised).setFill()
                context.fill(CGRect(x: at, y: 10, width: 1, height: TimelineSurface.ruler - 10))
            }
            second += step
        }
        let marks = doc.markers.compactMap { marker in marker["at"].int.map { (at: $0, name: marker["name"].string ?? "") } }.sorted { $0.at < $1.at }
        for (index, marker) in marks.enumerated() {
            let mx = x(marker.at)
            guard mx >= headerWidth - 8, mx <= bounds.width + 8 else { continue }
            UIColor(Theme.warning).setFill()
            UIBezierPath(ovalIn: CGRect(x: mx - 4, y: TimelineSurface.ruler - 10, width: 8, height: 8)).fill()
            // A name stops at the next marker instead of running into it.
            let space = min(index + 1 < marks.count ? x(marks[index + 1].at) - mx - 12 : 150, 150)
            if !marker.name.isEmpty, space > 14 {
                let mAttrs: [NSAttributedString.Key: Any] = [.font: UIFont.systemFont(ofSize: 8.5, weight: .semibold), .foregroundColor: UIColor(Theme.warning)]
                (marker.name as NSString).draw(with: CGRect(x: mx + 6, y: TimelineSurface.ruler - 12, width: space, height: 12),
                                               options: [.usesLineFragmentOrigin, .truncatesLastVisibleLine], attributes: mAttrs, context: nil)
            }
        }
        context.restoreGState()
    }

    private func drawHeaders(_ context: CGContext) {
        UIColor(Theme.page).setFill()
        context.fill(CGRect(x: 0, y: 0, width: headerWidth, height: bounds.height))

        // Corner expand/collapse button
        let corner = CGRect(x: 0, y: 0, width: headerWidth, height: TimelineSurface.ruler)
        UIColor(Theme.surface).setFill()
        context.fill(corner)
        let toggleIcon = headersExpanded ? "chevron.left" : "chevron.right"
        if let img = UIImage(systemName: toggleIcon, withConfiguration: UIImage.SymbolConfiguration(pointSize: 11, weight: .semibold)) {
            let tinted = img.withTintColor(UIColor(Theme.secondary), renderingMode: .alwaysOriginal)
            tinted.draw(at: CGPoint(x: headerWidth - 18, y: 6))
        }
        if headersExpanded {
            let attrs: [NSAttributedString.Key: Any] = [.font: UIFont.systemFont(ofSize: 10, weight: .semibold), .foregroundColor: UIColor(Theme.secondary)]
            ("TRACKS" as NSString).draw(at: CGPoint(x: 8, y: 7), withAttributes: attrs)
        }

        let primaryTrackId = leadItem.flatMap { doc.track(of: $0)?.id }
        for (index, track) in doc.tracks.enumerated() {
            let top = (rowTops.indices.contains(index) ? CGFloat(rowTops[index]) : TimelineSurface.ruler + CGFloat(index) * rowHeight) - offset.y
            let box = CGRect(x: 0, y: top, width: headerWidth - 1, height: rowHeight - 3)
            guard box.maxY > TimelineSurface.ruler, box.minY < bounds.height else { continue }
            UIColor(Theme.surface).setFill()
            context.fill(box)

            // Primary track indicator bar
            if track.id == primaryTrackId {
                UIColor(Theme.accent).setFill()
                context.fill(CGRect(x: 0, y: box.minY, width: 3, height: box.height))
            }

            let nameAttrs: [NSAttributedString.Key: Any] = [
                .font: UIFont.systemFont(ofSize: headersExpanded ? 11 : 9, weight: .semibold),
                .foregroundColor: UIColor(track.visible ? Theme.text : Theme.tertiary),
            ]
            if headersExpanded {
                symbol(track.symbol, size: 9, color: UIColor(Theme.secondary), at: CGPoint(x: 8, y: box.minY + 4))
                (track.name as NSString).draw(with: CGRect(x: 25, y: box.minY + 3, width: headerWidth - 35, height: 15),
                                              options: [.usesLineFragmentOrigin, .truncatesLastVisibleLine], attributes: nameAttrs, context: nil)
                let btns: [(String, Bool, UIColor)] = [
                    ("S", track.solo, UIColor(Theme.warning)),
                    ("L", track.locked, UIColor(Theme.error)),
                    ("M", track.muted, UIColor(Theme.accent)),
                    ("V", !track.visible, UIColor(Theme.secondary)),
                    (track.items.contains { !$0.keyframeLanes.isEmpty } ? "◆" : "⋯", expandedKeyTracks.contains(track.id), UIColor(Theme.accent)),
                ]
                for (i, (glyph, on, color)) in btns.enumerated() {
                    let b = CGRect(x: 6 + CGFloat(i) * 25, y: box.maxY - 21, width: 22, height: 18)
                    (on ? color : UIColor(Theme.raised)).setFill()
                    UIBezierPath(roundedRect: b, cornerRadius: 4).fill()
                    let gAttrs: [NSAttributedString.Key: Any] = [.font: UIFont.systemFont(ofSize: 9.5, weight: .bold), .foregroundColor: on ? UIColor.black : UIColor(Theme.text)]
                    let sz = (glyph as NSString).size(withAttributes: gAttrs)
                    (glyph as NSString).draw(at: CGPoint(x: b.midX - sz.width / 2, y: b.midY - sz.height / 2), withAttributes: gAttrs)
                }
            } else {
                symbol(track.symbol, size: 11, color: UIColor(track.visible ? Theme.text : Theme.tertiary), at: CGPoint(x: 6, y: box.minY + 4))
                ("\(index + 1)" as NSString).draw(at: CGPoint(x: 27, y: box.minY + 5), withAttributes: nameAttrs)
                // State dots in slim header
                var dx: CGFloat = 6
                let dy = box.maxY - 10
                if track.solo { UIColor(Theme.warning).setFill(); context.fillEllipse(in: CGRect(x: dx, y: dy, width: 5, height: 5)); dx += 7 }
                if track.locked { UIColor(Theme.error).setFill(); context.fillEllipse(in: CGRect(x: dx, y: dy, width: 5, height: 5)); dx += 7 }
                if track.muted { UIColor(Theme.accent).setFill(); context.fillEllipse(in: CGRect(x: dx, y: dy, width: 5, height: 5)); dx += 7 }
                if !track.visible { UIColor(Theme.tertiary).setFill(); context.fillEllipse(in: CGRect(x: dx, y: dy, width: 5, height: 5)) }
            }
        }

        // Keyframe lane labels
        for lane in keyLanes {
            let y = lane.top - offset.y
            guard y + lane.height > TimelineSurface.ruler, y < bounds.height else { continue }
            let box = CGRect(x: 0, y: y, width: headerWidth - 1, height: lane.height - 2)
            UIColor(Theme.raised).withAlphaComponent(0.6).setFill()
            context.fill(box)
            let arrows = headersExpanded ? 2 * TimelineSurface.laneArrow : 0
            // The clip first, because two clips of a track can have the same lane. On one line the property would be cut off.
            let lines = [(doc.item(lane.itemId)?.title ?? "", Theme.tertiary), (keyLabels[lane.property] ?? lane.property, Theme.text)]
            for (index, (text, color)) in lines.enumerated() {
                let attrs: [NSAttributedString.Key: Any] = [.font: UIFont.systemFont(ofSize: 8.5, weight: .medium), .foregroundColor: UIColor(color)]
                (text as NSString).draw(with: CGRect(x: 8, y: box.minY + CGFloat(index) * 10, width: headerWidth - 12 - arrows, height: 11),
                                        options: [.usesLineFragmentOrigin, .truncatesLastVisibleLine], attributes: attrs, context: nil)
            }
            if headersExpanded {
                for (index, name) in ["chevron.left", "chevron.right"].enumerated() {
                    let middle = headerWidth - arrows + (CGFloat(index) + 0.5) * TimelineSurface.laneArrow
                    symbol(name, size: 11, color: UIColor(Theme.text), at: CGPoint(x: middle - 4, y: box.midY - 7))
                }
            }
        }

        // Right divider of sticky header column
        UIColor(Theme.raised).setFill()
        context.fill(CGRect(x: headerWidth - 1, y: 0, width: 1, height: bounds.height))
    }
}
