# Performance evidence

## Trails first launch and typing during Gradle · 2027-01-01

Used the signed `d2fcb38` build on the same M1 Max Mac and the same short `Trail.kt` sample. On each first launch, the sampler made a new copy of the signed app bundle with `cp -cRp` and checked that the executable had a distinct inode. The copy was launched for the first time without a signature verification pass over that copy. The control relaunched one bundle path. Both series ran on the already-running macOS session with the same probe, window size, and dark Graphite settings. The first-launch condition includes Launch Services work for a fresh bundle path and does not establish post-reboot or system-wide cold-cache performance.

| Launch request to first frame showing Kotlin glyphs | Trials | Median | Range |
| --- | ---: | ---: | ---: |
| First launch of a fresh bundle | 8 | 921.8 ms | 914.2–1,668.7 ms |
| Relaunch of the same bundle path | 8 | 562.6 ms | 456.7–1,651.5 ms |

Fresh bundles ran as one batch, followed by the reused-bundle batch. One reused-bundle sample had a 517 ms gap between the preceding complete frame and the first matching frame. All rows retain the preceding frame timestamp so the observation gap is visible. [Startup samples](measurements/trails-fresh-bundle-startup.csv) · [First-launch screenshot](screenshots/trails-fresh-bundle-first-paint.jpg)

Computer Use ran `:app:assembleDebug` from Vulpin’s Build pane in a disposable Trails checkout. Gradle 9.9.2 used JDK 25, the installed Android SDK and cached dependencies with `--offline --no-build-cache --rerun-tasks`. Gradle exited successfully after 20.7 seconds, reported 78 executed tasks, and wrote the demo and full debug APKs. Vulpin reported 21.2 seconds. The source file matched the tracked bytes after the scratch line was restored.

| Native key-down to rendered glyph | Keys | Median | Range |
| --- | ---: | ---: | ---: |
| Idle with Build Output visible | 10 | 22.8 ms | 14.2–25.5 ms |
| Gradle running | 15 | 18.2 ms | 13.4–28.6 ms |
| Gradle running after task output began | 5 | 20.8 ms | 13.4–28.6 ms |

The five keys after task output are included in the 15 build keys. The other ten were entered between wrapper launch and the first `> Task` output. Each key and its matching frame fell before Gradle exited. This single build and small control sample do not establish that builds improve typing latency. The measurements stop at the compositor and exclude display scanout. [Typing samples](measurements/trails-gradle-typing.csv) · [Typing during Gradle](screenshots/trails-gradle-typing.jpg)

Repeat with `bash scripts/trails-pixels.sh --fresh-bundle 8` and `bash scripts/trails-pixels.sh 8`. For the build, use the typing window and place an executable `gradlew` in its disposable Trails root. Have it invoke the installed Gradle 9.9.2 with the three flags above and forward Vulpin’s arguments. Record wrapper start, the first `> Task` line and exit using the same host monotonic clock as the launch sampler. With Build Output visible, type on the last line, restore the original text, start the task, and repeat the typing sample. The samples classify each key using its timestamp and the recorded Gradle markers.

## Trails compositor first paint and typing · 2027-01-01

