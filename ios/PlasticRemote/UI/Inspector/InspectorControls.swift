import SwiftUI

struct InspectorNumberRow: View {
    let editor: Editor
    let model: InspectorModel
    let control: JSON
    /// For a value that the phone keeps itself, such as the length of the next freeze frame.
    var keep: ((Double) -> Void)?

    @State private var localValue: Double?
    @State private var showInput = false
    @State private var typed = ""
    @State private var mistake: String?

    private var id: String { control["id"].string ?? "" }
    private var label: String { control["label"].string ?? "" }
    private var baseValue: Double { control["value"].double ?? 0 }
    private var minValue: Double { control["min"].double ?? 0 }
    private var maxValue: Double { control["max"].double ?? 1 }
    private var step: Double { control["step"].double ?? 0.01 }
    private var grid: Double { control["grid"].double ?? 0.001 }
    private var unit: String { control["unit"].string ?? "" }
    private var percent: Bool { control["percent"].bool ?? false }
    private var isLog: Bool { control["log"].bool ?? false }
    private var animated: Bool { control["animated"].bool ?? false }
    private var disabled: Bool { control["disabled"].bool ?? false }
    private var current: Double { localValue ?? baseValue }

    private var displayText: String {
        if localValue == nil, let shown = control["display"].string { return shown }
        let decimals = percent ? max(1, InspectorMath.decimals(step: step * 100)) : grid >= 1 ? 0 : max(2, InspectorMath.decimals(step: step))
        let num = String(format: "%.\(decimals)f", percent ? current * 100 : current)
        return unit.isEmpty || unit == "%" || unit == "°" || unit == "×" ? num + unit : "\(num) \(unit)"
    }

    /// Shows the new value at once and keeps it until the Mac's own value arrives, so quick taps add up.
    private func commit(_ value: Double) {
        let value = InspectorMath.snap(value, min: minValue, max: maxValue, grid: grid)
        if let keep { keep(value); return }
        localValue = value
        Task {
            _ = await model.send(editor, control: id, value: .number(value), name: label)
            if localValue == value { localValue = nil }
        }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            HStack(spacing: 4) {
                if animated {
                    Image(systemName: "diamond.fill")
                        .font(.system(size: 8))
                        .foregroundStyle(Theme.accent)
                        .accessibilityLabel("Animated")
                }
                Text(label)
                    .font(.subheadline)
                    .foregroundStyle(disabled ? Theme.tertiary : Theme.text)
                    .lineLimit(1)
                    .minimumScaleFactor(0.75)
                Spacer(minLength: 4)
                Button {
                    let decimals = percent ? max(1, InspectorMath.decimals(step: step * 100)) : max(3, InspectorMath.decimals(step: step))
                    typed = String(format: "%.\(decimals)f", percent ? current * 100 : current)
                    mistake = nil
                    showInput = true
                } label: {
                    Text(displayText)
                        .font(.subheadline.monospacedDigit())
                        .foregroundStyle(disabled ? Theme.tertiary : Theme.text)
                        .padding(.horizontal, 8)
                        .frame(minWidth: 68, minHeight: 34)
                        .background(Theme.page, in: .rect(cornerRadius: 8))
                        .frame(minHeight: 44)
                        .contentShape(.rect)
                }
                .buttonStyle(.tap)
                .disabled(disabled)
                .accessibilityLabel("\(label), \(displayText)")
                .accessibilityHint("Type a value")
                .accessibilityIdentifier("inspector.\(id).value")

                stepperButton("minus", "Decrease \(label)") { commit(current - step) }
                stepperButton("plus", "Increase \(label)") { commit(current + step) }
            }
            if control["slider"].bool == true, maxValue > minValue {
                Slider(
                    value: Binding(
                        get: { InspectorMath.fraction(of: current, min: minValue, max: maxValue, log: isLog) },
                        set: { fraction in
                            let value = InspectorMath.value(at: fraction, min: minValue, max: maxValue, grid: grid, log: isLog)
                            localValue = value
                            model.draft(editor, control["draft"], [value])
                        }
                    ),
                    in: 0...1,
                    onEditingChanged: { editing in
                        if !editing, let value = localValue {
                            commit(value)
                            if keep != nil { localValue = nil }
                        }
                    }
                )
                .tint(Theme.accent)
                .disabled(disabled)
                .accessibilityLabel(label)
                .accessibilityValue(displayText)
                .accessibilityIdentifier("inspector.\(id)")
            }
            InspectorNote(control: control)
        }
        .alert(label, isPresented: $showInput) {
            TextField(unit.isEmpty ? "Value" : unit, text: $typed)
                .keyboardType(.numbersAndPunctuation)
            Button("Apply", action: applyTyped)
            Button("Cancel", role: .cancel) {}
        } message: {
            if let mistake { Text(mistake) }
        }
    }

    private func applyTyped() {
        if let number = InspectorMath.number(typed, unit: unit) {
            commit(percent ? number / 100 : number)
            return
        }
        mistake = "\(label) needs a number."
        // Every button closes an alert. It opens again with the text, so that can be corrected.
        Task {
            try? await Task.sleep(for: .milliseconds(300))
            showInput = true
        }
    }

    private func stepperButton(_ symbol: String, _ name: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(systemName: symbol)
                .font(.caption.weight(.bold))
                .frame(width: 36, height: 34)
                .background(Theme.raised, in: .rect(cornerRadius: 8))
                .frame(width: 44, height: 44)
                .contentShape(.rect)
        }
        .buttonStyle(.tap)
        .disabled(disabled)
        .accessibilityLabel(name)
        .accessibilityIdentifier("inspector.\(id).\(symbol)")
    }
}

