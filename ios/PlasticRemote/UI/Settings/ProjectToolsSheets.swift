import SwiftUI

/// What needs a decision before or while editing: at most one line, the most urgent one.
struct EditorStatusBanner: View {
    let editor: Editor
    let onOpenMacWindow: () -> Void
    @State private var draft: CrashDraft?
    @State private var missing: [MissingFile] = []
    @State private var sheet: OpeningSheet?
    /// Only when the project opens. Later the banner says it.
    @State private var asksToSave = false

    private enum OpeningSheet: String, Identifiable {
        case draft, missing
        var id: String { rawValue }
    }

    var body: some View {
        VStack(spacing: 0) {
            Color.clear.frame(height: 0)
            banner
        }
        .task(id: "\(editor.loaded) \(editor.macWindow.open)") { await lookForDraft() }
        // From the desk to the sofa: what was not saved there would be missing here, and edits on both sides would clash.
        .onChange(of: editor.loaded, initial: true) { _, loaded in
            let window = editor.macWindow
            asksToSave = loaded && window.open && window.dirty && !window.readOnly && sheet == nil
        }
        .alert("Save your edits on the Mac first?", isPresented: $asksToSave) {
            Button("Save on Mac") { Task { await editor.saveOnMac() } }
            Button("Not now", role: .cancel) {}
        } message: {
            Text("This project is open on your Mac with edits that are not saved. Until they are, you don't see them here.")
        }
        // A relink ends the missing files, and a drive can go away while the project is open.
        .task(id: [editor.loaded ? "loaded" : "", editor.doc.revision] + editor.timeline.missingMedia.sorted()) {
            // Several quick edits need only one answer.
            try? await Task.sleep(for: .milliseconds(300))
            if !Task.isCancelled { await lookForMissing() }
        }
        .sheet(item: $sheet) { sheet in
            switch sheet {
            case .draft: if let draft { CrashDraftSheet(editor: editor, draft: draft) { Task { await lookForDraft() } } }
            case .missing: MissingFilesSheet(editor: editor, items: missing) { Task { await lookForMissing() } }
            }
        }
    }

    @ViewBuilder private var banner: some View {
        let win = editor.macWindow
        if !editor.loaded, let problem = editor.problem {
            BannerCard(symbol: "exclamationmark.triangle.fill", tint: Theme.error, text: "Couldn't open this project. \(problem)",
                       actionTitle: "Retry") { editor.load() }
                .accessibilityIdentifier("editor.openFailure")
        } else if win.readOnly {
            BannerCard(symbol: "lock.fill", tint: Theme.error,
                       text: win.readOnlyReason ?? "This project is read-only. Restart Plastic on your Mac to update before editing.",
                       actionTitle: "Mac Window", action: onOpenMacWindow)
                .accessibilityIdentifier("editor.readonlyBanner")
        } else if let draft {
            BannerCard(symbol: "clock.arrow.circlepath", tint: Theme.warning,
                       text: draft.usable ? "Plastic closed on your Mac with unsaved work." : "An old draft on your Mac no longer fits this project.",
                       actionTitle: "Review") { sheet = .draft }
                .accessibilityIdentifier("editor.draftBanner")
        } else if win.conflictCount > 0 {
            BannerCard(symbol: "exclamationmark.triangle.fill", tint: Theme.warning,
                       text: win.mergeBlocked
                           ? "The Mac window's unsaved edits don't fit the saved project."
                           : "\(win.conflictCount) item\(win.conflictCount == 1 ? "" : "s") changed here and in the Mac window.",
                       actionTitle: "Choose", action: onOpenMacWindow)
                .accessibilityIdentifier("editor.conflictBanner")
        } else if win.open && win.dirty {
            BannerCard(symbol: "macwindow", tint: Theme.accent, text: "Unsaved edits are open in Plastic on your Mac.",
                       actionTitle: "Save on Mac") { Task { await editor.saveOnMac() } }
                .accessibilityIdentifier("editor.dirtyMacBanner")
        } else if !missing.isEmpty {
            BannerCard(symbol: "link.badge.plus", tint: Theme.warning,
                       text: "\(missing.count) file\(missing.count == 1 ? " is" : "s are") missing on your Mac.",
                       actionTitle: "Review") { sheet = .missing }
                .accessibilityIdentifier("editor.missingBanner")
        }
    }

    private func lookForMissing() async {
        guard editor.loaded, let reply = try? await editor.ask("library.missing") else { return }
        missing = (reply["missing"].array ?? []).map(MissingFile.init)
    }

    private func lookForDraft() async {
        guard editor.loaded else { return }
        guard let reply = try? await editor.ask("recovery.get") else { return }
        let found = CrashDraft(reply["draft"])
        // Ask before the first edit. A chat that opens with a draft message has the screen already.
        if let found, found.usable, found.id != draft?.id, editor.initialChatDraft == nil { sheet = .draft }
        draft = found
    }
}

private struct BannerCard: View {
    let symbol: String
    let tint: Color
    let text: String
    let actionTitle: String
    let action: () -> Void
    /// A tap shows all of a long text.
    @State private var isOpen = false

