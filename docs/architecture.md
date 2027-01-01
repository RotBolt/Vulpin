# Vulpin architecture

The native [workbench](../src/workbench.rs) opens the folder tree on the left and keeps the process-backed workspace tools in a resizable bottom dock. A local agent proposal opens beside the editor on wide windows. Tool selection reveals the existing session instead of allocating another frontend, worker or terminal process.

## Current ownership

| Boundary | Responsibility |
| --- | --- |
| [src/lib.rs](../src/lib.rs) | Standard-library project model. Canonical root, relative paths, directory enumeration, UTF-8 reads, exclusive creation, conflict-aware saves and extension-based language selection. |
| [src/buffer.rs](../src/buffer.rs) | Process-local buffer identity, revision-checked edit callbacks, pending save ownership and reconciliation. |
| [src/kotlin.rs](../src/kotlin.rs) | Cancellable Tree-sitter queries over live snapshots and project files. [Kotlin commands](../src/intelligence.rs) own focus, syntax markers and revision checks for completion. |
| [src/compiler.rs](../src/compiler.rs) | Private snapshot creation, K2 process, UTF-16 mapping and validation. [Inspection](../src/builds/semantic.rs) owns revisions and diagnostics. |
| [src/sync.rs](../src/sync.rs) | Explicit Gradle model import. [Variants](../src/builds/variants.rs) owns the selection in each window. |
| [src/android.rs](../src/android.rs) | Android SDK, emulator lifecycle and APK installation. [Devices](../src/builds/devices.rs) owns emulator handles independently of project reloads. |
| [src/gradle.rs](../src/gradle.rs) | Static Gradle hints from settings, scripts and source directories. Reads at most 256 KiB per script with a 4 MiB budget and 256 included projects. |
| [src/build.rs](../src/build.rs) | Unix task execution, process-group cancellation and [compiler locations](../src/build/diagnostic.rs). The [Build panel](../src/builds.rs) owns task selection and the last run’s output. |
| [src/adapter.rs](../src/adapter.rs) | Opt-in Unix socket, versioned input, project and Git queries. [Agent panel](../src/agent.rs) owns snapshots, human review, worktree scans and recent outcomes. |
| [src/resolve.rs](../src/resolve.rs) | Conflict preview, live editor handoff and staging through [Git conflict operations](../src/git/conflicts.rs). |
| [src/navigation.rs](../src/navigation.rs) | Cancellable path ranking and literal search. Live snapshots shadow files, including deleted files still open in the editor. |
| [src/git.rs](../src/git.rs) | Git porcelain v2 status, index updates, [hunks](../src/git/hunks.rs), [commits](../src/git/commits.rs), [local branches](../src/git/branches.rs) and [worktrees](../src/git/trees.rs) at an explicit root. |
| [src/repository.rs](../src/repository.rs) | Full-window review and branch controls, background repository jobs, open-window guards and tab reconciliation. |
| [src/inspect.rs](../src/inspect.rs) | Read-only file review using [saved comparisons](../src/git/comparison.rs) and [file history](../src/git/history.rs). The [diff renderer](../src/diff.rs) shares one parsed patch between layouts. |
| [src/timeline.rs](../src/timeline.rs) | Repository and line review. Uses [commit and file queries](../src/git/log.rs), [line attribution](../src/git/blame.rs) and the shared diff renderer. |
| [src/tabs.rs](../src/tabs.rs) | Recent tab order, path labels, open-tab filtering and reopening. [Breadcrumbs](../src/crumbs.rs) browse directories relative to the project root. |
| [src/split.rs](../src/split.rs) | Maps two visible panes to distinct entries in Studio's tab list. The [palette](../src/palette.rs) binds commands to existing window actions. |
| [src/main.rs](../src/main.rs) | GPUI Kit application, one Studio per window. Owns folder cache, tabs, editor entities, prompts, focus and terminal rendering. [Picker](../src/picker.rs) and [Git changes](../src/changes.rs) are window controls. |
| [src/terminal.rs](../src/terminal.rs) | One lazily started shell per window via portable-pty. Bounded channels connect reader and writer threads. A waiter reaps the child. vt100 holds screen and scrollback. |
| [Cargo.toml](../Cargo.toml) | Default desktop feature. The ui-test feature adds GPUI test support. No background workspace daemon or remote API. |

