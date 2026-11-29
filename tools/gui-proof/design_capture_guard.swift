import AppKit
import CoreGraphics

func fail(_ message: String) -> Never {
    FileHandle.standardError.write(Data((message + "\n").utf8))
    exit(1)
}

let args = CommandLine.arguments
if args.count == 2 && args[1] == "--retina-display" {
    guard CGPreflightScreenCaptureAccess() else { fail("Screen Recording permission is not available") }
    let key = NSDeviceDescriptionKey("NSScreenNumber")
    guard let screen = NSScreen.screens.first(where: { $0.backingScaleFactor == 2 }),
          let id = screen.deviceDescription[key] as? NSNumber else {
        fail("no active 2x Retina display")
    }
    print(id.uint32Value)
    exit(0)
}
guard args.count == 2, let targetPID = Int32(args[1]), targetPID >= 0 else {
    fail("usage: design-capture-guard <proof-editor-pid, or 0 before launch>")
}
guard let foreground = NSWorkspace.shared.frontmostApplication,
      let windows = CGWindowListCopyWindowInfo([], kCGNullWindowID) as? [[String: Any]],
      !windows.isEmpty else {
    fail("could not read frontmost app or window levels")
}

let desktop = Int(CGWindowLevelForKey(.desktopWindow))
var proofWindows = [[String: Int]]()
var visible = [[String: Int]]()
var known: [Int32: Bool] = [:]
for window in windows {
    guard let pid = window[kCGWindowOwnerPID as String] as? Int32 else { continue }
    if pid != targetPID {
        // Other proof runs can share this desktop. Do not count the installed editor.
        guard let owner = window[kCGWindowOwnerName as String] as? String,
              owner.lowercased().hasPrefix("plastic") else { continue }
        if known[pid] == nil {
            let ps = Process()
            ps.executableURL = URL(fileURLWithPath: "/bin/ps")
            ps.arguments = ["-o", "command=", "-p", String(pid)]
            let out = Pipe()
            ps.standardOutput = out
            try ps.run()
            let command = String(decoding: out.fileHandleForReading.readDataToEndOfFile(), as: UTF8.self)
            ps.waitUntilExit()
            // `plastic app open` also passes --no-activate, so only binaries outside the installed
            // locations count as other proof runs; the user's own editor windows are allowed.
            let installed = command.contains("/Applications/Plastic.app/")
                || command.contains("Application Support/plastic/bin/")
            known[pid] = command.contains("plastic-preview") && command.contains(" --no-activate") && !installed
        }
        guard known[pid] == true else { continue }
    }
    guard let layer = window[kCGWindowLayer as String] as? Int,
          let id = window[kCGWindowNumber as String] as? Int else {
        fail("could not read proof window level or ID")
    }
    let entry = ["pid": Int(pid), "window": id, "layer": layer]
    if pid == targetPID { proofWindows.append(entry) }
    if layer >= desktop && (pid == targetPID || window[kCGWindowIsOnscreen as String] as? Bool == true) {
        visible.append(entry)
    }
}
let report: [String: Any] = [
    "frontmost_pid": foreground.processIdentifier,
    "desktop_level": desktop,
    "visible": visible,
    "windows": proofWindows,
]
let json = try JSONSerialization.data(withJSONObject: report, options: [.sortedKeys])
print(String(decoding: json, as: UTF8.self))