    var body: some View {
        HStack(spacing: 10) {
            Image(systemName: symbol).foregroundStyle(tint)
            Button { isOpen.toggle() } label: {
                Group {
                    if isOpen {
                        ViewThatFits(in: .vertical) {
                            words
                            ScrollView { words }
                        }
                        .frame(maxHeight: 200)
                    } else {
                        words.lineLimit(3)
                    }
                }
                .frame(minHeight: 44)
                .contentShape(.rect)
            }
            .buttonStyle(.plain)
            .accessibilityHint(isOpen ? "Shows less" : "Shows all of it")
            Button(actionTitle, action: action)
                .font(.caption.weight(.semibold))
                .foregroundStyle(tint)
                .frame(minHeight: 44)
        }
        .padding(.horizontal, 12)
        .background(tint.opacity(0.14))
    }

    private var words: some View {
        Text(text).font(.caption).foregroundStyle(Theme.text).multilineTextAlignment(.leading)
            .frame(maxWidth: .infinity, alignment: .leading)
    }
}

struct MacWindowSheet: View {
    let editor: Editor

    @Environment(\.dismiss) private var dismiss
    @State private var busy = false
    @State private var message: String?
    @State private var isError = false
    @State private var confirmDiscard = false
    @State private var confirmClose = false

    var body: some View {
        let win = editor.macWindow
        NavigationStack {
            List {
                Section("Window status") {
                    LabeledContent("Mac window", value: win.open ? "Open" : "Closed")
                    if win.open {
                        LabeledContent("Changes", value: win.dirty ? "Unsaved edits" : "Saved")
                        if let selected = win.selected { LabeledContent("Selected", value: selected) }
                        if let percent = win.exportPercent { LabeledContent("Exporting", value: "\(percent)%") }
                    }
                    // Also without a window, when this Mac can't write the project's version.
                    if win.readOnly { LabeledContent("Access", value: "Read-only") }
                    if let reason = win.readOnlyReason, !reason.isEmpty {
                        Text(reason).font(.caption).foregroundStyle(Theme.error)
                    }
                    if win.startup == "missing" {
                        Text("The window asks what to do about missing files.").font(.caption).foregroundStyle(Theme.warning)
                    } else if win.startup == "recovery" {
                        Text("The window asks about unsaved work from last time. Close this sheet to decide here.").font(.caption).foregroundStyle(Theme.warning)
                    } else if let prompt = win.prompt, !prompt.isEmpty {
                        Text("Dialog open on Mac: \(prompt)").font(.caption).foregroundStyle(Theme.warning)
                    }
                    if win.open, let status = win.status, !status.isEmpty {
                        Text("Last message: \(status)").font(.caption).foregroundStyle(Theme.tertiary).textSelection(.enabled)
                    }
                }
                .listRowBackground(Theme.surface)

                if win.conflictCount > 0 { conflicts(win) }

                Section("Actions") {
                    Button {
                        Task { await run("mac.open", done: win.open ? "Now in front on your Mac" : "Opened on Mac") }
                    } label: {
                        Label(win.open ? "Switch to Mac window" : "Open on Mac", systemImage: "macwindow")
                    }
                    .disabled(busy)
                    .accessibilityIdentifier("macWindow.open")

                    if win.open {
                        Button("Show this spot on the Mac", systemImage: "scope") { Task { await show() } }
                            .disabled(busy || win.startup != nil)
                            .accessibilityIdentifier("macWindow.show")

                        Button {
                            Task { await run("mac.save", done: "Saved on Mac") }
                        } label: {
                            Label("Save on Mac", systemImage: "square.and.arrow.down")
                        }
                        .disabled(busy || win.readOnly || win.conflictCount > 0 || !win.dirty)
                        .accessibilityIdentifier("macWindow.save")

                        if win.dirty && !win.readOnly && !win.mergeBlocked {
                            Button("Discard the window's edits…", systemImage: "trash", role: .destructive) { confirmDiscard = true }
                                .disabled(busy)
                                .accessibilityIdentifier("macWindow.discard")
                        }

                        Button(role: .destructive) {
                            if win.dirty { confirmClose = true } else { Task { await run("mac.close", done: "Closed on Mac") } }
                        } label: {
                            Label(win.dirty ? "Close on Mac…" : "Close on Mac", systemImage: "xmark.square")
                        }
                        .disabled(busy)
                        .accessibilityIdentifier("macWindow.close")
                    }
                }
                .listRowBackground(Theme.surface)

                if busy {
                    Section { ProgressView("Waiting for your Mac…") }
                        .listRowBackground(Theme.surface)
                } else if let message {
                    Section {
                        Text(message).font(.footnote).foregroundStyle(isError ? Theme.error : Theme.waveform)
                            .accessibilityIdentifier("macWindow.message")
                    }
                    .listRowBackground(Theme.surface)
                }
            }
            .scrollContentBackground(.hidden)
            .background(Theme.page)
            .navigationTitle("Mac Window")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Done") { dismiss() } }
            }
            .confirmationDialog("Discard the window's unsaved edits?", isPresented: $confirmDiscard, titleVisibility: .visible) {
                Button("Discard edits", role: .destructive) { Task { await run("mac.discard", done: "Discarded the window's edits") } }
                Button("Cancel", role: .cancel) {}
            } message: {
                Text("All unsaved edits in the Mac window are lost, and its undo steps. The saved project stays.")
            }
            .confirmationDialog("Close the Mac window?", isPresented: $confirmClose, titleVisibility: .visible) {
                if !win.readOnly && win.conflictCount == 0 {
                    Button("Save and close") { Task { await run("mac.close", ["unsaved": "save"], done: "Saved and closed on Mac") } }
                }
                Button("Discard edits and close", role: .destructive) {
                    Task { await run("mac.close", ["unsaved": "discard"], done: "Closed on Mac without saving") }
                }
                Button("Cancel", role: .cancel) {}
            } message: {
                Text("The window has unsaved edits.")
            }
            // An event brings the state without names, so ask again for those.
            .task(id: "\(win.open)|\(win.dirty)|\(win.readOnly)|\(win.conflictCount)|\(win.mergeBlocked)") {
                await editor.refreshMacWindow()
            }
        }
    }

    private func conflicts(_ win: MacWindowState) -> some View {
        Section {
            Names(win.conflictNames)
            if win.mergeBlocked {
                Button("Discard the window's edits…", systemImage: "trash", role: .destructive) { confirmDiscard = true }
                    .disabled(busy)
                    .accessibilityIdentifier("macWindow.discardBlocked")
            } else {
                Button("Keep the window's version", systemImage: "macwindow") {
                    Task { await run("mac.keep_yours", done: "Saved the window's version") }
                }
                .disabled(busy)
                .accessibilityIdentifier("macWindow.keepYours")
                Button("Keep the saved version", systemImage: "checkmark.circle") {
                    Task { await run("mac.take_theirs", done: "Kept the saved version") }
                }
                .disabled(busy)
                .accessibilityIdentifier("macWindow.takeTheirs")
            }
        } header: {
            Text("Changed on both sides")
        } footer: {
            Text(win.mergeBlocked
                 ? "These edits don't fit together. The saved project, with your iPhone edits, stays as it is."
                 : "The saved version has your iPhone edits. The choice is only for these items; all other edits stay.")
        }
        .listRowBackground(Theme.surface)
    }

    private func show() async {
        var params: JSON = ["frame": .int(editor.player.frame)]
        if let lead = editor.lead { params["item"] = .string(lead) }
        await run("mac.show", params, done: "Shown on your Mac")
    }

    private func run(_ method: String, _ params: JSON = [:], done: String) async {
        busy = true
        defer { busy = false }
        do {
            _ = try await editor.ask(method, params)
            message = done
            isError = false
        } catch {
            message = error.localizedDescription
            isError = true
        }
        await editor.refreshMacWindow()
    }
}

