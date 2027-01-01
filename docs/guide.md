# Vulpin user guide

[Return to the project overview](../README.md). Vulpin was previously developed as Strand and briefly KitFox. The app is now `Vulpin.app` and the executable is `vulpin`. Existing worktree storage and protocol identifiers are preserved.

Vulpin is a native workspace for mobile development, built in Rust with GPUI Kit. This guide covers the current Kotlin, Android and Kotlin Multiplatform workflows, including editing, Git and Gradle tasks. Each window owns its project model. Terminals and builds launch on demand.

See the [product specification](../SPEC.md), [engineering instructions](../AGENTS.md), [roadmap](../ROADMAP.md) and [development log](development.md) for current scope and verification status.

## macOS

Install Rust through rustup and use full Xcode. Vulpin pins Rust 1.101.0 in this checkout. Rust 1.92 cannot compile the locked GPUI dependencies. From the project root run:

    bash scripts/mac-check.sh

This runs the test suite, builds an optimized executable and assembles a local ad-hoc signed target/Vulpin.app. It opens a sample Kotlin practice folder. The first build downloads the pinned dependencies and may take several minutes. If Xcode reports missing Metal tools, install its Metal Toolchain component. For a development build against your own folder:

    cargo run --locked -- /absolute/path/to/project

Append a project-relative path to open a file on launch, for example `cargo run --locked -- examples/learning src/Partition.kt`.

Use a disposable project for initial verification. There is no installer, signing identity or notarization. The included GitHub Actions workflow runs only when installed in a GitHub repository. No repository is required for local builds.

## First run

1. Press Cmd+P and open Partition.kt, or choose **Project** in the header to browse the tree. The sample uses three-way partitioning. Check the line numbers and distinct Kotlin token colors.
2. Edit and switch tabs. A dot marks a modified tab. Cmd+S saves it. Cmd+W asks before discarding edits. Cmd+N opens New File in the active file's folder, or in the project root when no file is open. Choose a new filename anywhere inside the project. Cmd+O opens another folder in a separate window. Refresh rescans expanded folders. On Linux use Ctrl instead of Cmd.
3. Open Terminal with Option+F12 or **Terminal** in the floating action bar. Type pwd and git status in a Git project. The shell starts in the project directory. Hide and reopen the terminal to keep the session. Use the scroll wheel or Shift+Page Up/Down for scrollback. Closing a window ends its shell.
4. Edit the same file outside Vulpin, then try to save a different change inside Vulpin. The status bar should report the conflict. Copy out any wanted edits before discarding and reopening.

Project stays on the left as a folder tree. Git, Build, Kotlin, Devices, Preview, and Terminal share the right-hand work area. The floating action bar outlines the active tool. **Review** opens agent proposals beside the editor.

## Preferences

Choose **Preferences** in the floating action bar, press **Cmd+,** on macOS, or search for **Preferences** under **Commands**. Set **Appearance** to System, Light, or Dark and choose Graphite, Blueprint, or Iris under **Color scheme**. Both choices apply to all Vulpin windows and save automatically. The default is Dark with Graphite.

On macOS Vulpin stores the choice in `~/Library/Application Support/Vulpin/preferences.json`. To edit it directly, close Vulpin and set `"appearance"` to `"system"`, `"light"`, or `"dark"`. Set `VULPIN_CONFIG_DIR` to an absolute directory before launching to use a separate preferences file.

## Keyboard navigation

