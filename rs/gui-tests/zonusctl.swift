// zonusctl: reads and drives the real Zonus app the way VoiceOver and a hand would, through the
// macOS Accessibility API and synthetic input. Used by rs/gui-tests (harness/ctl.py). Derived from
// zonus-ui's scripts/macos/galleryctl.swift.
//
//   zonusctl trusted                         whether this process may use the AX API
//   zonusctl tree PID                        the app's windows as JSON lines: depth, role, subrole,
//                                            name, value, frame (screen points, top-left origin),
//                                            enabled, focused; the system menu bar is left out,
//                                            and a sheet's file listing (the user's files) too
//   zonusctl press PID ROLE NAME [N]         AXPress on the Nth (0-based) element of ROLE named NAME
//   zonusctl setvalue PID ROLE NAME VALUE    sets its AXValue (a number, else text)
//   zonusctl focus PID ROLE NAME             sets AXFocused on it
//   zonusctl raise PID                       activates the app and raises its main window; prints
//                                            "active" when it already was, else "activated"
//   zonusctl click X Y [right|double]        a click at a screen point
//   zonusctl move X Y                        the pointer to a screen point (hover)
//   zonusctl drag X1 Y1 X2 Y2 [STEPS] [MODS] a drag, with modifiers held (cmd,shift,alt,ctrl)
//   zonusctl modclick X Y MODS               a click with modifiers held
//   zonusctl scroll X Y LINES_Y [LINES_X]    the wheel over a point
//   zonusctl keys CODE[:cmd|:shift|:alt|:ctrl]...   key presses by virtual key code
//   zonusctl type TEXT                       TEXT as Unicode key events (layout-independent)
//   zonusctl shot PID FILE                   the app's frontmost window into a PNG
import AppKit
import ApplicationServices
import CoreGraphics
import Foundation

let args = Array(CommandLine.arguments.dropFirst())
func die(_ s: String) -> Never { FileHandle.standardError.write((s + "\n").data(using: .utf8)!); exit(1) }

func attr(_ e: AXUIElement, _ a: String) -> AnyObject? {
    var v: AnyObject?
    return AXUIElementCopyAttributeValue(e, a as CFString, &v) == .success ? v : nil
}
func app(_ pid: String) -> AXUIElement {
    guard let p = Int32(pid) else { die("not a pid: \(pid)") }
    return AXUIElementCreateApplication(p)
}

struct Info {
    var role, sub, title, desc, value: String?
    var frame: CGRect?
    var enabled, focused: Bool
    var kids: [AXUIElement]
    var name: String { title ?? desc ?? "" }
}
let infoKeys = [kAXRoleAttribute, kAXSubroleAttribute, kAXTitleAttribute, kAXDescriptionAttribute,
                kAXValueAttribute, kAXPositionAttribute, kAXSizeAttribute, kAXChildrenAttribute,
                kAXEnabledAttribute, kAXFocusedAttribute] as CFArray
func info(_ e: AXUIElement) -> Info {
    var out: CFArray?
    let r = AXUIElementCopyMultipleAttributeValues(e, infoKeys, AXCopyMultipleAttributeOptions(rawValue: 0), &out)
    let v = r == .success ? (out as? [AnyObject]) ?? [] : []
    // A missing attribute comes back as an AXValue holding the error.
    func s(_ o: AnyObject?) -> String? {
        guard let o = o else { return nil }
        if let t = o as? String { return t.isEmpty ? nil : t }
        if let n = o as? NSNumber { return n.stringValue }
        return nil
    }
    func ax(_ o: AnyObject?, _ t: AXValueType) -> AXValue? {
        guard let o = o else { return nil }
        return CFGetTypeID(o) == AXValueGetTypeID() && AXValueGetType(o as! AXValue) == t ? (o as! AXValue) : nil
    }
    let get = { (i: Int) -> AnyObject? in v.count == 10 ? v[i] : attr(e, (infoKeys as! [String])[i]) }
    var f: CGRect?
    if let p = ax(get(5), .cgPoint), let z = ax(get(6), .cgSize) {
        var pt = CGPoint.zero, sz = CGSize.zero
        AXValueGetValue(p, .cgPoint, &pt)
        AXValueGetValue(z, .cgSize, &sz)
        f = CGRect(origin: pt, size: sz)
    }
    let flag = { (o: AnyObject?) -> Bool in (o as? NSNumber)?.boolValue ?? false }
    return Info(role: s(get(0)), sub: s(get(1)), title: s(get(2)), desc: s(get(3)), value: s(get(4)), frame: f,
                enabled: get(8).map { ($0 as? NSNumber)?.boolValue ?? true } ?? true, focused: flag(get(9)),
                kids: (get(7) as? [AXUIElement]) ?? [])
}

