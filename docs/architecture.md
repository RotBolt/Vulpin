# Strand architecture

## Current ownership

| Boundary | Responsibility |
| --- | --- |
| [src/lib.rs](../src/lib.rs) | Standard-library project model. Canonical root, relative paths, directory enumeration, UTF-8 reads, exclusive creation, conflict-aware saves and extension-based language selection. |
| [src/main.rs](../src/main.rs) | GPUI Kit application, one Studio per window. Owns folder cache, expansion state, tabs, editor entities, save revisions, prompts, shortcuts, focus and terminal rendering. |
| [src/terminal.rs](../src/terminal.rs) | One lazily started shell per window via portable-pty. Bounded channels connect reader and writer threads. A waiter reaps the child. vt100 holds screen and scrollback. |
| [Cargo.toml](../Cargo.toml) | Default desktop feature. The ui-test feature adds GPUI test support. No background workspace daemon or remote API. |

The app opens the requested directory or the current working directory. Opening another project creates a window in the process. Project scans, reads and saves use the background executor. New file creation still runs in the prompt callback. Expanded rows are flattened on render. Measure large trees before changing the cache or view.

## File lifecycle

1. A tab holds the last successfully read or saved text plus the live editor state. A change marks the tab dirty and advances its revision. A close request guards dirty or saving tabs.
2. Save snapshots the current text and revision. A second save during a pending write is ignored. The background task writes a new sibling file, copies permissions and syncs it.
3. Recheck the relative path and compare disk bytes to the saved snapshot in 64 KiB chunks. A mismatch, including an invalid UTF-8 replacement, fails the save. Failed writes attempt to remove the temporary file. A successful rename advances the saved snapshot.
4. The completion handler locates the tab by path. Later edits remain dirty if they differ from the saved result. Failure retains the live editor buffer.

The comparison and rename are separate operations. A concurrent writer can still race them. Replacement does not preserve hard-link identity or extended metadata. There is no crash recovery. The shell runs with the user's privileges. Project path checks do not sandbox it.

## Evolution

Keep reusable operations in the library and native input, rendering and dialogs in the desktop layer. Extract revision checks and completion transitions before adding a second editing client. Keep a single authoritative live buffer and expose versioned snapshots on demand. A future adapter must identify the workspace and buffer instance as well as the revision so a close/reopen cannot authorize an old proposal.

The transport, buffer identity scheme, Kotlin backend and Compose renderer are open. Compare real workloads before selecting them. Keep builds, language services and rendering workers lazy, cancellable and scoped to the correct worktree. Avoid sharing mutable build or editor state between worktrees.
