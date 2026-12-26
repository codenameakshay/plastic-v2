import SwiftUI

/// Context actions for the selected keyframe, gap or clips, shown in the tool strip under the timeline.
struct SelectionTools: View {
    let editor: Editor
    @Binding var panel: Panel?
    private var store: TimelineStore { editor.timeline }
    private var readOnly: Bool { editor.macWindow.readOnly }

    var body: some View {
        if let key = store.key(in: editor.doc) {
            ToolButton("Key left", "arrow.left") { store.nudgeKey(editor, by: -1) }.disabled(readOnly)
            ToolButton("Key right", "arrow.right") { store.nudgeKey(editor, by: 1) }.disabled(readOnly)
            ToolButton("Prev key", "backward.end") { store.stepKey(editor, item: key.itemId, property: key.property, next: false) }
            ToolButton("Next key", "forward.end") { store.stepKey(editor, item: key.itemId, property: key.property, next: true) }
            ToolButton("Keyframe", "diamond") { store.activeSheet = .keyframe(key) }
            ToolButton("Delete key", "trash") { store.deleteKey(editor) }.disabled(readOnly)
        } else if editor.selection.isEmpty, let gap = store.gap(in: editor.doc) {
            ToolButton("Delete gap", "trash") { store.close(gap, editor) }.disabled(readOnly)
        }
        if !editor.selection.isEmpty {
            // The panels come after the clip's own tools, out of view. This brings them back.
            ToolButton("Back", "chevron.backward") { editor.selection = [] }.accessibilityLabel("Clear the selection")
        }
        // With nothing selected the Mac splits the clip under the playhead.
        ToolButton("Split", "square.split.2x1") { store.split(editor) }
            .disabled(readOnly || editor.primary.map(isOutside) ?? false)
        if !editor.selection.isEmpty { ToolButton("Delete", "trash") { store.delete(editor) }.disabled(readOnly) }
        if editor.primary?.kind == .caption {
            ToolButton("Text", "character.cursor.ibeam") {
                store.adjustTab = "captions"
                panel = .captions
            }
        }
        if let item = editor.primary, item.kind == .text {
            ToolButton("Text", "character.cursor.ibeam") { store.wantedText = item.id }.disabled(readOnly)
        }
        // With nothing selected it shows the whole project.
        ToolButton(Panel.inspector.title, Panel.inspector.symbol) { panel = .inspector }
        if let item = editor.primary, item.kind == .video || item.kind == .audio {
            ToolButton("Speed", "speedometer") { store.activeSheet = .speed(item.id) }.disabled(readOnly)
            ToolButton("Volume", "speaker.wave.2") { store.activeSheet = .audio(item.id) }.disabled(readOnly || !item.hasAudio)
        }
        if let item = editor.primary {
            ToolButton("Trim In", "arrow.right.to.line") { store.trimToPlayhead(editor, start: true) }
                .disabled(readOnly || isOutside(item))
            ToolButton("Trim Out", "arrow.left.to.line") { store.trimToPlayhead(editor, start: false) }
                .disabled(readOnly || isOutside(item))
        }
        if let lead = editor.lead, !editor.selection.isEmpty {
            if editor.selection.count == 1, store.macClosesGaps, Magnet.canLift(lead, in: editor.doc) {
                ToolButton("Overlay", "square.stack") { store.lift(editor, item: lead) }.disabled(readOnly)
            }
            ToolButton("More", "ellipsis.circle") { store.activeSheet = .clipActions(lead) }
            ToolButton("Copy", "doc.on.doc") { store.copySelection(editor) }
            ToolButton("Duplicate", "plus.square.on.square") { store.duplicateSelection(editor) }.disabled(readOnly)
            let sounds = store.soundClips(editor)
            if !sounds.isEmpty {
                let mutes = sounds.contains { !$0.isMuted }
                ToolButton(mutes ? "Mute" : "Unmute", mutes ? "speaker.slash" : "speaker.wave.2") { store.mute(editor) }.disabled(readOnly)
            }
            // With "Close gaps" on, Delete does that.
            if !store.canCloseGaps { ToolButton("Close up", "trash.slash") { store.rippleDelete(editor) }.disabled(readOnly) }
        }
    }

    private func isOutside(_ item: Item) -> Bool { editor.playhead <= item.start || editor.playhead >= item.end }
}