/// The Mac's line of help under a control.
struct InspectorNote: View {
    let control: JSON

    var body: some View {
        if let note = control["note"].string {
            Text(note).font(.caption).foregroundStyle(Theme.tertiary).fixedSize(horizontal: false, vertical: true)
        }
    }
}

struct InspectorToggleRow: View {
    let editor: Editor
    let model: InspectorModel
    let control: JSON
    /// Shows the tap at once, until the Mac's own value arrives.
    @State private var localValue: Bool?

    var body: some View {
        let id = control["id"].string ?? ""
        let label = control["label"].string ?? ""
        let value = localValue ?? control["value"].bool ?? false
        let working = control["job"].string != nil && model.jobs(editor).contains(where: \.isRunning)
        let disabled = working || (control["disabled"].bool ?? false)
        Toggle(isOn: Binding(
            get: { value },
            set: { on in
                // Some effects need the Mac to look through the clip first. The job switches them on.
                if on, let job = control["job"].string { Task { await model.start(editor, job, [:]) }; return }
                localValue = on
                Task {
                    await model.send(editor, control: id, value: .bool(on), name: label)
                    if localValue == on { localValue = nil }
                }
            }
        )) {
            Text(label).font(.subheadline)
        }
        .tint(Theme.accent)
        .disabled(disabled)
        .frame(minHeight: 44)
        .accessibilityIdentifier("inspector.\(id)")
    }
}

struct InspectorChoiceRow: View {
    let editor: Editor
    let model: InspectorModel
    let control: JSON
    /// Shows the tap at once, until the Mac's own value arrives.
    @State private var localValue: String?

    private func choose(_ option: String) {
        localValue = option
        Task {
            await model.send(editor, control: control["id"].string ?? "", value: .string(option), name: control["label"].string ?? "")
            if localValue == option { localValue = nil }
        }
    }