The app accepts a project directory and optional relative file. Opening another project creates another window. The initial root is resolved before starting GPUI. Subsequent project opens, file creation, scans, reads and writes use the background executor. A later selection invalidates an outstanding read. The picker holds one request identity. Replacing or closing it cancels obsolete work through a weak reference. After a 90 ms debounce, search materializes one shared rope snapshot at a time off the UI thread. The UI keeps at most 100 hits. Git is requested explicitly and renders up to 200 paths. A slow Git process can still hold a worker until it exits.

## Kotlin and Gradle

Opening a project starts neither analysis nor Gradle. Each Tree-sitter command snapshots open ropes, parses the active file first and discards syntax trees as it goes. Other open buffers precede disk files. The query stops at 256 hits, 2,048 Kotlin files or a 24 MiB budget, with a 2 MiB individual limit. Dropping the palette cancels the query. Applying a completion rechecks buffer identity, revision, text and IME state, then uses one undoable editor replacement. The editor clears diagnostic marks on changes.

Explicit sync runs a temporary [init script](../src/sync/model.gradle) with the existing cancellable runner. Android Components and Kotlin Android/JVM compilations supply task identities, roots and outputs. Only the selected compilation resolves its classpath. For project dependencies, explicit sync matches each resolved compile edge to a single local API publication. Ambiguous or unmodeled publications generate a warning. Android KMP libraries supply their Android SDK boot classpath. The private report is limited to 8 MiB, 256 projects and 512 compilations. A successful result replaces the model together with the selection. Changing a build script in Vulpin clears the active scope. External changes require a fresh sync.

Compiler inspection stages up to 1,024 Kotlin and Java files totaling 16 MiB in a private directory. Open buffers take precedence. Gradle supplies common roots for the active compilation using the difference between all source sets and directly attached source sets. A change in a file’s common status invalidates the worker model even when its bytes match. The [JVM worker](../src/compiler/worker.rs) replaces changed snapshots and reuses one resolved FIR model for unchanged inputs. An edit rebuilds the selected compilation in the warm JVM. The worker has a 512 MiB heap, 45-second request deadline and 2 MiB response limit. It recycles after 24 queries, exits after 60 seconds idle and has a background reaper. A changed archive classpath or an untracked class directory forces a fresh worker.

The [Java helper](../src/compiler/VulpinK2.java) visits resolved expressions, matches declarations by symbol identity and queries the receiver's scope for public members. The completion UI rechecks open dependency revisions and live text before insertion. Live diagnostics use a 450 ms debounce and discard cancelled or stale results. Combined source analysis can differ from separate Gradle modules and their compiler flags.

Find Usages traverses the current FIR model on demand and emits at most 256 distinct reference ranges. It keeps no persistent reference index. [Rename validation](../src/compiler/refactor.rs) builds a candidate for a local or file-private function and runs it through the same worker, checking that the edited references still bind to the declaration. [The editor](../src/kotlin_rename.rs) checks the live inputs and buffer revision before applying one undoable range replacement. Saving uses the normal file conflict checks.

[Compose Preview](../src/build/preview.rs) runs the trusted project's explicit root Gradle task against saved files. It hands a private output path to the renderer, limits the returned PNG to 4 MiB and 2,048 pixels per side, and decodes off the UI thread. The pane keeps the previous frame during refresh and releases it when a new valid frame arrives. Auto refresh is explicit per window and debounces successful saves by 160 ms while Preview is visible. Compiler problems use the Gradle diagnostic workflow.

An optional `vulpin-preview.json` declares a Kotlin file and bootstrap inputs. The [preview session](../src/build/preview/session.rs) stages that file and requests a new frame from a project-provided JVM. Gradle starts only when the worker is cold or the bootstrap inputs change. The sample worker uses the Compose compiler plugin, creates a fresh scene and classloader for each changed file, and caches the last frame for identical input. It recycles after 12 requests or 45 seconds idle. The Android fixture uses the regular Gradle preview task to render Android resources with Layoutlib and directs reference image writes to the private session directory.

[Preferences](../src/preferences.rs) saves the global appearance choice atomically, updates GPUI and the workspace colors together, and responds to system appearance changes when selected.

