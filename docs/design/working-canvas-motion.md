# Working canvas motion study

[Open the interactive prototype](working-canvas.html) · [Compare screenshots](working-canvas-study.html) · [Watch the original spring study](working-canvas-motion.mp4). Use **Lift tray**, **Follow dock**, or **Tool column** in the prototype header to switch the design with the current tool open. The study links are for comparison. The prototypes use the same six tools, left Project tree, and right Activity.

| Treatment | Where tools open | Trade-off |
| --- | --- | --- |
| [Lift tray](working-canvas-lift.png) | A broad surface rises into its own space below the editor. | Good room for output and controls. The last visible lines can move out of the viewport. |
| [Follow dock](working-canvas-follow.png) | A compact floating surface tracks the selected item along the dock. | Keeps the editor at full size. The panel can cover code while open. |
| [Tool column](working-canvas-rail.png) | A narrow panel rises below Activity on the right. | Keeps the full code viewport and preserves the task header. Long logs and diffs have less horizontal room. |

Lift tray is the leading option for a full mobile development workspace. Its output stays out of the source and task surfaces and it gives Build, Terminal, Git, and Preview consistent space. The cost is less visible code while a tool is open. Try scrolling a long log and following its diagnostic back to the source before choosing a native layout.

## What moves

The dock selection and open tool react together. Follow dock carries position and velocity if you change tools mid-flight. Project and Activity slide in from their respective sides. A returned patch moves its own Activity card or review control a few pixels while the source stays still. Opening review puts the proposal at the affected line. [Apple’s Animate with springs session](https://developer.apple.com/videos/play/wwdc2023/10158/)

Reduced motion applies final states immediately. Narrow windows put the tools into the document flow.

## Resource limits

One on-demand frame callback updates active transforms. The tool content is reused during unrelated activity updates. A closing tray becomes inert immediately, then clears its content after settling. The loop stops when the last spring settles, with a 550 ms upper limit per target. The concepts use opaque surfaces and no backdrop blur. There is no animation dependency.

In a 1280 × 820 headless Chrome run on macOS, Lift tray retained 410 DOM nodes after each of three batches of 40 open, switch, and close cycles. Used JavaScript heap after a forced collection was 755 KiB initially, then 805, 812, and 814 KiB. The frame callback queue peaked at one and went to zero at rest. The sampled heap covers the page's JavaScript. Native rendering cost, process-tree memory, and typing latency still require measurement on a real GPUI slice.

The three standalone screenshots show the same simulated Build diagnostic. The browser checks also exercised rapid changes of direction in Follow dock, all six tools, inline review, the stale revision guard, terminal draft and focus retention during agent completion, reduced motion, and the narrow layout.

## Long output

Build, Kotlin, Git, and Terminal have an independent output region that scrolls in both directions while the controls stay in place. **Expand output** uses the canvas and **Restore size** returns to the compact layout. Opening the same report again retains where you were reading. Git has independently scrollable history and diff reports.

The samples include more than 400 Build lines, more than 320 Kotlin lines, 240 Git commits, and a 24-file sample diff. Terminal starts with sample Git scrollback. Type a command and press Enter. Use Up and Down for command history. Try `help`, `git log --oneline`, or `./gradlew :app:assembleDemoDebug`. The simulated Terminal retains the latest 800 output lines and 80 commands. [Expanded Build](working-canvas-build-output.png) · [Expanded Terminal](working-canvas-terminal-output.png)
