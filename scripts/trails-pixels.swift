// Temporary, app-scoped ScreenCaptureKit probe for the Trails fixture.
import AppKit
import CoreImage
import CoreMedia
import CoreVideo
import ScreenCaptureKit

private func now() -> Double { CMClockGetTime(CMClockGetHostTimeClock()).seconds }
private func emit(_ line: String) {
    // A single write keeps frame and input rows intact across queues.
    FileHandle.standardError.write(Data((line + "\n").utf8))
}
private var activeProbe: Probe?

@_cdecl("startVulpinProbe")
public func startVulpinProbe() {
    guard let path = ProcessInfo.processInfo.environment["VULPIN_PIXELS_DIR"],
          let trial = ProcessInfo.processInfo.environment["VULPIN_PIXELS_TRIAL"],
          let mode = ProcessInfo.processInfo.environment["VULPIN_PIXELS_MODE"]
    else { return }
    let probe = Probe(URL(fileURLWithPath: path), trial: trial, typing: mode == "typing")
    activeProbe = probe
    probe.start()
}

private final class Probe: NSObject, SCStreamOutput, SCStreamDelegate, @unchecked Sendable {
    let output: URL
    let trial: String
    let typing: Bool
    let queue = DispatchQueue(label: "dev.vulpin.frame-evidence")
    var stream: SCStream?
    var monitor: Any?
    var ready = false
    var visible = false
    var hadEmptyFrame = false
    var frameTime = 0.0
    var width = 0
    var scale: CGFloat = 1
    var latestSavedWidth = 0

    init(_ output: URL, trial: String, typing: Bool) {
        self.output = output
        self.trial = trial
        self.typing = typing
    }

    func start() {
        emit(String(format: "probe,%@,%.9f", trial, now()))
        if typing {
            DispatchQueue.main.async {
                self.monitor = NSEvent.addLocalMonitorForEvents(matching: [.keyDown]) { event in
                    let modifiers: NSEvent.ModifierFlags = [.command, .option, .shift, .control]
                    if event.keyCode == 7, !event.isARepeat, event.modifierFlags.intersection(modifiers).isEmpty {
                        emit(String(format: "key,%@,%.9f", self.trial, event.timestamp))
                    }
                    return event
                }
            }
        }
        Task {
            do {
                var content = try await SCShareableContent.currentProcess
                for _ in 0..<100 {
                    if content.applications.contains(where: { $0.processID == getpid() }) { break }
                    try await Task.sleep(for: .milliseconds(6))
                    content = try await SCShareableContent.currentProcess
                }
                guard let display = content.displays.first(where: { $0.displayID == CGMainDisplayID() }) else {
                    emit("failure,\(trial),no display")
                    return
                }
                // The application list is absent until AppKit registers the process.
                if let app = content.applications.first(where: { $0.processID == getpid() }) {
                    try await capture(SCContentFilter(display: display, including: [app], exceptingWindows: []))
                } else {
                    emit("failure,\(trial),application not registered for capture")
                }
            } catch { emit("failure,\(trial),\(error)") }
        }
    }

    private func capture(_ filter: SCContentFilter) async throws {
        let config = SCStreamConfiguration()
        config.width = Int(filter.contentRect.width * CGFloat(filter.pointPixelScale))
        config.height = Int(filter.contentRect.height * CGFloat(filter.pointPixelScale))
        config.pixelFormat = kCVPixelFormatType_32BGRA
        config.minimumFrameInterval = CMTime(value: 1, timescale: 120)
        config.queueDepth = 3
        config.showsCursor = false
        scale = CGFloat(filter.pointPixelScale)
        let capture = SCStream(filter: filter, configuration: config, delegate: self)
        stream = capture
        try capture.addStreamOutput(self, type: .screen, sampleHandlerQueue: queue)
        try await capture.startCapture()
        emit(String(format: "capture_start,%@,%.9f,%d,%d", trial, now(), config.width, config.height))
    }

    func stream(_ stream: SCStream, didStopWithError error: Error) {
        emit("failure,\(trial),\(error)")
    }

