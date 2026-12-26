import SwiftUI

/// Overview mini-map above the timeline: shows the full edit, visible span, In/Out range and playhead.
struct TimelineOverview: View {
    let editor: Editor
    let store: TimelineStore
    let viewport: TimelineViewport
    @State private var resumes = false

    var body: some View {
        GeometryReader { geo in
            let width = max(geo.size.width, 1)
            let total = max(editor.doc.end, editor.doc.canvas.frame)
            let xOf: (Int64) -> CGFloat = { time in
                CGFloat(min(max(Double(time) / Double(total), 0), 1)) * width
            }
            ZStack(alignment: .leading) {
                RoundedRectangle(cornerRadius: 3).fill(Theme.surface)
                // In/Out range tint
                if let range = editor.player.range {
                    let fps = max(editor.doc.canvas.fps, 1)
                    let start = Flicks.from(seconds: Double(range.lowerBound) / Double(fps))
                    let end = Flicks.from(seconds: Double(range.upperBound) / Double(fps))
                    let lo = xOf(start), hi = xOf(end)
                    Rectangle().fill(Theme.accent.opacity(0.28))
                        .frame(width: max(2, hi - lo))
                        .offset(x: lo)
                }
                // Visible window
                let lo = xOf(viewport.visibleStart), hi = xOf(viewport.visibleEnd)
                RoundedRectangle(cornerRadius: 3)
                    .strokeBorder(Theme.secondary.opacity(0.7), lineWidth: 1)
                    .background(RoundedRectangle(cornerRadius: 3).fill(Color.white.opacity(0.08)))
                    .frame(width: max(12, hi - lo))
                    .offset(x: min(lo, width - 12))
                // Playhead tick
                Rectangle().fill(Color.white).frame(width: 2)
                    .offset(x: max(0, min(xOf(editor.playhead) - 1, width - 2)))
            }
            .contentShape(.rect)
            .gesture(
                DragGesture(minimumDistance: 0).onChanged { value in
                    let fraction = max(0, min(value.location.x / width, 1))
                    let target = Int64((Double(fraction) * Double(max(editor.doc.frames - 1, 0))).rounded())
                    if editor.player.isPlaying { resumes = true }
                    editor.player.seek(target)
                }
                .onEnded { _ in
                    if resumes, !editor.player.isPlaying { editor.player.play() }
                    resumes = false
                }
            )
        }
        .frame(height: 16)
        .accessibilityLabel("Timeline overview")
        .accessibilityIdentifier("timeline.overview")
    }
}

/// Compact thumb toolbar sitting directly above the timeline lanes.
struct TimelineBar: View {
    let editor: Editor
    let store: TimelineStore
    let viewport: TimelineViewport
    var wide = false
    @State private var startHeight: CGFloat?
    private var player: Player { editor.player }

    private func mark(_ change: () -> Void) {
        change()
        UIImpactFeedbackGenerator(style: .light).impactOccurred()
    }

    var body: some View {
        HStack(spacing: 0) {
            // Undo and redo stay in place, next to the thumb.
            iconButton("Undo", "arrow.uturn.backward", "timeline.undo") { editor.undo() }
                .disabled(!editor.canUndo || editor.macWindow.readOnly)
                .padding(.leading, 6)
            iconButton("Redo", "arrow.uturn.forward", "timeline.redo") { editor.redo() }
                .disabled(!editor.canRedo || editor.macWindow.readOnly)
            if !wide { handle }
            tools
        }
        .modifier(DenseBar())
        .background(Theme.page)
    }

    /// Drag it to share the screen between the picture and the timeline. Tap it to put the timeline away.
    private var handle: some View {
        Image(systemName: store.lanesHidden ? "chevron.up" : "line.3.horizontal")
            .font(.system(size: 13, weight: .medium))
            .foregroundStyle(Theme.secondary)
            .frame(width: 40, height: 44)
            .contentShape(.rect)
            .onTapGesture { toggleLanes() }
            .gesture(
                DragGesture(minimumDistance: 6, coordinateSpace: .global)
                    .onChanged { value in resize(from: startHeight ?? shownHeight, by: -value.translation.height) }
                    .onEnded { _ in startHeight = nil }
            )
            .accessibilityElement()
            .accessibilityLabel("Timeline height")
            .accessibilityValue(store.lanesHidden ? "Hidden" : "Shown")
            .accessibilityHint("Double tap to show or hide the timeline. Swipe up or down to resize it.")
            .accessibilityAddTraits(.isButton)
            .accessibilityAction { toggleLanes() }
            .accessibilityAdjustableAction { direction in
                resize(from: shownHeight, by: direction == .increment ? 40 : -40)
                startHeight = nil
            }
            .accessibilityIdentifier("timeline.resize")
    }