Device discovery and startup run independently of sync. Vulpin cold-boots one read-only AVD per window, waits for Android boot completion and tracks the child process group. Stop only targets that owned group. Deployment rechecks the selected ADB transport and emulator properties, matches one local APK against AGP metadata and aapt, then installs and launches the resolved component. Build, install and launch share cancellation. Android may already have applied an install when cancellation occurs.

Static task discovery and execution are separate. The user starts one task against saved files in the current window. A worker checks the project root, resolves the wrapper or Gradle executable and passes one validated task as an argument. The wrapper and build logic are trusted code. A dedicated thread merges stdout and stderr, caps lines at 8 KiB before decoding and sends through a bounded 128-event channel. The window retains 1,000 lines and the first 256 diagnostics. Cancellation signals the child group, allows 750 ms for shutdown, escalates and waits for the leader. Detached processes can escape process groups. Single-use Gradle daemons and compiler workers need independent observation.

Location parsing accepts project files only. Navigation rereads disk off the UI thread, checks modification time against build start, converts one-based UTF-16 columns and compares any open editor with the reread file. A newer selection or build cancels the jump. This guards ordinary edits. It cannot prove exactly which bytes a compiler read across concurrent external changes.

## Editor focus and commands

The active tab owns the target for Save, Close and file commands. A split remembers the other tab index and which side has focus. Selection of a visible tab changes focus without moving either file. Opening a third tab reuses the active side. Mouse capture selects a pane before the underlying editor handles a click. A focus subscription also handles keyboard focus changes. Closing a visible tab collapses the split. Closing a hidden clean tab adjusts both indices in place. A branch reload maps surviving panes back by relative path.

GPUI Kit filters a per-invocation command list. A deferred confirmation must identify the same palette entity before dispatch. Commands restore editor focus and call the same operations as the toolbar. The picker, breadcrumbs menu and palette are mutually exclusive.

The tab picker filters only open paths and sorts by the last selection sequence, with the active tab last. It checks the current input before acting on Return because an input event can arrive late. Close compares the live rope against the saved text and blocks while saving. The last 32 distinct closed paths carry no buffer state. Breadcrumbs reuse explorer listings or load one directory on a worker. Dismissing the menu drops the task and a selection sequence guards late results.

## Read-only file review

Each Studio allows one active Git read for the file viewer and one replaceable pending selection. A generation check drops results after navigation or dismissal. A running Git subprocess can finish after dismissal. Saved comparisons recheck the selected Git record after reading the patch. Untracked text uses the project's bounded reader. These views never update the index.

File history parses NUL-separated first-parent Git records, following detected renames and keeping the path at each revision. Selecting an entry loads its patch by object ID. At most 100 records and 512 KiB of log output are accepted. A virtual list renders the visible rows. The side-by-side layout pairs deletions and additions in order within each run and shares scroll state. Intraline highlighting marks the span between the common Unicode prefix and suffix.

Repository history reads up to 100 commits reachable from HEAD in Git date order. Changed files and patches use full object IDs. The worker checks the selected path pair against the same commit before generating a literal patch. Roots use the empty tree and merges use their first parent. Metadata is limited to 512 KiB per response and 2,000 changed files per commit.

Blame reads a tracked working file up to 512 KiB, verifies its metadata again and compares every returned source line against the saved text. The parser caps Git output at 4 MiB and decodes historical filenames. Selecting a committed line opens that object and path directly, even outside the recent list. The timeline keeps one running read and one replaceable selection, discards stale results and virtualizes changed files and annotated lines.

## Tool windows and Git

[Panels](../src/panels.rs) hold three independent preferred sizes per window. GPUI Kit handles provide drag and reset. The final mouse-up also sets the extent when macOS coalesces the drag. The terminal grid uses the font advance and available viewport. A one-element queue coalesces kernel resize requests on the PTY writer thread. Both vt100 grids are checked before shrinking to avoid splitting a wide glyph. The screen is capped at 512 columns and 256 rows.

One background operation per Git panel inspects or updates the repository. Refresh requests coalesce. Before submitting an edit the UI checks the affected tabs, including both names of a rename and live text whose change notification may still be queued. A pending index update delays normal window close.

