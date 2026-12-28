import AVFoundation
import SwiftUI
import VisionKit

struct PairView: View {
    let link: MacLink
    @Binding var incoming: PairingCode?
    @State private var scanning = false
    @State private var scanProblem: String?
    @State private var typed = ""
    @State private var typing = false
    @State private var working = false
    @State private var problem: String?
    @State private var trouble: Trouble?
    /// The code that did not get through. It stays good for five minutes, so it can go again without a scan.
    @State private var failed: PairingCode?
    @State private var cameraDenied = false
    @State private var asked: PairingCode?

    var body: some View {
        // With large text or in landscape the steps need more room than the screen has.
        GeometryReader { screen in
            ScrollView { content.frame(maxWidth: .infinity, minHeight: screen.size.height) }.scrollBounceBehavior(.basedOnSize)
        }
        .background(Theme.page)
        .sheet(isPresented: $scanning, onDismiss: { scanProblem = nil }) {
            ZStack(alignment: .bottom) {
                Scanner { text in
                    guard let code = PairingCode(text) else {
                        scanProblem = Self.unrecognizedQRMessage
                        return
                    }
                    scanProblem = nil
                    scanning = false
                    pair(code)
                }
                .ignoresSafeArea()
                VStack(spacing: 12) {
                    if let scanProblem {
                        Label(scanProblem, systemImage: "exclamationmark.triangle.fill")
                            .font(.callout)
                            .foregroundStyle(Theme.warning)
                            .multilineTextAlignment(.center)
                            .padding(.horizontal, 16)
                            .padding(.vertical, 12)
                            .frame(maxWidth: .infinity)
                            .glassEffect(.regular, in: .rect(cornerRadius: 16))
                            .accessibilityIdentifier("pair.scanProblem")
                    }
                    Button("Close") { scanning = false }
                        .buttonStyle(.glass)
                        .frame(minHeight: 44)
                        .accessibilityIdentifier("pair.scanner.close")
                }
                .padding(20)
            }
        }
        .alert("Pairing link", isPresented: $typing) {
            TextField("plastic://pair…", text: $typed).textInputAutocapitalization(.never).autocorrectionDisabled()
            Button("Pair") {
                if let code = PairingCode(typed) { pair(code) } else { problem = Self.invalidLinkMessage }
            }
            Button("Cancel", role: .cancel) {}
        } message: { Text("In Plastic on your Mac, open Settings › iPhone and copy the pairing link.") }
        .onChange(of: incoming, initial: true) {
            if let code = incoming { incoming = nil; asked = code }
        }
        // Any app or web page can open a link. The user has to want it.
        .alert("Pair with \(asked?.name ?? "this Mac")?", isPresented: Binding(get: { asked != nil }, set: { if !$0 { asked = nil } }), presenting: asked) { code in
            Button("Pair") { pair(code) }
            Button("Cancel", role: .cancel) {}
        } message: { _ in Text("Only continue if you just asked Plastic on that Mac for a pairing link.") }
    }

    private var content: some View {
        VStack(spacing: 28) {
            Spacer()
            Image(systemName: "macbook.and.iphone").font(.system(size: 64, weight: .light)).foregroundStyle(Theme.accent)
            VStack(spacing: 10) {
                Text("Edit on your Mac, from here").font(.title2.weight(.semibold))
                Text(link.phase == .removed ? "This iPhone was removed on your Mac. Pair it again to continue."
                     : "In Plastic on your Mac, open Settings › iPhone. Then scan the code.")
                    .foregroundStyle(Theme.secondary).multilineTextAlignment(.center)
                Text("You need Plastic on a Mac with Apple silicon, your Mac awake, and both on the same Wi-Fi for the first time.")
                    .font(.callout)
                    .foregroundStyle(Theme.tertiary)
                    .multilineTextAlignment(.center)
                    .accessibilityIdentifier("pair.requirements")
            }
            if let trouble {
                TroubleSteps(trouble: trouble).padding(16).background(Theme.surface, in: .rect(cornerRadius: 18))
            } else if let problem {
                Label(problem, systemImage: "exclamationmark.triangle").font(.callout).foregroundStyle(Theme.error)
                    .accessibilityIdentifier("pair.problem")
            }
            if cameraDenied { SettingsButton() }
            Spacer()
            if working {
                ProgressView("Pairing…").controlSize(.large)
            } else {
                VStack(spacing: 12) {
                    if let failed, trouble != nil {
                        Button { pair(failed) } label: { Label("Try again", systemImage: "arrow.clockwise").frame(maxWidth: .infinity) }
                            .buttonStyle(.glassProminent).accessibilityIdentifier("pair.retry")
                    }
                    if DataScannerViewController.isSupported {
                        Button { scan() } label: { Label("Scan code", systemImage: "qrcode.viewfinder").frame(maxWidth: .infinity) }
                            .buttonStyle(.glassProminent).accessibilityIdentifier("pair.scan")
                    }
                    Button("Paste a pairing link") { typing = true }.buttonStyle(.glass).accessibilityIdentifier("pair.paste")
                }
                .controlSize(.extraLarge)
            }
        }
        .padding(24)
        .frame(maxWidth: 560)
    }

    static let unrecognizedQRMessage = "That QR code isn't from Plastic. In Plastic on your Mac, open Settings › iPhone and scan the code shown there."
    static let invalidLinkMessage = "That isn't a Plastic pairing link. Copy the link from Settings › iPhone in Plastic on your Mac and try again."

    private func scan() {
        Task {
            cameraDenied = await !AVCaptureDevice.requestAccess(for: .video)
            trouble = nil
            scanProblem = nil
            problem = cameraDenied ? "Plastic may not use the camera. Allow it in Settings, or paste the link." : nil
            scanning = !cameraDenied
        }
    }

    private func pair(_ code: PairingCode) {
        guard !working else { return }
        working = true
        problem = nil
        trouble = nil
        cameraDenied = false
        Task {
            do { try await link.pair(with: code) } catch let blocked as MacLink.Blocked {
                trouble = blocked.trouble
                failed = code
            } catch { problem = error.localizedDescription }
            working = false
        }
    }
}

private struct Scanner: UIViewControllerRepresentable {
    var found: (String) -> Void

    func makeUIViewController(context: Context) -> DataScannerViewController {
        let scanner = DataScannerViewController(recognizedDataTypes: [.barcode(symbologies: [.qr])], isHighlightingEnabled: true)
        scanner.delegate = context.coordinator
        try? scanner.startScanning()
        return scanner
    }

    func updateUIViewController(_ scanner: DataScannerViewController, context: Context) {}
    func makeCoordinator() -> Coordinator { Coordinator(found: found) }

    final class Coordinator: NSObject, DataScannerViewControllerDelegate {
        let found: (String) -> Void
        init(found: @escaping (String) -> Void) { self.found = found }
        func dataScanner(_ scanner: DataScannerViewController, didAdd items: [RecognizedItem], allItems: [RecognizedItem]) {
            for case .barcode(let code) in items { if let text = code.payloadStringValue { found(text) } }
        }
    }
}