    func stream(_ stream: SCStream, didOutputSampleBuffer sample: CMSampleBuffer, of type: SCStreamOutputType) {
        guard type == .screen,
              let info = (CMSampleBufferGetSampleAttachmentsArray(sample, createIfNecessary: false) as? [[SCStreamFrameInfo: Any]])?.first,
              let status = info[.status] as? Int, SCFrameStatus(rawValue: status) == .complete,
              let ticks = info[.displayTime] as? UInt64, ticks != 0,
              let image = CMSampleBufferGetImageBuffer(sample)
        else { return }
        let stamp = CMClockMakeHostTimeFromSystemUnits(ticks).seconds
        guard stamp > frameTime else { return }
        let previous = frameTime
        frameTime = stamp
        if !ready {
            ready = true
            emit(String(format: "capture_first_frame,%@,%.9f", trial, stamp))
        }
        let windows = CGWindowListCopyWindowInfo(.optionOnScreenOnly, kCGNullWindowID) as? [[String: Any]] ?? []
        guard let window = windows.first(where: {
            $0[kCGWindowOwnerPID as String] as? pid_t == getpid() &&
            $0[kCGWindowLayer as String] as? Int == 0 &&
            (($0[kCGWindowBounds as String] as? [String: CGFloat])?["Width"] ?? 0) >= 1170 &&
            (($0[kCGWindowBounds as String] as? [String: CGFloat])?["Height"] ?? 760) >= 760
        }), let bounds = window[kCGWindowBounds as String] as? [String: CGFloat] else {
            traceEmpty(stamp)
            return
        }
        let left = Int((bounds["X"] ?? 0) * scale)
        let top = Int((bounds["Y"] ?? 0) * scale)
        let width = Int((bounds["Width"] ?? 0) * scale)
        let height = Int((bounds["Height"] ?? 0) * scale)
        let fullWidth = CVPixelBufferGetWidth(image), fullHeight = CVPixelBufferGetHeight(image)
        guard left >= 0, top >= 0, left + width <= fullWidth, top + height <= fullHeight else { return }

        guard CVPixelBufferLockBaseAddress(image, .readOnly) == kCVReturnSuccess else { return }
        defer { CVPixelBufferUnlockBaseAddress(image, .readOnly) }
        guard let pixels = CVPixelBufferGetBaseAddress(image)?.assumingMemoryBound(to: UInt8.self) else { return }
        let pitch = CVPixelBufferGetBytesPerRow(image)
        func pixel(_ x: Int, _ y: Int) -> UnsafeMutablePointer<UInt8> {
            pixels + (top + Int(CGFloat(y) * scale)) * pitch + (left + Int(CGFloat(x) * scale)) * 4
        }
        func blueCount(_ ys: Range<Int>, _ xs: Range<Int>) -> Int {
            ys.reduce(0) { total, y in
                total + xs.filter { x in
                    let p = pixel(x, y)
                    return Int(p[0]) > Int(p[2]) + 38 && p[1] > 110 && p[2] < 190
                }.count
            }
        }
        let packageInk = blueCount(116..<133, 53..<110)
        let functionInk = blueCount(194..<215, 53..<82)
        let bg = pixel(425, 155)
        guard bg[0] < 40, bg[1] < 40, bg[2] < 40, packageInk >= 16, functionInk >= 8 else {
            traceEmpty(stamp)
            return
        }
        let region = CGRect(x: left, y: fullHeight - top - height, width: width, height: height)
        if !visible {
            visible = true
            if trial == "2" || typing {
                save(image, region, typing ? "typing-start.jpg" : "first-paint.jpg")
            }
            emit(String(format: "paint,%@,%.9f,%.9f,%d,%d,%d", trial, stamp, previous,
                        hadEmptyFrame ? 1 : 0, packageInk, functionInk))
        }
        guard typing else { return }
        var lastInk = 0
        for x in 54..<367 {
            let bright = (319..<333).filter { y in
                let p = pixel(x, y)
                return min(p[0], p[1], p[2]) > 130
            }.count
            if bright >= 3 { lastInk = x - 53 }
        }
        // A blinking caret extends the ink by at most two points, within
        // the same 7.8-point glyph cell.
        let glyphs = Int((Double(lastInk) / 7.8).rounded())
        if glyphs != self.width {
            emit(String(format: "glyphs,%@,%.9f,%d", trial, stamp, glyphs))
            self.width = glyphs
            if glyphs == 15, latestSavedWidth == 0 {
                latestSavedWidth = glyphs
                save(image, region, "typing.jpg")
            }
        }
    }

    private func traceEmpty(_ stamp: Double) {
        if !visible && !hadEmptyFrame {
            hadEmptyFrame = true
            emit(String(format: "empty,%@,%.9f", trial, stamp))
        }
    }

    private func save(_ image: CVPixelBuffer, _ region: CGRect, _ file: String) {
        let cropped = CIImage(cvPixelBuffer: image).cropped(to: region)
        let destination = output.appendingPathComponent(file)
        do {
            try CIContext().writeJPEGRepresentation(of: cropped, to: destination,
                                                     colorSpace: CGColorSpace(name: CGColorSpace.sRGB)!)
        } catch { emit("screenshot_failure,\(trial),\(error)") }
    }
}