Git operations clear inherited Git environment overrides and use literal paths. A staging selection includes the canonical root, branch and HEAD, raw status record, and file metadata. Index updates acquire the worktree's index.lock exclusively and recheck the selection. Git updates a temporary index in the same private Git directory. Hunk actions recompute the diff and require the reviewed patch to match. For partial files, staged hunks must also appear in the HEAD-to-disk diff. A metadata recheck precedes atomic publication. Staging and unstaging leave working files intact.

Commit review uses a temporary copy of the locked index to write an immutable tree. The patch compares that tree with the parent or empty tree. The lock is released during human review. Submission locks the index again and compares the root, branch, parent, tree and patch. After checking hook and signing requirements, Vulpin uses `commit-tree`, checks symbolic HEAD and updates the named branch with `update-ref` conditional on the old tip. A failed ref update can leave an unreachable object. The symbolic HEAD check and branch update are separate.

Branch switching checks open windows and live tabs, including pending saves. The worker verifies tracked paths and Git status before calling `git switch` with ignored-file overwrite disabled. After any switch attempt, the worker rereads open paths because a failing checkout hook can follow a successful checkout. The UI invalidates old folder scans, retains unchanged or newly edited tabs, remounts changed files and closes unavailable clean files.

Managed worktrees have a path receipt in their private Git directory. Cleanup checks window roots in the same process and revalidates the receipt, path, branch and commit. It locks the linked index, checks tracked flags and status including ignored files, then calls Git without force. The branch remains. A separate process or external writer can race these checks. Git filters and checkout hooks can run during normal operations, so projects must be trusted. Forced termination may leave a lock file.

## Resolving conflicts

For UU and AA records the worker reads the two unmerged blobs by object ID and captures the working text and index identity. The marker parser handles ordinary and diff3 blocks with byte ranges. Side choices preserve text outside the selected block. Three virtual lists show the two stages and result. Opening a draft in a live tab checks the saved snapshot and actual editor contents. The ordinary save path protects against an external write.

Staging requires a fresh review of a marker-free saved result. Under the index lock the worker repeats the review, updates a temporary index and checks the stage-zero path, mode and blob bytes before publication. Changed disk metadata or index identity invalidates the review. The working file stays untouched by staging. Git owns merge and rebase completion.

## Local agent sessions

The [v1 protocol](adapter.md) uses one socket worker per enabled window. Only a one-element channel connects the worker to the window. GPUI lends immutable rope clones for searches and snapshots. The worker handles serialization, directory reads and Git operations. Worktree scans run on the background executor, check cancellation during traversal and return only if the task ID still matches. Stopping sharing drops the receiver and window-owned state. An in-flight read can take time to finish.

A proposal consumes the last snapshot token for that session. The window keeps the buffer instance, revision and rope together. Before applying the edit it checks all three, the bound proposal ID and any active IME composition. The accepted replacement uses the editor's undo-aware range operation. The adapter retains no direct save or stage authority. The socket is accessible to local processes running under the same account.

## File lifecycle

1. A tab holds the last successfully read or saved text plus the live editor state. A change marks the tab dirty and advances its revision. A close request guards dirty or saving tabs.
2. Save snapshots the current text and revision. A second save during a pending write is ignored. The background task writes a new sibling file, copies permissions and syncs it.
3. Recheck the relative path and compare disk bytes to the saved snapshot in 64 KiB chunks. A mismatch, including an invalid UTF-8 replacement, fails the save. Failed writes attempt to remove the temporary file. A successful rename advances the saved snapshot.
4. The completion handler checks the pending buffer instance and generation. The write returns the last saved snapshot on failure or the new one on success. Later edits stay dirty if they differ from the saved result. This also handles delayed editor change events without clearing the revision. Failure retains the live editor buffer.

The comparison and rename are separate operations. A concurrent writer can still race them. Replacement does not preserve hard-link identity or extended metadata. There is no crash recovery. The shell runs with the user's privileges. Project path checks do not sandbox it.

## Evolution

Per-client identity, multi-file transactions, long-term Kotlin backend selection and the Compose renderer remain open. Keep builds, language services and rendering workers lazy, cancellable and scoped to the correct worktree.

## Branding compatibility

The app is Vulpin. The executable and Rust library are both `vulpin`, and the Kotlin compiler worker uses the Java class `VulpinK2`. New managed worktrees use the Vulpin storage directory. The original storage directory and receipts remain recognized. The agent protocol stays at v1, and the preview runner accepts the previous Gradle task and worker protocol when a project still uses them.
