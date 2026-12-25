import SwiftUI

struct PresetStrip: View {
    let editor: Editor
    @Bindable var model: CaptionsModel
    let caption: CaptionRow

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack {
                Text("Preset")
                    .font(.subheadline.weight(.semibold))
                Spacer()
                Picker("Scope", selection: $model.applyToAll) {
                    Text("This one").tag(false)
                    Text("All captions").tag(true)
                }
                .pickerStyle(.segmented)
                .frame(maxWidth: 190)
                .accessibilityIdentifier("captions.preset.scope")
            }

            HStack(spacing: 8) {
                Button {
                    model.stepPreset(editor, itemID: caption.id, delta: -1)
                } label: {
                    Image(systemName: "chevron.left")
                        .frame(width: 44, height: 44)
                }
                .buttonStyle(.bordered)
                .accessibilityLabel("Previous preset")
                .accessibilityIdentifier("captions.preset.prev")

                Text(model.presets.first(where: { $0.id == caption.preset })?.label ?? caption.preset)
                    .font(.subheadline.weight(.medium))
                    .frame(maxWidth: .infinity)
                    .lineLimit(1)

                Button {
                    model.stepPreset(editor, itemID: caption.id, delta: 1)
                } label: {
                    Image(systemName: "chevron.right")
                        .frame(width: 44, height: 44)
                }
                .buttonStyle(.bordered)
                .accessibilityLabel("Next preset")
                .accessibilityIdentifier("captions.preset.next")
            }
            .disabled(caption.locked)

            if let receipt = model.shownReceipt(editor, for: caption) {
                HStack(spacing: 10) {
                    Text(receipt.count == 1 ? "Applied to this caption" : "Applied to \(receipt.count) captions")
                        .font(.caption.weight(.medium))
                        .foregroundStyle(Theme.secondary)
                    Spacer()
                    Button("Undo") { model.undoPreset(editor, receipt) }
                        .frame(minHeight: 44)
                        .accessibilityIdentifier("captions.preset.undo")
                    if receipt.count > 1 {
                        Button("Only this one") { model.keepPresetOnlyThis(editor, receipt) }
                            .frame(minHeight: 44)
                            .accessibilityIdentifier("captions.preset.only_this")
                    }
                }
                .font(.caption.weight(.semibold))
                .padding(.horizontal, 12)
                .background(Theme.raised, in: .rect(cornerRadius: 10))
            }

            ScrollView(.horizontal, showsIndicators: false) {
                LazyHStack(spacing: 10) {
                    ForEach(model.presets) { preset in
                        presetCard(preset)
                    }
                }
                .padding(.vertical, 2)
            }
        }
        .padding(14)
        .background(Theme.surface, in: .rect(cornerRadius: 12))
    }

    private func presetCard(_ preset: CaptionPresetInfo) -> some View {
        let selected = caption.preset == preset.id
        return Button {
            model.applyPreset(editor, preset: preset, itemID: caption.id)
        } label: {
            VStack(spacing: 6) {
                ZStack {
                    RoundedRectangle(cornerRadius: 8)
                        .fill(Theme.raised)
                    if let image = model.presetImages[preset.id] {
                        Image(uiImage: image)
                            .resizable()
                            .scaledToFill()
                    } else {
                        Text("Aa")
                            .font(.headline.weight(.bold))
                            .foregroundStyle(Theme.secondary)
                    }
                }
                .frame(width: 128, height: 52)
                .clipShape(.rect(cornerRadius: 8))
                .overlay(alignment: .topTrailing) {
                    if preset.isSubject {
                        Image(systemName: "person.fill")
                            .font(.caption2)
                            .padding(4)
                            .background(.black.opacity(0.6), in: .circle)
                            .padding(4)
                            .accessibilityLabel("Behind subject preset")
                    }
                }
                .overlay {
                    RoundedRectangle(cornerRadius: 8)
                        .strokeBorder(selected ? Theme.accent : .clear, lineWidth: 2)
                }

                Text(preset.label)
                    .font(.caption2.weight(selected ? .semibold : .regular))
                    .foregroundStyle(selected ? Theme.text : Theme.secondary)
                    .lineLimit(1)
                    .frame(width: 128)
            }
        }
        .buttonStyle(.plain)
        .disabled(caption.locked)
        .onAppear { model.loadPresetImage(preset, link: editor.link) }
        .accessibilityLabel("\(preset.label)\(preset.isSubject ? ", behind subject" : "")")
        .accessibilityIdentifier("captions.preset.\(preset.id)")
    }
}
