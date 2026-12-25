import SwiftUI

struct SettingsView: View {
    let link: MacLink
    let canMoveLibrary: Bool

    @Environment(\.dismiss) private var dismiss
    @State private var settings: SettingsSnapshot?
    @State private var agents: [AgentRow] = []
    @State private var brewAvailable = false
    @State private var checkingAgents = false
    @State private var checkingFirewall = false
    @State private var firewallMessage: String?
    @State private var extraDraft = ""
    @State private var agentToolsPreview: [(label: String, targets: [(short: String, full: String)])]?
    @State private var agentToolsPlan = ""
    @State private var agentToolsInstaller: String?
    @State private var readingTools = false
    @State private var agentToolsError: String?
    @State private var agentsError: String?
    @State private var installing: AgentRow?
    @State private var unpairing: PairedDeviceRow?
    @State private var checkingUpdate = false
    @State private var updateMessage: String?
    @State private var showFullToolPaths = false
    @State private var showToolInstallConfirm = false
    @State private var confirmUnpair = false
    @State private var showStorage = false
    @State private var showDoctor = false
    @State private var showShortcuts = false
    @State private var showDocs = false
    @State private var showJobs = false
    @State private var showFonts = false
    @State private var error: String?
    @State private var notice: Editor.Notice?
    @State private var jobs: JobStore
    @State private var activeJobID: String?

    init(link: MacLink, canMoveLibrary: Bool = false) {
        self.link = link
        self.canMoveLibrary = canMoveLibrary
        _jobs = State(initialValue: JobStore(link: link))
    }

    private var versionMismatch: String? {
        VersionCheck.mismatch(macProtocol: settings?.protocolVersion ?? link.macProtocol)
    }

