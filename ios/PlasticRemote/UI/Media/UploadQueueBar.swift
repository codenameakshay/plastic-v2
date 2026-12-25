import SwiftUI

/// Compact live progress bar for resumable background uploads with pause, resume, retry and cancel.
struct UploadQueueBar: View {
    let uploads: Uploads
    let projectID: String?
    /// One line, for the editor, where every point of height counts.
    var compact = false
    @State private var showsAll = false

    private var gathering: [Uploads.Gathering] { uploads.gathered.values.filter { projectID == nil || $0.projectID == projectID } }
    private var isShort: Bool { !showsAll && (compact || shown.count > 2) }

    private var shown: [Uploads.Item] {
        uploads.items(for: projectID).filter { $0.state != .done }
    }

    var body: some View {
        if !shown.isEmpty || !gathering.isEmpty {
            VStack(spacing: 6) {
                ForEach(Array(gathering.enumerated()), id: \.offset) { _, one in
                    HStack(spacing: 10) {
                        ProgressView().controlSize(.small)
                        Text(one.total == 1 ? "Getting it from Photos…" : "Getting \(one.done + 1) of \(one.total) from Photos…").font(.caption.weight(.medium))
                        Spacer(minLength: 0)
                    }
                    .padding(.horizontal, 12)
                    .frame(minHeight: 36)
                    .background(Theme.surface, in: RoundedRectangle(cornerRadius: 10))
                    .accessibilityElement(children: .combine)
                    .accessibilityIdentifier("upload.gathering")
                }
                if isShort, !shown.isEmpty { summary }
                if !isShort, shown.count > 2 || compact {
                    Button("Show less", systemImage: "chevron.up") { showsAll = false }.font(.caption).frame(maxWidth: .infinity, minHeight: 32)
                }
                ScrollView { VStack(spacing: 6) {
                ForEach(isShort ? [] : shown) { item in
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
                } }
                .scrollBounceBehavior(.basedOnSize)
                .frame(maxHeight: isShort ? 0 : min(CGFloat(shown.count) * 58, 240))
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 6)
            .accessibilityElement(children: .contain)
            .accessibilityIdentifier("upload.queue")
        }
    }

    /// All of them in one line. What needs the user comes first.
    private var summary: some View {
        let failed = shown.filter { $0.state == .failed }
        let size = shown.reduce(0) { $0 + $1.size }
        let sent = shown.reduce(0.0) { $0 + Double($1.size) * ($1.state == .finishing ? 1 : $1.progress) }
        let text = if let first = failed.first {
            failed.count == 1 ? "\(first.name) did not arrive" : "\(failed.count) files did not arrive"
        } else { shown.count == 1 ? "Sending \(shown[0].name)" : "Sending \(shown.count) files" }
        return Button { showsAll = true } label: {
            HStack(spacing: 10) {
                Image(systemName: failed.isEmpty ? "arrow.up.circle.fill" : "exclamationmark.triangle.fill")
                    .foregroundStyle(failed.isEmpty ? Theme.accent : Theme.error)
                Text(text).font(.caption.weight(.medium)).lineLimit(1)
                ProgressView(value: size > 0 ? min(1, sent / Double(size)) : 0)
                Image(systemName: "chevron.down").font(.caption2).foregroundStyle(Theme.tertiary)
            }
            .padding(.horizontal, 12)
            .frame(minHeight: 36)
            .background(Theme.surface, in: RoundedRectangle(cornerRadius: 10))
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .accessibilityIdentifier("upload.summary")
    }
}
