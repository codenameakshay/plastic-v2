import SwiftUI

/// What is wrong with the connection, and what to do about it.
struct TroubleSteps: View {
    let trouble: Trouble

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Label(trouble.title, systemImage: trouble == .offline ? "wifi.slash" : "exclamationmark.triangle.fill")
                .font(.headline)
                .foregroundStyle(Theme.warning)
            ForEach(Array(trouble.steps.enumerated()), id: \.offset) { index, step in
                HStack(alignment: .firstTextBaseline, spacing: 10) {
                    if trouble.steps.count > 1 { Text("\(index + 1)").font(.callout.weight(.semibold).monospacedDigit()).foregroundStyle(Theme.tertiary) }
                    Text(step).font(.callout).foregroundStyle(Theme.text).fixedSize(horizontal: false, vertical: true)
                }
                .accessibilityElement(children: .combine)
            }
            if trouble == .localNetworkDenied { SettingsButton() }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("link.trouble")
    }
}

/// Opens this app's page in iOS Settings, where its permissions are.
struct SettingsButton: View {
    @Environment(\.openURL) private var openURL

    var body: some View {
        Button("Open Settings", systemImage: "gear") { if let url = URL(string: UIApplication.openSettingsURLString) { openURL(url) } }
            .buttonStyle(.prominent)
            .frame(minHeight: 44)
            .accessibilityIdentifier("open.settings")
    }
}

/// Whether the Mac is there, in words as well as colour. A tap says more.
struct LinkBadge: View {
    let link: MacLink
    @State private var asks = false

    var body: some View {
        Button { asks = true } label: {
            HStack(spacing: 6) {
                Circle().fill(link.phase == .online ? Theme.waveform : Theme.warning).frame(width: 8, height: 8)
                Text(link.phase == .online ? link.mac?.name ?? "Mac" : link.trouble == nil ? "Connecting…" : "No connection")
                    .font(.caption.weight(.medium)).lineLimit(1).fixedSize()
            }
            .padding(.horizontal, 6)
        }
        .accessibilityElement(children: .combine)
        .accessibilityHint("Shows the connection to your Mac")
        .accessibilityIdentifier("link.status")
        .sheet(isPresented: $asks) { LinkSheet(link: link) }
    }
}

private struct LinkSheet: View {
    let link: MacLink
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            List {
                LinkSections(link: link)
            }
            .scrollContentBackground(.hidden)
            .background(Theme.page)
            .navigationTitle("Connection").navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .topBarLeading) { Button("Close", systemImage: "xmark") { dismiss() }.accessibilityIdentifier("link.close") } }
        }
        .presentationDetents([.medium, .large])
    }
}

/// The connection as rows of a list, for its own sheet and for Settings without a Mac.
struct LinkSections: View {
    let link: MacLink
    @State private var address = ""

    var body: some View {
        Section {
            if link.phase == .online {
                Label("Connected", systemImage: "checkmark.circle.fill").foregroundStyle(Theme.waveform)
            } else if let trouble = link.trouble {
                TroubleSteps(trouble: trouble)
            } else {
                HStack(spacing: 10) { ProgressView(); Text("Looking for your Mac…") }
            }
            if link.phase != .online {
                Button("Try now", systemImage: "arrow.clockwise") { link.retry() }.accessibilityIdentifier("link.retry")
            }
        } footer: {
            if link.phase != .online { Text("Plastic keeps trying by itself. Edits you made wait on this iPhone until your Mac is back.") }
        }
        .listRowBackground(Theme.surface)
        Section {
            LabeledContent("Mac", value: link.mac?.name ?? "")
            if let host = link.currentHost { LabeledContent(link.phase == .online ? "Address" : "Last address", value: host) }
            if link.phase == .online, let delay = link.delay { LabeledContent("Answers in", value: "\(Int(delay.rounded())) ms") }
        }
        .listRowBackground(Theme.surface)
        if link.phase != .online {
            Section {
                HStack {
                    TextField("Name or IP address", text: $address)
                        .textInputAutocapitalization(.never).autocorrectionDisabled().keyboardType(.URL)
                        .accessibilityIdentifier("link.address")
                    Button("Use") { link.add(address: address); address = "" }
                        .disabled(address.trimmingCharacters(in: .whitespaces).isEmpty)
                        .accessibilityIdentifier("link.useAddress")
                }
            } header: { Text("Another address") } footer: {
                Text("For example your Mac's Tailscale name. This iPhone still connects only to the Mac it was paired with.")
            }
            .listRowBackground(Theme.surface)
        }
    }
}