/// Names in list rows. Two clips can have the same name.
private struct Names: View {
    let names: [String]
    init(_ names: [String]) { self.names = names }

    var body: some View {
        ForEach(names.indices, id: \.self) { Text(names[$0]).font(.subheadline) }
    }
}

/// Decides about unsaved work that a crash left on the Mac.
private struct CrashDraftSheet: View {
    let editor: Editor
    let draft: CrashDraft
    let onDone: () -> Void

    @Environment(\.dismiss) private var dismiss
    @State private var busy = false
    @State private var error: String?
    @State private var confirmDiscard = false

    var body: some View {
        NavigationStack {
            List {
                Section {
                    Text(draft.usable
                         ? "Plastic closed on your Mac before this work was saved. You can add it to the project and undo that afterwards."
                         : draft.reason)
                        .font(.subheadline)
                    if let written = draft.written { LabeledContent("Last change", value: written.formatted(date: .abbreviated, time: .shortened)) }
                }
                .listRowBackground(Theme.surface)
                if !draft.changes.isEmpty {
                    Section("What it holds") { Names(draft.changes) }
                        .listRowBackground(Theme.surface)
                }
                if !draft.conflicts.isEmpty {
                    Section {
                        Names(draft.conflicts)
                    } header: {
                        Text("Also changed since")
                    } footer: {
                        Text("The draft replaces the newer version of these.")
                    }
                    .listRowBackground(Theme.surface)
                }
                if let error {
                    Section { Text(error).font(.footnote).foregroundStyle(Theme.error) }.listRowBackground(Theme.surface)
                }
                Section {
                    if draft.usable {
                        Button { Task { await apply() } } label: { Text("Use the draft").frame(maxWidth: .infinity, minHeight: 44) }
                            .buttonStyle(.prominent)
                            .accessibilityIdentifier("draft.use")
                    }
                    Button("Discard the draft…", role: .destructive) { confirmDiscard = true }
                        .frame(minHeight: 44)
                        .accessibilityIdentifier("draft.discard")
                }
                .disabled(busy)
                .listRowBackground(Theme.surface)
            }
            .scrollContentBackground(.hidden)
            .background(Theme.page)
            .navigationTitle("Unsaved work")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Later") { dismiss() }.accessibilityIdentifier("draft.later") }
            }
            .confirmationDialog("Discard this draft?", isPresented: $confirmDiscard, titleVisibility: .visible) {
                Button("Discard draft", role: .destructive) { Task { await discard() } }
                Button("Keep draft", role: .cancel) {}
            } message: {
                Text("Only the unsaved work goes. The project stays as it is.")
            }
        }
    }

    private func apply() async {
        await work { try await editor.perform("edit.recovery.apply", ["draft": .string(draft.id)]) }
    }

    private func discard() async {
        await work { try await editor.ask("recovery.discard", ["draft": .string(draft.id)]) }
    }

    private func work(_ action: () async throws -> JSON) async {
        busy = true
        defer { busy = false }
        do {
            _ = try await action()
            onDone()
            dismiss()
        } catch {
            self.error = error.localizedDescription
        }
    }
}

