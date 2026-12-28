import SwiftUI

/// Every panel an editor can open. A feature adds a case here and a view in its own file.
enum Panel: String, Identifiable, CaseIterable {
    case inspector, media, text, captions, audio, effects, layout, timeline, chat, export, commands

    var id: String { rawValue }

    var title: String {
        switch self {
        case .inspector: "Adjust"
        case .media: "Media"
        case .text: "Titles"
        case .captions: "Captions"
        case .audio: "Audio"
        case .effects: "Effects"
        case .layout: "Canvas"
        case .timeline: "Timeline"
        case .chat: "Chat"
        case .export: "Export"
        case .commands: "Commands"
        }
    }

    var symbol: String {
        switch self {
        case .inspector: "slider.horizontal.3"
        case .media: "photo.on.rectangle"
        case .text: "textformat"
        case .captions: "captions.bubble"
        case .audio: "waveform"
        case .effects: "camera.filters"
        case .layout: "crop"
        case .timeline: "timeline.selection"
        case .chat: "bubble.left.and.text.bubble.right"
        case .export: "square.and.arrow.up"
        case .commands: "magnifyingglass"
        }
    }

    /// Panels that change the picture open at half height, so the picture stays in view.
    var detents: Set<PresentationDetent> {
        switch self {
        case .chat, .export, .media, .commands, .captions, .text, .effects, .audio: [.large, .medium]
        default: [.medium, .large, .height(260)]
        }
    }

    /// Beside the picture on a wide screen. The others need the whole screen, or close themselves.
    var fitsBeside: Bool { self != .export && self != .commands }

    /// The height that a panel opens with: the lowest one.
    var opening: PresentationDetent { detents.contains(.height(260)) ? .height(260) : .medium }

    @ViewBuilder func view(_ editor: Editor) -> some View {
        switch self {
        case .inspector: InspectorPanel(editor: editor)
        case .media: MediaPanel(editor: editor)
        case .text: TitlesPanel(editor: editor)
        case .captions: CaptionsPanel(editor: editor)
        case .audio: AudioPanel(editor: editor)
        case .effects: EffectsPanel(editor: editor)
        case .layout: CanvasPanel(editor: editor)
        case .timeline: TimelinePanel(editor: editor)
        case .chat: ChatPanel(editor: editor)
        case .export: ExportPanel(editor: editor)
        case .commands: CommandPanel(editor: editor)
        }
    }
}

/// The row under the timeline. It shows what fits the selection first, then the panels.
struct ToolStrip: View {
    let editor: Editor
    @Binding var panel: Panel?
    var wide = false

    private var toolGroup: String {
        let key = editor.timeline.key(in: editor.doc) != nil
        let gap = editor.selection.isEmpty && editor.timeline.gap(in: editor.doc) != nil
        return "\(editor.selection.isEmpty)|\(String(describing: editor.primary?.kind))|\(key)|\(gap)"
    }

    var body: some View {
        HStack(spacing: 0) {
            ScrollViewReader { scroll in
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 4) {
                        Color.clear.frame(width: 0, height: 0).id("start")
                        SelectionTools(editor: editor, panel: $panel)
                        ForEach([Panel.chat, .media, .text, .captions, .audio, .effects, .layout, .timeline]) { choice in
                            ToolButton(choice.title, choice.symbol) { panel = choice }
                        }
                    }
                    .padding(.horizontal, 12)
                }
                // Other tools start at their beginning without tearing down the scroll view or dropping focus.
                .onChange(of: toolGroup) { _, _ in scroll.scrollTo("start", anchor: .leading) }
            }
            Divider().overlay(Theme.raised).padding(.vertical, 12)
            // Always in reach: every action can be found here by name.
            ToolButton("Find", Panel.commands.symbol) { panel = .commands }
                .accessibilityLabel("Find a command")
        }
        .frame(height: wide ? 52 : 64)
        .modifier(DenseBar())
    }
}

struct ToolButton: View {
    let name: String
    let symbol: String
    let action: () -> Void

    init(_ name: String, _ symbol: String, action: @escaping () -> Void) {
        self.name = name
        self.symbol = symbol
        self.action = action
    }

    var body: some View {
        Button(action: action) {
            VStack(spacing: 5) {
                Image(systemName: symbol).font(.system(size: 19)).frame(height: 22).accessibilityHidden(true)
                Text(name).font(.caption2).lineLimit(1)
            }
            .frame(minWidth: 60, minHeight: 52)
            .contentShape(.rect)
        }
        .buttonStyle(.tap)
        .accessibilityShowsLargeContentViewer { Label(name, systemImage: symbol) }
        .accessibilityIdentifier("tool.\(name.lowercased())")
    }
}

/// A bar with many small controls. As in Apple's own bars, very large text stops growing here, and a long press
/// shows a control in large type instead. Otherwise two of its ten buttons would fill the screen.
struct DenseBar: ViewModifier {
    func body(content: Content) -> some View { content.dynamicTypeSize(...DynamicTypeSize.xLarge) }
}