    var body: some View {
        let id = control["id"].string ?? ""
        let label = control["label"].string ?? ""
        let value = localValue ?? control["value"].string ?? ""
        let style = control["style"].string ?? "menu"
        let disabled = control["disabled"].bool ?? false
        let options = control["options"].array ?? []
        let currentLabel = options.first { $0["id"].string == value }?["label"].string ?? value

        if style == "segmented", options.count <= 4 {
            VStack(alignment: .leading, spacing: 6) {
                Text(label).font(.subheadline).foregroundStyle(Theme.secondary)
                HStack(spacing: 4) {
                    ForEach(options, id: \.self) { opt in
                        let optId = opt["id"].string ?? ""
                        let optLabel = opt["label"].string ?? optId
                        let active = optId == value
                        Button { choose(optId) } label: {
                            Text(optLabel)
                                .font(.caption.weight(active ? .semibold : .regular))
                                .foregroundStyle(active ? Theme.ink : Theme.text)
                                .frame(maxWidth: .infinity, minHeight: 44)
                                .background(active ? Theme.accent : Theme.page, in: .rect(cornerRadius: 8))
                        }
                        .buttonStyle(.tap)
                        .disabled(disabled)
                        .accessibilityIdentifier("inspector.\(id).\(optId)")
                        .accessibilityAddTraits(active ? .isSelected : [])
                    }
                }
            }
            .frame(minHeight: 44)
        } else {
            HStack {
                Text(label).font(.subheadline)
                Spacer()
                Menu {
                    ForEach(options, id: \.self) { opt in
                        let optId = opt["id"].string ?? ""
                        let optLabel = opt["label"].string ?? optId
                        Button { choose(optId) } label: {
                            if optId == value {
                                Label(optLabel, systemImage: "checkmark")
                            } else {
                                Text(optLabel)
                            }
                        }
                    }
                } label: {
                    HStack(spacing: 6) {
                        Text(currentLabel.isEmpty ? "Choose…" : currentLabel)
                            .font(.subheadline)
                            .lineLimit(1)
                        Image(systemName: "chevron.up.chevron.down").font(.caption2)
                    }
                    .foregroundStyle(disabled ? Theme.tertiary : Theme.accent)
                    .padding(.horizontal, 12)
                    .frame(minHeight: 44)
                    .background(Theme.page, in: .rect(cornerRadius: 8))
                }
                .disabled(disabled)
                .accessibilityIdentifier("inspector.\(id)")
            }
            .frame(minHeight: 44)
            InspectorNote(control: control)
        }
    }
}

struct InspectorActionRow: View {
    let control: JSON
    var busy = false
    let action: () -> Void

    var body: some View {
        let id = control["id"].string ?? ""
        let label = control["label"].string ?? ""
        let disabled = busy || (control["disabled"].bool ?? false)
        let destructive = control["destructive"].bool ?? false
        VStack(alignment: .leading, spacing: 4) {
            Button(role: destructive ? .destructive : nil, action: action) {
                Text(label)
                    .font(.subheadline.weight(.medium))
                    .foregroundStyle(disabled ? Theme.tertiary : (destructive ? Theme.error : Theme.accent))
                    .frame(maxWidth: .infinity, minHeight: 44)
                    .background(Theme.page, in: .rect(cornerRadius: 10))
            }
            .buttonStyle(.tap)
            .disabled(disabled)
            .accessibilityIdentifier("inspector.\(id)")
            InspectorNote(control: control)
        }
    }
}

struct InspectorReadoutRow: View {
    let control: JSON

    var body: some View {
        HStack(alignment: .top, spacing: 10) {
            Text(control["label"].string ?? "")
                .font(.subheadline)
                .foregroundStyle(Theme.secondary)
            Spacer(minLength: 8)
            Text(control["value"].string ?? "")
                .font(.footnote)
                .foregroundStyle(Theme.tertiary)
                .multilineTextAlignment(.trailing)
        }
        .frame(minHeight: 28)
    }
}

/// The text stays with its clip in the model, so it can never be saved to another one.
struct InspectorMultilineRow: View {
    let editor: Editor
    let model: InspectorModel
    let control: JSON

