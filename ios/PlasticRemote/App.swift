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
    /// A project file from Files or Mail. It waits here until a Mac is paired.
    @State private var projectFile: URL?

    var body: some Scene {
        WindowGroup {
            Group {
                if link.mac == nil || link.phase == .removed { PairView(link: link, incoming: $pairing) }
                else { LibraryView(link: link, projectFile: $projectFile) }
            }
            .tint(Theme.accent)
            .preferredColorScheme(.dark)
            .onChange(of: link.phase, initial: true) { Uploads.shared.attach(link: link) }
            .onOpenURL { url in
                if url.isFileURL { projectFile = url } else { pairing = PairingCode(url.absoluteString) }
            }
        }
    }
}