    var body: some View {
        NavigationStack {
            List {
                if let mismatch = versionMismatch {
                    Section {
                        Label(mismatch, systemImage: "exclamationmark.triangle.fill")
                            .font(.subheadline)
                            .foregroundStyle(Theme.warning)
                            .accessibilityIdentifier("settings.versionMismatch")
                    }
                    .listRowBackground(Theme.surface)
                }

                if settings == nil, link.phase != .online {
                    LinkSections(link: link)
                    Section {
                        Button("Unpair this iPhone", role: .destructive) { confirmUnpair = true }.accessibilityIdentifier("settings.unpairOffline")
                    } footer: { Text("Your Mac keeps this iPhone in its list until you remove it there, in Settings › iPhone.") }
                    .listRowBackground(Theme.surface)
                }

                if let settings {
                    Section("This Mac") {
                        LabeledContent("Name", value: settings.macName)
                        LabeledContent("Address in use", value: link.currentHost ?? "Not connected")
                        if let delay = link.delay {
                            LabeledContent("Delay", value: "\(Int(delay.rounded())) ms")
                        }
                        LabeledContent("Mac version", value: settings.macVersion)
                        LabeledContent("iPhone version", value: VersionCheck.appVersion)
                        LabeledContent("Protocol", value: "\(settings.protocolVersion)")
                        Button {
                            Task { await checkFirewall() }
                        } label: {
                            HStack {
                                Text("Check firewall")
                                Spacer()
                                if checkingFirewall { ProgressView().controlSize(.small) }
                            }
                        }
                        if let firewallMessage {
                            Text(firewallMessage).font(.caption).foregroundStyle(Theme.secondary)
                        }
                        Button {
                            Task { await checkUpdate() }
                        } label: {
                            HStack {
                                Text("Check for a Mac update")
                                Spacer()
                                if checkingUpdate { ProgressView().controlSize(.small) }
                            }
                        }
                        .disabled(checkingUpdate)
                        .accessibilityIdentifier("settings.checkUpdate")
                        if let updateMessage {
                            Text(updateMessage).font(.caption).foregroundStyle(Theme.secondary)
                        }
                    }
                    .listRowBackground(Theme.surface)

                    Section("Your addresses") {
                        ForEach(settings.extraAddresses, id: \.self) { addr in
                            HStack {
                                Text(addr).font(.footnote.monospaced())
                                Spacer()
                                Button("Remove", role: .destructive) {
                                    Task { await removeAddress(addr) }
                                }
                                .buttonStyle(.borderless)
                                .frame(minHeight: 44)
                            }
                        }
                        HStack {
                            TextField("Host or host:port", text: $extraDraft)
                                .textInputAutocapitalization(.never)
                                .autocorrectionDisabled()
                                .accessibilityIdentifier("settings.addressField")
                            Button("Add") {
                                Task { await addAddress() }
                            }
                            .buttonStyle(.borderless)
                            .disabled(extraDraft.trimmingCharacters(in: .whitespaces).isEmpty)
                            .frame(minHeight: 44)
                            .accessibilityIdentifier("settings.addressAdd")
                        }
                        Text("Optional extra addresses such as a tunnel or port forward.")
                            .font(.caption).foregroundStyle(Theme.tertiary)
                    }
                    .listRowBackground(Theme.surface)

                    Section("Power & preview") {
                        Toggle("Keep Mac awake on power", isOn: Binding(
                            get: { settings.stayAwake },
                            set: { newValue in Task { await setAwake(newValue) } }
                        ))
                        .accessibilityIdentifier("settings.keepAwake")

                        Picker("Preview quality", selection: Binding(
                            get: { settings.previewQuality },
                            set: { newValue in Task { await setQuality(newValue) } }
                        )) {
                            ForEach(settings.qualityOptions) { option in
                                Text(option.label).tag(option.percent)
                            }
                        }
                        .accessibilityIdentifier("settings.previewQuality")
                        Text("Lower quality speeds up code graphics preview without changing exports.")
                            .font(.caption).foregroundStyle(Theme.tertiary)
                    }
                    .listRowBackground(Theme.surface)

                    Section {
                        ForEach(settings.devices) { device in
                            HStack {
                                VStack(alignment: .leading, spacing: 2) {
                                    HStack(spacing: 6) {
                                        Text(device.name).font(.subheadline.weight(.medium))
                                        if device.isThisDevice {
                                            Text("This iPhone")
                                                .font(.caption2.weight(.semibold))
                                                .padding(.horizontal, 6).padding(.vertical, 2)
                                                .background(Theme.accent.opacity(0.2), in: Capsule())
                                                .foregroundStyle(Theme.accent)
                                        }
                                    }
                                    if let seen = device.lastSeen {
                                        Text("Last seen \(seen.formatted(.relative(presentation: .named)))")
                                            .font(.caption).foregroundStyle(Theme.tertiary)
                                    } else {
                                        Text("Never connected").font(.caption).foregroundStyle(Theme.tertiary)
                                    }
                                }
                                Spacer()
                                if !device.isThisDevice {
                                    Button("Remove", role: .destructive) { unpairing = device }
                                        .buttonStyle(.borderless)
                                        .frame(minHeight: 44)
                                        .accessibilityLabel("Remove \(device.name)")
                                        .accessibilityIdentifier("settings.device.remove.\(device.id)")
                                }
                            }
                        }
                        Button("Unpair this iPhone", role: .destructive) {
                            confirmUnpair = true
                        }
                        .frame(minHeight: 44)
                        .accessibilityIdentifier("settings.unpair")
                    } header: {
                        Text("Paired devices")
                    } footer: {
                        Text("Remove an iPhone you lost. It is disconnected at once and needs a new code to pair again.")
                    }
                    .listRowBackground(Theme.surface)

                    agentsSection

                    if let job = jobs.job(activeJobID) {
                        Section("Task on your Mac") {
                            JobRow(job: job, store: jobs)
                            if job.isDone, let message = job.result["message"].string {
                                Text(message).font(.footnote).foregroundStyle(Theme.waveform)
                            }
                            if job.isFailed {
                                DisclosureGroup("Details") {
                                    Text(job.detail).font(.caption.monospaced()).foregroundStyle(Theme.secondary).textSelection(.enabled)
                                }
                                .accessibilityIdentifier("settings.job.details")
                            }
                        }
                        .listRowBackground(Theme.surface)
                    }

                    Section("Agent tools") {
                        Button {
                            Task { await previewTools() }
                        } label: {
                            HStack {
                                Text(readingTools ? "Reading destinations…" : "Preview skills & MCP destinations")
                                Spacer()
                                if readingTools { ProgressView().controlSize(.small) }
                            }
                        }
                        .disabled(readingTools)
                        .accessibilityIdentifier("settings.previewAgentTools")
                        if let agentToolsError {
                            Text("Couldn't prepare agent tools. Preview them to try again.").font(.footnote).foregroundStyle(Theme.error)
                            DisclosureGroup("Details") {
                                Text(agentToolsError).font(.caption.monospaced()).foregroundStyle(Theme.secondary).textSelection(.enabled)
                            }
                            .accessibilityIdentifier("settings.agentTools.details")
                        }
                        if let preview = agentToolsPreview {
                            Toggle("Show full Mac paths", isOn: $showFullToolPaths)
                            if showFullToolPaths, let agentToolsInstaller {
                                Text("Installer: \(agentToolsInstaller)").font(.caption.monospaced()).foregroundStyle(Theme.tertiary)
                            }
                            ForEach(preview, id: \.label) { group in
                                Text(group.label).font(.caption.weight(.semibold)).foregroundStyle(Theme.secondary)
                                ForEach(group.targets, id: \.full) { target in
                                    Text(showFullToolPaths ? target.full : target.short)
                                        .font(.caption.monospaced())
                                        .foregroundStyle(Theme.tertiary)
                                }
                            }
                            Button("Install agent tools on Mac") {
                                showToolInstallConfirm = true
                            }
                            .accessibilityIdentifier("settings.installAgentTools")
                        }
                    }
                    .listRowBackground(Theme.surface)

                    Section("Library & storage") {
                        VStack(alignment: .leading, spacing: 4) {
                            Text("Library location").font(.caption).foregroundStyle(Theme.tertiary)
                            Text(settings.libraryLocation).font(.footnote.monospaced()).foregroundStyle(Theme.secondary)
                            if settings.libraryOverridden {
                                Text("Set by PLASTIC_LIBRARY on your Mac.").font(.caption).foregroundStyle(Theme.tertiary)
                            }
                        }
                        Button(settings.libraryOverridden || !canMoveLibrary ? "Storage…" : "Storage and move library…", systemImage: "internaldrive") { showStorage = true }
                            .accessibilityIdentifier("settings.storage")
                    }
                    .listRowBackground(Theme.surface)

                    Section("Tools & resources") {
                        Button("Tools check (doctor)…", systemImage: "wrench.and.screwdriver") { showDoctor = true }
                            .accessibilityIdentifier("settings.doctor")
                        Button("Background jobs…", systemImage: "clock.arrow.circlepath") { showJobs = true }
                            .accessibilityIdentifier("settings.jobs")
                        Button("Google Fonts…", systemImage: "textformat") { showFonts = true }
                            .accessibilityIdentifier("settings.fonts")
                        Button("Mac keyboard shortcuts…", systemImage: "keyboard") { showShortcuts = true }
                            .accessibilityIdentifier("settings.shortcuts")
                        Button("Help & guides…", systemImage: "book") { showDocs = true }
                            .accessibilityIdentifier("settings.docs")
                    }
                    .listRowBackground(Theme.surface)

                    Section("First-run") {
                        Button("Reset first-run setup") {
                            Task { await resetOnboarding() }
                        }
                        .accessibilityIdentifier("settings.resetOnboarding")
                        if let problem = settings.onboardingError {
                            Text(problem).font(.caption).foregroundStyle(Theme.warning)
                        }
                        Text("Shows the getting-started tips again, in the project list here and on your Mac.")
                            .font(.caption).foregroundStyle(Theme.tertiary)
                    }
                    .listRowBackground(Theme.surface)

                    Section("Privacy") {
                        Text(settings.privacyNote)
                            .font(.footnote)
                            .foregroundStyle(Theme.secondary)
                    }
                    .listRowBackground(Theme.surface)

                    Section("About & licences") {
                        LabeledContent("Product", value: "Plastic")
                        LabeledContent("Version", value: "\(VersionCheck.appVersion) (Mac \(settings.macVersion))")
                        if let url = settings.websiteURL {
                            Link("Plastic website", destination: url)
                        }
                        if let url = settings.releasesURL {
                            Link("What's New", destination: url)
                        }
                        if let url = settings.issuesURL {
                            Link("Report an Issue", destination: url)
                        }
                        NavigationLink("Licences") {
                            LicensesSheet(licenses: settings.licenses)
                        }
                    }
                    .listRowBackground(Theme.surface)
                }
            }
            .scrollContentBackground(.hidden)
            .background(Theme.page)
            .overlay {
                if settings == nil && error == nil, link.phase == .online {
                    ProgressView("Loading settings…")
                } else if let error, settings == nil, link.phase == .online {
                    ContentUnavailableView("Couldn't load settings", systemImage: "gear", description: Text(error))
                }
            }
            .overlay(alignment: .bottom) {
                MessageBar(notice: $notice).padding(.bottom, 12)
            }
            .navigationTitle("Settings")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Done") { dismiss() } }
            }
            .sheet(isPresented: $showStorage) { StorageSheet(link: link, canMove: canMoveLibrary) }
            .sheet(isPresented: $showDoctor) { DoctorSheet(link: link) }
            .sheet(isPresented: $showShortcuts) { ShortcutsSheet(link: link) }
            .sheet(isPresented: $showDocs) { DocsSheet(link: link) }
            .sheet(isPresented: $showJobs) { JobsSheet(link: link) }
            .sheet(isPresented: $showFonts) { FontsSheet(link: link) }
            .confirmationDialog("Unpair this iPhone?", isPresented: $confirmUnpair, titleVisibility: .visible) {
                Button("Unpair", role: .destructive) { Task { await unpairSelf() } }
                Button("Cancel", role: .cancel) {}
            } message: {
                Text("This iPhone will be removed from your Mac and will need a new pairing code to reconnect.")
            }
            .confirmationDialog("Install agent tools on your Mac?", isPresented: $showToolInstallConfirm, titleVisibility: .visible) {
                Button("Install") { Task { await installAgentTools() } }
                Button("Cancel", role: .cancel) {}
            } message: {
                Text("Plastic will install skills and register MCP tools at the previewed destinations.")
            }
            .confirmationDialog("Install \(installing?.label ?? "") with Homebrew on your Mac?",
                                isPresented: Binding(get: { installing != nil }, set: { if !$0 { installing = nil } }),
                                titleVisibility: .visible, presenting: installing) { agent in
                Button("Install") { Task { await installAgent(agent.id) } }
                Button("Cancel", role: .cancel) {}
            }
            .confirmationDialog("Remove \(unpairing?.name ?? "")?",
                                isPresented: Binding(get: { unpairing != nil }, set: { if !$0 { unpairing = nil } }),
                                titleVisibility: .visible, presenting: unpairing) { device in
                Button("Remove", role: .destructive) { Task { await unpair(device) } }
                Button("Cancel", role: .cancel) {}
            } message: { _ in
                Text("Its connections end now. Chats, exports and downloads that any iPhone started stop too.")
            }
            .onChange(of: jobs.job(activeJobID)?.json) { _, _ in
                guard let job = jobs.job(activeJobID), job.isDone, job.kind == "agent_install" else { return }
                if job.result["installed"].bool == false {
                    agentsError = "Homebrew finished, but your Mac can't find the program. Open Terminal on your Mac and check its PATH."
                }
                Task { await recheckAgents() }
            }
            .onAppear { link.listen("settings_view", event: { jobs.take($0) }, online: { Task { await jobs.load() } }) }
            .onDisappear { link.stopListening("settings_view") }
            .task { await load() }
        }
    }

    private func load() async {
        do {
            let reply = try await link.ask("settings.get", repeats: true)
            settings = SettingsSnapshot(reply)
            error = nil
            if let quick = try? await link.ask("chat.agents.list", repeats: true) { take(quick) }
            // Whether they are signed in takes the Mac a few seconds to find out.
            await recheckAgents()
        } catch {
            self.error = error.localizedDescription
        }
    }

    private func say(_ error: Error) { notice = Editor.Notice(text: error.localizedDescription, isError: true) }

    private func addAddress() async {
        guard var current = settings else { return }
        let trimmed = extraDraft.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }
        var list = current.extraAddresses
        if !list.contains(trimmed) { list.append(trimmed) }
        do {
            let reply = try await link.ask("settings.set_addresses", ["addresses": .array(list.map(JSON.string))])
            current.extraAddresses = (reply["extra_addresses"].array ?? []).compactMap(\.string)
            settings = current
            extraDraft = ""
            notice = Editor.Notice(text: "Saved address")
        } catch {
            say(error)
        }
    }

    private func removeAddress(_ addr: String) async {
        guard var current = settings else { return }
        let list = current.extraAddresses.filter { $0 != addr }
        do {
            let reply = try await link.ask("settings.set_addresses", ["addresses": .array(list.map(JSON.string))])
            current.extraAddresses = (reply["extra_addresses"].array ?? []).compactMap(\.string)
            settings = current
        } catch {
            say(error)
        }
    }

    private func setAwake(_ on: Bool) async {
        guard var current = settings else { return }
        do {
            let reply = try await link.ask("settings.set_awake", ["stay_awake": .bool(on)])
            current.stayAwake = reply["stay_awake"].bool ?? on
            settings = current
        } catch {
            say(error)
        }
    }

    private func setQuality(_ percent: Int) async {
        guard var current = settings else { return }
        do {
            let reply = try await link.ask("viewer.quality_set", ["percent": .int(Int64(percent))])
            current.previewQuality = Int(reply["percent"].int ?? Int64(percent))
            settings = current
        } catch {
            say(error)
        }
    }

    private func unpairSelf() async {
        _ = try? await link.ask("settings.unpair_self")
        link.unpair()
        dismiss()
    }

    private func setAgent(_ id: String, enabled: Bool) async {
        do {
            take(try await link.ask("chat.agents.set", ["provider": .string(id), "enabled": .bool(enabled)]))
        } catch {
            say(error)
        }
    }

    private func take(_ reply: JSON) {
        let known = agents
        agents = (reply["agents"].array ?? []).map { json in
            var agent = AgentRow(json)
            // Only a check says whether it is signed in. Until the next one the last answer stands.
            if agent.signedIn == nil { agent.signedIn = known.first { $0.id == agent.id }?.signedIn }
            return agent
        }
        brewAvailable = reply["brew_available"].bool ?? false
        if let problem = reply["error"].string { agentsError = problem }
    }

    private var agentsSection: some View {
        Section("Local agents") {
            if let agentsError { Text(agentsError).font(.caption).foregroundStyle(Theme.error) }
            ForEach(agents) { agent in
                VStack(alignment: .leading, spacing: 4) {
                    Toggle(agent.label, isOn: Binding(
                        get: { agent.enabled },
                        set: { on in Task { await setAgent(agent.id, enabled: on) } }
                    ))
                    .font(.body).foregroundStyle(Theme.text)
                    .disabled(!agent.installed)
                    .accessibilityIdentifier("settings.agent.\(agent.id)")
                    if !agent.installed {
                        if brewAvailable {
                            Button("Install \(agent.label)…") { installing = agent }
                                .buttonStyle(.bordered)
                                .frame(minHeight: 44)
                                .accessibilityIdentifier("settings.agent.install.\(agent.id)")
                        } else {
                            Text("Not installed. Install it or Homebrew on your Mac, then check again.")
                        }
                    } else if agent.signedIn == false {
                        Text(agent.id == "codex"
                            ? "Not signed in. Custom providers can still work. For OpenAI, run this in Terminal on your Mac, then check again:"
                            : "Not signed in. Run this in Terminal on your Mac, then check again:")
                        Text(agent.loginCommand).font(.caption.monospaced()).foregroundStyle(Theme.text).textSelection(.enabled)
                    } else {
                        Text(agent.signedIn == true ? "Installed · Signed in" : "Installed")
                    }
                }
                .font(.caption).foregroundStyle(Theme.tertiary)
            }
            Button {
                agentsError = nil
                Task { await recheckAgents() }
            } label: {
                HStack {
                    Text("Check agents again")
                    Spacer()
                    if checkingAgents { ProgressView().controlSize(.small) }
                }
            }
            .disabled(checkingAgents)
            .accessibilityIdentifier("settings.agents.recheck")
        }
        .listRowBackground(Theme.surface)
    }

    private func recheckAgents() async {
        guard !checkingAgents else { return }
        checkingAgents = true
        defer { checkingAgents = false }
        do {
            take(try await link.ask("chat.agents.recheck"))
        } catch {
            say(error)
        }
    }

    private func unpair(_ device: PairedDeviceRow) async {
        do {
            _ = try await link.ask("settings.unpair", ["device": .string(device.id)])
            settings?.devices.removeAll { $0.id == device.id }
            notice = Editor.Notice(text: "Removed \(device.name)")
        } catch {
            say(error)
        }
    }

    private func checkUpdate() async {
        checkingUpdate = true
        defer { checkingUpdate = false }
        do {
            let reply = try await link.ask("settings.check_update")
            updateMessage = reply["available"].bool == true
                ? "A newer Plastic is ready. Run \u{201C}plastic update\u{201D} in Terminal on your Mac."
                : "Plastic on your Mac is up to date."
        } catch {
            updateMessage = error.localizedDescription
        }
    }

    private func installAgent(_ id: String) async {
        agentsError = nil
        do {
            let job = try await jobs.start("chat.agents.install", ["provider": .string(id)])
            activeJobID = job.id
        } catch {
            say(error)
        }
    }

    private func checkFirewall() async {
        checkingFirewall = true
        defer { checkingFirewall = false }
        do {
            let reply = try await link.ask("settings.check_firewall")
            let blocked = reply["blocked"].bool ?? false
            firewallMessage = blocked
                ? (reply["message"].string ?? "The macOS firewall appears to be blocking connections.")
                : "No firewall block detected."
        } catch {
            firewallMessage = error.localizedDescription
        }
    }

    private func previewTools() async {
        readingTools = true
        agentToolsError = nil
        defer { readingTools = false }
        do {
            let reply = try await link.ask("settings.agent_tools_preview")
            agentToolsPlan = reply["plan"].string ?? ""
            agentToolsInstaller = reply["installer"].string
            agentToolsPreview = (reply["groups"].array ?? []).map { group in
                let targets = (group["targets"].array ?? []).map {
                    (short: $0["short"].string ?? "", full: $0["full"].string ?? "")
                }
                return (label: group["label"].string ?? "", targets: targets)
            }
        } catch {
            (agentToolsPreview, agentToolsError) = (nil, error.localizedDescription)
        }
    }

    private func installAgentTools() async {
        do {
            let job = try await jobs.start("settings.agent_tools_install", ["plan": .string(agentToolsPlan)])
            activeJobID = job.id
        } catch {
            say(error)
        }
    }

    private func resetOnboarding() async {
        do {
            _ = try await link.ask("settings.reset_onboarding", ["completed": .bool(false)])
            settings?.onboardingError = nil
            notice = Editor.Notice(text: "The tips are back in the project list.")
        } catch {
            say(error)
        }
    }
}
