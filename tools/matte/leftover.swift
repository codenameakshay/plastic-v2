// Shared by the Vision helpers that Plastic embeds: it is compiled in front of each of them.
import AVFoundation

/// Seconds of a leftover frame at the start of a clip that was trimmed inside a frame without re-encoding.
/// AVFoundation returns that sliver first, at time 0. FFmpeg, and so the renderer, drops it and counts from
/// the first whole frame. Zero when the trim falls on a frame.
func leftover(_ track: AVAssetTrack) -> Double {
    guard let start = track.segments.first(where: { !$0.isEmpty })?.timeMapping.source.start,
          let cursor = track.makeSampleCursor(presentationTimeStamp: start),
          cursor.presentationTimeStamp < start, cursor.stepInPresentationOrder(byCount: 1) == 1 else { return 0 }
    return max(0, (cursor.presentationTimeStamp - start).seconds)
}