| macOS | Action |
| --- | --- |
| Cmd+Shift+O or Cmd+P | Find a file by name, path or letters in order |
| Cmd+Shift+P | Search and run a command |
| Cmd+, | Open Preferences |
| Cmd+B / Option+F7 | Go to a Kotlin definition / find usages in the active compilation |
| Shift+F6 | Review a Kotlin function rename |
| Cmd+Option+O / Cmd+J | Filter Kotlin project symbols / complete an identifier |
| Cmd+Option+K | Inspect a Kotlin expression with the installed K2 compiler |
| Cmd+0 | Toggle Build |
| Cmd+\ | Split the editor or return to a single pane |
| Cmd+Shift+F | Search the project for case-sensitive literal text, including unsaved editor contents |
| Up / Down, Return, Escape | Choose a result, open it or dismiss the picker |
| Page Up / Page Down | Move seven results at a time in file, text or tab searches |
| Cmd+F / Cmd+R | Find / replace within the current editor |
| Cmd+Shift+[ / Cmd+Shift+] | Previous / next tab |
| Cmd+E | Filter open tabs by path |
| Ctrl+Tab | Switch to the last active tab |
| Cmd+Shift+T | Reopen the most recently closed file from disk |
| Cmd+1 / Cmd+9 | Toggle the Project tree or Git tool |
| Cmd+Option+Left / Right | Resize the active side tool or, when it is closed, the Project tree |
| Cmd+Option+Up / Down | Resize the tool when it is stacked below the editor |

File and text searches show up to 100 results. Up and Down wrap at the ends. Page Up and Page Down stop at the first or last match. Use a narrower query to refine matches. Search skips generated directories using the same rules as the explorer.

Tools open beside the editor and share one resizable right-hand area. Drag its left edge, or use Cmd+Option+Left/Right. Narrow windows stack tools below the editor, where the top edge and Cmd+Option+Up/Down resize them. Double-click a divider to restore its default. Use **Activity** in the header to review an agent task while a tool is open. The terminal header shows columns × rows. Run `stty size` to check the shell's rows and columns.

### Kotlin and Gradle

Place the cursor on a name in a Kotlin file or script. **Go to Definition** (Cmd+B) uses K2 in synced Gradle compilations and falls back to a source lookup when K2 cannot find a source declaration. It jumps to a unique result and lists ambiguous matches. **Find Usages** (Option+F7) lists resolved references to the selected callable, including calls and callable references, in the active compilation. If K2 cannot resolve the symbol, the list is labeled **Text matches**. **Project Symbols** and **Complete Identifier** filter as you type. Return opens a location or [inserts a completion](screenshots/member-candidate.jpg). Undo works normally. **Syntax Diagnostics** in Commands checks the active buffer and marks [parser errors](screenshots/kotlin-syntax.jpg). These commands include unsaved edits. Cmd+J uses the installed K2 compiler for public members after a dot in Kotlin source. Sync Gradle to include dependency classes. The source-based commands also cover Kotlin scripts and unqualified identifiers. In **Kotlin** in the floating action bar, enable **Live on** to refresh diagnostics after a pause in editing.

**Rename Kotlin Function** (Shift+F6) reviews a local or file-private function in its own source file. Enter the new name and review the declaration and reference lines, then choose **Apply rename**. K2 checks the proposed name and bindings before the editor changes the buffer. Save when ready, or use Cmd+Z to undo the entire rename. Sync Gradle first in Gradle projects. Rename requires an error-free compilation and leaves comments and strings alone. Public APIs, type names, compiler-plugin references and cross-compilation rename are outside this workflow.

Open the folder containing Gradle settings. Choose **Build** in the floating action bar or press Cmd+0 to inspect [modules, targets, variants and source sets](screenshots/gradle-discovery.jpg). **Rescan** reads saved settings and build scripts without executing project code. Suggestions come from literal declarations and directories. Dynamic builds may need an explicit task. Choose a bordered task button to fill the task field, or enter a task such as `:app:assembleDebug` or `:shared:jvmTest`. Save edits and choose **Run task**. Use the root `tasks` suggestion for Gradle's own listing.

**Run tasks only in trusted projects.** Gradle runs project code with your account's permissions and may download tools and dependencies. Vulpin prefers an executable `gradlew` in the project, otherwise it searches for installed Gradle. Supply a compatible JDK and Android SDK as required by your build. Set `JAVA_HOME`, `ANDROID_HOME` and `PATH` when launching the executable from a shell, or configure the SDK in the project's local.properties.