/// The app's windows and what is in them; never the system menu bar (the app's own menus are
/// inside its window), and never a sheet's file listing, which shows the user's own files.
func walk(_ pid: String, _ f: (AXUIElement, Info, Int) -> Bool) {
    func go(_ e: AXUIElement, _ d: Int, _ inSheet: Bool) {
        let i = info(e)
        if !f(e, i, d) { return }
        let sheet = inSheet || i.role == "AXSheet" || i.sub == "AXDialog"
        if sheet && ["AXOutline", "AXTable", "AXBrowser", "AXList"].contains(i.role ?? "") { return }
        for c in i.kids { go(c, d + 1, sheet) }
    }
    let wins = (attr(app(pid), kAXWindowsAttribute) as? [AXUIElement]) ?? []
    for w in wins { go(w, 0, false) }
}
func find(_ pid: String, _ role: String, _ n: String, _ index: Int = 0) -> AXUIElement {
    var found: AXUIElement?
    var seen = 0
    walk(pid) { e, i, _ in
        if found != nil { return false }
        if i.role == role && i.name == n {
            if seen == index { found = e; return false }
            seen += 1
        }
        return true
    }
    guard let f = found else { die("no \(role) named \(n)") }
    return f
}
func json(_ s: String?) -> String {
    guard let s = s else { return "null" }
    var out = "\""
    for u in s.unicodeScalars {
        switch u {
        case "\"": out += "\\\""
        case "\\": out += "\\\\"
        case "\n": out += "\\n"
        case "\r": out += "\\r"
        case "\t": out += "\\t"
        default:
            if u.value < 0x20 { out += String(format: "\\u%04x", u.value) } else { out.unicodeScalars.append(u) }
        }
    }
    return out + "\""
}

let src = CGEventSource(stateID: .hidSystemState)
// The pacing galleryctl measured on macOS 26: a click 30 ms between events, a drag slower.
let PAUSE: useconds_t = 30_000, STEP: useconds_t = 10_000
let DRAG_PAUSE: useconds_t = 100_000, DRAG_STEP: useconds_t = 25_000, DRAG_LAND: useconds_t = 150_000
let modKeys: [(String, CGKeyCode, CGEventFlags)] = [("cmd", 55, .maskCommand), ("shift", 56, .maskShift),
                                                     ("alt", 58, .maskAlternate), ("ctrl", 59, .maskControl)]
func flagsOf(_ s: String) -> [(String, CGKeyCode, CGEventFlags)] { modKeys.filter { s.contains($0.0) } }
func postKey(_ code: CGKeyCode, _ down: Bool, _ flags: CGEventFlags) {
    let e = CGEvent(keyboardEventSource: src, virtualKey: code, keyDown: down)!
    e.flags = flags
    e.post(tap: .cghidEventTap); usleep(STEP)
}
/// Each modifier as a key of its own, pressed before and released after, as a hand does: a flag
/// on the event alone leaves the app (winit) thinking the modifier is still held.
func holding(_ mods: String, _ body: (CGEventFlags) -> Void) {
    let held = flagsOf(mods)
    var flags: CGEventFlags = []
    for m in held { flags.insert(m.2); postKey(m.1, true, flags) }
    body(flags)
    for m in held.reversed() { flags.remove(m.2); postKey(m.1, false, flags) }
}
func mouse(_ t: CGEventType, _ p: CGPoint, _ flags: CGEventFlags = [], button: CGMouseButton = .left, clicks: Int64 = 1) {
    guard let e = CGEvent(mouseEventSource: src, mouseType: t, mouseCursorPosition: p, mouseButton: button) else { return }
    e.flags = flags
    e.setIntegerValueField(.mouseEventClickState, value: clicks)
    e.post(tap: .cghidEventTap)
}
func pt(_ x: String, _ y: String) -> CGPoint { CGPoint(x: Double(x)!, y: Double(y)!) }

