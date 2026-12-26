import SwiftUI

struct ExportFormView: View {
    let store: ExportStore
    let catalogue: ExportOptionsCatalogue
    @State private var showCanvasFPSConfirm = false
    @State private var pendingCanvasFPS: Int?
    @State private var inTimeText = ""
    @State private var outTimeText = ""
    @State private var gifStartText = ""
    @State private var gifEndText = ""
    @State private var timeError: String?
    @State private var picksFolder = false

    private var draft: ExportDraft { store.draft }
    private var destination: ExportDestinationOption? { store.currentDestination }
    private var isVideo: Bool { draft.destination == "video" }
    private var isGif: Bool { draft.destination == "gif" }
    private var isAudio: Bool { draft.destination == "audio" }
    private var isFrame: Bool { draft.destination == "frame" }
    private var isSubtitles: Bool { draft.destination == "subtitles" }
    private var hasCustomSize: Bool { draft.customWidth != nil }
    /// The rate of the file, which the Mac also knows for Auto.
    private var outputFPS: Int64 { Int64(max(store.estimate?.fps ?? catalogue.canvasFPS, 1)) }

    private var primaryDestinations: [ExportDestinationOption] {
        catalogue.destinations.filter { ExportStore.primaryDestinations.contains($0.id) }
    }
    private var otherDestinations: [ExportDestinationOption] {
        catalogue.destinations.filter { !ExportStore.primaryDestinations.contains($0.id) }
    }
    private var hasNonDefaultMore: Bool {
        ExportStore.hasNonDefaultMoreOptions(draft: draft, catalogue: catalogue)
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 18) {
                if store.editor.dirtyOnMac { unsavedSection }
                destinationSection
                if isVideo { presetsSection }
                if isAudio { audioFormatSection }
                if isGif { gifSizeSection }
                if isFrame { StillFrameDescription(player: store.editor.player, width: catalogue.canvasWidth, height: catalogue.canvasHeight) }
                if isVideo || isAudio || isGif { deliveryTogglesSection }
                if let problem = store.problem {
                    Label(problem, systemImage: "exclamationmark.triangle.fill")
                        .font(.footnote)
                        .foregroundStyle(Theme.warning)
                        .accessibilityIdentifier("export.problem")
                }
                if let message = store.statusMessage {
                    Label(message, systemImage: "checkmark.circle.fill")
                        .font(.footnote.weight(.medium))
                        .foregroundStyle(Theme.waveform)
                        .padding(12)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .background(Theme.waveform.opacity(0.12), in: .rect(cornerRadius: 12))
                }
                moreOptionsSection
            }
            .padding(16)
        }
        .safeAreaInset(edge: .bottom, spacing: 0) { actionsSection }
        .scrollDismissesKeyboard(.interactively)
        .sheet(isPresented: $picksFolder) {
            MacFolderPicker(editor: store.editor, action: "Export to") { folder in
                store.draft.folder = "mac:\(folder.id)"
                store.draft.pickedFolder = folder.name
                store.scheduleEstimate()
            }
        }
        .onAppear {
            if hasNonDefaultMore { store.showAdvanced = true }
        }
        // The name may be taken now by an export that has ended since.
        .task { await store.refreshEstimate() }
        .alert("Change project frame rate?", isPresented: $showCanvasFPSConfirm) {
            Button("Cancel", role: .cancel) { pendingCanvasFPS = nil }
            Button("Change to \(pendingCanvasFPS ?? catalogue.canvasFPS) fps") {
                if let fps = pendingCanvasFPS { store.changeCanvasFPS(fps) }
                pendingCanvasFPS = nil
            }
        } message: {
            Text("Canvas FPS changes the project itself, not just this export file. It can be undone.")
        }
    }

    // MARK: - Unsaved edits on the Mac

    private var unsavedSection: some View {
        HStack(alignment: .top, spacing: 10) {
            Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(Theme.warning)
            Text("The Mac window has edits that are not saved. They will be missing from this export.")
                .font(.footnote)
                .frame(maxWidth: .infinity, alignment: .leading)
            Button("Save on Mac") { Task { await store.editor.saveOnMac() } }
                .buttonStyle(.quiet)
                .frame(minHeight: 44)
                .accessibilityIdentifier("export.saveOnMac")
        }
        .padding(12)
        .background(Theme.warning.opacity(0.12), in: .rect(cornerRadius: 12))
    }

    // MARK: - Destination

    private var destinationSection: some View {
        VStack(alignment: .leading, spacing: 8) {
            sectionTitle("What to make")
            chips {
                ForEach(primaryDestinations) { dest in
                    chip(dest.shortLabel, selected: draft.destination == dest.id, id: "export.dest.\(dest.id)") {
                        timeError = nil
                        store.draft.destination = dest.id
                        if dest.id == "frame" { store.draft.frameNumber = store.editor.player.frame }
                        store.scheduleEstimate()
                    }
                }
            }
        }
    }

    private var deliveryTogglesSection: some View {
        VStack(alignment: .leading, spacing: 4) {
            if isVideo {
                Toggle("Save to Photos when done", isOn: Bindable(store).goesToPhotos)
                    .font(.subheadline)
                    .frame(minHeight: 44)
                    .accessibilityIdentifier("export.toPhotos")
            }
            Toggle("Share when done", isOn: Bindable(store).shareWhenDone)
                .font(.subheadline)
                .frame(minHeight: 44)
                .accessibilityIdentifier("export.shareWhenDone")
        }
    }

    // MARK: - More options

    private var moreOptionsSection: some View {
        DisclosureGroup(isExpanded: Binding(
            get: { store.showAdvanced },
            set: { store.showAdvanced = $0 }
        )) {
            VStack(alignment: .leading, spacing: 18) {
                if !otherDestinations.isEmpty {
                    VStack(alignment: .leading, spacing: 8) {
                        sectionTitle("Project files & subtitles")
                        chips {
                            ForEach(otherDestinations) { dest in
                                chip(dest.shortLabel, selected: draft.destination == dest.id, id: "export.dest.\(dest.id)") {
                                    timeError = nil
                                    store.draft.destination = dest.id
                                    store.scheduleEstimate()
                                }
                            }
                        }
                    }
                }
                if isVideo { deliverySection }
                if destination?.takesRange == true { rangeSection }
                if isGif { gifMoreSection }
                if isSubtitles { subtitleFormatSection }
                if let destination, destination.copiesMedia || !destination.importSteps.isEmpty { timelineSection(destination) }
                if isVideo || isAudio { loudnessSection }
                if isVideo { captionOptionsSection }
                fileSection
                if isVideo || isGif { advancedFields }
                canvasFPSSection
                if destination?.checks == true {
                    Button {
                        store.verify()
                    } label: {
                        Text(store.checkPassed ? "Verified" : "Check before exporting")
                            .frame(maxWidth: .infinity, minHeight: 44)
                    }
                    .buttonStyle(.quiet)
                    .disabled(store.editor.link.phase != .online)
                    .accessibilityIdentifier("export.verify")
                }
            }
            .padding(.top, 12)
        } label: {
            HStack(spacing: 8) {
                Text("More options").font(.subheadline.weight(.medium))
                if hasNonDefaultMore && !store.showAdvanced {
                    Text("Custom").font(.caption2.weight(.semibold)).foregroundStyle(Theme.accent)
                }
            }
            .frame(minHeight: 44)
        }
        .accessibilityIdentifier("export.moreOptions")
    }

    // MARK: - Presets

    private var presetsSection: some View {
        VStack(alignment: .leading, spacing: 8) {
            sectionTitle("Export preset")
            let active = draft.activePreset(in: catalogue.presets)?.id
            chips {
                ForEach(catalogue.presets) { preset in
                    chip(preset.label, selected: active == preset.id, id: "export.preset.\(preset.id)") {
                        store.update { $0.applyPreset(preset) }
                    }
                }
            }
        }
    }

    // MARK: - Delivery (size / aspect)

    private var deliverySection: some View {
        VStack(alignment: .leading, spacing: 10) {
            sectionTitle("Size & aspect")
            chips {
                ForEach(catalogue.deliveryPresets) { preset in
                    let selected = !hasCustomSize && draft.sizeIndex == preset.sizeIndex
                        && draft.aspectIndex == preset.aspectIndex
                        && draft.fpsIndex == preset.fpsIndex
                    chip(preset.label, selected: selected, id: "export.delivery.\(preset.id)") {
                        store.update { $0.applyDeliveryPreset(preset) }
                    }
                }
            }
            chips {
                ForEach(catalogue.aspects) { aspect in
                    chip(aspect.shortLabel, selected: !hasCustomSize && draft.aspectIndex == aspect.index, id: "export.aspect.\(aspect.index)") {
                        store.update {
                            $0.presetID = nil
                            $0.customWidth = nil
                            $0.customHeight = nil
                            $0.aspectIndex = aspect.index
                            if $0.sizeIndex == 0 { $0.sizeIndex = 1 }
                        }
                    }
                }
            }
            chips {
                ForEach(catalogue.sizes) { size in
                    chip(size.label, selected: !hasCustomSize && draft.sizeIndex == size.index, id: "export.size.\(size.index)") {
                        store.update { $0.chooseSize(size.index) }
                    }
                }
                chip("Custom", selected: hasCustomSize, id: "export.size.custom") {
                    guard !hasCustomSize else { return }
                    let now = store.estimate
                    store.update {
                        $0.presetID = nil
                        $0.customWidth = now?.width ?? catalogue.canvasWidth
                        $0.customHeight = now?.height ?? catalogue.canvasHeight
                    }
                }
            }
            if hasCustomSize {
                HStack(spacing: 10) {
                    ExportNumberField(label: "Width", value: draft.customWidth.map(Double.init), id: "export.size.width") { width in
                        if let width { store.update { $0.customWidth = max(0, Int(width)) } }
                    }
                    ExportNumberField(label: "Height", value: draft.customHeight.map(Double.init), id: "export.size.height") { height in
                        if let height { store.update { $0.customHeight = max(0, Int(height)) } }
                    }
                }
            }
        }
    }

    // MARK: - Range

    private var rangeSection: some View {
        VStack(alignment: .leading, spacing: 10) {
            sectionTitle("Range")
            chips {
                ForEach(catalogue.rangeModes) { mode in
                    chip(mode.label, selected: draft.rangeMode == mode.id, id: "export.range.\(mode.id)") {
                        timeError = nil
                        store.update { $0.rangeMode = mode.id }
                    }
                }
            }
            if let marked = store.editor.player.range {
                Button("Use timeline In/Out marks") {
                    let frame = store.editor.doc.canvas.frame
                    store.update {
                        $0.rangeMode = "custom"
                        $0.customStartFlicks = marked.lowerBound * frame
                        $0.customEndFlicks = marked.upperBound * frame
                    }
                }
                .font(.footnote.weight(.medium))
                .frame(minHeight: 44)
                .accessibilityIdentifier("export.range.useInOut")
            }
            if draft.rangeMode == "custom", catalogue.durationFlicks > 0 { customRange }
            if draft.rangeMode != "entire", let span = store.estimate?.spanLabel {
                Text(span).font(.caption.monospacedDigit()).foregroundStyle(Theme.secondary)
                    .accessibilityIdentifier("export.range.readout")
            }
        }
    }

    private var customRange: some View {
        let step = Flicks.perSecond / outputFPS
        let total = max(1, (catalogue.durationFlicks + step - 1) / step)
        let range = RangeDrag.frames(draft.customStartFlicks, draft.customEndFlicks, fps: outputFPS, total: total)
        return VStack(alignment: .leading, spacing: 10) {
            ExportRangeStrip(store: store, duration: catalogue.durationFlicks, fps: outputFPS, range: range) {
                store.draft.customStartFlicks = $0.lowerBound * step
                store.draft.customEndFlicks = $0.upperBound * step
                store.scheduleEstimate()
            } commit: {
                store.saveOptions()
            }
            HStack(spacing: 10) {
                timeField("In", now: range.lowerBound * step, text: $inTimeText, id: "export.range.in") { await apply("in", $inTimeText) }
                timeField("Out", now: range.upperBound * step, text: $outTimeText, id: "export.range.out") { await apply("out", $outTimeText) }
            }
            if let timeError {
                Text(timeError).font(.caption).foregroundStyle(Theme.error)
            }
            HStack {
                Text("In and Out snap to output frames.").font(.caption).foregroundStyle(Theme.tertiary)
                Spacer()
                Button("Reset range") {
                    timeError = nil
                    store.update {
                        $0.customStartFlicks = nil
                        $0.customEndFlicks = nil
                    }
                }
                .font(.caption)
                .frame(minHeight: 44)
                .accessibilityIdentifier("export.range.reset")
            }
        }
    }

    private func apply(_ edge: String, _ text: Binding<String>) async {
        guard !text.wrappedValue.isEmpty else { return }
        timeError = await store.applyTime(edge: edge, text: text.wrappedValue)
        if timeError == nil { text.wrappedValue = "" }
    }

    // MARK: - GIF

    private var gifSizeSection: some View {
        VStack(alignment: .leading, spacing: 8) {
            sectionTitle("Size")
            chips {
                ForEach(Array(catalogue.gif.sizes.enumerated()), id: \.offset) { idx, size in
                    chip("\(size)p", selected: draft.gifSizeIndex == idx, id: "export.gif.size.\(idx)") {
                        store.draft.gifSizeIndex = idx
                        store.scheduleEstimate()
                    }
                }
            }
        }
    }

    private var gifMoreSection: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack {
                sectionTitle("GIF options")
                Spacer()
                Text("Max \(Int(catalogue.gif.maxSeconds))s").font(.caption).foregroundStyle(Theme.tertiary)
            }
            if catalogue.durationFlicks > 0 { gifRange }
            Picker("Frame rate", selection: Binding(
                get: { store.draft.gifRateIndex },
                set: { store.draft.gifRateIndex = $0; store.scheduleEstimate() }
            )) {
                ForEach(Array(catalogue.gif.rates.enumerated()), id: \.offset) { idx, fps in
                    Text("\(fps) fps").tag(idx)
                }
            }
            .pickerStyle(.menu)
            .accessibilityIdentifier("export.gif.fps")
            Picker("Colours", selection: Binding(
                get: { store.draft.gifPaletteIndex },
                set: { store.draft.gifPaletteIndex = $0 }
            )) {
                ForEach(Array(catalogue.gif.palettes.enumerated()), id: \.offset) { idx, count in
                    Text("\(count) colours").tag(idx)
                }
            }
            .pickerStyle(.menu)
            .accessibilityIdentifier("export.gif.colors")
            Picker("Dithering", selection: Binding(
                get: { store.draft.gifDitherIndex },
                set: { store.draft.gifDitherIndex = $0 }
            )) {
                ForEach(catalogue.gif.dithers) { dither in
                    Text(dither.label).tag(dither.index)
                }
            }
            .pickerStyle(.menu)
            .accessibilityIdentifier("export.gif.dither")
        }
    }

    private var gifRange: some View {
        let rates = catalogue.gif.rates
        let fps = Int64(max(rates.indices.contains(draft.gifRateIndex) ? rates[draft.gifRateIndex] : 10, 1))
        let step = Flicks.perSecond / fps, longest = Int64(catalogue.gif.maxSeconds) * fps
        let total = max(1, (catalogue.durationFlicks + step - 1) / step)
        let range = RangeDrag.frames(draft.gifStartFlicks, draft.gifEndFlicks, fps: fps, total: total, longest: longest)
        let (from, to) = (range.lowerBound * step, min(range.upperBound * step, catalogue.durationFlicks))
        return VStack(alignment: .leading, spacing: 10) {
            ExportRangeStrip(store: store, duration: catalogue.durationFlicks, fps: fps, longest: longest, range: range) {
                store.draft.gifStartFlicks = $0.lowerBound * step
                store.draft.gifEndFlicks = min($0.upperBound * step, catalogue.durationFlicks)
                store.scheduleEstimate()
            } commit: {}
            HStack(alignment: .bottom, spacing: 10) {
                timeField("Start", now: from, text: $gifStartText, id: "export.gif.start") { await applyGif(from, to) }
                timeField("End", now: to, text: $gifEndText, id: "export.gif.end") { await applyGif(from, to) }
                Button("Apply") { Task { await applyGif(from, to) } }
                    .buttonStyle(.quiet)
                    .frame(minHeight: 44)
                    .disabled(gifStartText.isEmpty && gifEndText.isEmpty)
                    .accessibilityIdentifier("export.gif.apply")
            }
            if let timeError {
                Text(timeError).font(.caption).foregroundStyle(Theme.error)
            }
        }
    }

    /// An empty field keeps its end where it is.
    private func applyGif(_ from: Int64, _ to: Int64) async {
        guard !gifStartText.isEmpty || !gifEndText.isEmpty else { return }
        func text(_ typed: String, _ now: Int64) -> String { typed.isEmpty ? String(format: "%.9f", Flicks.seconds(now)) : typed }
        timeError = await store.applyGifRange(start: text(gifStartText, from), end: text(gifEndText, to))
        if timeError == nil { (gifStartText, gifEndText) = ("", "") }
    }

    // MARK: - Audio / Subtitles / Frame / Timeline

    private var audioFormatSection: some View {
        VStack(alignment: .leading, spacing: 8) {
            sectionTitle("Audio format")
            Picker("Audio format", selection: Binding(
                get: { store.draft.audioFormat },
                set: { store.draft.audioFormat = $0; store.scheduleEstimate() }
            )) {
                ForEach(catalogue.audioFormats) { fmt in
                    Text(fmt.label).tag(fmt.id)
                }
            }
            .pickerStyle(.segmented)
            .accessibilityIdentifier("export.audio.format")
        }
    }

    private var subtitleFormatSection: some View {
        VStack(alignment: .leading, spacing: 8) {
            sectionTitle("Subtitle format")
            Picker("Subtitle format", selection: Binding(
                get: { store.draft.subtitleFormat },
                set: { store.draft.subtitleFormat = $0; store.scheduleEstimate() }
            )) {
                ForEach(catalogue.subtitleFormats) { fmt in
                    Text(fmt.label).tag(fmt.id)
                }
            }
            .pickerStyle(.segmented)
            .accessibilityIdentifier("export.subtitles.format")
        }
    }

    private func timelineSection(_ destination: ExportDestinationOption) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            if destination.copiesMedia {
                Toggle("Include media files", isOn: Binding(
                    get: { store.draft.includeMedia },
                    set: { store.draft.includeMedia = $0; store.scheduleEstimate() }
                ))
                .accessibilityIdentifier("export.includeMedia")
            }
            if !destination.importSteps.isEmpty {
                VStack(alignment: .leading, spacing: 8) {
                    sectionTitle("Import steps")
                    ForEach(Array(destination.importSteps.enumerated()), id: \.element.id) { index, step in
                        HStack(alignment: .top, spacing: 10) {
                            Text("\(index + 1)")
                                .font(.caption.weight(.bold))
                                .frame(width: 22, height: 22)
                                .background(Theme.raised, in: .circle)
                            VStack(alignment: .leading, spacing: 2) {
                                Text(step.title).font(.subheadline.weight(.medium))
                                Text(step.detail).font(.caption).foregroundStyle(Theme.secondary)
                            }
                        }
                    }
                }
                .padding(12)
                .background(Theme.surface, in: .rect(cornerRadius: 12))
            }
        }
    }

    // MARK: - Loudness & Captions

    private var loudnessSection: some View {
        VStack(alignment: .leading, spacing: 10) {
            Toggle("Normalize loudness", isOn: Binding(
                get: { store.draft.normalizeLoudness },
                set: { store.draft.normalizeLoudness = $0; store.scheduleEstimate() }
            ))
            .accessibilityIdentifier("export.loudness")
            if store.draft.normalizeLoudness {
                HStack(alignment: .bottom, spacing: 10) {
                    ExportNumberField(label: "Target (LUFS)", value: draft.targetLUFS, id: "export.loudness.target") { target in
                        if let target { store.draft.targetLUFS = target; store.scheduleEstimate() }
                    }
                    ExportNumberField(label: "True peak (dBTP)", value: draft.peakDBTP, id: "export.loudness.ceiling") { peak in
                        if let peak { store.draft.peakDBTP = peak; store.scheduleEstimate() }
                    }
                }
                Text(String(format: "Target %g to %g LUFS, peak %g to %g dBTP.", catalogue.lufsMin, catalogue.lufsMax, catalogue.peakMin, catalogue.peakMax))
                    .font(.caption).foregroundStyle(Theme.tertiary)
                chips {
                    ForEach(catalogue.peakCeilings, id: \.self) { ceiling in
                        chip(String(format: "Peak ≤ %.1f", ceiling), selected: draft.peakDBTP == ceiling, id: "export.loudness.ceiling.\(ceiling)") {
                            store.draft.peakDBTP = ceiling
                            store.scheduleEstimate()
                        }
                    }
                }
            }
        }
    }

    private var captionOptionsSection: some View {
        VStack(alignment: .leading, spacing: 10) {
            toggle("Burn in captions", \.burnCaptions, id: "export.burnCaptions")
            toggle("Also export subtitles (.srt)", \.srtSidecar, id: "export.srtSidecar")
            toggle("Also export subtitles (.vtt)", \.vttSidecar, id: "export.vttSidecar")
            if holdsSubtitles(store.currentFormat) {
                toggle("Subtitle track that players can turn on", \.subtitleTrack, id: "export.subtitleTrack")
            }
        }
    }

    private func holdsSubtitles(_ format: ExportFormatOption?) -> Bool { ["mp4", "mov"].contains(format?.fileExtension) }

    private func toggle(_ label: String, _ path: WritableKeyPath<ExportDraft, Bool> & Sendable, id: String) -> some View {
        Toggle(label, isOn: Binding(
            get: { store.draft[keyPath: path] },
            set: { store.draft[keyPath: path] = $0; store.scheduleEstimate() }
        ))
        .accessibilityIdentifier(id)
    }

    // MARK: - File & Summary

    private var fileSection: some View {
        VStack(alignment: .leading, spacing: 8) {
            if !isFrame {
                sectionTitle("File name")
                TextField(catalogue.defaultName, text: Binding(
                    get: { store.draft.name },
                    set: { store.draft.name = $0; store.scheduleEstimate() }
                ))
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .textFieldStyle(.field)
                .accessibilityIdentifier("export.filename")
            }
            HStack {
                Text("Folder on your Mac").font(.subheadline)
                Spacer()
                Menu {
                    Picker("Folder on your Mac", selection: Binding(
                        get: { store.draft.folder },
                        set: { store.draft.folder = $0; store.scheduleEstimate() }
                    )) {
                        ForEach(catalogue.folders) { folder in
                            Text(folder.label).tag(folder.id)
                        }
                        if draft.folder.hasPrefix("mac:"), let name = draft.pickedFolder { Text(name).tag(draft.folder) }
                    }
                    Button("Another folder…", systemImage: "folder") { picksFolder = true }
                        .accessibilityIdentifier("export.folder.other")
                } label: {
                    HStack(spacing: 4) {
                        Text(folderName).lineLimit(1)
                        Image(systemName: "chevron.up.chevron.down").font(.caption2)
                    }
                    .font(.subheadline)
                    .frame(minHeight: 44)
                    .contentShape(.rect)
                }
                .accessibilityLabel("Folder on your Mac, \(folderName)")
                .accessibilityIdentifier("export.folder")
            }
            .frame(minHeight: 44)
            if let est = store.estimate {
                VStack(alignment: .leading, spacing: 4) {
                    Text(est.filename).font(.caption.monospaced()).foregroundStyle(Theme.secondary)
                        .accessibilityIdentifier("export.output.name")
                    HStack(spacing: 12) {
                        if est.width > 0, est.height > 0, isVideo || isGif || isFrame {
                            Text("\(est.width) × \(est.height)").font(.caption.monospacedDigit()).foregroundStyle(Theme.tertiary)
                        }
                        if est.fps > 0, isVideo || isGif {
                            Text("\(est.fps) fps").font(.caption.monospacedDigit()).foregroundStyle(Theme.tertiary)
                        }
                        if est.frames > 0, isVideo || isGif {
                            Text("\(est.frames) frames").font(.caption.monospacedDigit()).foregroundStyle(Theme.tertiary)
                        }
                        Spacer()
                        if let label = est.label {
                            Text(label).font(.caption.weight(.semibold).monospacedDigit()).foregroundStyle(Theme.text)
                                .accessibilityIdentifier("export.estimate")
                        }
                    }
                }
                .padding(12)
                .background(Theme.surface, in: .rect(cornerRadius: 12))
            }
        }
    }

    private var folderName: String {
        catalogue.folders.first { $0.id == draft.folder }?.label ?? draft.pickedFolder ?? "Choose"
    }

    // MARK: - Advanced fields

    private var advancedFields: some View {
        VStack(alignment: .leading, spacing: 12) {
            if isVideo {
                advancedPicker("Format", \.formatIndex, catalogue.formats.map { ($0.index, $0.label) }, id: "export.advanced.format") { index in
                    store.draft.codecIndex = 0
                    if !holdsSubtitles(catalogue.formats.first { $0.index == index }) { store.draft.subtitleTrack = false }
                }
                if let format = store.currentFormat, !store.hasOwnCodec {
                    advancedPicker("Codec", \.codecIndex, format.codecs.map { ($0.index, $0.label) }, id: "export.advanced.codec")
                }
                advancedPicker("Frame rate", \.fpsIndex, catalogue.rates.map { ($0.index, $0.label) }, id: "export.advanced.fps")
                if store.currentCodec?.hasBitrate != false, !store.hasOwnCodec {
                    advancedPicker("Quality", \.qualityIndex, catalogue.quality.map { ($0.index, $0.label) }, id: "export.advanced.quality") { _ in
                        store.draft.bitrate = nil
                    }
                    ExportNumberField(
                        label: "Own bitrate, \(catalogue.bitrateMin) to \(catalogue.bitrateMax) Mbps", placeholder: "From quality",
                        value: draft.bitrate.map(Double.init), id: "export.advanced.bitrate"
                    ) { mbps in
                        store.update {
                            $0.presetID = nil
                            $0.bitrate = mbps.map { max(0, Int($0)) }
                        }
                    }
                }
            }
            toggle("Keep Plastic watermark", \.watermark, id: "export.watermark")
            if store.watermarkClean != nil || store.watermarkMarked != nil {
                HStack(spacing: 8) {
                    if let clean = store.watermarkClean {
                        watermarkTile("Clean", image: clean)
                    }
                    if let marked = store.watermarkMarked {
                        watermarkTile("With watermark", image: marked)
                    }
                }
            }
        }
        .task(id: "\(store.editor.doc.revision) \(store.editor.player.isPlaying ? -1 : store.editor.player.frame)") {
            guard !store.editor.player.isPlaying else { return }
            try? await Task.sleep(for: .milliseconds(300))
            if !Task.isCancelled { await store.loadWatermarkComparison() }
        }
    }

    private func advancedPicker(
        _ label: String, _ path: WritableKeyPath<ExportDraft, Int> & Sendable, _ choices: [(index: Int, label: String)], id: String,
        also: @escaping @MainActor (Int) -> Void = { _ in }
    ) -> some View {
        HStack {
            Text(label).font(.subheadline)
            Spacer()
            Picker(label, selection: Binding(
                get: { store.draft[keyPath: path] },
                set: { index in
                    also(index)
                    store.update {
                        $0.presetID = nil
                        $0[keyPath: path] = index
                    }
                }
            )) {
                ForEach(choices, id: \.index) { choice in
                    Text(choice.label).tag(choice.index)
                }
            }
            .labelsHidden()
            .accessibilityIdentifier(id)
        }
        .frame(minHeight: 44)
    }

    private func watermarkTile(_ label: String, image: UIImage) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            Image(uiImage: image).resizable().scaledToFill().frame(height: 56).clipShape(.rect(cornerRadius: 6))
            Text(label).font(.caption2).foregroundStyle(Theme.tertiary)
        }
        .frame(maxWidth: .infinity)
    }

    // MARK: - Canvas FPS

    private var canvasFPSSection: some View {
        HStack {
            VStack(alignment: .leading, spacing: 2) {
                Text("Project frame rate").font(.subheadline)
                Text("Changes the timeline itself").font(.caption).foregroundStyle(Theme.tertiary)
            }
            Spacer()
            Menu {
                ForEach(catalogue.canvasFPSRates, id: \.self) { rate in
                    Button("\(rate) fps") {
                        guard rate != catalogue.canvasFPS else { return }
                        pendingCanvasFPS = rate
                        showCanvasFPSConfirm = true
                    }
                }
            } label: {
                Text("\(catalogue.canvasFPS) fps")
                    .font(.subheadline.monospacedDigit())
                    .padding(.horizontal, 12)
                    .padding(.vertical, 8)
                    .background(Theme.raised, in: .rect(cornerRadius: 8))
            }
            .frame(minHeight: 44)
            .accessibilityIdentifier("export.canvasFPS")
        }
    }

    // MARK: - Actions

    /// One big button stays in reach below the form.
    private var actionsSection: some View {
        Group {
            if isFrame {
                Button {
                    store.exportFrameToPhotos()
                } label: {
                    Label(store.savingFrame ? "Saving frame…" : "Export frame to Photos", systemImage: "photo.badge.arrow.down")
                        .font(.body.weight(.semibold))
                        .frame(maxWidth: .infinity, minHeight: 48)
                }
                .buttonStyle(.prominent)
                .disabled(store.savingFrame || store.editor.link.phase != .online)
                .accessibilityIdentifier("export.frame.photos")
            } else {
                ExportStartButton(store: store, title: primaryButtonTitle)
                    .accessibilityIdentifier("export.start")
            }
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 8)
        .background(.bar)
    }

    private var primaryButtonTitle: String {
        switch draft.destination {
        case "gif": "Export GIF"
        case "audio": "Export audio"
        case "subtitles": "Export subtitles"
        case "package": "Export package"
        case "fcpxml", "premiere", "edl", "otio": "Export timeline"
        default: "Export"
        }
    }

    // MARK: - Helpers

    private func sectionTitle(_ title: String) -> some View {
        Text(title).font(.caption.weight(.semibold)).foregroundStyle(Theme.tertiary)
    }

    private func chips<Content: View>(@ViewBuilder _ content: () -> Content) -> some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 8) { content() }
        }
    }

    private func chip(_ title: String, selected: Bool, id: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Text(title)
                .font(.subheadline.weight(selected ? .semibold : .regular))
                .foregroundStyle(selected ? Theme.ink : Theme.text)
                .padding(.horizontal, 12)
                .frame(minHeight: 44)
                .background(selected ? Theme.accent : Theme.raised, in: .rect(cornerRadius: 10))
        }
        .buttonStyle(.tap)
        .accessibilityAddTraits(selected ? .isSelected : [])
        .accessibilityIdentifier(id)
    }

    /// Shows the time now, and takes seconds, minutes or hours.
    private func timeField(_ label: String, now: Int64, text: Binding<String>, id: String, submit: @escaping () async -> Void) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(label).font(.caption2).foregroundStyle(Theme.tertiary)
            TextField(exportTime(now), text: text)
                .font(.subheadline.monospacedDigit())
                .textFieldStyle(.field)
                .keyboardType(.numbersAndPunctuation)
                .submitLabel(.done)
                .onSubmit { Task { await submit() } }
                .accessibilityLabel("\(label), now \(exportTime(now))")
                .accessibilityIdentifier(id)
        }
    }
}

