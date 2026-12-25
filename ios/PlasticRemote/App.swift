import SwiftUI
import UIKit

final class RemoteAppDelegate: NSObject, UIApplicationDelegate {
    func application(
        _ application: UIApplication,
        handleEventsForBackgroundURLSession identifier: String,
        completionHandler: @escaping () -> Void
    ) {
        if identifier == Uploads.sessionIdentifier {
            Uploads.backgroundCompletionHandler = completionHandler
            _ = Uploads.shared
        } else if identifier == ExportDownloader.sessionIdentifier {
            ExportDownloader.shared.setBackgroundCompletion(completionHandler)
        } else {
            completionHandler()
        }
    }
}

@main
struct PlasticRemoteApp: App {
    @UIApplicationDelegateAdaptor(RemoteAppDelegate.self) private var appDelegate
    @State private var link = MacLink()
    @State private var pairing: PairingCode?
    /// A project file or footage from another app. It waits here until a Mac is paired.
    @State private var files: [URL] = []

    var body: some Scene {
        WindowGroup {
            Group {
                if link.mac == nil || link.phase == .removed { PairView(link: link, incoming: $pairing) }
                else { LibraryView(link: link, files: $files) }
            }
            .tint(Theme.accent)
            .preferredColorScheme(.dark)
            .onChange(of: link.phase, initial: true) {
                Uploads.shared.attach(link: link)
                if link.phase == .online {
                    Editor.resumeDelivering(link: link)
                    if let web = link.web { ExportDownloader.shared.move(to: web) }
                }
            }
            .task {
                Editor.deliver(link: link)
                Away.shared.attach(link: link)
            }
            .onOpenURL { url in
                if url.isFileURL { files.append(url) } else { pairing = PairingCode(url.absoluteString) }
            }
        }
    }
}