    @State private var problem: String?

    var body: some View {
        let id = control["id"].string ?? ""
        let value = control["value"].string ?? ""
        let disabled = control["disabled"].bool ?? false
        let key = "\(model.clip)/\(id)"
        VStack(alignment: .leading, spacing: 8) {
            TextEditor(text: Binding(
                get: { model.drafts[key]?.text ?? value },
                set: { text in
                    let base = model.drafts[key]?.base ?? value
                    model.drafts[key] = text == base ? nil : .init(base: base, text: text)
                }
            ))
            .font(.body)
            .scrollContentBackground(.hidden)
            .padding(8)
            .frame(minHeight: 88)
            .background(Theme.page, in: .rect(cornerRadius: 10))
            .disabled(disabled)
            .accessibilityLabel(control["label"].string ?? "Text")
            .accessibilityIdentifier("inspector.\(id)")
            if let problem { Text(problem).font(.caption).foregroundStyle(Theme.error) }
            if let draft = model.drafts[key], !disabled {
                HStack {
                    Button("Cancel") { model.drafts[key] = nil; problem = nil }
                        .buttonStyle(.quiet)
                        .accessibilityIdentifier("inspector.\(id).cancel")
                    Spacer()
                    Button("Apply") {
                        Task {
                            problem = await model.sendText(editor, control: id, value: ["base": .string(draft.base), "text": .string(draft.text)], draft: key, name: control["label"].string ?? "Text")
                        }
                    }
                    .buttonStyle(.prominent)
                    .accessibilityIdentifier("inspector.\(id).apply")
                }
            }
        }
    }
}

struct InspectorColorRow: View {
    let editor: Editor
    let model: InspectorModel
    let control: JSON

    @State private var open = false

    var body: some View {
        let id = control["id"].string ?? ""
        let label = control["label"].string ?? ""
        let hex = control["value"].string
        let disabled = control["disabled"].bool ?? false
        Button { open = true } label: {
            HStack(spacing: 12) {
                RoundedRectangle(cornerRadius: 6)
                    .fill(hex.flatMap(Color.init(hexString:)) ?? .clear)
                    .overlay(RoundedRectangle(cornerRadius: 6).stroke(Theme.raised, lineWidth: 1))
                    .frame(width: 28, height: 28)
                Text(label).font(.subheadline).foregroundStyle(Theme.text)
                Spacer()
                Text(hex?.uppercased() ?? "Default")
                    .font(.caption.monospaced())
                    .foregroundStyle(Theme.secondary)
            }
            .frame(minHeight: 44)
        }
        .buttonStyle(.tap)
        .disabled(disabled)
        .accessibilityIdentifier("inspector.\(id)")
        .sheet(isPresented: $open) {
            InspectorColorSheet(editor: editor, model: model, control: control)
                .presentationDetents([.medium])
        }
    }
}

struct InspectorColorSheet: View {
    let editor: Editor
    let model: InspectorModel
    let control: JSON
    @Environment(\.dismiss) private var dismiss

    @State private var text = ""
    @State private var picked = Color.white
    /// The opacity of the colour on show, for a typed form that has none: RGB and HSL.
    @State private var alpha: Int64 = 255
    /// The colour as the Mac writes it: HEX, RGB, RGBA and HSL.
    @State private var forms: [JSON] = []
    @State private var form = "HEX"
    @State private var problem: String?
    @State private var reading: Task<Void, Never>?
    /// The picture shows a colour that is not saved.
    @State private var drafting = false

