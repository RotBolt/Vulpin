// Run from the checkout root with a disposable fixture. Keep hands off the
// launched windows, which close automatically. Attach mode never sends signals.
//
// swift scripts/desktop-bench.swift examples/learning 5
// swift scripts/desktop-bench.swift --attach <vulpin-pid> 30
// VULPIN_BENCH_FILE=src/Partition.kt swift scripts/desktop-bench.swift --registered examples/learning 5
// VULPIN_BENCH_BINARY=/absolute/path/to/vulpin swift scripts/desktop-bench.swift --registered examples/learning 5
// Set VULPIN_BENCH_VM=1 to append window visibility and physical footprint.
//
// The first normal on-screen window is a proxy for presentation. Core Graphics
// cannot tell us when text was painted or when the editor accepted input.
// RSS sums may double-count shared pages. Interval CPU uses ps time (10 ms
// resolution) for processes present in both samples. Short-lived helpers can
// escape sampling. One fully occupied core is 100%.
import CoreGraphics
import Darwin
import Foundation

let measureVM = ProcessInfo.processInfo.environment["VULPIN_BENCH_VM"] == "1"

struct Failure: Error, CustomStringConvertible {
    let description: String
    init(_ message: String) { description = message }
}

func now() -> Double {
    Double(DispatchTime.now().uptimeNanoseconds) / 1e9
}

