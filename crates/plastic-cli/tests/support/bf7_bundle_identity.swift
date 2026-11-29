import AppKit
import CoreGraphics
import Darwin

func fail(_ message: String) -> Never {
    FileHandle.standardError.write(Data("\(message)\n".utf8))
    exit(1)
}

func require(_ condition: @autoclosure () -> Bool, _ message: String) {
    if !condition() { fail(message) }
}

let args = CommandLine.arguments
guard args.count == 3, let pid = pid_t(args[1]), let app = NSRunningApplication(processIdentifier: pid) else {
    fail("Could not find the running proof editor")
}
let bundle = URL(fileURLWithPath: args[2]).resolvingSymlinksInPath()
let actualBundle = app.bundleURL?.resolvingSymlinksInPath()
require(actualBundle?.path == bundle.path, "Unexpected bundle URL: \(String(describing: actualBundle))")
require(app.localizedName == "Plastic", "Unexpected app name: \(String(describing: app.localizedName))")
require(app.activationPolicy == .accessory, "The proof editor is not an accessory app")
require(!app.isActive, "The proof editor is the active app")

var executable = [CChar](repeating: 0, count: Int(MAXPATHLEN) * 4)
require(proc_pidpath(pid, &executable, UInt32(executable.count)) > 0, "Could not read the editor executable path")
let path = String(decoding: executable.prefix { $0 != 0 }.map { UInt8(bitPattern: $0) }, as: UTF8.self)
require(path == bundle.appendingPathComponent("Contents/MacOS/plastic-preview").path, "Unexpected editor process path: \(path)")

let desktop = Int(CGWindowLevelForKey(.desktopWindow))
guard let windows = CGWindowListCopyWindowInfo([], kCGNullWindowID) as? [[String: Any]] else {
    fail("Could not read window layers")
}
let editorWindows = windows.filter { ($0[kCGWindowOwnerPID as String] as? pid_t) == pid }
require(editorWindows.contains { ($0[kCGWindowLayer as String] as? Int) == desktop - 1 },
        "The editor has no proof window below the desktop picture")
require(editorWindows.allSatisfy { ($0[kCGWindowLayer as String] as? Int ?? desktop) < desktop
        || $0[kCGWindowIsOnscreen as String] as? Bool != true },
        "The editor has a window above the desktop picture")
print(app.bundleIdentifier ?? "")