    private var id: String { control["id"].string ?? "" }
    private var label: String { control["label"].string ?? "Colour" }
    private var allowClear: Bool { control["allow_clear"].bool ?? false }
    private var swatches: [JSON] { control["swatches"].array ?? [] }
    private var current: String { control["value"].string ?? "#FFFFFF" }

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 18) {
                    LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 10), count: 4), spacing: 10) {
                        ForEach(swatches, id: \.self) { swatch in
                            let hex = swatch["hex"].string ?? "#FFFFFF"
                            let name = swatch["name"].string ?? hex
                            Button { apply(hex) } label: {
                                VStack(spacing: 4) {
                                    RoundedRectangle(cornerRadius: 10)
                                        .fill(Color(hexString: hex) ?? .white)
                                        .overlay(RoundedRectangle(cornerRadius: 10).stroke(Theme.raised, lineWidth: 1))
                                        .frame(height: 44)
                                    Text(name).font(.caption2).foregroundStyle(Theme.secondary)
                                }
                            }
                            .buttonStyle(.tap)
                            .accessibilityLabel(name)
                            .accessibilityIdentifier("colour.swatch.\(name.lowercased())")
                        }
                    }

                    ColorPicker("Custom colour", selection: $picked, supportsOpacity: true)
                        .frame(minHeight: 44)
                        .onChange(of: picked) { _, next in
                            guard let hex = next.hexString else { return }
                            read(hex)
                            showOnPicture(next)
                        }
                        .accessibilityIdentifier("colour.custom")

                    if !forms.isEmpty {
                        Picker("Write as", selection: $form) {
                            ForEach(forms, id: \.self) { Text($0["label"].string ?? "").tag($0["label"].string ?? "") }
                        }
                        .pickerStyle(.segmented)
                        .onChange(of: form) { _, _ in show() }
                        .accessibilityIdentifier("colour.form")
                    }

                    VStack(alignment: .leading, spacing: 6) {
                        HStack(spacing: 10) {
                            TextField("Colour", text: $text)
                                .font(.body.monospaced())
                                .textInputAutocapitalization(.never)
                                .autocorrectionDisabled()
                                .padding(.horizontal, 12)
                                .frame(minHeight: 44)
                                .background(Theme.surface, in: .rect(cornerRadius: 10))
                                .onSubmit { applyTyped() }
                                .accessibilityIdentifier("colour.text")
                            Button("Apply") { applyTyped() }
                                .buttonStyle(.prominent)
                                .frame(minHeight: 44)
                                .accessibilityIdentifier("colour.apply")
                        }
                        if let problem { Text(problem).font(.caption).foregroundStyle(Theme.error) }
                    }

                    if let eyedropper = model.onRequestEyedropper {
                        Button {
                            dismiss()
                            eyedropper { sampled in model.sendNow(editor, control: id, value: .string(sampled), name: label) }
                        } label: {
                            Label("Sample from preview", systemImage: "eyedropper")
                                .frame(maxWidth: .infinity, minHeight: 44)
                        }
                        .buttonStyle(.quiet)
                    }

                    if allowClear {
                        Button("Reset to default", role: .destructive) { apply("") }
                            .frame(maxWidth: .infinity, minHeight: 44)
                            .buttonStyle(.quiet)
                    }
                }
                .padding(16)
            }
            .background(Theme.page)
            .navigationTitle(label)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Done") { dismiss() } }
            }
        }
        .onAppear {
            text = current
            picked = Color(hexString: current) ?? .white
            read(current)
        }
        // The picture shows the colour while it is chosen. Without Apply it goes back.
        .onDisappear { if drafting { editor.player.draft([]) } }
    }

    /// The Mac leaves an edit open for the colours that it can draw before they are saved.
    private func showOnPicture(_ colour: Color) {
        guard let hex = colour.hexString, !control["draft"].isNull, hex != current else { return }
        drafting = true
        model.draft(editor, control["draft"], InspectorMath.channels(ofHex: hex))
    }

    /// Asks the Mac to write a colour in each form.
    private func read(_ colour: String) {
        alpha = InspectorMath.alpha(ofHex: colour)
        reading?.cancel()
        reading = Task {
            // The picker reports every step of a drag.
            try? await Task.sleep(for: .milliseconds(60))
            guard !Task.isCancelled else { return }
            let answer = try? await editor.ask("inspector.colour", ["text": .string(colour)])
            guard !Task.isCancelled else { return }
            guard let answer else { text = colour; return }
            forms = answer["forms"].array ?? []
            show()
        }
    }

    private func show() {
        problem = nil
        if let written = forms.first(where: { $0["label"].string == form })?["text"].string { text = written }
    }

    /// The Mac turns what was typed into a hex colour first. RGB and HSL say nothing about opacity, so the colour keeps the one on show.
    private func applyTyped() {
        let typed = text.trimmingCharacters(in: .whitespaces)
        if typed.isEmpty || typed.hasPrefix("#") { apply(typed); return }
        Task {
            do {
                let answer = try await editor.ask("inspector.colour", ["text": .string(typed), "alpha": .int(alpha)])
                apply(answer["hex"].string ?? typed)
            } catch { problem = error.localizedDescription }
        }
    }

    /// The sheet stays open when the Mac cannot read the colour, so the text can be corrected.
    private func apply(_ colour: String) {
        Task {
            problem = await model.send(editor, control: id, value: .string(colour), name: label)
            guard problem == nil else { return }
            drafting = false
            dismiss()
        }
    }
}

