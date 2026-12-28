import SwiftUI

/// The Mac app's colours, so a clip is the same colour on both screens.
enum Theme {
    static let page = Color(hex: 0x141414)
    static let surface = Color(hex: 0x202020)
    static let raised = Color(hex: 0x2e2e2e)
    static let track = Color(hex: 0x1d1d1d)
    static let text = Color(hex: 0xf5f5f5)
    static let secondary = Color(hex: 0xc2c2c2)
    static let tertiary = Color(hex: 0xababab)
    static let accent = Color(hex: 0x85b2f9)
    static let ink = Color(hex: 0x101821)
    static let error = Color(hex: 0xe37878)
    static let warning = Color(hex: 0xfbbd23)
    static let waveform = Color(hex: 0x3cdda7)

    static func clip(_ kind: Item.Kind) -> UIColor {
        switch kind {
        case .video: UIColor(hex: 0x2680d9)
        case .audio: UIColor(hex: 0x1c7054)
        case .image: UIColor(hex: 0xa347d1)
        case .text: UIColor(hex: 0x834052)
        case .caption: UIColor(hex: 0x5d4db3)
        case .code: UIColor(hex: 0xb5405f)
        case .adjustment, .shader: UIColor(hex: 0xaa5909)
        case .zoom: UIColor(hex: 0x2258c3)
        case .other: UIColor(hex: 0x404040)
        }
    }

    static func symbol(_ kind: Item.Kind) -> String {
        switch kind {
        case .video: "film"
        case .audio: "waveform"
        case .image: "photo"
        case .text: "textformat"
        case .caption: "captions.bubble"
        case .code: "sparkles"
        case .adjustment: "camera.filters"
        case .shader: "wand.and.stars"
        case .zoom: "plus.magnifyingglass"
        case .other: "square"
        }
    }
}

extension UIColor {
    convenience init(hex: UInt32) {
        self.init(red: CGFloat(hex >> 16 & 255) / 255, green: CGFloat(hex >> 8 & 255) / 255, blue: CGFloat(hex & 255) / 255, alpha: 1)
    }
}

extension Color {
    init(hex: UInt32) { self.init(uiColor: UIColor(hex: hex)) }
}

/// `00:01:02:15`, as the Mac shows it and as Go to timecode reads it.
func timecode(_ frame: Int64, fps: Int64) -> String {
    let fps = max(fps, 1), clamped = max(0, frame), seconds = clamped / fps
    return String(format: "%02d:%02d:%02d:%02d", seconds / 3600, seconds / 60 % 60, seconds % 60, clamped % fps)
}

/// The filled button. Its label is dark, because white on the light accent is hard to read.
struct ProminentButtonStyle: PrimitiveButtonStyle {
    @Environment(\.isEnabled) private var enabled

    func makeBody(configuration: Configuration) -> some View {
        if enabled { Button(configuration).buttonStyle(.borderedProminent).foregroundStyle(Theme.ink) }
        else { OffButton(configuration: configuration) }
    }
}

extension PrimitiveButtonStyle where Self == ProminentButtonStyle {
    static var prominent: ProminentButtonStyle { .init() }
}

/// The other button.
struct QuietButtonStyle: PrimitiveButtonStyle {
    @Environment(\.isEnabled) private var enabled

    func makeBody(configuration: Configuration) -> some View {
        if enabled { Button(configuration).buttonStyle(.bordered) } else { OffButton(configuration: configuration) }
    }
}

extension PrimitiveButtonStyle where Self == QuietButtonStyle {
    static var quiet: QuietButtonStyle { .init() }
}

/// A button that looks like its label. Unlike `.plain`, the empty space between a name and its value can be tapped too.
struct TapButtonStyle: ButtonStyle {
    @Environment(\.isEnabled) private var enabled

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .contentShape(.rect)
            .opacity(!enabled ? 0.4 : configuration.isPressed ? 0.6 : 1)
    }
}

extension ButtonStyle where Self == TapButtonStyle {
    static var tap: TapButtonStyle { .init() }
}

/// A button that is off. iOS fills it with black on the darkest background, which looks like a hole.
private struct OffButton: View {
    let configuration: PrimitiveButtonStyleConfiguration

    var body: some View {
        Button(configuration)
            .buttonStyle(.plain)
            .padding(.horizontal, 12)
            .padding(.vertical, 7)
            .foregroundStyle(Theme.tertiary.opacity(0.7))
            .background(Theme.raised.opacity(0.6), in: .capsule)
    }
}

/// A field to type in, in the colours of the app. The one of iOS is black in the dark.
struct FieldStyle: TextFieldStyle {
    func _body(configuration: TextField<Self._Label>) -> some View {
        configuration
            .padding(.horizontal, 10)
            .padding(.vertical, 8)
            .background(Theme.raised, in: .rect(cornerRadius: 8))
    }
}

extension TextFieldStyle where Self == FieldStyle {
    static var field: FieldStyle { .init() }
}
