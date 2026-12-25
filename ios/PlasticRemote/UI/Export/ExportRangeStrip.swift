import SwiftUI

/// The timeline as a strip of pictures with the export range on it.
struct ExportRangeStrip: View {
    let store: ExportStore
    let duration: Int64
    /// The rate of the output, so the edges land on frames that the file will have.
    let fps: Int64
    /// The longest range in frames, for a GIF.
    var longest: Int64?
    let range: Range<Int64>
    let change: (Range<Int64>) -> Void
    let commit: () -> Void

    @State private var drag: RangeDrag?
    /// What the strip shows, in frames. Nil is all of it.
    @State private var view: Range<Int64>?
    @State private var tiles: [ExportStripTile?] = []

    private static let height = 52.0
    private static let reach = 22.0

    private var step: Int64 { max(1, Flicks.perSecond / max(fps, 1)) }
    private var total: Int64 {
        guard duration > 0 else { return 1 }
        return max(1, duration / step + (duration % step > 0 ? 1 : 0))
    }
    private var shown: Range<Int64> {
        guard let view, view.upperBound <= total else { return 0..<total }
        return view
    }

    var body: some View {
        VStack(spacing: 6) {
            GeometryReader { proxy in strip(width: max(Double(proxy.size.width), 1)) }
                .frame(height: Self.height)
                .accessibilityElement(children: .ignore)
                .accessibilityLabel("Export range")
                .accessibilityValue("\(label(range.lowerBound)) to \(label(range.upperBound))")
                .accessibilityIdentifier("export.range.strip")
            HStack {
                Button("Zoom to range") { view = RangeDrag.zoomed(range, total: total) }
                    .accessibilityIdentifier("export.range.zoom")
                Spacer()
                if view != nil {
                    Button("Show full strip") { view = nil }
                        .accessibilityIdentifier("export.range.overview")
                }
            }
            .font(.caption)
            .buttonStyle(.borderless)
            .frame(minHeight: 44)
        }
        .task(id: [shown.lowerBound, shown.upperBound, duration, fps]) {
            tiles = await store.strip(from: shown.lowerBound * step, to: shown.upperBound * step) ?? tiles
        }
    }

    private func strip(width: Double) -> some View {
        let shown = shown, frames = Double(shown.upperBound - shown.lowerBound)
        func place(_ frame: Int64) -> Double { max(0, min(1, Double(frame - shown.lowerBound) / frames)) * width }
        func frame(_ x: Double) -> Int64 { shown.lowerBound + Int64((max(0, min(1, x / width)) * frames).rounded()) }
        let start = place(range.lowerBound), end = place(range.upperBound)
        let narrow = end - start < Self.reach * 2
        return ZStack(alignment: .topLeading) {
            pictures(width: width, seconds: Flicks.seconds(Int64(frames) * step))
            Color.black.opacity(0.6).frame(width: start)
            Color.black.opacity(0.6).frame(width: max(0, width - end)).offset(x: end)
            RoundedRectangle(cornerRadius: 4).stroke(Theme.accent, lineWidth: 2)
                .frame(width: max(2, end - start)).offset(x: start)
            handle(narrow).offset(x: min(max(0, start), width - 14))
            handle(narrow).offset(x: min(max(0, end - 14), width - 14), y: narrow ? Self.height / 2 : 0)
        }
        .frame(width: width, height: Self.height)
        .background(Theme.surface)
        .clipShape(.rect(cornerRadius: 8))
        .contentShape(.rect)
        .gesture(
            DragGesture(minimumDistance: 6)
                .onChanged { value in
                    let held = drag ?? take(value.startLocation, start: start, end: end, anchor: frame(Double(value.startLocation.x)))
                    drag = held
                    change(held.moved(to: frame(Double(value.location.x)), total: total, longest: longest))
                }
                .onEnded { _ in
                    drag = nil
                    commit()
                }
        )
        .simultaneousGesture(
            SpatialTapGesture().onEnded { tap in
                let at = Double(tap.location.x)
                guard longest != nil, at < start || at > end else { return }
                change(RangeDrag.centred(range, on: frame(at), total: total))
                commit()
            }
        )
    }

    private func take(_ point: CGPoint, start: Double, end: Double, anchor: Int64) -> RangeDrag {
        var grip = RangeDrag.grip(at: Double(point.x), upper: Double(point.y) < Self.height / 2, start: start, end: end, reach: Self.reach)
        // The whole timeline has nowhere to move to, so a drag inside it draws.
        if grip == .inside, longest == nil, range == 0..<total { grip = .outside }
        return RangeDrag(grip: grip, range: range, anchor: anchor)
    }

    private func pictures(width: Double, seconds: Double) -> some View {
        let art = store.editor.art
        _ = art.revision
        return HStack(spacing: 0) {
            ForEach(Array(tiles.enumerated()), id: \.offset) { _, tile in
                ZStack {
                    Theme.raised
                    if let tile, let image = picture(tile, from: art, step: ClipArt.step(secondsPerTile: seconds / Double(max(tiles.count, 1)))) {
                        Image(uiImage: image).resizable().scaledToFill()
                    }
                }
                .frame(width: width / Double(max(tiles.count, 1)), height: Self.height)
                .clipped()
            }
        }
    }

    private func picture(_ tile: ExportStripTile, from art: ClipArt, step: Double) -> UIImage? {
        let length = Flicks.seconds(store.editor.doc.media[tile.media]?["duration"].int ?? 0)
        return art.tile(tile.media, at: tile.seconds ?? 0, step: step, length: tile.seconds == nil ? 0 : length)
    }

    private func handle(_ narrow: Bool) -> some View {
        ZStack {
            RoundedRectangle(cornerRadius: 4).fill(Theme.accent)
            Capsule().fill(Theme.ink).frame(width: 2, height: 14)
        }
        .frame(width: 14, height: narrow ? Self.height / 2 : Self.height)
    }

    private func label(_ frame: Int64) -> String { exportTime(frame * step) }
}

/// `1:05.25`, in a form that the Mac also reads.
func exportTime(_ flicks: Int64) -> String {
    let secs = Flicks.seconds(flicks)
    guard secs.isFinite else { return "0:00.00" }
    let hundredths = Int(min(max(0, secs) * 100, Double(Int.max / 2)).rounded())
    let tail = String(format: "%02d.%02d", hundredths / 100 % 60, hundredths % 100), minutes = hundredths / 6000
    return minutes >= 60 ? String(format: "%d:%02d:", minutes / 60, minutes % 60) + tail : "\(minutes):" + tail
}
