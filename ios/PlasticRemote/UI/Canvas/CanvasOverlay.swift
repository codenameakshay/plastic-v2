import SwiftUI
import UIKit

/// What lies over the picture: the selected clip's frame, crop handles, snap lines, the opacity slider and the
/// colour picker. It draws in points on the stage, so handles keep their size when the picture is zoomed.
struct CanvasOverlay: View {
    let editor: Editor
    @Bindable var viewer: ViewerModel
    let picture: PictureFrame

    // Colour picker, as a part of the picture's width and height.
    @State private var eyePoint = CGPoint(x: 0.5, y: 0.5)
    @State private var eye: (hex: String, color: Color)?

    var body: some View {
        ZStack {
            CanvasTouches(editor: editor, viewer: viewer)
                .accessibilityElement()
                .accessibilityLabel("Picture")
                .accessibilityHint("Choose clips on the timeline.")
                .accessibilityActions {
                    if let box = viewer.selectedBox(editor), box.isText, !box.locked, !editor.macWindow.readOnly {
                        Button("Edit the text of the chosen title") { viewer.beginInlineEdit(box: box, editor: editor) }
                    }
                }
                .accessibilityIdentifier("canvas.touches")

            Group {
                if let x = viewer.guideX.map({ CGFloat($0) }) { guide(from: CGPoint(x: x, y: 0), to: CGPoint(x: x, y: picture.raster.height)) }
                if let y = viewer.guideY.map({ CGFloat($0) }) { guide(from: CGPoint(x: 0, y: y), to: CGPoint(x: picture.raster.width, y: y)) }
                if viewer.isCropping, let box = viewer.box(for: viewer.cropItemID), let crop = viewer.cropCurrent {
                    cropFrame(box, crop)
                } else if let box = viewer.selectedBox(editor), !viewer.eyedropperActive {
                    selectionFrame(box)
                }
            }
            .allowsHitTesting(false)

            if let opacity = viewer.opacityHUD, let box = viewer.selectedBox(editor) { opacitySlider(box, opacity) }
            if viewer.eyedropperActive { eyedropper }
        }
    }

    // MARK: Frames

    private func guide(from start: CGPoint, to end: CGPoint) -> some View {
        Path { path in
            path.move(to: picture.toStage(start))
            path.addLine(to: picture.toStage(end))
        }
        .stroke(Theme.accent.opacity(0.9), lineWidth: 1)
    }

    @ViewBuilder
    private func selectionFrame(_ box: PlacedBox) -> some View {
        let frame = picture.toStage(box.rect)
        Rectangle().strokeBorder(Theme.accent, lineWidth: 1.5)
            .frame(width: max(frame.width, 4), height: max(frame.height, 4))
            .position(x: frame.midX, y: frame.midY)
        if box.movable, viewer.inlineItemID == nil {
            let corners = [CGPoint(x: frame.minX, y: frame.minY), CGPoint(x: frame.maxX, y: frame.minY),
                           CGPoint(x: frame.maxX, y: frame.maxY), CGPoint(x: frame.minX, y: frame.maxY)]
            ForEach(corners.indices, id: \.self) { index in knob(corners[index], "Size handle \(index + 1)", "canvas.scaleHandle.\(index)") }
        }
    }

    @ViewBuilder
    private func cropFrame(_ box: PlacedBox, _ crop: PlacedBox.CropRect) -> some View {
        let corners = box.corners(crop).map { picture.toStage($0) }, edges = box.edges(crop).map { picture.toStage($0) }
        Path { path in
            path.addLines(corners)
            path.closeSubpath()
        }
        .stroke(Theme.accent, lineWidth: 2)
        ForEach(edges.indices, id: \.self) { edge in
            knob(edges[edge], "Crop " + ["left", "top", "right", "bottom"][edge], "canvas.cropHandle.\(edge)")
        }
    }

    private func knob(_ point: CGPoint, _ label: String, _ id: String) -> some View {
        Circle().fill(Theme.accent)
            .overlay(Circle().stroke(Color.black, lineWidth: 2))
            .frame(width: 12, height: 12)
            // A handle at the edge of the stage stays in sight.
            .position(x: min(max(point.x, 6), viewer.stage.width - 6), y: min(max(point.y, 6), viewer.stage.height - 6))
            .accessibilityElement()
            .accessibilityLabel(label)
            .accessibilityIdentifier(id)
    }

    // MARK: Opacity