struct InspectorFontRow: View {
    let editor: Editor
    let model: InspectorModel
    let control: JSON
    @State private var open = false

    var body: some View {
        let disabled = control["disabled"].bool ?? false
        let current = control["value"].string ?? "Inter"
        Button {
            model.loadFonts(editor)
            open = true
        } label: {
            HStack {
                Text("Font").font(.subheadline).foregroundStyle(Theme.secondary)
                Spacer()
                Text(current).font(.subheadline).lineLimit(1)
                Image(systemName: "chevron.right").font(.caption).foregroundStyle(Theme.tertiary)
            }
            .frame(minHeight: 44)
        }
        .buttonStyle(.tap)
        .disabled(disabled)
        .accessibilityIdentifier("inspector.title_font")
        .sheet(isPresented: $open) {
            InspectorFontSheet(editor: editor, model: model, current: current)
        }
    }
}

struct InspectorFontSheet: View {
    let editor: Editor
    let model: InspectorModel
    let current: String
    @Environment(\.dismiss) private var dismiss
    @State private var query = ""
    @State private var addsFonts = false
    @Environment(ViewerModel.self) private var viewer: ViewerModel?

    private var filtered: [String] {
        let q = query.trimmingCharacters(in: .whitespaces).lowercased()
        return q.isEmpty ? model.fonts : model.fonts.filter { $0.lowercased().contains(q) }
    }

    var body: some View {
        NavigationStack {
            Group {
                if model.fontsLoading {
                    ProgressView("Loading fonts…")
                } else if let error = model.fontsError {
                    ContentUnavailableView("Couldn't load fonts", systemImage: "textformat", description: Text(error))
                } else if filtered.isEmpty {
                    ContentUnavailableView.search(text: query)
                } else {
                    List(filtered, id: \.self) { family in
                        Button {
                            model.sendNow(editor, control: "title_font", value: .string(family), name: "Font")
                            dismiss()
                        } label: {
                            HStack {
                                VStack(alignment: .leading, spacing: 3) {
                                    // The Mac draws it. The iPhone has few of the Mac's fonts and would show its own instead.
                                    if let sample = viewer?.sampleStore(for: editor.link).fontSample(family) {
                                        Image(uiImage: sample).renderingMode(.template).resizable().scaledToFit()
                                            .frame(maxWidth: .infinity, maxHeight: 26, alignment: .leading)
                                            .accessibilityHidden(true)
                                    }
                                    Text(family).font(.caption).foregroundStyle(Theme.secondary)
                                }
                                Spacer(minLength: 8)
                                if family == current {
                                    Image(systemName: "checkmark").foregroundStyle(Theme.accent)
                                }
                            }
                            .frame(minHeight: 44)
                        }
                        .tint(Theme.text)
                    }
                }
            }
            .navigationTitle("Fonts")
            .navigationBarTitleDisplayMode(.inline)
            .searchable(text: $query, prompt: "Search fonts")
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Done") { dismiss() } }
                ToolbarItem(placement: .primaryAction) {
                    Button("More fonts", systemImage: "plus") { addsFonts = true }.accessibilityIdentifier("fonts.more")
                }
            }
            .sheet(isPresented: $addsFonts, onDismiss: { model.loadFonts(editor, again: true) }) { FontsSheet(link: editor.link) }
        }
    }
}