private struct MissingFile: Identifiable {
    let id: String
    let name: String
    let clips: [String]

    init(_ json: JSON) {
        id = json["id"].string ?? ""
        name = json["name"].string ?? id
        clips = (json["clips"].array ?? []).compactMap(\.string)
    }
}

/// Names the files that the Mac can't find, and the clips that need them.
private struct MissingFilesSheet: View {
    let editor: Editor
    let items: [MissingFile]
    let onChanged: () -> Void

    @Environment(\.dismiss) private var dismiss
    @State private var confirmRemove = false
    @State private var showFind = false

    var body: some View {
        NavigationStack {
            List {
                Section {
                    ForEach(items) { item in
                        VStack(alignment: .leading, spacing: 3) {
                            Text(item.name).font(.subheadline.weight(.medium))
                            Text(item.clips.isEmpty ? "Not on the timeline" : "Used by \(item.clips.formatted(.list(type: .and)))")
                                .font(.caption).foregroundStyle(Theme.tertiary)
                        }
                    }
                } footer: {
                    Text("Connect the drive that holds them, or open a file in Media to replace it.")
                }
                .listRowBackground(Theme.surface)
                Section {
                    Button("Find on your Mac", systemImage: "magnifyingglass") { showFind = true }
                        .disabled(editor.macWindow.readOnly)
                        .accessibilityIdentifier("missing.find")
                    Button("Remove these files and their clips…", role: .destructive) { confirmRemove = true }
                        .disabled(editor.macWindow.readOnly)
                        .accessibilityIdentifier("missing.remove")
                }
                .listRowBackground(Theme.surface)
            }
            .scrollContentBackground(.hidden)
            .background(Theme.page)
            .navigationTitle("Missing files")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Done") { dismiss() } }
            }
            .sheet(isPresented: $showFind, onDismiss: { onChanged(); dismiss() }) { FindMissingSheet(editor: editor) }
            .confirmationDialog("Remove \(items.count) missing file\(items.count == 1 ? "" : "s") and their clips?",
                                isPresented: $confirmRemove, titleVisibility: .visible) {
                Button("Remove", role: .destructive) {
                    editor.run("edit.media.remove_missing", done: "Removed missing files") { _ in onChanged() }
                    dismiss()
                }
                Button("Cancel", role: .cancel) {}
            } message: {
                Text("You can undo this.")
            }
        }
    }
}

struct HistorySheet: View {
    let editor: Editor

    @Environment(\.dismiss) private var dismiss
    @State private var revisions: [HistoryRevision] = []
    @State private var loading = true
    @State private var error: String?
    @State private var pendingRestore: HistoryRevision?

    var body: some View {
        NavigationStack {
            List {
                if let error, !revisions.isEmpty {
                    Text(error).font(.footnote).foregroundStyle(Theme.error).listRowBackground(Theme.surface)
                }
                ForEach(revisions) { rev in
                    HStack(spacing: 12) {
                        VStack(alignment: .leading, spacing: 3) {
                            Text(rev.label).font(.subheadline.weight(.medium)).lineLimit(2)
                            HStack(spacing: 6) {
                                Text("Rev \(rev.rev)")
                                Text("· \(rev.writer)")
                                if let date = rev.date {
                                    Text("· \(date.formatted(.relative(presentation: .named)))")
                                }
                            }
                            .font(.caption).foregroundStyle(Theme.tertiary)
                            Text("\(rev.items) items · \(clockText(rev.durationSecs))")
                                .font(.caption2).foregroundStyle(Theme.tertiary)
                        }
                        Spacer()
                        Button("Restore") { pendingRestore = rev }
                            .buttonStyle(.bordered)
                            .controlSize(.small)
                            .frame(minHeight: 44)
                            .disabled(editor.macWindow.readOnly)
                            .accessibilityIdentifier("history.restore.\(rev.rev)")
                    }
                    .listRowBackground(Theme.surface)
                }
            }
            .scrollContentBackground(.hidden)
            .background(Theme.page)
            .overlay {
                if loading && revisions.isEmpty { ProgressView("Loading history…") }
                else if let error, revisions.isEmpty {
                    ContentUnavailableView("Couldn't load history", systemImage: "clock.arrow.circlepath", description: Text(error))
                } else if revisions.isEmpty {
                    ContentUnavailableView("No saved revisions", systemImage: "clock", description: Text("Revisions appear here each time the project is saved."))
                }
            }
            .navigationTitle("Project History")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Done") { dismiss() } }
            }
            .confirmationDialog(
                "Restore revision \(pendingRestore?.rev ?? 0)?",
                isPresented: Binding(get: { pendingRestore != nil }, set: { if !$0 { pendingRestore = nil } }),
                titleVisibility: .visible
            ) {
                Button("Restore") {
                    if let target = pendingRestore { Task { await restore(target) } }
                }
                Button("Cancel", role: .cancel) { pendingRestore = nil }
            } message: {
                Text("This brings back the timeline, frame size and frame rate of \"\(pendingRestore?.label ?? "")\". You can undo it afterwards.")
            }
            .task { await load() }
        }
    }

    private func load() async {
        loading = true
        defer { loading = false }
        do {
            let reply = try await editor.ask("history.list")
            revisions = (reply["revisions"].array ?? []).map(HistoryRevision.init)
            error = nil
        } catch {
            self.error = error.localizedDescription
        }
    }

    private func restore(_ rev: HistoryRevision) async {
        pendingRestore = nil
        do {
            _ = try await editor.perform("edit.history.restore", ["rev": .int(rev.rev)])
            editor.notice = Editor.Notice(text: "Restored revision \(rev.rev)")
            await load()
            dismiss()
        } catch {
            self.error = error.localizedDescription
        }
    }
}

