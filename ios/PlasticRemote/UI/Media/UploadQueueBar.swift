import SwiftUI

/// Compact live progress bar for resumable background uploads with pause, resume, retry and cancel.
struct UploadQueueBar: View {
    let uploads: Uploads
    let projectID: String?

    private var shown: [Uploads.Item] {
        uploads.items(for: projectID).filter { $0.state != .done }
    }

    var body: some View {
        if !shown.isEmpty {
            VStack(spacing: 6) {
                ForEach(shown) { item in
                    HStack(spacing: 10) {
                        VStack(alignment: .leading, spacing: 3) {
                            HStack(spacing: 6) {
                                Text(item.name).font(.caption.weight(.medium)).lineLimit(1)
                                Spacer(minLength: 4)
                                Text(item.statusText)
                                    .font(.caption2)
                                    .foregroundStyle(item.state == .failed ? Theme.error : Theme.tertiary)
                                    .lineLimit(item.state == .failed ? 3 : 1)
                            }
                            if item.state == .uploading || item.state == .paused {
                                ProgressView(value: item.progress)
                            } else if item.state == .preparing || item.state == .finishing {
                                ProgressView().controlSize(.mini)
                            }
                        }

                        if item.state == .uploading || item.state == .preparing {
                            Button("Pause", systemImage: "pause.circle.fill") { uploads.pause(item.id) }
                                .frame(width: 44, height: 44)
                                .accessibilityIdentifier("upload.pause.\(item.id)")
                        } else if item.state == .paused {
                            Button("Resume", systemImage: "play.circle.fill") { uploads.resume(item.id) }
                                .frame(width: 44, height: 44)
                                .accessibilityIdentifier("upload.resume.\(item.id)")
                        } else if item.state == .failed, !item.localFile.isEmpty { // Photos may not have handed the file over.
                            Button("Retry", systemImage: "arrow.clockwise.circle.fill") { uploads.retry(item.id) }
                                .frame(width: 44, height: 44)
                                .accessibilityIdentifier("upload.retry.\(item.id)")
                        }

                        Button("Cancel", systemImage: "xmark.circle.fill") { uploads.cancel(item.id) }
                            .foregroundStyle(Theme.tertiary)
                            .frame(width: 44, height: 44)
                            .accessibilityIdentifier("upload.cancel.\(item.id)")
                    }
                    .labelStyle(.iconOnly)
                    .buttonStyle(.plain)
                    .padding(.leading, 12)
                    .padding(.vertical, 4)
                    .background(Theme.surface, in: RoundedRectangle(cornerRadius: 10))
                }
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 6)
            .accessibilityIdentifier("upload.queue")
        }
    }
}