func hasWindow(_ pid: pid_t, registered: Bool) -> Bool? {
    let windows = CGWindowListCopyWindowInfo(
        registered ? [.excludeDesktopElements] : [.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID
    ) as? [[String: Any]]
    return windows?.contains {
        $0[kCGWindowOwnerPID as String] as? pid_t == pid
            && $0[kCGWindowLayer as String] as? Int == 0
            && ($0[kCGWindowAlpha as String] as? Double ?? 0) > 0
            && (($0[kCGWindowBounds as String] as? [String: Any])?["Width"] as? Double ?? 0) > 500
    }
}

func firstWindow(_ app: Process, since start: Double, registered: Bool) throws -> Double {
    while app.isRunning && now() - start < 20 {
        if hasWindow(app.processIdentifier, registered: registered) == true {
            return now() - start
        }
        Thread.sleep(forTimeInterval: 0.005)
    }
    throw Failure(app.isRunning ? "No matching window within 20 s" : "Vulpin exited before displaying a window")
}

struct Usage {
    let rssKiB: Int
    let cpuSeconds: Double
}

struct Sample {
    let time: Double
    let tree: [pid_t: Usage]

    init(root: pid_t) throws {
        let ps = Process()
        let pipe = Pipe()
        ps.executableURL = URL(fileURLWithPath: "/bin/ps")
        ps.arguments = ["-ax", "-o", "pid=,ppid=,rss=,time="]
        ps.environment = ["LC_ALL": "C"]
        ps.standardOutput = pipe
        try ps.run()
        let bytes = pipe.fileHandleForReading.readDataToEndOfFile()
        time = now()
        ps.waitUntilExit()
        guard ps.terminationStatus == 0 else { throw Failure("ps failed") }

        var children: [pid_t: [pid_t]] = [:]
        var usage: [pid_t: Usage] = [:]
        for row in String(decoding: bytes, as: UTF8.self).split(separator: "\n") {
            let fields = row.split(whereSeparator: \.isWhitespace)
            guard fields.count == 4, let pid = pid_t(fields[0]), let parent = pid_t(fields[1]),
                  let rss = Int(fields[2]) else { continue }
            let parts = fields[3].split(separator: ":")
            guard parts.count == 2, let minutes = Double(parts[0]), let seconds = Double(parts[1])
            else { throw Failure("Unexpected macOS ps CPU time format") }
            children[parent, default: []].append(pid)
            usage[pid] = Usage(rssKiB: rss, cpuSeconds: minutes * 60 + seconds)
        }
        guard usage[root] != nil else { throw Failure("Vulpin process is no longer running") }
        var pending = [root]
        var selected: [pid_t: Usage] = [:]
        while let pid = pending.popLast() {
            guard selected[pid] == nil else { continue }
            selected[pid] = usage[pid]
            pending.append(contentsOf: children[pid] ?? [])
        }
        tree = selected
    }
}

func number(_ value: Double) -> String {
    String(format: "%.3f", locale: Locale(identifier: "en_US_POSIX"), value)
}

func footprint(_ pid: pid_t) -> UInt64? {
    var usage = rusage_info_v4()
    let result = withUnsafeMutablePointer(to: &usage) { pointer in
        pointer.withMemoryRebound(to: rusage_info_t?.self, capacity: 1) {
            proc_pid_rusage(pid, RUSAGE_INFO_V4, $0)
        }
    }
    return result == 0 ? usage.ri_phys_footprint : nil
}

func vmColumns(_ pid: pid_t) -> [String] {
    return [
        hasWindow(pid, registered: false).map { $0 ? "1" : "0" } ?? "",
        footprint(pid).map { number(Double($0) / 1_048_576) } ?? "",
    ]
}

func monitor(pid: pid_t, run: Int, start: Double, window: Double?, samples: Int) throws {
    var previous = try Sample(root: pid)
    for index in 1...samples {
        Thread.sleep(forTimeInterval: 1)
        let current = try Sample(root: pid)
        let interval = current.time - previous.time
        func cpu(_ child: pid_t) -> Double {
            guard let before = previous.tree[child], let after = current.tree[child] else { return 0 }
            return max(0, after.cpuSeconds - before.cpuSeconds) * 100 / interval
        }
        let treeRSS = current.tree.values.reduce(0) { $0 + $1.rssKiB }
        let treeCPU = current.tree.keys.reduce(0.0) { $0 + cpu($1) }
        let row = [
            String(run), String(pid), String(index), number((current.time - start) * 1000),
            window.map { number($0 * 1000) } ?? "", String(current.tree.count),
            number(Double(current.tree[pid]!.rssKiB) / 1024), number(Double(treeRSS) / 1024),
            number(cpu(pid)), number(treeCPU),
        ]
        print((row + (measureVM ? vmColumns(pid) : [])).joined(separator: ","))
        fflush(stdout)
        previous = current
    }
}

func benchmark(_ args: [String]) throws {
    let attach = args.first == "--attach"
    let registered = args.first == "--registered"
    let params = args.dropFirst(attach || registered ? 1 : 0)
    guard (1...2).contains(params.count), let subject = params.first,
          let count = Int(params.dropFirst().first ?? (attach ? "30" : "1")), count > 0 else {
        throw Failure("Usage: swift scripts/desktop-bench.swift [--registered] DIRECTORY [RUNS] | --attach PID [SAMPLES]")
    }
    let metric = registered ? "registered_ms" : "first_window_ms"
    let vmHeader = measureVM ? ",window_onscreen,root_footprint_mib" : ""
    print("run,pid,sample,elapsed_ms,\(metric),processes,root_rss_mib,tree_rss_mib,root_cpu_pct,tree_cpu_pct\(vmHeader)")
    if attach {
        var path = [UInt8](repeating: 0, count: Int(4 * MAXPATHLEN))
        guard let pid = pid_t(subject), pid > 0,
              proc_pidpath(pid, &path, UInt32(path.count)) > 0,
              String(decoding: path.prefix { $0 != 0 }, as: UTF8.self).hasSuffix("/vulpin")
        else { throw Failure("Supply the PID of a running vulpin executable") }
        try monitor(pid: pid, run: 1, start: now(), window: nil, samples: count)
        return
    }
    let fixture = URL(fileURLWithPath: subject).standardizedFileURL
    guard try fixture.resourceValues(forKeys: [.isDirectoryKey]).isDirectory == true else {
        throw Failure("Supply a fixture directory")
    }
    let binaryPath = ProcessInfo.processInfo.environment["VULPIN_BENCH_BINARY"]
        ?? "target/Vulpin.app/Contents/MacOS/vulpin"
    let binary = URL(fileURLWithPath: binaryPath).standardizedFileURL
    guard FileManager.default.isExecutableFile(atPath: binary.path) else {
        throw Failure("Supply an executable with VULPIN_BENCH_BINARY")
    }
    for run in 1...count {
        let app = Process()
        app.executableURL = binary
        app.arguments = [fixture.path]
        if let file = ProcessInfo.processInfo.environment["VULPIN_BENCH_FILE"] {
            app.arguments?.append(file)
            // Older archived binaries still use the previous profiling key.
            app.environment = ProcessInfo.processInfo.environment.merging(
                ["VULPIN_PROFILE": "1", "STRAND_PROFILE": "1"]
            ) { _, new in new }
        }
        app.standardOutput = FileHandle.nullDevice
        let start = now()
        try app.run()
        defer {
            if app.isRunning {
                app.terminate()
                app.waitUntilExit()
            }
        }
        let window = try firstWindow(app, since: start, registered: registered)
        Thread.sleep(forTimeInterval: 2)
        try monitor(pid: app.processIdentifier, run: run, start: start, window: window, samples: 3)
    }
}

do {
    try benchmark(Array(CommandLine.arguments.dropFirst()))
} catch {
    fputs("desktop-bench: \(error)\n", stderr)
    exit(1)
}