Use the tool divider to resize Build. **Output** streams the latest 1,000 lines and **Copy output** copies that history. **Problems** lists up to 256 file diagnostics. Click a [compiler message](screenshots/gradle-diagnostic.jpg) to select its source. Save and rebuild if the file changed. Hide the panel to keep working or choose **Cancel build** to [stop the task](screenshots/gradle-cancel.jpg). The next run replaces the previous output.

### Variant selection, compiler inspection and Android

1. In a **trusted** project, save edits and choose **Build → Variants → Sync Gradle**. Sync evaluates build logic and can download dependencies. Check the highlighted [compilation and source roots](screenshots/android-variants.jpg). **Select & sync** switches the Gradle task, Kotlin source scope, classpath and deployment target together. Synced KMP Android and JVM targets include their platform sources and separate **Common** roots. **Rescan** returns to static discovery. Sync again after changing build configuration or generating sources.
2. In a `.kt` file, place the caret on a call or property and press **Cmd+Option+K**. If the project still needs sync, choose **Sync & inspect** in the Kotlin tab. This evaluates the saved build scripts and inspects the original caret if it is still active when sync completes. The tab shows the [inferred type and source declaration](screenshots/kotlin-k2.jpg) when available. Click **Go to declaration** or a [diagnostic](screenshots/kotlin-live.jpg) to navigate. Inspection includes unsaved edits after sync. For projects without Gradle files, K2 uses the project sources directly. Use an installed JDK and Kotlin 2.3.20 distribution. Set `JAVA_HOME` and `KOTLIN_HOME` if discovery fails.
3. In [**Devices**](screenshots/emulator-devices.jpg), start an installed AVD in a detached, read-only session or refresh to find an online emulator. Use **Build & run** on the intended emulator to assemble, install or replace the selected app and [launch its activity](screenshots/android-launched.jpg). Use a disposable AVD. Cancelling after installation can leave the app installed. **Stop emulator** controls only the session started from that window. Stop before closing Vulpin or close the emulator separately.

Device control requires Android SDK Emulator, Platform-Tools and Build-Tools. Set `ANDROID_HOME` or install under `~/Library/Android/sdk` on Mac. The device tools ignore project-local SDK overrides. Try [Trails](../examples/trails/README.md) to compare the [demo](screenshots/trails-demo.png) and [full](screenshots/trails-full.png) apps.

### Compose Preview prototype

From a trusted project, choose **Preview** in the floating action bar, then **Render preview**. **Auto on** refreshes after saves while Preview is visible. Use **Open Build** to read **Problems** or **Output**. The [desktop sample](../examples/compose-preview/README.md) compiles the selected saved source in a warm JVM. The [Android sample](../examples/layoutlib-preview/README.md) uses the Layoutlib screenshot engine and reuses Gradle build outputs.

### Tabs and breadcrumbs

Choose **Tabs** or press Cmd+E for [open files in recent order](screenshots/modified-tabs.jpg). The current file comes last. Type part of a path, such as `test/`, and press Return. Tabs with the same name include enough parent folders to tell them apart. Middle-click a tab to close it. Vulpin asks before discarding edits. Each window remembers up to 32 closed paths. Reopening reads the saved file, so discarded edits cannot be recovered.

Click a folder in the [path below the tabs](screenshots/breadcrumbs.jpg) to browse its children. Click the filename or run **Browse Breadcrumbs** to find siblings. Up and Down select an entry, Right enters a folder and Left or Backspace goes up. Return opens the selection. Escape returns to the editor.

### Commands and split editors

Choose **Commands** or press Cmd+Shift+P. Type part of a command, such as `git`, use the arrow keys and press Return. Escape dismisses the palette. File commands appear when a file is open.

Press Cmd+\ or run **Split Editor** from Commands to edit two different files side by side. With one tab open, pick a second file. With several tabs, the next tab opens beside the active one. Click a pane or run **Focus Other Pane** to move between them. Save and Close act on the highlighted pane. Opening a third file replaces the active view and keeps the previous tab open. Drag the divider to resize or double-click it to center it. **Unsplit Editor** keeps both tabs and their edits.