struct VerifySheet: View {
    let editor: Editor

    @Environment(\.dismiss) private var dismiss
    @State private var scriptDiff = false
    @State private var noRetakes = false
    @State private var allowHeal = false
    @State private var onlyRange = false
    @State private var rates: [Int64] = []
    @State private var rate: Int64?
    @State private var activeJobID: String?
    @State private var report: VerifyReport?
    @State private var error: String?

    private var activeJob: Job? { editor.jobs.job(activeJobID) }

    var body: some View {
        NavigationStack {
            List {
                Section("Checks") {
                    Toggle("Compare speech with captions (slow)", isOn: $scriptDiff)
                    Toggle("Skip retake checks", isOn: $noRetakes)
                    if let range = editor.player.range {
                        Toggle("Only In to Out (\(timecode(range.lowerBound, fps: editor.doc.canvas.fps)) – \(timecode(range.upperBound, fps: editor.doc.canvas.fps)))", isOn: $onlyRange)
                            .accessibilityIdentifier("verify.range")
                    }
                    if !rates.isEmpty {
                        Picker("Delivery rate", selection: $rate) {
                            Text("Default").tag(Int64?.none)
                            ForEach(rates, id: \.self) { Text("\($0) fps").tag(Int64?.some($0)) }
                        }
                        .accessibilityIdentifier("verify.rate")
                    }
                    Button {
                        Task { await runVerify(fixJoins: false) }
                    } label: {
                        Label("Run Verify", systemImage: "checkmark.shield")
                    }
                    .disabled(activeJob?.isRunning == true)
                    .accessibilityIdentifier("verify.run")
                }
                .listRowBackground(Theme.surface)

                if let job = activeJob {
                    Section("Progress") {
                        JobRow(job: job, store: editor.jobs)
                    }
                    .listRowBackground(Theme.surface)
                }

                if let report {
                    Section("Summary") {
                        HStack(spacing: 12) {
                            Image(systemName: report.ok ? "checkmark.seal.fill" : "exclamationmark.triangle.fill")
                                .font(.title2)
                                .foregroundStyle(report.ok ? Theme.waveform : Theme.error)
                            VStack(alignment: .leading, spacing: 2) {
                                Text(report.ok ? "Ready to export" : "Problems found")
                                    .font(.headline)
                                Text("\(report.errors) errors · \(report.warnings) warnings")
                                    .font(.caption).foregroundStyle(Theme.tertiary)
                                if report.fixedJoins > 0 || report.fixedFlashes > 0 {
                                    Text("Fixed \(report.fixedJoins) joins and \(report.fixedFlashes) flashes.")
                                        .font(.caption).foregroundStyle(Theme.waveform)
                                }
                            }
                        }
                        if !editor.macWindow.readOnly {
                            Toggle("Allow healing cuts", isOn: $allowHeal)
                            Button {
                                Task { await runVerify(fixJoins: true) }
                            } label: {
                                Label("Fix joins & flashes", systemImage: "wand.and.stars")
                            }
                            .disabled(activeJob?.isRunning == true)
                            .accessibilityIdentifier("verify.fixJoins")
                        }
                    }
                    .listRowBackground(Theme.surface)

                    if !report.items.isEmpty {
                        Section("Problems") {
                            ForEach(report.items) { issue in
                                Button {
                                    jump(to: issue)
                                } label: {
                                    VStack(alignment: .leading, spacing: 4) {
                                        HStack {
                                            Image(systemName: issue.severity == "error" ? "xmark.circle.fill" : "exclamationmark.triangle.fill")
                                                .foregroundStyle(issue.severity == "error" ? Theme.error : Theme.warning)
                                            Text(issue.message).font(.subheadline).foregroundStyle(Theme.text).multilineTextAlignment(.leading)
                                            Spacer()
                                            if let frame = issue.frame {
                                                Text(timecode(frame, fps: editor.doc.canvas.fps))
                                                    .font(.caption.monospacedDigit())
                                                    .foregroundStyle(Theme.accent)
                                            }
                                        }
                                        if !issue.fix.isEmpty {
                                            Text(issue.fix).font(.caption).foregroundStyle(Theme.tertiary).multilineTextAlignment(.leading)
                                        }
                                    }
                                    .padding(.vertical, 2)
                                }
                                .accessibilityIdentifier("verify.issue")
                            }
                        }
                        .listRowBackground(Theme.surface)
                    }
                }

                if let error {
                    Section {
                        Text(error).font(.footnote).foregroundStyle(Theme.error)
                    }
                    .listRowBackground(Theme.surface)
                }
            }
            .scrollContentBackground(.hidden)
            .background(Theme.page)
            .navigationTitle("Verify Project")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Done") { dismiss() } }
            }
            .onChange(of: activeJob?.json) { _, _ in
                guard let job = activeJob else { return }
                if job.isDone { report = VerifyReport(job.result) }
                else if job.isFailed { error = job.detail }
            }
            .task { rates = ((try? await editor.link.ask("verify.options", repeats: true))?["fps"].array ?? []).compactMap(\.int) }
        }
    }

    private func runVerify(fixJoins: Bool) async {
        error = nil
        do {
            var params: JSON = ["project": .string(editor.id), "no_retakes": .bool(noRetakes)]
            if fixJoins {
                params["allow_heal"] = .bool(allowHeal)
            } else {
                params["script_diff"] = .bool(scriptDiff)
            }
            if let rate { params["fps"] = .int(rate) }
            if onlyRange, let range = editor.player.range {
                let fps = Double(max(editor.doc.canvas.fps, 1))
                params["from_time"] = .number(Double(range.lowerBound) / fps)
                params["to_time"] = .number(Double(range.upperBound) / fps)
            }
            let method = fixJoins ? "verify.fix_joins" : "verify.run"
            let job = try await editor.jobs.start(method, params)
            activeJobID = job.id
        } catch {
            self.error = error.localizedDescription
        }
    }

    private func jump(to issue: VerifyIssue) {
        if let frame = issue.frame {
            editor.player.seek(frame)
        } else if let secs = issue.timeSecs {
            editor.player.seek(Int64((secs * Double(editor.doc.canvas.fps)).rounded()))
        }
        if let itemID = issue.item, editor.doc.item(itemID) != nil {
            editor.selection = [itemID]
        }
        dismiss()
    }
}

