// Measure Launch Services request to a registered or onscreen normal window.
// This is a window-registration proxy, not first paint or key-to-pixel latency.
// swift scripts/launch-bench.swift target/Vulpin.app PROJECT FILE [RUNS]
// STRAND_BENCH_PHASES=1 adds Launch Services completion and frontmost timestamps.
import AppKit
import CoreGraphics
import Foundation

let arguments = Array(CommandLine.arguments.dropFirst())
guard (3...4).contains(arguments.count), let runs = Int(arguments.count == 4 ? arguments[3] : "6"),
      (1...20).contains(runs) else {
    fputs("Usage: launch-bench.swift APP PROJECT FILE [RUNS]\n", stderr)
    exit(1)
}
let appURL = URL(fileURLWithPath: arguments[0]).standardizedFileURL
let project = URL(fileURLWithPath: arguments[1]).standardizedFileURL
let phases = ProcessInfo.processInfo.environment["STRAND_BENCH_PHASES"] == "1"
func monotonicTime() -> Double { Double(DispatchTime.now().uptimeNanoseconds) / 1_000_000_000 }
func windowExists(_ pid: pid_t, onscreen: Bool) -> Bool {
    let mode: CGWindowListOption = onscreen ? [.optionOnScreenOnly, .excludeDesktopElements] : [.excludeDesktopElements]
    let windows = CGWindowListCopyWindowInfo(mode, kCGNullWindowID) as? [[String: Any]] ?? []
    return windows.contains {
        $0[kCGWindowOwnerPID as String] as? pid_t == pid &&
        $0[kCGWindowLayer as String] as? Int == 0 &&
        (($0[kCGWindowBounds as String] as? [String: Any])?["Width"] as? Double ?? 0) > 500 &&
        (($0[kCGWindowBounds as String] as? [String: Any])?["Height"] as? Double ?? 0) > 200
    }
}
func advanceRunLoop() { RunLoop.current.run(until: Date(timeIntervalSinceNow: 0.005)) }
print("run,pid,registered_ms,onscreen_ms" + (phases ? ",launch_callback_ms,frontmost_ms" : ""))
fflush(stdout)
for run in 1...runs {
    let configuration = NSWorkspace.OpenConfiguration()
    configuration.arguments = [project.path, arguments[2]]
    if let config = ProcessInfo.processInfo.environment["VULPIN_CONFIG_DIR"] {
        configuration.environment = ["VULPIN_CONFIG_DIR": config]
    }
    configuration.createsNewApplicationInstance = true
    configuration.activates = true
    var application: NSRunningApplication?
    var failure: Error?
    var completed = false
    let start = monotonicTime()
    var callbackTime: Double?
    NSWorkspace.shared.openApplication(at: appURL, configuration: configuration) { app, error in
        application = app
        failure = error
        callbackTime = monotonicTime() - start
        completed = true
    }
    while !completed && monotonicTime() - start < 20 { advanceRunLoop() }
    guard let app = application else {
        fputs("Launch failed: \(String(describing: failure))\n", stderr)
        exit(1)
    }
    var registered: Double?
    var visible: Double?
    var frontmost: Double?
    while monotonicTime() - start < 20 && visible == nil && !app.isTerminated {
        if registered == nil && windowExists(app.processIdentifier, onscreen: false) { registered = monotonicTime() - start }
        if windowExists(app.processIdentifier, onscreen: true) { visible = monotonicTime() - start }
        if phases && frontmost == nil && NSWorkspace.shared.frontmostApplication?.processIdentifier == app.processIdentifier {
            frontmost = monotonicTime() - start
        }
        advanceRunLoop()
    }
    if let registered {
        func milliseconds(_ value: Double?) -> String {
            value.map { String(format: "%.3f", locale: Locale(identifier: "en_US_POSIX"), $0 * 1000) } ?? ""
        }
        var row = [String(run), String(app.processIdentifier), milliseconds(registered), milliseconds(visible)]
        if phases { row += [milliseconds(callbackTime), milliseconds(frontmost)] }
        print(row.joined(separator: ","))
        fflush(stdout)
    }
    // This script owns the newly launched, unedited instance only.
    _ = app.terminate()
    let closing = monotonicTime()
    while !app.isTerminated && monotonicTime() - closing < 5 { advanceRunLoop() }
    if !app.isTerminated || registered == nil { exit(1) }
}