### Review a file and its history

Run **File Diff** from Commands or choose the diff next to a path in **Git** in the floating action bar. **Unstaged** compares the index with the saved file. **Staged** compares HEAD with the index. Save first to include editor changes. Choose **Unified** or **Side by side** and use **Previous hunk** and **Next hunk** to move between changes. Colored spans mark the changed middle of paired lines.

Run **File History** from Commands to see up to 100 changes to the file along the first-parent chain. Click a commit to review its patch. Vulpin follows renames detected by Git and compares merges with their first parent. Use **Refresh** after external changes and Escape to return to the editor. Both views are read-only and support UTF-8 text patches up to 128 KiB, 800 lines and 4,096 bytes per line.

### Repository history and Git blame

Open Git with Cmd+9 and choose [Repository history](screenshots/repository-history.jpg) or run **Repository History** from Commands. Select a commit, then a changed file to review its patch. Vulpin lists up to 100 commits reachable from HEAD, including merged branches. Merge patches compare against the first parent. The viewer accepts up to 2,000 paths per commit and uses the same patch limits as file history.

Run **Git Blame** from Commands to open [file annotations](screenshots/git-blame.jpg). It reads the tracked file on disk. Save first to include editor changes. Saved changes without a commit are highlighted as **Uncommitted**. Click a committed line to inspect [its original patch](screenshots/blame-origin.jpg), including changes before a rename. Escape returns to blame, then to the editor. Use **Refresh** after changes on disk.

Blame accepts regular UTF-8 files up to 512 KiB, 10,000 lines and 4,096 bytes per line. Very long commit metadata can exceed the 4 MiB Git output limit.

### Stage saved changes

Open a trusted Git checkout or linked worktree at its root and press Cmd+9. Click a file name to open it. Use **Stage** or **Unstage** for a whole file. On modified text files, choose **Hunks** to review and stage or unstage an individual hunk. Check the result with `git diff --cached`. Unstaging leaves working files intact.

Save the affected tabs first. Git refreshes after saves while visible and after index operations. Click **Refresh** after external changes. The panel shows the first 200 paths. Whole-file actions are unavailable on partially staged files. Review overlapping or index-only edits, links and submodules in Git. Inline review accepts UTF-8 diffs up to 64 KiB, 400 lines and 2,048 bytes per line per comparison, without mode changes.

### Resolve Git conflicts

1. Open Git with Cmd+9 and choose **Resolve** beside a conflicted file. Save any edits first. The [upper panes](screenshots/merge-review.jpg) show Git stages 2 and 3. The result below starts with the saved working file.
2. Choose **Use ours**, **Use theirs** or **Use both** for the highlighted block. Previous and Next navigate remaining blocks. **Reset preview** restores the saved version. Escape leaves the preview without writing.
3. Choose **Open in editor**, finish any manual edits and save with Cmd+S. Return to **Resolve**, review the saved text and choose **Stage resolution**. If Git or the file changed meanwhile, refresh and review again. Finish the merge or rebase in Git.

Vulpin handles same-mode regular UTF-8 files with both-modified or both-added conflicts, up to 128 KiB, 4,096 lines and 4,096 bytes per line. Use Git for deletion or rename conflicts, shorter custom markers, binary files or filters that change the staged bytes. During rebase, check the actual stage contents before choosing a side.

### Commit reviewed changes

In Git, choose **Review commit** to see the staged diff, local branch and tree ID. Enter a short message and choose **Commit staged**. Unstaged and unsaved edits stay out of the commit. If the index or branch changes during review, use **Refresh diff** and check the new patch. Escape returns to the editor.

Review supports UTF-8 text patches up to 128 KiB, 800 lines and 4,096 bytes per line. Use Git directly for binary or larger patches, detached HEAD, ongoing merges, signed commits or repositories with executable commit hooks. Vulpin makes local commits only.

### Switch branches or open a worktree