struct InspectorAnchorGrid: View {
    let editor: Editor
    let model: InspectorModel
    let control: JSON

    var body: some View {
        let current = Int(control["value"].int ?? 4)
        let name = control["name"].string ?? "Center"
        let labels = control["labels"].array?.compactMap(\.string) ?? Array(repeating: "Anchor", count: 9)
        let disabled = control["disabled"].bool ?? false

        HStack(alignment: .center) {
            VStack(alignment: .leading, spacing: 2) {
                Text("Anchor point").font(.subheadline)
                Text(name).font(.caption).foregroundStyle(Theme.secondary)
            }
            Spacer()
            Grid(horizontalSpacing: 6, verticalSpacing: 6) {
                ForEach(0..<3, id: \.self) { row in
                    GridRow {
                        ForEach(0..<3, id: \.self) { col in
                            let index = row * 3 + col
                            let active = index == current
                            Button {
                                model.sendNow(editor, control: "anchor", value: .int(Int64(index)), name: "Anchor point")
                            } label: {
                                ZStack {
                                    RoundedRectangle(cornerRadius: 8)
                                        .fill(active ? Theme.accent.opacity(0.25) : Theme.page)
                                        .overlay(RoundedRectangle(cornerRadius: 8)
                                            .stroke(active ? Theme.accent : Theme.raised, lineWidth: 1))
                                    Circle()
                                        .fill(active ? Theme.accent : Theme.tertiary)
                                        .frame(width: 8, height: 8)
                                }
                                .frame(width: 44, height: 44)
                            }
                            .buttonStyle(.tap)
                            .disabled(disabled)
                            .accessibilityLabel(labels.indices.contains(index) ? labels[index] : "Anchor")
                            .accessibilityIdentifier("inspector.anchor.\(index)")
                        }
                    }
                }
            }
        }
    }
}

extension Color {
    init?(hexString: String) {
        let clean = hexString.trimmingCharacters(in: .whitespaces).replacingOccurrences(of: "#", with: "")
        guard let value = UInt64(clean, radix: 16) else { return nil }
        switch clean.count {
        case 6:
            self.init(red: Double((value >> 16) & 255) / 255,
                      green: Double((value >> 8) & 255) / 255,
                      blue: Double(value & 255) / 255)
        case 8:
            self.init(red: Double((value >> 24) & 255) / 255,
                      green: Double((value >> 16) & 255) / 255,
                      blue: Double((value >> 8) & 255) / 255,
                      opacity: Double(value & 255) / 255)
        default:
            return nil
        }
    }

    /// In sRGB, which the project uses. The picker can return other colour spaces.
    var hexString: String? {
        var (red, green, blue, alpha): (CGFloat, CGFloat, CGFloat, CGFloat) = (0, 0, 0, 0)
        guard UIColor(self).getRed(&red, green: &green, blue: &blue, alpha: &alpha) else { return nil }
        let bytes = [red, green, blue, alpha].map { Int((min(max($0, 0), 1) * 255).rounded()) }
        return "#" + bytes.prefix(bytes[3] == 255 ? 3 : 4).map { String(format: "%02X", $0) }.joined()
    }
}
