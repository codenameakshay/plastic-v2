import SwiftUI

/// Stereo level meters. The lines are the Mac's scale and its warning levels, the bright mark is the held peak. A tap clears the clip lights.
struct StereoMetersView: View {
    let player: Player

    var body: some View {
        if let scale = player.meterScale {
            HStack(spacing: 3) {
                bar(player.meters.left, scale)
                bar(player.meters.right, scale)
            }
            .frame(width: 20, height: 40)
            .frame(width: 30, height: 44)
            .contentShape(.rect)
            .onTapGesture { player.clearClipLights() }
            .accessibilityElement(children: .ignore)
            .accessibilityLabel("Audio levels")
            .accessibilityValue("Left \(words(player.meters.left, scale)), right \(words(player.meters.right, scale))")
            .accessibilityAddTraits(.isButton)
            .accessibilityHint("Clears the clip lights")
            .accessibilityIdentifier("viewer.meters")
        }
    }

    private func words(_ channel: Meters.Channel, _ scale: Meters.Scale) -> String {
        let level = (channel.level.isFinite && channel.level > scale.floor)
            ? "\(Int(min(max(channel.level.rounded(), -1000), 1000))) decibels" : "silent"
        return channel.clipped ? level + ", clipped" : level
    }

    private func color(_ level: Double, _ scale: Meters.Scale) -> Color {
        level > scale.hot ? Theme.error : level > scale.warn ? Theme.warning : Theme.waveform
    }

    private func bar(_ channel: Meters.Channel, _ scale: Meters.Scale) -> some View {
        VStack(spacing: 2) {
            RoundedRectangle(cornerRadius: 1).fill(channel.clipped ? Theme.error : Theme.raised).frame(height: 4)
            SwiftUI.Canvas { context, size in
                func y(_ level: Double) -> CGFloat { size.height * (1 - scale.part(level)) }
                func fill(from top: Double, to bottom: Double, _ color: Color) {
                    context.fill(Path(CGRect(x: 0, y: y(top), width: size.width, height: max(0, y(bottom) - y(top)))), with: .color(color))
                }
                fill(from: 0, to: scale.floor, Theme.raised)
                // Each zone keeps its own colour, as on the Mac.
                fill(from: min(channel.level, scale.warn), to: scale.floor, Theme.waveform)
                if channel.level > scale.warn { fill(from: min(channel.level, scale.hot), to: scale.warn, Theme.warning) }
                if channel.level > scale.hot { fill(from: channel.level, to: scale.hot, Theme.error) }
                for level in scale.ticks + [scale.warn, scale.hot] {
                    context.fill(Path(CGRect(x: 0, y: y(level), width: size.width, height: 0.5)), with: .color(Theme.page))
                }
                if channel.peak > scale.floor {
                    context.fill(Path(CGRect(x: 0, y: min(y(channel.peak), size.height - 1.5), width: size.width, height: 1.5)), with: .color(color(channel.peak, scale)))
                }
            }
        }
    }
}