    private var shownHeight: CGFloat { store.lanesHidden ? 0 : store.lanesFrame.height }

    private func toggleLanes() {
        withAnimation(.easeOut(duration: 0.2)) { store.lanesHidden.toggle() }
        UISelectionFeedbackGenerator().selectionChanged()
    }

    private func resize(from start: CGFloat, by change: CGFloat) {
        startHeight = start
        let height = start + change
        // Less than a track and a half is of no use, so there the timeline goes away.
        store.lanesHidden = height < 60
        // The bottom of the lanes stays in place. About 400 points above them keep a small picture and its controls.
        if !store.lanesHidden { store.lanesHeight = min(height, max(120, store.lanesFrame.maxY - 400)) }
    }

    private var tools: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 2) {
                if store.looking {
                    chip("Playhead", systemImage: "scope", active: true, id: "timeline.follow") { store.followPlayhead() }
                }
                // Tool mode picker
                Menu {
                    ForEach(TimelineTool.allCases) { tool in
                        Button {
                            store.tool = tool
                            UISelectionFeedbackGenerator().selectionChanged()
                        } label: {
                            Label(tool.title, systemImage: tool.symbol)
                        }
                    }
                } label: {
                    HStack(spacing: 4) {
                        Image(systemName: store.tool.symbol).font(.system(size: 13, weight: .semibold))
                        Text(store.tool.title).font(.caption.weight(.semibold))
                    }
                    .padding(.horizontal, 10)
                    .frame(minHeight: 32)
                    .background(store.tool == .select ? Theme.surface : Theme.accent, in: .capsule)
                    .foregroundStyle(store.tool == .select ? Theme.text : Theme.ink)
                    .frame(minHeight: 44)
                    .contentShape(.rect)
                }
                .accessibilityLabel("Timeline tool: \(store.tool.title)")
                .accessibilityIdentifier("timeline.tool")

                chip("Multi", systemImage: "checkmark.circle", active: store.multiSelect, id: "timeline.multiselect") {
                    store.multiSelect.toggle()
                    UISelectionFeedbackGenerator().selectionChanged()
                }

                chip("Snap", systemImage: "arrow.right.and.line.vertical.and.arrow.left", active: store.snapping, id: "timeline.snap") {
                    store.snapping.toggle()
                    UISelectionFeedbackGenerator().selectionChanged()
                }

                if !store.loadedMeta || store.macClosesGaps {
                    chip("Close gaps", systemImage: "link", active: store.closesGaps, id: "timeline.close_gaps") {
                        store.closesGaps.toggle()
                        UISelectionFeedbackGenerator().selectionChanged()
                    }
                }

                chip("In", systemImage: "arrow.right.to.line", active: player.markIn != nil, id: "timeline.mark_in") { mark { player.setMarkIn() } }
                chip("Out", systemImage: "arrow.left.to.line", active: player.markOut != nil, id: "timeline.mark_out") { mark { player.setMarkOut() } }
                if player.range != nil {
                    iconButton("Play from In to Out", "play.rectangle", "timeline.play_range") { player.playRange() }
                    iconButton("Clear In and Out", "xmark", "timeline.clear_range") { mark { player.clearMarks() } }
                }
                chip("Loop", systemImage: "repeat", active: player.loops, id: "timeline.loop") {
                    player.loops.toggle()
                    UISelectionFeedbackGenerator().selectionChanged()
                }
                Menu {
                    ForEach(store.previewRates, id: \.self) { rate in
                        Button(String(format: "%g×", rate)) { player.rate = rate }
                    }
                } label: {
                    Text(String(format: "%g×", player.rate))
                        .font(.caption.weight(.semibold).monospacedDigit())
                        .padding(.horizontal, 10)
                        .frame(minHeight: 32)
                        .background(player.rate == 1 ? Theme.surface : Theme.accent, in: .capsule)
                        .foregroundStyle(player.rate == 1 ? Theme.text : Theme.ink)
                        .frame(minHeight: 44)
                        .contentShape(.rect)
                }
                .accessibilityLabel("Playback speed")
                .accessibilityIdentifier("timeline.rate")

                iconButton("Back 5 seconds", "gobackward.5", "timeline.back_5s") { player.seek(player.frame - editor.doc.canvas.fps * 5) }
                iconButton("Forward 5 seconds", "goforward.5", "timeline.forward_5s") { player.seek(player.frame + editor.doc.canvas.fps * 5) }
                iconButton("Previous edit", "backward.end.fill", "timeline.prev_edit") { store.navigate(editor, kind: "prev_edit") }
                iconButton("Next edit", "forward.end.fill", "timeline.next_edit") { store.navigate(editor, kind: "next_edit") }
                if !editor.doc.markers.isEmpty {
                    iconButton("Previous marker", "chevron.left", "timeline.prev_marker") { store.navigate(editor, kind: "prev_marker") }
                }
                iconButton("Add marker", "flag.fill", "timeline.marker_add") { store.addMarkerAtPlayhead(editor) }
                    .disabled(editor.macWindow.readOnly)
                if !editor.doc.markers.isEmpty {
                    iconButton("Next marker", "chevron.right", "timeline.next_marker") { store.navigate(editor, kind: "next_marker") }
                }

                iconButton("Transition at cut", "square.2.layers.3d.top.filled", "timeline.transition") { store.activeSheet = .transitions }

                let hasKeys = editor.doc.tracks.contains { $0.items.contains { !$0.keyframeLanes.isEmpty } }
                if hasKeys {
                    chip("Keys", systemImage: "diamond", active: !store.expandedKeyTracks.isEmpty, id: "timeline.lanes_toggle") {
                        store.toggleAllKeyframeLanes(editor.doc)
                    }
                }

                chip(store.isFitted ? "Fitted" : "Fit", systemImage: "arrow.up.left.and.arrow.down.right", active: store.isFitted, id: "timeline.fit") {
                    store.toggleFit()
                }

                if !editor.selection.isEmpty {
                    iconButton("Zoom to selection", "magnifyingglass", "timeline.zoom_selection") {
                        store.zoomToSelection(editor: editor, availableWidth: viewport.width)
                    }
                }

                if store.clipboardCount > 0 {
                    chip("Paste", systemImage: "doc.on.clipboard", active: false, id: "timeline.paste") {
                        store.pasteAtPlayhead(editor)
                    }
                    .disabled(editor.macWindow.readOnly)
                }

            }
            .padding(.horizontal, 6)
        }
    }

    private func chip(_ title: String, systemImage: String, active: Bool, id: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            HStack(spacing: 4) {
                Image(systemName: systemImage).font(.system(size: 12)).accessibilityHidden(true) // A checkmark reads as "selected".
                Text(title).font(.caption.weight(.medium)).lineLimit(1)
            }
            .padding(.horizontal, 9)
            .frame(minHeight: 32)
            .background(active ? Theme.accent : Theme.surface, in: .capsule)
            .foregroundStyle(active ? Theme.ink : Theme.text)
            .frame(minHeight: 44)
            .contentShape(.rect)
        }
        .buttonStyle(.tap)
        .accessibilityAddTraits(active ? .isSelected : [])
        .accessibilityShowsLargeContentViewer { Label(title, systemImage: systemImage) }
        .accessibilityIdentifier(id)
    }

    private func iconButton(_ label: String, _ symbol: String, _ id: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(systemName: symbol)
                .font(.system(size: 13, weight: .medium))
                .frame(width: 34, height: 32)
                .background(Theme.surface, in: .circle)
                .foregroundStyle(Theme.text)
                .frame(width: 40, height: 44)
                .contentShape(.rect)
        }
        .buttonStyle(DimmingButtonStyle())
        .accessibilityLabel(label)
        .accessibilityShowsLargeContentViewer { Label(label, systemImage: symbol) }
        .accessibilityIdentifier(id)
    }
}

/// A plain button that shows when it is pressed or cannot be used.
private struct DimmingButtonStyle: ButtonStyle {
    @Environment(\.isEnabled) private var enabled
    func makeBody(configuration: Configuration) -> some View {
        configuration.label.opacity(!enabled ? 0.35 : configuration.isPressed ? 0.6 : 1)
    }
}
