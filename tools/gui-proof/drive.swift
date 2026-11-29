// Read desktop state and capture an editor window without activating it.
import AppKit
import CoreGraphics
import Foundation
import ImageIO
import ScreenCaptureKit
import UniformTypeIdentifiers

func fail(_ message: String) -> Never {
    FileHandle.standardError.write(Data((message + "\n").utf8))
    exit(1)
}

let args = CommandLine.arguments
guard args.count >= 3, let pid = Int32(args[2]) else {
    fail("usage: drive {desktop,watch} 0 | drive trash-root 0 <project> | drive {bounds,window-id} <pid> | drive shot <pid> <out.png> | drive shot-independent <pid> <out.png> [window-id]")
}

func report(_ value: String) {
    FileHandle.standardOutput.write(Data((value + "\n").utf8))
}

if args[1] == "watch" {
    // The proof runner owns the write end, even if it cannot run its finally block.
    DispatchQueue.global().async {
        _ = FileHandle.standardInput.readDataToEndOfFile()
        exit(0)
    }
    let workspace = NSWorkspace.shared
    let observer = workspace.notificationCenter.addObserver(
        forName: NSWorkspace.didActivateApplicationNotification,
        object: nil, queue: nil
    ) { notification in
        if let app = notification.userInfo?[NSWorkspace.applicationUserInfoKey] as? NSRunningApplication {
            report(String(app.processIdentifier))
        }
    }
    report("ready")
    withExtendedLifetime(observer) { RunLoop.current.run() }
    fail("activation watcher stopped")
}

if args[1] == "desktop" {
    let started = ProcessInfo.processInfo.systemUptime
    let front = NSWorkspace.shared.frontmostApplication?.processIdentifier ?? 0
    guard let cursor = CGEvent(source: nil)?.location else { fail("no desktop cursor sample") }
    // kCGAnyInputEventType is a C macro (all bits set).
    let anyInput = CGEventType(rawValue: UInt32.max)!
    let sampledAt = ProcessInfo.processInfo.systemUptime
    let idle = CGEventSource.secondsSinceLastEventType(.hidSystemState, eventType: anyInput)
    guard idle.isFinite && idle >= 0 else { fail("no HID input clock sample") }
    print(front, cursor.x, cursor.y, started, sampledAt, idle)
    exit(0)
}

if args[1] == "trash-root" {
    guard args.count == 4, pid == 0 else { fail("usage: drive trash-root 0 <project>") }
    let project = URL(fileURLWithPath: args[3], isDirectory: true)
    do {
        let trash = try FileManager.default.url(for: .trashDirectory, in: .userDomainMask,
                                               appropriateFor: project, create: false)
        report(trash.path)
    } catch {
        fail("cannot locate native Trash for copied project: \(error)")
    }
    exit(0)
}

guard ["bounds", "window-id", "shot", "shot-independent"].contains(args[1]) else {
    fail("unsupported read-only driver command: \(args[1])")
}
guard pid > 0 else { fail("invalid editor pid") }
// Proof editors sit one level below the desktop picture so the user never sees them;
// list every window and match only this editor's pid at layer 0 or that proof level.
let proofLevel = Int(CGWindowLevelForKey(.desktopWindow)) - 1
let info = CGWindowListCopyWindowInfo([], kCGNullWindowID)
    as? [[String: Any]] ?? []
let windows: [(CGRect, CGWindowID)] = info.compactMap { entry in
    guard entry[kCGWindowOwnerPID as String] as? Int32 == pid,
          [0, proofLevel].contains(entry[kCGWindowLayer as String] as? Int ?? -1),
          let bounds = entry[kCGWindowBounds as String] as? NSDictionary,
          let rect = CGRect(dictionaryRepresentation: bounds),
          let id = entry[kCGWindowNumber as String] as? CGWindowID else { return nil }
    return (rect, id)
}
if args[1] == "window-id" {
    guard windows.count == 1 else { fail("expected exactly one window for editor pid \(pid), found \(windows.count)") }
    report(String(windows[0].1))
    exit(0)
}
let target: (CGRect, CGWindowID)?
if args[1] == "shot-independent" && args.count == 5 {
    guard let requested = CGWindowID(args[4]), requested != kCGNullWindowID else { fail("invalid window ID") }
    target = windows.first(where: { $0.1 == requested })
} else {
    target = windows.max(by: { $0.0.width * $0.0.height < $1.0.width * $1.0.height })
}
guard let (rect, id) = target else {
    fail("no window for editor pid \(pid)")
}

switch args[1] {
case "bounds":
    print(Int(rect.minX), Int(rect.minY), Int(rect.width), Int(rect.height), id)
case "shot":
    guard args.count == 4 else { fail("missing screenshot destination") }
    let cap = Process()
    cap.executableURL = URL(fileURLWithPath: "/usr/sbin/screencapture")
    cap.arguments = ["-x", "-o", "-l\(id)", args[3]]
    do { try cap.run() } catch { fail("cannot start window capture: \(error)") }
    cap.waitUntilExit()
    if cap.terminationStatus != 0 { fail("cannot capture window \(id)") }
case "shot-independent":
    guard args.count == 4 || args.count == 5 else { fail("invalid screenshot arguments") }
    guard #available(macOS 14.0, *) else { fail("window capture fallback requires macOS 14") }
    guard CGPreflightScreenCaptureAccess() else { fail("no Screen Recording permission for capture fallback") }
    DispatchQueue.global().asyncAfter(deadline: .now() + 8) { fail("window capture fallback timed out") }
    Task {
        do {
            let content = try await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: false)
            guard let window = content.windows.first(where: { $0.windowID == id && $0.owningApplication?.processID == pid }) else {
                fail("ScreenCaptureKit cannot find editor window \(id)")
            }
            let filter = SCContentFilter(desktopIndependentWindow: window)
            let config = SCStreamConfiguration()
            let scale = CGFloat(filter.pointPixelScale)
            config.width = Int((filter.contentRect.width * scale).rounded())
            config.height = Int((filter.contentRect.height * scale).rounded())
            config.showsCursor = false
            config.ignoreShadowsSingleWindow = true
            let image = try await SCScreenshotManager.captureImage(contentFilter: filter, configuration: config)
            let output = URL(fileURLWithPath: args[3]) as CFURL
            guard let png = CGImageDestinationCreateWithURL(output, UTType.png.identifier as CFString, 1, nil) else {
                fail("cannot open fallback screenshot destination")
            }
            CGImageDestinationAddImage(png, image, nil)
            guard CGImageDestinationFinalize(png) else { fail("cannot write fallback screenshot") }
            report(String(id))
            exit(0)
        } catch {
            fail("ScreenCaptureKit could not capture window \(id): \(error.localizedDescription)")
        }
    }
    dispatchMain()
default:
    fail("unknown command \(args[1])")
}
