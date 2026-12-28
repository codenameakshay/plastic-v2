import AVFoundation
import Observation
import SwiftUI
import UniformTypeIdentifiers

@Observable
final class CameraSession {
    static let shared = CameraSession()
    var active = 0
    var isOpen: Bool { active > 0 }
}

extension View {
    /// The camera of the iPhone, for a clip or a photo that goes straight into a project.
    /// Photos keeps a copy, so a cancelled upload can't lose what was filmed. `taken` owns the file.
    func camera(isPresented: Binding<Bool>, taken: @escaping (URL) -> Void) -> some View {
        fullScreenCover(isPresented: isPresented) {
            Camera { file in
                isPresented.wrappedValue = false
                guard let file else { return }
                let photosCopy = Camera.cloneForPhotos(file)
                taken(file)
                if let photosCopy {
                    Task {
                        defer { try? FileManager.default.removeItem(at: photosCopy.deletingLastPathComponent()) }
                        try? await MediaSaver.addToPhotos(photosCopy, isVideo: photosCopy.pathExtension != "jpg")
                    }
                }
            }
            .ignoresSafeArea()
            .onAppear { CameraSession.shared.active += 1 }
            .onDisappear { CameraSession.shared.active = max(0, CameraSession.shared.active - 1) }
        }
    }
}

struct Camera: UIViewControllerRepresentable {
    /// A simulator has no camera.
    static var available: Bool { UIImagePickerController.isSourceTypeAvailable(.camera) }
    /// The file, or nothing after Cancel.
    let done: (URL?) -> Void

    func makeCoordinator() -> Coordinator { Coordinator(done: done) }

    func makeUIViewController(context: Context) -> UIImagePickerController {
        let camera = UIImagePickerController()
        camera.sourceType = .camera
        camera.mediaTypes = [UTType.movie.identifier, UTType.image.identifier]
        camera.cameraCaptureMode = .video
        camera.videoQuality = .typeHigh
        camera.videoMaximumDuration = 60 * 60 // Without this the camera stops after 10 minutes.
        camera.delegate = context.coordinator
        return camera
    }

    func updateUIViewController(_ camera: UIImagePickerController, context: Context) {
        context.coordinator.done = done
    }

    final class Coordinator: NSObject, UIImagePickerControllerDelegate, UINavigationControllerDelegate {
        var done: (URL?) -> Void
        init(done: @escaping (URL?) -> Void) { self.done = done }

        func imagePickerControllerDidCancel(_ picker: UIImagePickerController) { done(nil) }

        func imagePickerController(_ picker: UIImagePickerController, didFinishPickingMediaWithInfo info: [UIImagePickerController.InfoKey: Any]) {
            done(Camera.file(info))
        }
    }

    /// Lightweight APFS clone so saving to Photos does not block `taken` or race with cleanup.
    static func cloneForPhotos(_ file: URL) -> URL? {
        let folder = URL.temporaryDirectory.appending(path: "photos-\(UUID().uuidString)", directoryHint: .isDirectory)
        let copy = folder.appending(path: file.lastPathComponent)
        do {
            try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            try FileManager.default.copyItem(at: file, to: copy)
            return copy
        } catch {
            try? FileManager.default.removeItem(at: folder)
            return nil
        }
    }

    /// What the camera made, as a file with a name that says when.
    static func file(_ info: [UIImagePickerController.InfoKey: Any], now: Date = .now) -> URL? {
        let stamp = now.formatted(.verbatim("\(year: .defaultDigits)-\(month: .twoDigits)-\(day: .twoDigits) \(hour: .twoDigits(clock: .twentyFourHour, hourCycle: .zeroBased)).\(minute: .twoDigits).\(second: .twoDigits)", timeZone: .current, calendar: .init(identifier: .gregorian)))
        // The name makes it a file that `Uploads.isInboxCopy` knows as ours to remove.
        let folder = URL.temporaryDirectory.appending(path: "\(UUID().uuidString)-Inbox", directoryHint: .isDirectory)
        do {
            try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            if let clip = info[.mediaURL] as? URL {
                let ext = clip.pathExtension.isEmpty ? "mov" : clip.pathExtension.lowercased()
                let file = folder.appending(path: "Clip \(stamp).\(ext)")
                try FileManager.default.moveItem(at: clip, to: file)
                return file
            }
            let wrote: URL? = try autoreleasepool {
                guard let photo = info[.originalImage] as? UIImage, let data = photo.jpegData(compressionQuality: 0.95) else { return nil }
                let file = folder.appending(path: "Photo \(stamp).jpg")
                try data.write(to: file, options: .atomic)
                return file
            }
            if wrote == nil { try? FileManager.default.removeItem(at: folder) }
            return wrote
        } catch {
            try? FileManager.default.removeItem(at: folder)
            return nil
        }
    }
}