Measured the signed `61aa642` release on an M1 Max MacBook Pro running macOS 26.5.1. A disposable copy opened the 255-byte `shared/src/commonMain/kotlin/trails/Trail.kt` at 1180 × 760 points in dark Graphite. Tools were closed and live Kotlin analysis was off. The temporary probe ran inside a separate local copy of the bundle and captured frames for that app alone, using the timestamp supplied by WindowServer. It added an AppKit monitor scoped to the benchmark app for the typing run. The release binary on disk contains no probe code. [ScreenCaptureKit frame timestamps](https://developer.apple.com/documentation/screencapturekit/scstreamframeinfo/displaytime) · [AppKit event timestamps](https://developer.apple.com/documentation/appkit/nsevent/timestamp)

| Measurement | Samples | Median | p95 | Range |
| --- | ---: | ---: | ---: | ---: |
| Launch request to first captured frame showing Kotlin glyphs | 7 of 8 attempts | 471.4 ms | 527.4 ms | 433.7–527.4 ms |
| Native key-down timestamp to the first captured frame showing the next glyph | 15 | 22.6 ms | 30.9 ms | 10.0–30.9 ms |
| Typing subset with approximately 140 ms between keys | 10 | 22.0 ms | 26.0 ms | 10.0–26.0 ms |

Startup starts immediately before spawning `open -n`. The detector requires blue ink at both the `package` and `fun` positions on the dark editor. Each successful run had a preceding complete frame without the match 8.3–25.0 ms earlier. The first trial in the repeat and all eight attempts in an earlier pilot failed to capture a qualifying frame within their time limits. Those rows are retained with no timing estimate. The [startup screenshot](screenshots/trails-compositor-first-paint.jpg) comes from the first matching frame in trial two, during the window entrance animation. [Startup samples](measurements/trails-compositor-first-paint.csv)

Computer Use verified the blank line in Trails, entered five rapid and ten paced `x` keys, then removed the scratch text. The final frame showed all 15 glyphs, and the file on disk matched the tracked fixture afterward. The detector converts the rightmost ink on the scratch line into monospace columns. Each key had a distinct matching compositor frame. The p95 uses nearest rank, so it is the largest sample in each group of 15 or fewer. [Typing screenshot](screenshots/trails-compositor-typing.jpg) · [Typing samples](measurements/trails-compositor-typing.csv)

These results cover the first captured compositor frame with the expected content. They exclude physical switch travel and panel scanout, and capture and the event monitor may add overhead. Cold-cache startup and performance during active analysis or builds remain open.

To repeat, build the signed release with `bash scripts/mac-check.sh --build-only`, then run `bash scripts/trails-pixels.sh 8` on the primary Mac display. The sampler writes its launch timestamps and frame logs to the printed results directory and opens a fresh typing window. Use the blank line at the end of `Trail.kt` for 15 individual `x` keypresses. Pair the AppKit `key` timestamp with the first `glyphs` row for the corresponding count. Both clocks measure host uptime in seconds. Remove the scratch text without saving.

## Native Side Split in Trails · 2027-01-01

Compared the signed bottom-dock build at `fb1ff60` with the signed Side Split build. Both used the same disposable Trails project, the 255-byte `Trail.kt`, dark Graphite, and the default 1180 × 760 window. Live Kotlin analysis, tools, and the PTY were closed for the matched measurements.

| Metric | Bottom dock | Side Split |
| --- | ---: | ---: |
| Idle process-tree RSS, median | 109.188 MiB | 109.562 MiB |
| Idle root physical footprint, median | 47.313 MiB | 47.782 MiB |
| Key handler to GPUI callback, median of four matched keys | 0.982 ms | 1.104 ms |

The memory samples used three launches per build, with three samples per launch. Launch order was baseline, Side Split, Side Split, baseline, baseline, Side Split. The process trees each contained one process. Core Graphics registered all windows and reported them offscreen during these samples. This is a matched idle editor comparison with tools closed. [Memory samples](measurements/trails-side-split-memory.csv)

For typing, Computer Use sent the same first four individual keys, `a` through `d`, on the final blank line. Verified the text in both native editors and restored it without writing the file. A later Side Split batch was interrupted by a ScreenCaptureKit failure and its callbacks took about seven seconds. The CSV retains that batch separately. These small samples compare key handling to the GPUI callback. Physical key-to-pixel latency and a matched comparison with both shells running remain open. [Typing samples](measurements/trails-side-split-typing.csv)

Separately, Computer Use exercised a live PTY in Trails, including a drag that changed `stty size` from `49 87` to `49 105`. The output survived switching to Build and back. Verified the final terminal's ANSI and prompt-glyph rendering in both the default and Iris schemes. [PTY resize](screenshots/trails-side-split-pty-resize.jpg) · [ANSI colors](screenshots/trails-side-split-terminal.jpg) · [Iris](screenshots/trails-side-split-iris.jpg)

## Trails first-paint and typing observation · 2027-01-01

Used Computer Use on this Mac to verify rendered Kotlin text after launching three signed copies of the current build. Each opened the same disposable `Trail.kt`. The first screenshot with the expected blue `package` glyphs returned 2.01–2.08 s after the Computer Use launch request. This is an upper bound covering launch, tool scheduling, and screenshot capture and delivery. The screenshot does not establish the time of first paint. [Rendered editor](screenshots/trails-first-paint-check.jpg)

For typing, aligned the AppKit key-event clock to the capture client's wall clock and checked that the scratch line's rightmost ink advanced by the expected number of glyphs. Four screenshots confirmed the requested glyph at 413–618 ms after the native key timestamp. The values are upper bounds because the capture backend supplies no acquisition timestamp. One trial did not show the latest glyph within the allowed screenshot attempts. Both Undo operations restored the scratch buffer, and the source on disk still matched the fixture. [Observations](measurements/trails-visible-observation-bounds.csv) · [Typed glyphs](screenshots/trails-key-to-pixel-check.jpg) · [AppKit event timestamps](https://developer.apple.com/documentation/appkit/nsevent/timestamp)

The disposable Metal probe found the editor and inserted glyphs in submitted drawables, but every `presentedTime` was zero on this setup. The temporary ScreenCaptureKit display stream did not yield a verified trail of the corresponding glyph changes. The Instruments export reported compositor frame lifetimes, but it did not establish which displayed swap contained the editor's glyphs. Exact first paint and key-to-pixel latency remain unmeasured. No probe code or launch changes entered the signed app. [Metal presentation timestamps](https://developer.apple.com/documentation/metal/mtldrawable/presentedtime) · [ScreenCaptureKit](https://developer.apple.com/documentation/ScreenCaptureKit) · [Instruments frame lifetimes](https://developer.apple.com/documentation/xcode/understanding-hitches-in-your-app)

The launch sampler now checks window height as well as width. During diagnosis macOS returned layer-zero menu bar surfaces that matched the earlier width-only registration filter. The sampler still reports window metadata, independent of the screenshot observations.

## Trails window presentation and typing recheck · 2027-01-01

Reran Launch Services with the same disposable Trails project, `Trail.kt`, light preferences and default window size. Each pair alternated order. The runs exclude the first pair of each experiment. The [launch sampler](../scripts/launch-bench.swift) also reports Launch Services completion and when it first observes the process as frontmost with `STRAND_BENCH_PHASES=1`. It observes window registration and onscreen status after Launch Services returns the app's PID. The onscreen marker describes the window's presence in Core Graphics, regardless of its contents.

| Paired experiment | Warm pairs | Median change in time to onscreen | Median change in process-relative editor readiness |
| --- | ---: | ---: | ---: |
| Original dock → prefetch, original signed builds | 14 | +21.1 ms | |
| Queued read → prefetch, same instrumented bundle | 18 | +50.9 ms | −44.9 ms |
| Prefetch → prefetch with an explicit frame request | 14 | +0.4 ms | |
| Mount during creation → mount just after the first layout, same instrumented bundle | 12 | −12.5 ms | +0.7 ms |
| Repeat of the same-bundle mount comparison | 16 | −4.9 ms | +4.9 ms |
| Signed prefetch release → signed release with the later mount | 10 | +2.5 ms | |

The paired median takes the difference within each round before taking the median. In the same-bundle read experiment, time to frontmost was about 168 ms in both modes. The median interval from registration to onscreen rose from 114 to 156 ms, placing most of the observed delay after registration. The probes do not separate GPUI drawing, Metal submission, and macOS window composition within that interval. An explicit frame request did not improve the result. Mounting the prefetched editor just after the initial layout gave inconsistent results across runs. The signed release comparison did not reproduce the improvement, so the existing mount timing stays in place. [Raw presentation and readiness samples](measurements/workbench-presentation-recheck.csv)

Computer Use typed 28 individual characters into the trailing blank line of `Trail.kt` in each original signed tool-dock build and verified both buffers before and after Undo. The original dock measured 0.42 ms median and 2.96 ms p95. The prefetch build measured 0.48 ms median and 7.25 ms p95, with two samples above 7 ms. The runs used a small Kotlin file with the dock closed and live analysis off. GPUI executes the sampled callback before drawing and submitting the next frame. The samples therefore measure key handling to that callback, and the tail does not by itself identify a typing regression or establish when edited pixels became visible. The original prefetch change did not touch the key handler or edit subscriber. [Raw keystrokes](measurements/workbench-typing-recheck.csv) · [Native typing evidence](screenshots/workbench-typing-recheck-trails.jpg)

## Shared workbench startup and typing follow-up · 2027-01-01

Opened the same 255-byte `Trail.kt` in a disposable Trails project using the pre-workbench build (`bebb17f`), the original tool dock (`e0afa19`), and the tool dock with concurrent startup reads. All three signed bundles used the same light preferences and default window size. The launch order rotated over seven rounds. The table excludes round one and uses two idle samples per launch, starting about two seconds after the editor mounted. Core Graphics reported the normal window onscreen in every sample. All measured trees had one process. [Raw startup and memory samples](measurements/workbench-startup-followup.csv)

| Warm median | Previous layout | Original tool dock | Tool dock with startup fix |
| --- | ---: | ---: | ---: |
| Process entry to first editor mount and focus | 276.9 ms | 271.9 ms | 233.8 ms |
| Process entry to editor's next GPUI frame callback | 323.9 ms | 318.5 ms | 308.3 ms |
| Idle process-tree RSS | 113.8 MiB | 113.5 MiB | 113.5 MiB |
| Idle process physical footprint | 71.1 MiB | 69.9 MiB | 70.0 MiB |
| Resident IOSurface from `vmmap -summary` | 28.4 MiB | 28.4 MiB | 28.4 MiB |

GPUI draws once inside window creation. Previously the app queued the initial file read from that window's builder, so the synchronous draw ran before the editor was mounted. Prefetching lets the saved file mount during window construction and avoids the extra turn through the open pipeline when the read has completed. Slow reads continue asynchronously while the workspace remains usable.

A separate Launch Services run rotated the same bundles over twelve rounds and excluded the first. The warm median to a registered window was 319.3 ms for the previous layout, 319.0 ms for the original dock, and 310.9 ms for the fixed dock. The median to any onscreen window was 423.9, 414.9, and 445.2 ms respectively. The fixed build was about 30 ms slower to this onscreen marker than the original dock, even though its editor mounted sooner. Core Graphics cannot identify which contents appeared at that marker. Use `swift scripts/launch-bench.swift APP PROJECT FILE 1` with the same `VULPIN_CONFIG_DIR` to repeat. [Raw Launch Services samples](measurements/workbench-launch-followup.csv)

The original 130 ms editor delay and 10.2 MiB idle RSS increase did not recur with all windows onscreen. Separate runs during native verification reported 42.1 MiB of resident IOSurface at the same window size, 13.7 MiB higher than the matched runs. Those surface differences are large enough to affect comparisons of this size. The earlier benchmark did not collect VM categories, so its gap cannot be attributed to one category. In a separate fixed-build process already at 42.1 MiB of IOSurface, opening Project and Build moved RSS from about 113.4 to 119.9 MiB and footprint from 83.3 to 91.2 MiB. The surface total stayed at 42.1 MiB during that interaction.

Used Computer Use to send 23 individual printable key events to the same trailing blank line in each tool-dock build, in batches of three and five. Both buffers contained 23 inserted characters and Undo restored their text. The app logged the interval from key-down handling to its next GPUI frame callback. [Raw keystroke timings](measurements/workbench-typing-followup.csv)

| Key-down to GPUI frame callback | Original tool dock | Tool dock with startup fix |
| --- | ---: | ---: |
| Median | 1.06 ms | 2.17 ms |
| p95, nearest rank | 2.37 ms | 2.91 ms |

These samples include local scheduling variation and cannot establish key-to-pixel latency or the size of a sustained typing change. The run used a short Kotlin file with the tool dock closed and live Kotlin analysis off. [Typing in Trails](screenshots/workbench-typing-trails.jpg) · [Project and Build in Trails](screenshots/workbench-perf-trails.jpg)

To repeat, launch each archived signed bundle using `open -n --stderr LOG --env VULPIN_CONFIG_DIR=CONFIG --env STRAND_PROFILE=1 APP --args PROJECT shared/src/commonMain/kotlin/trails/Trail.kt`. Use `first_editor_us` from its log. The process-relative frame callback estimate adds the difference between `open_frame_us` and `focused_us` to `first_editor_us`. After the editor mounts, run `STRAND_BENCH_VM=1 swift scripts/desktop-bench.swift --attach PID 2` and `vmmap -summary PID`. The sampler reports whether the window is onscreen and obtains the process physical footprint from `proc_pid_rusage`. For typing, leave profiling on and collect `input_frame_us` as each character appears.

## Native Shared workbench on Trails · 2026-12-31

Compared the signed pre-workbench build at `bebb17f` with the final tool-dock build on the same Mac, the same disposable Trails checkout and the same light-mode settings. Both opened the 255-byte `shared/src/commonMain/kotlin/trails/Trail.kt` at the default window size. The [desktop sampler](../scripts/desktop-bench.swift) ran five paired launches, alternating which build ran first. The table excludes the first pair. Each launch contributed three idle RSS samples starting about three seconds after window registration. No Gradle, K2, emulator, agent or terminal process was active in the measured trees. [Raw samples](measurements/shared-workbench-trails.csv)

| Warm median | Previous layout | Shared workbench |
| --- | ---: | ---: |
| Idle process-tree RSS | 103.5 MiB | 113.7 MiB |
| Process launch to window registration | 235.2 ms | 326.1 ms |
| Process entry to first editor mount and focus | 279.5 ms | 409.5 ms |

The workbench had about 10.2 MiB higher median RSS and slower median startup in this sample. Warm RSS varied from 96.3–111.9 MiB for the previous layout and 97.4–114.0 MiB for the workbench. Window Server registered windows even when it did not report them onscreen, so the matched test used `--registered`. These timings establish registration and editor readiness. First paint and key-to-pixel response remain unmeasured.

To repeat, set `VULPIN_CONFIG_DIR` to the same test preferences directory and `STRAND_BENCH_FILE=shared/src/commonMain/kotlin/trails/Trail.kt`. Set `STRAND_BENCH_BINARY` to each archived signed app’s executable and alternate invocations of `swift scripts/desktop-bench.swift --registered /absolute/path/to/Trails 1`. The script prints RSS samples to stdout and `first_editor_us` to stderr.

## Kotlin usages and rename · 2026-12-31

On macOS arm64 with JDK 21 and Kotlin 2.3.20, sync demoDebug in a disposable Trails copy and attach `swift scripts/desktop-bench.swift --attach PID 130` to the signed app. Open `MainActivity.kt`, inspect a `line()` call with Cmd+Option+K, run Option+F7, then review and apply the rename to `addTrailLine`. The [samples](measurements/trails-kotlin-refactor.csv) record whole-tree RSS. Shared pages can count more than once, and brief peaks can fall between samples.

| Phase | Median process-tree RSS | Samples |
| --- | ---: | ---: |
| Synced editor before K2 | 118.3 MiB | 11 |
| Warm usages results | 428.6 MiB | 8 |
| Rename review | 428.8 MiB | 11 |
| After applying and undoing rename, K2 resident | 434.2 MiB | 50 |
| After compiler idle exit | 122.7 MiB | 29 |

The highest observed total was 435.4 MiB. At most two processes were present, the editor and one K2 JVM. The worker disappeared around 60 seconds after the last query. With the model warm, the lookup logged 13.6 ms and validation logged 289 ms. These are one-window observations for five source files, without Gradle sync or an emulator in the measurement window.

## Compose Kotlin inspection · 2026-12-31

In the signed app on macOS arm64 with JDK 21 and Kotlin 2.3.20, open `TrailCard.kt` from a disposable copy of [the Compose sample](../examples/compose-preview/README.md). Use **Sync & inspect** on `previewContent`, then inspect the `TrailCard()` call without editing the file. The Kotlin panel reported [2.31 s for the initial two-source analysis](screenshots/compose-nav-preview-content.jpg) and [0.01 s with the resolved model reused](screenshots/compose-nav-call.jpg). These are single observations from the panel timer, excluding Gradle sync.

## Android and JVM KMP sync · 2026-12-31

On macOS arm64 with JDK 21, Gradle 9.9.2, AGP 9.5.1 and Kotlin 2.3.20, the signed app inspected the Android call across five inputs in 2.70 s and the JVM call across four inputs in 2.43 s. These include frontend startup with their respective classpaths. The Android application sync ran one model task in 6 s in the terminal fixture trial. On a previously built copy, assembling the two debug APKs and running both shared test suites took 16 s for 87 tasks, with 43 executed and 44 up to date.

Attached the process-tree sampler to the signed app using `swift scripts/desktop-bench.swift --attach PID 28`. The largest sampled sum during sync and inspection was 879.1 MiB across three processes. At the last sample with the Android K2 worker resident, the two processes totaled 422.7 MiB. These are sampled RSS totals and include shared pages. See the [Trails walkthrough](../examples/trails/README.md) for the fixture.

## Warm Compose refresh and Layoutlib · 2026-12-31

Used signed Vulpin copies on macOS arm64 with JDK 21, Gradle 9.9.2, Kotlin 2.3.20 and dependency artifacts already cached. Build shows worker elapsed time rounded to 0.1 seconds. The save-triggered run also waits the configured 160 ms debounce. The [desktop sample](../examples/compose-preview/README.md) renders a 480 × 238 frame. The [Android sample](../examples/layoutlib-preview/README.md) rendered an 840 × 399 frame with AGP 9.5.1, screenshot engine 0.0.1-alpha16 and Layoutlib 16.1.0.

| Operation | Time |
| --- | --- |
| Desktop Preview, first frame with prior Gradle outputs | 8.5 s |
| Desktop Preview, changed save with worker warm | 0.5 s in Build plus debounce |
| Desktop compile, render and encode inside that warm worker | 448 ms |
| Three further edits in a separate CLI worker trial | 371 ms, 328 ms, 312 ms |
| Layoutlib, first frame from a fresh copy | 16.8 s |
| Layoutlib, after changing strings.xml | 12.3 s |

The desktop Preview previously took 9.3 seconds through Gradle on the small sample. This run skips Gradle for a changed saved source while the configured worker stays warm. It reuses loaded dependencies. It compiles the selected Kotlin file in full, and each frame has its own scene and classloader. Android uses Gradle's incremental build outputs and a fresh renderer. In the resource edit run, 13 Gradle tasks executed and 18 were up to date.

Used `swift scripts/desktop-bench.swift --attach PID SAMPLES` during the workflows. The desktop refresh reached 516.3 MiB sampled process-tree RSS with two processes. An idle follow-up showed 109.7 MiB with one process. The first Layoutlib run reached 1,378.6 MiB sampled process-tree RSS with five processes and settled at 122.7 MiB after the build, with one process. Sampling can miss transient peaks and shared pages can be counted in multiple processes.


## Vulpin and Android Studio · 2026-12-31

M1 Max, 32 GiB RAM, macOS 26.5.1 arm64. Vulpin 0.1.0 release from `9d83864` plus the local branding changes. Android Studio build `AI-262.10968.63.2622.17032966`, copied from the installed distribution into an isolated, ad-hoc signed benchmark bundle. Its application identifier and display name differ so Computer Use can target it without touching the existing Studio session. Bundled tools and VM options were preserved.

Both apps opened the same disposable Trails checkout and MainActivity.kt. The sample used the Gradle 9.9.2 wrapper. Android Studio completed sync in 24.151 s and finished indexing before sampling. Vulpin had no K2, build, preview or terminal worker active. No emulator ran for this comparison. This compares idle editing states, not equivalent language-service coverage.

### Memory

`scripts/memory-sample.py` collected 15 process snapshots, one second apart, using `ps`. RSS is resident memory. The tree includes descendants of the selected PID. Shared pages can be counted twice. Preexisting shared Gradle daemons, ADB and launchd-owned XPC helpers are outside that tree. Other applications were running on the Mac.

| App | PID | Median app RSS, MiB | Median tree RSS, MiB | Processes |
| --- | ---: | ---: | ---: | ---: |
| Vulpin | 89727 | 113.0 | 113.0 | 1 |
| Android Studio | 88450 | 3,205.5 | 3,896.7 | 3 |

[Raw samples](measurements/vulpin-vs-studio.csv) and [configuration](measurements/vulpin-comparison.json) preserve the observations. [Vulpin](screenshots/vulpin-editor.jpg) and [Studio](screenshots/android-studio-idle.jpg) show the source workloads.

Separate Computer Use captures show Activity Monitor's Memory column at [82.9 MB for Vulpin](screenshots/vulpin-memory.jpg) and [2.65 GB for Android Studio](screenshots/android-studio-memory.jpg), with the matching PIDs visible. `vmmap -summary` reported root physical footprints of 82.8M and 2.6G. Activity Monitor Memory and `ps` RSS are different metrics and were captured at different times. Neither is a build or emulator peak.

Reproduce after both apps have settled, substituting their current PIDs.

```sh
python3 scripts/memory-sample.py --app Vulpin=VULPIN_PID \
  --app 'Android Studio=STUDIO_PID' --samples 15 --out target/memory.csv
```

Android Studio used a private configuration via [STUDIO_PROPERTIES](https://developer.android.com/tools/variables). Only the configuration, cache, plugin and log paths were redirected, using the [documented properties](https://developer.android.com/studio/troubleshoot#directories).

### Startup

The original direct-executable test did not find a window. `scripts/launch-bench.swift` instead uses macOS Launch Services and polls Core Graphics for a normal window owned by each newly launched PID. The same file opens on every run. Each unedited instance is closed before the next launch. No cache purge was performed.

| Run | Registered window, ms | Onscreen window, ms |
| --- | ---: | ---: |
| 1 | 287.248 | 405.764 |
| 2 | 430.911 | 580.668 |
| 3 | 439.981 | 568.084 |
| 4 | 372.990 | 526.265 |
| 5 | 433.245 | 580.279 |
| 6 | 425.038 | 557.065 |
| Warm median, runs 2–6 | **430.911** | **568.084** |

[Raw launches](measurements/vulpin-startup.csv). This measures window registration and visibility, not painted source, responsiveness or completion of compiler analysis. The first run is not a cold-cache measurement. Android Studio startup was not timed.

```sh
swift scripts/launch-bench.swift target/Vulpin.app PROJECT_DIR \
  app/src/main/kotlin/org/example/trails/MainActivity.kt 6
```

## Warm K2 and Compose Preview · 2026-12-31

Measured signed release copies on macOS arm64 with JDK 21, Kotlin 2.3.20, Gradle 9.9.2 and Compose Multiplatform 1.10.3. The two-file Kotlin project defines a function returning a list and inspects its size. The Compose project renders a 480 × 238 PNG from a saved composable.

| Operation | Observed time |
| --- | --- |
| Cold K2 completion | 2.10 s |
| Live K2 after editing one file | 0.16 s analysis and 450 ms debounce |
| Live K2 after undo | 0.10 s analysis and 450 ms debounce |
| Inspect with unchanged FIR inputs | 0.01 s |
| First Compose render with dependency artifacts cached and no build outputs | 11.0 s |
| Compose render after the text edit | 9.3 s end to end |
| Render and encode within that Compose JVM | 427 ms |

Sampled via `swift scripts/desktop-bench.swift --attach PID SAMPLES` at about one-second intervals. The Kotlin window with its warm worker reached 473.1 MiB combined RSS, including 118.7 MiB for KitFox. In the final build, a separate idle trial went from 395.8 MiB across KitFox and K2 to 113.4 MiB with KitFox alone once the worker timed out and was reaped. During the edited preview run the highest sampled process-tree RSS was 1,015.0 MiB with four processes. After the preview finished it held around 119–120 MiB with one process. These are sampled totals and may count shared pages. The edited Compose render reused two of four Gradle task outputs and still exceeded the sub-second end-to-end target.


## K2 and Android · 2026-12-31

On macOS arm64, used signed release copies, JDK 21, Kotlin 2.3.20, Gradle 9.9.2 and an API 36 Google APIs arm64 AVD with Emulator 36.3.10. Reproduce with [Trails](../examples/trails/README.md). Each inspection starts a new JVM. The Build panel measured 2.82 s for the first expression across four sources and 2.58 s for the second request with an unsaved type mismatch. These individual measurements include snapshot preparation and compiler startup.

Gradle reported 23 s for 73 executed tasks assembling both debug APKs and testing shared JVM code. With outputs already present, Strand reported 10.6 s for the demo build, install and launch, including a 7 s Gradle invocation with 36 of 37 tasks up to date. On a separate fresh copy, fullDebug sync took 7 s for one model task and assembly took 13 s for 37 executed tasks, both measured by Gradle.

Ran `target/desktop-bench --attach <strand-pid> 2` on the window owning the second emulator. The rows show the two approximately one-second samples in each state.

| State | Processes | Strand RSS, MiB | Tree RSS, MiB |
| --- | --- | --- | --- |
| Full app on the running AVD | 3 / 3 | 120.688 / 120.688 | 4534.859 / 4534.859 |
| After verified AVD shutdown | 1 / 1 | 120.672 / 120.672 | 120.672 / 120.672 |

RSS sums can count shared pages multiple times. This captures descendants of one IDE process and excludes the separate verification client and any independently owned ADB server. Short-lived processes may fall between samples. These observations establish emulator teardown for this run. They do not measure peak build memory or resolve the earlier accessibility retention issue.

## Workspace I/O · 2026-12-27

macOS 26.5.1, arm64, Rust 1.92.0, optimized with `rustc -O`. Run `bash scripts/workspace-bench.sh` from the root with Rust and Python 3. It compiles only the workspace library and a [standalone harness](../scripts/workspace-bench.rs). Fixtures live in a temporary directory under target and are removed on exit.

Each process writes an 8 MiB synthetic Kotlin text file. For each operation it warms up once, then times 31 iterations. The read includes UTF-8 validation and dropping the returned text. Save includes a snapshot copy, changing one trailing byte, writing, syncing, checking for a conflict and renaming. The harness verifies final bytes. It reports median and nearest-rank p95. On macOS Python collects peak RSS for the benchmark child only.

Three alternating pairs used the same harness, first with the library from `99bc8aa`, then with preallocated reads and streamed save checks. Each cell lists runs 1, 2 and 3.

| Metric | Original | Updated |
| --- | --- | --- |
| Warm read median, ms | 2.345 / 2.017 / 2.421 | 1.561 / 1.331 / 1.543 |
| Warm read p95, ms | 3.290 / 2.277 / 3.224 | 1.745 / 1.552 / 1.818 |
| Save median, ms | 11.359 / 11.338 / 11.829 | 9.838 / 10.000 / 9.960 |
| Save p95, ms | 13.245 / 12.296 / 12.349 | 10.715 / 10.416 / 10.377 |
| Process peak RSS, MiB | 532.84 / 534.84 / 534.86 | 25.72 / 25.72 / 25.73 |

This workload stresses repeated maximum-size files. Peak RSS is a high-water mark across the whole run, including setup and allocator effects. It cannot establish a leak, per-file cost, desktop memory, typing latency or startup time. The two changes were measured together.

### Independent repeat on the same Mac

One further pair on Rust 1.92.0 using the same harness measured 534.91 MiB peak RSS with `99bc8aa` and 25.73 MiB with the changes in `8b03683`. Read medians were 2.240 and 1.678 ms. Save medians were 11.976 and 10.030 ms. The fixture and process scope are unchanged.

## Project queries

On the M1 Max with 32 GiB, macOS 26.5.1 and Rust 1.92.0, run `rustc -O --edition 2024 --test src/lib.rs -o target/queries` then `target/queries navigation::tests::large_project_queries --ignored --nocapture`. The test creates 64 directories with 64 tiny Kotlin files each. It checks 64 matches for each query. These worker times omit the picker's 90 ms debounce, rendering and open buffers.

| Query | First run (ms) | Five warm runs (ms) | Warm median (ms) |
| --- | --- | --- | --- |
| File name `scr63` | 5.431 | 4.749, 4.943, 4.778, 4.807, 4.809 | 4.807 |
| Literal `class Screen63` | 79.275 | 76.066, 79.167, 78.511, 78.451, 77.969 | 78.451 |

## Mac release baseline · 2026-12-27

Release build `2e1b9c6`, M1 Max, 32 GiB, macOS 26.5.1, Xcode 26.5, Rust 1.101.0. Use the signed bundle from the Mac check and the 678-byte sample at that revision. Reproduce the [raw launch log](measurements/macos-m1max-registered.log) with these commands.

```sh
swiftc -O scripts/desktop-bench.swift -o target/desktop-bench
STRAND_BENCH_FILE=src/Partition.kt target/desktop-bench --registered examples/learning 6
```

The machine had already run Strand. Discarding run 1, the five warm launches took a median 404.586 ms and nearest-rank p95 491.640 ms from starting the process to observing a registered window. From Rust main to installing and requesting focus for the first editor, the median was 444.377 ms and p95 507.099 ms. These clocks start at different points. Only three of six runs reached the next GPUI frame callback during observation. Treat occluded and visible runs separately when setting targets.

Without `--registered`, an earlier first launch took 1,385 ms to an onscreen window. A second attempt timed out after 20 s, as did a later single run. Core Graphics reported an offscreen window despite a running process and a responsive accessibility tree. Resizing refreshed captures. Launch Services via `open -n target/Strand.app --args "$PWD/examples/learning" src/Partition.kt` subsequently produced a visible window. A profiled Launch Services run on the disposable copy measured 209.716 ms to the editor and 54.118 ms from the open request to the next GPUI callback. Eight character key events took 573, 406, 350, 373, 362, 349, 211 and 573 microseconds to that callback. GPUI can run the callback before presentation. Cold cache startup, first visible text and physical key-to-pixel latency remain unmeasured.

### Memory and CPU

Use `target/desktop-bench --attach PID 3` for three roughly one-second intervals. RSS is summed across descendants and can double count shared pages. CPU uses 10 ms process time increments, with 100% equal to a full core. Short-lived children can be missed. The first row used the final visible bundle. Other rows used the preceding UI build before automatic explorer expansion, with intermittent occlusion. The Git fixture contained Partition.kt, a 367-byte binary search example and Large.kt (package declaration, blank line and 24,000 generated functions, 948,908 bytes). The terminal used /bin/sh.

| State | Processes | Tree RSS samples (MiB) | Tree CPU (%) |
| --- | --- | --- | --- |
| Visible Partition.kt | 1 | 124.969 / 124.969 / 124.969 | 0.906 / 0.894 / 1.813 |
| Two tabs, unsaved edit | 1 | 123.344 / 123.344 / 123.344 | 0 / 0 / 0 |
| Two tabs, Git and terminal | 2 | 125.625 / 125.625 / 125.625 | 0 / 0 / 0 |
| Third tab Large.kt, shell hidden | 2 | 263.875 / 263.875 / 263.875 | 0 / 0.904 / 0 |
| Large.kt closed | 2 | 266.781 / 266.781 / 266.781 | 0 / 0 / 0 |
| All tabs closed | 2 | 266.797 / 266.750 / 266.750 | 0 / 0 / 0 |

Large.kt took 1.600 ms to mount and request focus. Highlighting and painting continue afterward. After close, `vmmap -summary` measured Strand's physical footprint at 90.5 MiB (239.2 MiB peak), with 86.9 MiB resident in empty MALLOC_SMALL regions. RSS alone cannot establish a leak. Closing the project ended both processes. Repeat with a second project window still open to measure retained shared resources.

Proposed regression checks on this machine are a 140 MiB median tree RSS ceiling and 2% median CPU after settling on the visible sample, and 550 ms median from main to editor on the registered launch workload. These rounded thresholds allow headroom over the small samples. Repeat under consistent visibility before enforcing in CI.

## Repeated editor closes · 2026-12-29

On the same Mac, start separate signed release processes from the code at `97f3f04` with Partition.kt visible. Keep one window, no shell and no Git panel. Use Computer Use with accessibility active to open Large.kt in Project and press Cmd+W four times, returning to Partition.kt each time. Repeat in a fresh process with the identical 948,908 bytes named Large.txt. The fixture starts with `package practice` and a blank line, followed by 24,000 lines of `fun score00000(n: Int): Int = n + 0`, incrementing both numbers from 0 to 23999, padding the name to five digits and using LF.

Sample `ps -p PID -o rss=`, `pgrep -P PID` and `vmmap -summary PID` in sequence with a one-second sleep between passes. There were no children. Read allocated bytes from the final malloc zone TOTAL. These are individual observations in MiB, with asynchronous sampling and different settling times.

| File | Initial RSS | Live allocations before | Live while open, cycles 1–4 | Live after each close | RSS after close 4 | Physical footprint after close 4 |
| --- | ---: | ---: | --- | --- | ---: | ---: |
| Kotlin | 117.7 | 13.0 | 138.6 / 138.8 / 150.3 / 149.9 | 24.9 / 24.9 / 36.0 / 36.0 | 302.3 | 140.8 |
| Plain text | 116.8 | 12.9 | 66.5 / 66.7 / 76.3 / 76.3 | 24.7 / 24.7 / 35.7 / 35.7 | 226.3 | 141.5 |

At the end of the longer Kotlin sampling run RSS fell to 276.2 MiB and footprint to 104.8 MiB. Empty MALLOC_SMALL regions still accounted for 77.5 MiB of resident pages. Kotlin costs more while open, but both cases retained about 23 MiB of extra live allocations.

In a separate Kotlin run launched with `open -n --env MallocStackLogging=1`, `heap -s PID` attributed the two largest retained blocks to AccessKit consumer hash tables keyed by NodeId with NodeState values. They totaled 11,632,640 bytes after one close and 23,232,512 bytes after seven. This is consistent with retained table capacity. It does not prove whether entries survive or predict the long-run bound. A GPUI regression test checks that the closed editor's weak reference expires after repaint. Keep accessibility enabled. Next compare longer runs with and without an accessibility client and inspect table capacity under upstream AccessKit updates.

### Desktop after resizing and staging

With `ad37bda` running via Launch Services, two small Kotlin tabs, the Git panel at 510 points showing two hunks, and a previously resized /bin/sh session hidden, three one-second `desktop-bench --attach PID 3` samples each showed two processes, 116.156 MiB root RSS, 118.609 MiB tree RSS and 0% tree CPU. This fixture had no large file open during that process lifetime. It is a separate workload from the retention experiment.

### Two worktree windows · 2026-12-29

Opened the branch list in the main project and BinarySearch.kt, Git and a shell in the [linked checkout](screenshots/worktree-build.jpg). Before running the Kotlin compiler, `target/desktop-bench --attach PID 3` observed two processes, 119.250 MiB root RSS, 121.594 MiB summed RSS and 0.000% tree CPU at idle. The root PID was the signed release test copy with both windows. Separate app instances were outside this process tree. This sample precedes the final changes to branch validation and staged diff generation. It establishes neither a per-window cost nor peak compiler memory.

### Two visible editors · 2026-12-30

On the same Mac, used a signed release copy of `863fe70` with a separate bundle identifier. Opened a disposable Kotlin repository through Launch Services, reviewed working changes and history, ran Split Editor from the command palette, opened BinarySearch.kt next to Partition.kt and hid Project. With both files saved, editor focus active and no terminal, ran `target/desktop-bench --attach PID 3` without further input.

| Sample | Processes | Tree RSS, MiB | Tree CPU, % |
| --- | ---: | ---: | ---: |
| 1 | 1 | 129.969 | 0.914 |
| 2 | 1 | 129.984 | 0.902 |
| 3 | 1 | 129.984 | 0.906 |

This is a short [split editor](screenshots/split-editors.jpg) observation after interacting with Git. Other Strand instances were outside this process tree. A matched single-pane control and repeated large-file cycles are still needed to isolate the extra cost of a split or characterize retention.

## History and tab navigation · 2026-12-30

On macOS 26.5.1 arm64, used Computer Use with the signed release from the source in `b209459`. Opened a six-commit Kotlin repository, followed Git blame, undid an edit, closed and reopened a tab, reviewed repository history and browsed from main to test. Closed a background tab, opened and dismissed the tab picker and left [two same-named files visible](screenshots/tab-panes.jpg). No terminal or language service was running.

Ran `target/desktop-bench --attach <pid> 3` on that window's process. The sampler reports the sum of resident memory across the process tree.

| Elapsed (s) | Processes | Tree RSS (MiB) | Tree CPU (%) |
| ---: | ---: | ---: | ---: |
| 1.131 | 1 | 125.938 | 0.904 |
| 2.235 | 1 | 125.938 | 0.905 |
| 3.346 | 1 | 125.938 | 0.900 |

These idle samples exclude short-lived Git subprocesses that had already exited. Peak Git memory, long-run retention and input latency require separate measurements.

## Matched accessibility runs · 2026-12-30

On the same M1 Max, ran two signed release copies of the same executable with the opt-in workload in `a7e94b4`. Each launched a fresh RetentionLab, kept the small Partition.kt open, then opened and closed the same 948,908-byte [Large.kt](screenshots/retention-cycle.jpg) 16 times. The script samples the process tree with ps and the root's footprint and allocated malloc bytes with vmmap. Both runs had one process at every checkpoint. The AX column indicates GPUI's accessibility state.

| Run | Closed cycles | Tree RSS (MiB) | Footprint (vmmap) | Live malloc (vmmap) |
| --- | ---: | ---: | ---: | ---: |
| [Control](measurements/retention-control.csv) | 0 | 115.828 | 72.2M | 12.7M |
| Control | 1 | 192.359 | 96.1M | 13.3M |
| Control | 3 | 193.219 | 71.9M | 13.2M |
| Control | 16 | 194.188 | 72.8M | 13.1M |
| [AX active](measurements/retention-ax.csv) | 0 | 117.688 | 73.2M | 13.2M |
| AX active | 1 | 253.188 | 83.8M | 25.0M |
| AX active | 3 | 292.625 | 123.1M | 36.1M |
| AX active | 16 | 299.281 | 129.8M | 36.1M |

All 32 weak editor handles expired. The control ended with 78.36 MiB more RSS and only 0.4M more live malloc. With accessibility active, live malloc grew by 22.9M and stayed at 36.1M from close 3 through 16 at vmmap precision. This agrees with the earlier AccessKit allocation trace. The experiment does not prove that every retained byte belongs to AccessKit or establish an upper bound for larger inputs. Accessibility remains enabled normally.

Run from the checkout on macOS. The benchmark feature is excluded from normal builds.

```sh
cargo build --locked --release --features retention-bench
python3 scripts/retention-bench.py > target/control.csv
python3 scripts/retention-bench.py --ax > target/ax.csv
```

Leave the control untouched. For the second run, attach an accessibility client to the printed bundle ID within 180 seconds. Computer Use exposed the large source text in this run. The harness checks the requested AX state, allows 1.2 seconds to open and one second to settle after close, and waits for a sampler acknowledgement. A preliminary background run switched model state without showing the large editor. Both reported runs explicitly call GPUI draw before closing and while sampling so the editor layout runs even under frame throttling. These measurements do not establish frame latency.

In a separate release trial after staging a resolution and accepting an unsaved edit, `target/desktop-bench --attach <pid> 3` observed one process, 118.531 MiB tree RSS in all three samples and 1.806%, 0.902%, 0.900% CPU. Git and Agents were open, sharing was enabled and no external request was in flight. This excludes the short-lived standalone Python client.

## Remaining measurements

| Workload | Measure |
| --- | --- |
| Cold and warm launch | Match cache conditions and extend first-paint trials to cold starts, large files and physical display timing. |
| Idle | CPU and RSS after settling, then after opening and closing tools |
| Editing | Key-to-frame latency during builds and analysis, many tabs, and retained memory after close |
| Indexing and Kotlin | Time to first correct result, completion and diagnostic latency, cancellation and peak memory |
| Git and worktrees | Status, diff and switch latency, concurrent tasks and incremental cost per worktree |
| Compose | Cold first render, warm edit-to-frame time, errors, worker memory after repeated refresh and close |

## Kotlin and Gradle · 2026-12-30

Signed arm64 release, Computer Use active, JDK 21.0.9, Gradle 9.9.2, Kotlin 2.3.20 and AGP 9.5.1. Follow the [Trails steps](../examples/trails/README.md) with `STRAND_PROFILE=1`. The final run used a clean copy, Gradle on PATH and cached dependencies. Each value is one observation. Query timings start before scheduling on the worker and end when the UI accepts its results. They exclude rendering and any subsequent file open.

| Operation | Observed |
| --- | --- |
| Find Usages during :shared:jvmTest | 11.895 ms, three hits |
| Go to Definition after the Android build | 3.622 ms, one hit |
| Project Symbols | 3.649 ms, 15 hits |
| Complete Identifier in a wrapper-backed copy with an unsaved edit | 4.218 ms, one hit |
| :app:assembleDebug in the clean copy | 9.5 s, all 32 tasks executed |

For process-tree sampling, run `target/desktop-bench --attach <pid> 3` while recompiling after fixing the type error. During a wrapper-backed run of :shared:compileKotlinJvm, all three samples saw three processes. Strand RSS stayed at 128.1 MiB. Tree RSS was 736.8, 799.5 and 868.8 MiB. A separate post-build sample after packaging Android found one process at 129.5 MiB. Sampling omitted startup and part of the build. The highest sample is not a peak measurement. Summed RSS can double-count shared pages. This fixture sets Kotlin compilation in-process inside Gradle and limits workers to three. Other compiler strategies may leave detached workers.