struct ProxiesSheet: View {
    let editor: Editor

    @Environment(\.dismiss) private var dismiss
    @State private var rows: [ProxyRow] = []
    @State private var resolutions: [Int64] = []
    @State private var resolution: Int64 = 1080
    @State private var activeJobID: String?
    @State private var error: String?
    @State private var loading = true

    private var activeJob: Job? { editor.jobs.job(activeJobID) }

    var body: some View {
        NavigationStack {
            List {
                if let job = activeJob {
                    Section("Progress") {
                        JobRow(job: job, store: editor.jobs)
                    }
                    .listRowBackground(Theme.surface)
                }

                Section {
                    Picker("Resolution", selection: $resolution) {
                        ForEach(resolutions, id: \.self) { Text("\($0)p").tag($0) }
                    }
                    .pickerStyle(.segmented)
                    Button("Build proxies for all videos") {
                        Task { await build(media: nil) }
                    }
                    .disabled(activeJob?.isRunning == true || rows.isEmpty)
                    Button("Prune stale proxies") {
                        Task { await prune() }
                    }
                    .disabled(activeJob?.isRunning == true)
                }
                .listRowBackground(Theme.surface)

                Section("Videos") {
                    ForEach(rows) { row in
                        HStack {
                            VStack(alignment: .leading, spacing: 2) {
                                Text(row.name).font(.subheadline.weight(.medium)).lineLimit(1)
                                Text(statusLabel(row)).font(.caption).foregroundStyle(statusColor(row))
                            }
                            Spacer()
                            if row.status == "ready" {
                                Button("Remove", role: .destructive) { Task { await remove(row.id) } }
                                    .buttonStyle(.bordered)
                                    .frame(minHeight: 44)
                                    .disabled(activeJob?.isRunning == true)
                            } else if row.status != "missing" {
                                Button("Build") { Task { await build(media: [row.id]) } }
                                    .buttonStyle(.bordered)
                                    .frame(minHeight: 44)
                                    .disabled(activeJob?.isRunning == true)
                            }
                        }
                    }
                }
                .listRowBackground(Theme.surface)

                if let error {
                    Section { Text(error).font(.footnote).foregroundStyle(Theme.error) }
                        .listRowBackground(Theme.surface)
                }
            }
            .scrollContentBackground(.hidden)
            .background(Theme.page)
            .overlay {
                if loading && rows.isEmpty { ProgressView() }
                else if rows.isEmpty {
                    ContentUnavailableView("No video clips", systemImage: "film")
                }
            }
            .navigationTitle("Editing Proxies")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Done") { dismiss() } }
            }
            .onChange(of: activeJob?.json) { _, _ in
                if activeJob?.isDone == true { Task { await load() } }
            }
            .task { await load() }
        }
    }

    private func statusLabel(_ row: ProxyRow) -> String {
        switch row.status {
        case "ready": row.resolution.map { "Ready (\($0)p)" } ?? "Ready"
        case "stale": "Out of date"
        case "missing": "Source missing"
        default: "No proxy"
        }
    }

    private func statusColor(_ row: ProxyRow) -> Color {
        switch row.status {
        case "ready": Theme.waveform
        case "stale": Theme.warning
        case "missing": Theme.error
        default: Theme.tertiary
        }
    }

    private func load() async {
        loading = true
        defer { loading = false }
        do {
            let reply = try await editor.ask("proxies.status")
            rows = (reply["proxies"].array ?? []).map(ProxyRow.init)
            resolutions = (reply["resolutions"].array ?? []).compactMap(\.int)
            if !resolutions.contains(resolution), let last = resolutions.last { resolution = last }
            error = nil
        } catch {
            self.error = error.localizedDescription
        }
    }

    private func build(media: [String]?) async {
        do {
            var params: JSON = ["project": .string(editor.id), "res": .int(resolution)]
            if let media { params["media"] = .array(media.map(JSON.string)) }
            let job = try await editor.jobs.start("proxies.build", params)
            activeJobID = job.id
        } catch {
            self.error = error.localizedDescription
        }
    }

    private func remove(_ id: String) async {
        do {
            _ = try await editor.ask("proxies.remove", ["media": .string(id)])
            await load()
        } catch {
            self.error = error.localizedDescription
        }
    }

    private func prune() async {
        do {
            _ = try await editor.ask("proxies.prune")
            await load()
        } catch {
            self.error = error.localizedDescription
        }
    }
}