Choose **Branches** in Git. The lists show up to 200 local branches and 200 checkouts. Use **Switch** or enter a new name and choose **Create and switch**. Save tabs, finish Git operations, close other windows for this checkout and commit or stash changes including untracked files first. Git status can report a clean tree when files use `assume-unchanged` or `skip-worktree`. Vulpin refuses to switch in that case.

To keep working on two branches, enter a new branch name and choose **Create worktree**. Vulpin opens a separate window at the current commit with its own tabs and shell. Local edits stay in the original checkout. On macOS, managed checkouts live under `~/Library/Application Support/Strand/Worktrees`. Use **Open window** for an existing checkout.

To retire a managed checkout, stop any jobs there and close its windows. From another checkout, choose **Remove…** and confirm **Remove checkout**. Vulpin keeps the branch and commits. It refuses dirty, locked or detached checkouts and checks for ignored files such as build output. The open-window check covers one Vulpin process. Close other apps using the checkout before removal.

### Connect a local agent

Choose **Delegate**, then **Enable sharing** and **Copy path**. The adapter is off by default. While enabled, programs running under your account can read this project and unsaved buffers. Enable it only for trusted work. **Close panel** returns the space to the editor. **Stop sharing** ends the session.

From the Vulpin checkout, read the open tabs and current buffer with the bundled Python client.

    socket="$(pbpaste)"
    python3 scripts/strand-agent.py "$socket" '{"op":"workspace"}'
    python3 scripts/strand-agent.py "$socket" '{"op":"snapshot"}'

Incoming proposals add a **Review 1** button without moving focus. Open it to see the [source location and diff](screenshots/shared-workbench-review.jpg). **Apply to buffer** changes the live text. Cmd+Z undoes it and Cmd+S writes it to disk. **Dismiss** closes the proposal. If the source changed, clear the stale proposal and ask the client to request a fresh snapshot. **Recent** shows the last eight outcomes. See the [v1 client guide](adapter.md) for revision checks, search, Git inspection and cancellable worktree scans.

## Verification

    cargo fmt --check
    cargo build --locked
    cargo test --locked --features ui-test

For a standalone workspace I/O benchmark, run `bash scripts/workspace-bench.sh` with Rust and Python 3. See [measurements and limitations](performance.md).

The original Linux development build linked and its test suite passed. Tests cover path restrictions, lazy file listing, duplicate creation, binary rejection, Unicode round trips, external edits, a real PTY round trip and a headless GPUI window. The window test clicks project rows and tabs, enters Kotlin text, verifies the dirty-close guard, saves via button and shortcut, then checks the disk bytes. It does not validate macOS-specific dialogs, Metal presentation, actual pixel colors, accessibility, keyboard layout or display latency. Linux builds need GPUI native dependencies including X11, xkbcommon and fontconfig.

## Current boundaries

- Text files only, UTF-8 up to 8 MiB. Symlinks and common generated directories are omitted. External changes are checked on save, with a remaining race between the final check and rename. Save replaces the file with a sibling temporary file and preserves Unix permissions. Extended metadata and hard-link identity are not retained. No autosave or crash recovery. Do not use this as your only copy.
- One resizable PTY per window with ANSI colors and 1,000 scrollback lines. It uses an installed monospace Nerd Font when available, or the platform monospace font. Terminal selection and IME remain open. Narrowing across a wide glyph may keep extra columns to preserve it.
- Source lookups use Tree-sitter. Compiler-backed navigation, completion and inspection use version-sensitive K2 internals on demand. K2 supports up to 1,024 source files and 16 MiB. Android variants and Kotlin Multiplatform Android and JVM main compilations are supported on Unix. K2 follows the selected `actual` declaration for platform calls. Generated code, compiler plugins, custom dependency mappings and other KMP targets may be incomplete. Deployment needs one signed, unsplit APK with a launcher. No physical device support. No SDK is bundled. The local adapter supports reviewed single-range edits and searches. It cannot run builds.
- Model construction time printed on launch excludes first paint. See [Mac measurements and proposed regression checks](performance.md) and [native screenshots](development.md).