switch args.first {
case "trusted":
    print(AXIsProcessTrusted() ? "trusted" : "not trusted")
case "tree":
    walk(args[1]) { _, i, d in
        let f = i.frame.map { String(format: "[%.1f,%.1f,%.1f,%.1f]", $0.origin.x, $0.origin.y, $0.width, $0.height) } ?? "null"
        print("{\"d\":\(d),\"role\":\(json(i.role)),\"sub\":\(json(i.sub)),\"name\":\(json(i.name)),\"value\":\(json(i.value)),\"frame\":\(f),\"enabled\":\(i.enabled),\"focused\":\(i.focused)}")
        return true
    }
case "press":
    let r = AXUIElementPerformAction(find(args[1], args[2], args[3], args.count > 4 ? Int(args[4])! : 0), kAXPressAction as CFString)
    if r != .success { die("AXPress: \(r.rawValue)") }
case "setvalue":
    let e = find(args[1], args[2], args[3])
    let v: AnyObject = Double(args[4]).map { NSNumber(value: $0) } ?? (args[4] as NSString)
    let r = AXUIElementSetAttributeValue(e, kAXValueAttribute as CFString, v)
    if r != .success { die("set AXValue: \(r.rawValue)") }
case "focus":
    let r = AXUIElementSetAttributeValue(find(args[1], args[2], args[3]), kAXFocusedAttribute as CFString, kCFBooleanTrue)
    if r != .success { die("set AXFocused: \(r.rawValue)") }
case "raise":
    guard let pid = Int32(args[1]), let running = NSRunningApplication(processIdentifier: pid) else { die("no app \(args[1])") }
    if running.isActive { print("active"); exit(0) }
    print("activated")
    running.activate(options: [])
    if let w = (attr(app(args[1]), kAXWindowsAttribute) as? [AXUIElement])?.first {
        AXUIElementPerformAction(w, kAXRaiseAction as CFString)
    }
case "click":
    let p = pt(args[1], args[2])
    let kind = args.count > 3 ? args[3] : "left"
    mouse(.mouseMoved, p); usleep(PAUSE)
    if kind == "right" {
        mouse(.rightMouseDown, p, button: .right); usleep(PAUSE); mouse(.rightMouseUp, p, button: .right)
    } else if kind == "double" {
        mouse(.leftMouseDown, p); usleep(PAUSE); mouse(.leftMouseUp, p); usleep(PAUSE)
        mouse(.leftMouseDown, p, clicks: 2); usleep(PAUSE); mouse(.leftMouseUp, p, clicks: 2)
    } else {
        mouse(.leftMouseDown, p); usleep(PAUSE); mouse(.leftMouseUp, p)
    }
case "modclick":
    let p = pt(args[1], args[2])
    mouse(.mouseMoved, p); usleep(PAUSE)
    holding(args[3]) { flags in
        mouse(.leftMouseDown, p, flags); usleep(PAUSE); mouse(.leftMouseUp, p, flags); usleep(PAUSE)
    }
case "move":
    mouse(.mouseMoved, pt(args[1], args[2]))
case "drag":
    let a = pt(args[1], args[2]), b = pt(args[3], args[4])
    let steps = args.count > 5 ? Int(args[5])! : 20
    let mods = args.count > 6 ? args[6] : ""
    mouse(.mouseMoved, a); usleep(DRAG_PAUSE)
    holding(mods) { flags in
        mouse(.leftMouseDown, a, flags); usleep(DRAG_PAUSE)
        for i in 1...steps {
            let t = Double(i) / Double(steps)
            mouse(.leftMouseDragged, CGPoint(x: a.x + (b.x - a.x) * t, y: a.y + (b.y - a.y) * t), flags); usleep(DRAG_STEP)
        }
        usleep(DRAG_LAND); mouse(.leftMouseUp, b, flags); usleep(PAUSE)
    }
case "scroll":
    let p = pt(args[1], args[2])
    mouse(.mouseMoved, p); usleep(PAUSE)
    let y = Int32(args[3])!, x = args.count > 4 ? Int32(args[4])! : 0
    let e = CGEvent(scrollWheelEvent2Source: src, units: .line, wheelCount: 2, wheel1: y, wheel2: x, wheel3: 0)!
    e.post(tap: .cghidEventTap)
case "keys":
    for k in args.dropFirst() {
        let parts = k.split(separator: ":")
        holding(parts.count > 1 ? String(parts[1]) : "") { flags in
            postKey(CGKeyCode(Int(parts[0])!), true, flags)
            postKey(CGKeyCode(Int(parts[0])!), false, flags)
        }
        usleep(PAUSE)
    }
case "type":
    for ch in args[1] {
        let u = Array(String(ch).utf16)
        for down in [true, false] {
            let e = CGEvent(keyboardEventSource: src, virtualKey: 0, keyDown: down)!
            e.keyboardSetUnicodeString(stringLength: u.count, unicodeString: u)
            e.post(tap: .cghidEventTap); usleep(STEP)
        }
    }
case "shot":
    let pid = Int32(args[1])!
    let list = (CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as? [[String: Any]]) ?? []
    guard let w = list.first(where: { ($0[kCGWindowOwnerPID as String] as? Int32) == pid && ($0[kCGWindowLayer as String] as? Int) == 0 }),
          let n = w[kCGWindowNumber as String] as? Int else { die("no window of \(pid) on screen") }
    let t = Process()
    t.executableURL = URL(fileURLWithPath: "/usr/sbin/screencapture")
    t.arguments = ["-x", "-o", "-l", String(n), args[2]]
    try! t.run(); t.waitUntilExit()
default:
    die("usage: see the comment at the top of zonusctl.swift")
}