struct PackageProjectSheet: View {
    let editor: Editor

    @Environment(\.dismiss) private var dismiss
    @State private var activeJobID: String?
    @State private var packageURL: URL?
    @State private var showShare = false
    @State private var downloading = false
    @State private var error: String?

    private var activeJob: Job? { editor.jobs.job(activeJobID) }

    var body: some View {
        NavigationStack {
            List {
                Section {
                    Text("Creates a portable .plasticproj copy containing your timeline and media so you can archive or share it.")
                        .font(.footnote).foregroundStyle(Theme.secondary)
                    Button("Create portable copy") {
                        Task { await create() }
                    }
                    .buttonStyle(.prominent)
                    .disabled(activeJob?.isRunning == true || downloading)
                    .accessibilityIdentifier("package.create")
                }
                .listRowBackground(Theme.surface)

                if let job = activeJob {
                    Section("Progress") {
                        JobRow(job: job, store: editor.jobs)
                    }
                    .listRowBackground(Theme.surface)
                }

                if downloading {
                    Section { ProgressView("Downloading archive…") }
                        .listRowBackground(Theme.surface)
                }

                if let packageURL {
                    Section("Ready") {
                        if let missing = activeJob?.result["missing"].array?.compactMap(\.string), !missing.isEmpty {
                            Text("Not in the copy, because your Mac can't find them: \(missing.formatted(.list(type: .and))).")
                                .font(.footnote).foregroundStyle(Theme.warning)
                                .accessibilityIdentifier("package.missing")
                        }
                        Button("Save or Share \(packageURL.lastPathComponent)", systemImage: "square.and.arrow.up") {
                            showShare = true
                        }
                        .accessibilityIdentifier("package.share")
                    }
                    .listRowBackground(Theme.surface)
                }

                if let error {
                    Section { Text(error).font(.footnote).foregroundStyle(Theme.error) }
                        .listRowBackground(Theme.surface)
                }
            }
            .scrollContentBackground(.hidden)
            .background(Theme.page)
            .navigationTitle("Portable Copy")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Done") { dismiss() } }
            }
            .sheet(isPresented: $showShare) {
                if let packageURL { ExportShareSheet(url: packageURL) }
            }
            .onChange(of: activeJob?.json) { _, _ in
                guard let job = activeJob, job.isDone, let path = job.result["url"].string, let name = job.result["name"].string else { return }
                Task { await download(path: path, name: name) }
            }
        }
    }

    private func create() async {
        error = nil
        packageURL = nil
        do {
            let job = try await editor.jobs.start("package.create", ["project": .string(editor.id)])
            activeJobID = job.id
        } catch {
            self.error = error.localizedDescription
        }
    }

    private func download(path: String, name: String) async {
        guard !downloading else { return }
        downloading = true
        defer { downloading = false }
        do {
            guard let web = editor.link.web, let job = activeJobID else { throw MacLink.Offline() }
            // In the background and with resume, because an archive can be many gigabytes.
            packageURL = try await ExportDownloader.shared.fetch(id: "package-\(job)", path: path, name: name, web: web)
        } catch is CancellationError {
        } catch {
            self.error = error.localizedDescription
        }
    }
}

struct MotionTemplatesSheet: View {
    let editor: Editor

    @Environment(\.dismiss) private var dismiss
    @State private var templates: [MotionTemplate] = []
    @State private var loading = true
    @State private var error: String?

