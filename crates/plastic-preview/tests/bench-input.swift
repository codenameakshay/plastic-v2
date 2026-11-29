import CoreGraphics
import Foundation

let pid = Int32(CommandLine.arguments[1])!
let fromBottom = Double(CommandLine.arguments[2])!
func windows() -> [(Int32, CGRect)] {
    let list = CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID) as? [[String: Any]] ?? []
    return list.compactMap { window in
        guard let owner = window[kCGWindowOwnerPID as String] as? Int32,
              let rect = CGRect(dictionaryRepresentation: window[kCGWindowBounds as String] as! CFDictionary)
        else { return nil }
        return (owner, rect)
    }
}

let bounds = windows().filter { $0.0 == pid }.map(\.1).max { $0.width * $0.height < $1.width * $1.height }!
let position = CGPoint(x: bounds.minX + 320, y: bounds.maxY - fromBottom)
guard CGPreflightPostEventAccess() else { fatalError("Accessibility access is required") }
for type in [CGEventType.mouseMoved, .leftMouseDown, .leftMouseUp] {
    guard windows().first(where: { $0.1.contains(position) })?.0 == pid
    else { fatalError("the benchmark window is not on top at the click location") }
    let event = CGEvent(mouseEventSource: nil, mouseType: type, mouseCursorPosition: position, mouseButton: .left)!
    event.setIntegerValueField(.mouseEventClickState, value: 1)
    event.post(tap: .cghidEventTap)
    usleep(40_000)
}
