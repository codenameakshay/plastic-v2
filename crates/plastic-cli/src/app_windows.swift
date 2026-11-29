import AppKit
import CoreGraphics
import Darwin

// Preview accepts the project folder as its first argument. Darwin preserves
// the argument boundaries, even when a path contains spaces.
func project(_ pid: pid_t) -> URL? {
    var name = [CChar](repeating: 0, count: Int(MAXPATHLEN) * 4)
    guard proc_pidpath(pid, &name, UInt32(name.count)) > 0,
          String(cString: name).split(separator: "/").last == "plastic-preview" else { return nil }
    var mib: [Int32] = [CTL_KERN, KERN_PROCARGS2, pid]
    var size = 0
    guard sysctl(&mib, 3, nil, &size, nil, 0) == 0, size >= 4, size <= 1_048_576 else { return nil }
    var data = [UInt8](repeating: 0, count: size)
    guard data.withUnsafeMutableBytes({ sysctl(&mib, 3, $0.baseAddress, &size, nil, 0) }) == 0,
          size >= 4, size <= data.count else { return nil }
    let argc = data.withUnsafeBytes { $0.loadUnaligned(as: Int32.self) }
    guard argc >= 2 else { return nil }
    var cursor = MemoryLayout<Int32>.size
    func readArg() -> String? {
        guard cursor < size, let end = data[cursor..<size].firstIndex(of: 0) else { return nil }
        defer { cursor = end + 1 }
        return String(bytes: data[cursor..<end], encoding: .utf8)
    }
    _ = readArg() // Executable path, before argv.
    while cursor < size && data[cursor] == 0 { cursor += 1 }
    _ = readArg() // argv[0]
    guard let bundle = readArg() else { return nil }
    if bundle.hasPrefix("/") { return URL(fileURLWithPath: bundle).resolvingSymlinksInPath() }
    var paths = proc_vnodepathinfo()
    let capacity = Int32(MemoryLayout<proc_vnodepathinfo>.size)
    guard proc_pidinfo(pid, PROC_PIDVNODEPATHINFO, 0, &paths, capacity) == capacity else { return nil }
    let cwd = withUnsafeBytes(of: &paths.pvi_cdir.vip_path) { data in
        String(bytes: data.prefix { $0 != 0 }, encoding: .utf8)
    }
    guard let cwd, cwd.hasPrefix("/") else { return nil }
    return URL(fileURLWithPath: cwd).appendingPathComponent(bundle).resolvingSymlinksInPath()
}

let args = Array(CommandLine.arguments.dropFirst())
switch args.first {
case "list":
    // Proof editors sit one level below the desktop picture (invisible GUI proofs);
    // list them too, still front to back. Desktop elements would hide that level.
    let proofLevel = Int(CGWindowLevelForKey(.desktopWindow)) - 1
    let visible = CGWindowListCopyWindowInfo([.optionOnScreenOnly],
                                           kCGNullWindowID) as? [[String: Any]] ?? []
    let all = CGWindowListCopyWindowInfo([],
                                       kCGNullWindowID) as? [[String: Any]] ?? []
    var seen = Set<pid_t>()
    let rows: [[String: Any]] = (visible + all).compactMap { window in
        guard [0, proofLevel].contains((window[kCGWindowLayer as String] as? Int) ?? -1),
              let pid = window[kCGWindowOwnerPID as String] as? pid_t,
              seen.insert(pid).inserted, let folder = project(pid) else { return nil }
        return ["pid": pid, "project": folder.path]
    }
    FileHandle.standardOutput.write(try JSONSerialization.data(withJSONObject: rows))
case "focus":
    guard args.count == 3, let pid = pid_t(args[1]), project(pid)?.path == args[2],
          let app = NSRunningApplication(processIdentifier: pid), app.activate(options: []) else {
        FileHandle.standardError.write(Data("could not focus the matching Plastic editor window\n".utf8))
        exit(1)
    }
default:
    exit(2)
}