    private func opacitySlider(_ box: PlacedBox, _ opacity: Double) -> some View {
        VStack {
            Spacer()
            HStack(spacing: 10) {
                Text("\(Int((opacity * 100).rounded()))%").font(.caption.monospacedDigit().weight(.semibold)).frame(width: 40)
                Slider(value: Binding(get: { opacity }, set: { next in
                    viewer.opacityHUD = next
                    editor.player.draft([["op": "patch", "item": .string(box.id), "set": ["look": ["opacity": .number(next)]]]])
                }), in: 0...1) { editing in
                    guard !editing, let next = viewer.opacityHUD.map({ ($0 * 1000).rounded() / 1000 }) else { return }
                    if next == box.opacity { editor.player.draft([]) } else { viewer.saveTransform(box.id, ["look": ["opacity": .number(next)]], editor) }
                }
                .accessibilityLabel("Opacity")
                Button("Done") { viewer.opacityHUD = nil }
                    .font(.caption.weight(.semibold))
                    .frame(minWidth: 44, minHeight: 44)
            }
            .padding(.horizontal, 10)
            .frame(maxWidth: 320)
            .background(.ultraThinMaterial, in: RoundedRectangle(cornerRadius: 12))
            .padding(8)
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("canvas.opacityHUD")
    }

    // MARK: Colour picker

    private var eyedropper: some View {
        ZStack {
            Color.clear
                .contentShape(.rect)
                .gesture(DragGesture(minimumDistance: 0).onChanged { value in
                    let point = picture.toPicture(value.location)
                    look(CGPoint(x: min(max(point.x / picture.raster.width, 0), 1), y: min(max(point.y / picture.raster.height, 0), 1)))
                })
            let point = picture.toStage(CGPoint(x: eyePoint.x * picture.raster.width, y: eyePoint.y * picture.raster.height))
            ZStack {
                Circle().stroke(.white, lineWidth: 2).frame(width: 24, height: 24)
                Circle().stroke(.black.opacity(0.6), lineWidth: 1).frame(width: 26, height: 26)
                Circle().fill(eye?.color ?? .clear).frame(width: 8, height: 8)
            }
            .position(point)
            .allowsHitTesting(false)

            VStack {
                Spacer()
                HStack(spacing: 10) {
                    RoundedRectangle(cornerRadius: 6)
                        .fill(eye?.color ?? .clear)
                        .overlay(RoundedRectangle(cornerRadius: 6).stroke(.white.opacity(0.5), lineWidth: 1))
                        .frame(width: 24, height: 24)
                    Text(eye?.hex.uppercased() ?? "…")
                        .font(.caption.monospaced().weight(.semibold))
                    Button("Cancel") { viewer.finishEyedropper(hex: nil) }
                        .font(.caption)
                        .frame(minHeight: 44)
                        .accessibilityIdentifier("eyedropper.cancel")
                    Button("Pick") { viewer.finishEyedropper(hex: eye?.hex) }
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(Theme.accent)
                        .frame(minWidth: 44, minHeight: 44)
                        .disabled(eye == nil)
                        .accessibilityIdentifier("eyedropper.pick")
                }
                .padding(.horizontal, 12)
                .background(.ultraThinMaterial, in: Capsule())
                .padding(8)
            }
        }
        // The exact frame arrives a moment after the picker opens.
        .onChange(of: viewer.eyedropperImage, initial: true) { look(eyePoint) }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("canvas.eyedropper")
    }

    private func look(_ point: CGPoint) {
        eyePoint = point
        eye = viewer.eyedropperImage.flatMap { Self.pixel(of: $0, at: point) }
    }

    /// Draws one pixel in a known layout. The bytes of a decoded picture can be in any order.
    private static func pixel(of image: UIImage, at point: CGPoint) -> (hex: String, color: Color)? {
        guard let source = image.cgImage, source.width > 0, source.height > 0,
              point.x.isFinite, point.y.isFinite,
              let space = CGColorSpace(name: CGColorSpace.sRGB) else { return nil }
        let px = min(max(point.x, 0), 1), py = min(max(point.y, 0), 1)
        let x = min(max(0, Int((px * CGFloat(source.width - 1)).rounded())), source.width - 1)
        let y = min(max(0, Int((py * CGFloat(source.height - 1)).rounded())), source.height - 1)
        guard let one = source.cropping(to: CGRect(x: x, y: y, width: 1, height: 1)),
              let context = CGContext(data: nil, width: 1, height: 1, bitsPerComponent: 8, bytesPerRow: 4, space: space,
                                      bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else { return nil }
        context.draw(one, in: CGRect(x: 0, y: 0, width: 1, height: 1))
        let bytes = withExtendedLifetime(context) { context.data.map { [UInt8](UnsafeRawBufferPointer(start: $0, count: 4)) } }
        guard let bytes else { return nil }
        let (r, g, b) = (bytes[0], bytes[1], bytes[2])
        return (String(format: "#%02x%02x%02x", r, g, b), Color(red: Double(r) / 255, green: Double(g) / 255, blue: Double(b) / 255))
    }
}

/// The text of a title or caption, under the picture, which shows it while it is typed.
struct InlineTextBar: View {
    let editor: Editor
    @Bindable var viewer: ViewerModel
    @FocusState private var focused: Bool
    @State private var opened = false

    var body: some View {
        HStack(alignment: .bottom, spacing: 8) {
            TextField("Text", text: $viewer.inlineText, axis: .vertical)
                .lineLimit(1...4)
                .focused($focused)
                .padding(10)
                .background(Theme.surface, in: RoundedRectangle(cornerRadius: 10))
                .accessibilityIdentifier("canvas.inlineTextField")
            Button("Cancel") { viewer.cancelInlineText(editor) }
                .frame(minHeight: 44)
                .accessibilityIdentifier("canvas.inlineCancel")
            Button("Save") { viewer.commitInlineText(editor: editor) }
                .buttonStyle(.prominent)
                .frame(minHeight: 44)
                .accessibilityIdentifier("canvas.inlineSave")
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 6)
        .onAppear { focused = true }
        // As on the Mac, all of the text is selected at first, so typing replaces it.
        .onChange(of: focused) { _, now in
            guard now, !opened else { return }
            opened = true
            UIApplication.shared.sendAction(#selector(UIResponderStandardEditActions.selectAll(_:)), to: nil, from: nil, for: nil)
        }
        .onChange(of: viewer.inlineText) { viewer.draftInlineText(editor) }
    }
}

/// Title-safe (90%), action-safe (93%) and rule-of-thirds guides matching `pro_viewer.rs`.
struct GuidesLayer: View {
    var body: some View {
        GeometryReader { geo in
            let w = geo.size.width, h = geo.size.height
            let stroke = Color.white.opacity(0.25)
            ZStack {
                Rectangle().strokeBorder(stroke, lineWidth: 1)
                    .frame(width: w * 0.90, height: h * 0.90)
                Rectangle().strokeBorder(stroke, lineWidth: 1)
                    .frame(width: w * 0.93, height: h * 0.93)
                Path { path in
                    path.move(to: CGPoint(x: w / 3, y: 0))
                    path.addLine(to: CGPoint(x: w / 3, y: h))
                    path.move(to: CGPoint(x: 2 * w / 3, y: 0))
                    path.addLine(to: CGPoint(x: 2 * w / 3, y: h))
                    path.move(to: CGPoint(x: 0, y: h / 3))
                    path.addLine(to: CGPoint(x: w, y: h / 3))
                    path.move(to: CGPoint(x: 0, y: 2 * h / 3))
                    path.addLine(to: CGPoint(x: w, y: 2 * h / 3))
                }
                .stroke(stroke, lineWidth: 1)
            }
            .frame(width: w, height: h)
        }
    }
}

/// Crop toolbar shown over the viewer when crop mode is active.
struct CropToolbarView: View {
    let editor: Editor
    @Bindable var viewer: ViewerModel

    var body: some View {
        VStack(spacing: 8) {
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 6) {
                    ForEach(viewer.cropAspects, id: \.id) { choice in
                        Button(choice.label) {
                            viewer.previewCropAspect(choice.id, editor: editor)
                        }
                        .font(.caption.weight(viewer.cropAspect == choice.id ? .bold : .regular))
                        .foregroundStyle(viewer.cropAspect == choice.id ? Theme.ink : Theme.text)
                        .padding(.horizontal, 10)
                        .frame(minHeight: 44)
                        .background(viewer.cropAspect == choice.id ? Theme.accent : Theme.raised, in: Capsule())
                        .buttonStyle(.plain)
                        .accessibilityIdentifier("viewer.crop.\(choice.id)")
                    }
                }
                .padding(.horizontal, 10)
            }
            HStack(spacing: 12) {
                Button("Cancel") { viewer.cancelCrop(editor) }
                    .font(.subheadline)
                    .foregroundStyle(Theme.secondary)
                    .frame(minWidth: 72, minHeight: 44)
                    .background(Theme.raised, in: Capsule())
                    .accessibilityIdentifier("viewer.crop.cancel")
                Button("Apply") { viewer.commitCrop(editor: editor) }
                    .disabled(editor.macWindow.readOnly)
                    .font(.subheadline.weight(.semibold))
                    .foregroundStyle(Theme.ink)
                    .frame(minWidth: 72, minHeight: 44)
                    .background(Theme.accent, in: Capsule())
                    .accessibilityIdentifier("viewer.crop.apply")
            }
        }
        .padding(.vertical, 8)
        .background(.ultraThinMaterial, in: RoundedRectangle(cornerRadius: 14))
        .padding(.horizontal, 8)
    }
}