/// Starts an export. When the name is taken it asks first, also on a retry.
struct ExportStartButton: View {
    let store: ExportStore
    let title: String
    @State private var askReplace = false

    var body: some View {
        Button {
            Task {
                await store.refreshEstimate()
                if store.estimate?.taken == true { askReplace = true } else { store.startExport() }
            }
        } label: {
            Text(title)
                .font(.body.weight(.semibold))
                .frame(maxWidth: .infinity, minHeight: 48)
        }
        .buttonStyle(.prominent)
        .disabled(store.editor.link.phase != .online)
        .confirmationDialog(
            "“\(store.estimate?.wantedFilename ?? "")” already exists.", isPresented: $askReplace, titleVisibility: .visible
        ) {
            Button("Replace", role: .destructive) { store.startExport(replacing: true) }
            Button("Keep both") { store.startExport() }
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("The existing file stays in place until the new export finishes.")
        }
    }
}

/// Takes a number while it is typed, so a button pressed right after already uses it. The Mac checks the range.
private struct ExportNumberField: View {
    let label: String
    var placeholder = ""
    let value: Double?
    let id: String
    let change: (Double?) -> Void

    @State private var text = ""
    @FocusState private var editing: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(label).font(.caption2).foregroundStyle(Theme.tertiary)
            TextField(placeholder, text: $text)
                .font(.subheadline.monospacedDigit())
                .textFieldStyle(.field)
                .keyboardType(.numbersAndPunctuation)
                .submitLabel(.done)
                .focused($editing)
                .accessibilityLabel(label)
                .accessibilityIdentifier(id)
        }
        .onChange(of: text) { if editing { change(number) } }
        .onChange(of: editing) { if !editing { text = shown } }
        .onChange(of: value, initial: true) { if !editing { text = shown } }
    }

    private var number: Double? {
        Double(text.trimmingCharacters(in: .whitespaces).replacingOccurrences(of: ",", with: ".")).flatMap { abs($0) < 1_000_000 ? $0 : nil }
    }

    private var shown: String { value.map { String(format: "%g", $0) } ?? "" }
}

private struct StillFrameDescription: View {
    let player: Player
    let width: Int
    let height: Int

    var body: some View {
        Text("Renders frame \(player.frame) at full canvas size (\(width) × \(height)) as PNG.")
            .font(.subheadline)
            .foregroundStyle(Theme.secondary)
    }
}