    var body: some View {
        NavigationStack {
            List {
                ForEach(templates) { template in
                    NavigationLink {
                        MotionTemplateFormView(editor: editor, template: template) { dismiss() }
                    } label: {
                        VStack(alignment: .leading, spacing: 3) {
                            Text(template.name).font(.headline)
                            if !template.summary.isEmpty {
                                Text(template.summary).font(.caption).foregroundStyle(Theme.tertiary).lineLimit(2)
                            }
                        }
                    }
                    .listRowBackground(Theme.surface)
                }
            }
            .scrollContentBackground(.hidden)
            .background(Theme.page)
            .overlay {
                if loading && templates.isEmpty { ProgressView("Loading templates…") }
                else if let error, templates.isEmpty {
                    ContentUnavailableView("Couldn't load templates", systemImage: "sparkles", description: Text(error))
                } else if templates.isEmpty {
                    ContentUnavailableView("No templates available", systemImage: "sparkles")
                }
            }
            .navigationTitle("Motion Templates")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Done") { dismiss() } }
            }
            .task { await load() }
        }
    }

    private func load() async {
        loading = true
        defer { loading = false }
        do {
            let reply = try await editor.link.ask("motion.list", repeats: true)
            templates = (reply["templates"].array ?? []).map(MotionTemplate.init)
            error = nil
        } catch {
            self.error = error.localizedDescription
        }
    }
}

private struct MotionTemplateFormView: View {
    let editor: Editor
    let template: MotionTemplate
    let onDone: () -> Void

    @State private var values: [String: String] = [:]
    @State private var durationText = ""
    @State private var activeJobID: String?
    @State private var error: String?

    private var activeJob: Job? { editor.jobs.job(activeJobID) }

    var body: some View {
        Form {
            Section("Parameters") {
                ForEach(template.params) { param in
                    let text = Binding(get: { values[param.name] ?? param.defaultText }, set: { values[param.name] = $0 })
                    VStack(alignment: .leading, spacing: 4) {
                        if param.choices.isEmpty {
                            Text(param.name).font(.caption.weight(.medium)).foregroundStyle(Theme.secondary)
                            TextField(param.name, text: text, axis: param.isLong ? .vertical : .horizontal)
                                .font(param.isLong ? .footnote.monospaced() : .body)
                                .lineLimit(param.isLong ? 8 : 1)
                                .textInputAutocapitalization(param.isLong ? .never : .sentences)
                                .autocorrectionDisabled(param.isLong)
                                .accessibilityLabel(param.name)
                                .accessibilityIdentifier("motion.field.\(param.name)")
                        } else {
                            Picker(param.name, selection: text) { ForEach(param.choices, id: \.self) { Text($0).tag($0) } }
                                .accessibilityIdentifier("motion.field.\(param.name)")
                        }
                        if !param.description.isEmpty {
                            Text(param.description).font(.caption2).foregroundStyle(Theme.tertiary)
                        }
                    }
                }
                LabeledContent("Seconds") {
                    TextField("Seconds", text: $durationText)
                        .keyboardType(.decimalPad)
                        .multilineTextAlignment(.trailing)
                        .accessibilityIdentifier("motion.duration")
                }
            }
            .listRowBackground(Theme.surface)

            Section {
                Button("Place at playhead") { Task { await place() } }
                    .buttonStyle(.prominent)
                    .disabled(activeJob?.isRunning == true)
                    .accessibilityIdentifier("motion.place")
            }
            .listRowBackground(Theme.surface)

            if let job = activeJob {
                Section("Progress") { JobRow(job: job, store: editor.jobs) }
                    .listRowBackground(Theme.surface)
            }
            if let error {
                Section { Text(error).font(.footnote).foregroundStyle(Theme.error) }
                    .listRowBackground(Theme.surface)
            }
        }
        .scrollContentBackground(.hidden)
        .background(Theme.page)
        .navigationTitle(template.name)
        .navigationBarTitleDisplayMode(.inline)
        .onAppear {
            if durationText.isEmpty, let seconds = template.defaultDuration { durationText = seconds.formatted(.number.grouping(.never)) }
        }
        .onChange(of: activeJob?.json) { _, _ in
            if let job = activeJob, job.isDone {
                editor.notice = Editor.Notice(text: "Added \(template.name)")
                if let item = job.result["item"].string, editor.doc.item(item) != nil { editor.selection = [item] }
                onDone()
            } else if activeJob?.isFailed == true {
                error = activeJob?.detail
            }
        }
    }

    private func place() async {
        error = nil
        do {
            // The Mac fills in the default of every field that was not touched.
            var changed: [String: JSON] = [:]
            for param in template.params {
                if let text = values[param.name], text != param.defaultText { changed[param.name] = try param.value(text) }
            }
            var request: JSON = [
                "project": .string(editor.id),
                "template": .string(template.id),
                "at": .number(Flicks.seconds(editor.playhead)),
                "params": .object(changed),
            ]
            if !durationText.isEmpty {
                guard let seconds = Double(durationText.replacingOccurrences(of: ",", with: ".")), seconds > 0 else {
                    throw MacLink.MacError(errorDescription: "Enter the length in seconds.")
                }
                request["duration"] = .number(seconds)
            }
            let job = try await editor.jobs.start("motion.new", request)
            activeJobID = job.id
        } catch {
            self.error = error.localizedDescription
        }
    }
}
