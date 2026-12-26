import AVFoundation
import SwiftUI
import UniformTypeIdentifiers

extension View {
    /// The camera of the iPhone, for a clip or a photo that goes straight into a project.
    /// Photos keeps a copy, so a cancelled upload can't lose what was filmed. `taken` owns the file.
    func camera(isPresented: Binding<Bool>, taken: @escaping (URL) -> Void) -> some View {
        fullScreenCover(isPresented: isPresented) {
            Camera { file in
                isPresented.wrappedValue = false
                guard let file else { return }
                Task {
                    try? await MediaSaver.addToPhotos(file, isVideo: file.pathExtension != "jpg")
                    taken(file)
                }
            }
            .ignoresSafeArea()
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

    func updateUIViewController(_ camera: UIImagePickerController, context: Context) {}

    final class Coordinator: NSObject, UIImagePickerControllerDelegate, UINavigationControllerDelegate {
        let done: (URL?) -> Void
        init(done: @escaping (URL?) -> Void) { self.done = done }

        func imagePickerControllerDidCancel(_ picker: UIImagePickerController) { done(nil) }

        func imagePickerController(_ picker: UIImagePickerController, didFinishPickingMediaWithInfo info: [UIImagePickerController.InfoKey: Any]) {
            done(Camera.file(info))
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
                let file = folder.appending(path: "Clip \(stamp).\(clip.pathExtension.lowercased())")
                try FileManager.default.moveItem(at: clip, to: file)
                return file
            }
            guard let photo = info[.originalImage] as? UIImage, let data = photo.jpegData(compressionQuality: 0.95) else { return nil }
            let file = folder.appending(path: "Photo \(stamp).jpg")
            try data.write(to: file)
            return file
        } catch {
            return nil
        }
    }
}
