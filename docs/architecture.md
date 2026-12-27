# Strand architecture

## Current ownership

| Boundary | Responsibility |
| --- | --- |
| [src/lib.rs](../src/lib.rs) | Standard-library project model. Canonical root, relative paths, directory enumeration, UTF-8 reads, exclusive creation, conflict-aware saves and extension-based language selection. |
| [src/buffer.rs](../src/buffer.rs) | Process-local buffer identity, revision-checked edit callbacks, pending save ownership and reconciliation. |
| [src/navigation.rs](../src/navigation.rs) | Cancellable path ranking and literal search. Live snapshots shadow files, including deleted files still open in the editor. |
| [src/git.rs](../src/git.rs) | Read-only Git porcelain v2 inspection at an explicit worktree root. Separates index and disk state, including conflicts, renames and untracked paths. |
| [src/main.rs](../src/main.rs) | GPUI Kit application, one Studio per window. Owns folder cache, tabs, editor entities, prompts, focus and terminal rendering. [Picker](../src/picker.rs) and [Git changes](../src/changes.rs) are window controls. |
| [src/terminal.rs](../src/terminal.rs) | One lazily started shell per window via portable-pty. Bounded channels connect reader and writer threads. A waiter reaps the child. vt100 holds screen and scrollback. |
| [Cargo.toml](../Cargo.toml) | Default desktop feature. The ui-test feature adds GPUI test support. No background workspace daemon or remote API. |

The app accepts a project directory and optional relative file. Opening another project creates another window. The initial root is resolved before starting GPUI. Subsequent project opens, file creation, scans, reads and writes use the background executor. A later selection invalidates an outstanding read. The picker holds one request identity. Replacing or closing it cancels obsolete work through a weak reference. After a 90 ms debounce, search materializes one shared rope snapshot at a time off the UI thread. The UI keeps at most 100 hits. Git is requested explicitly and renders up to 200 paths. A slow Git process can still hold a worker until it exits.

## File lifecycle

1. A tab holds the last successfully read or saved text plus the live editor state. A change marks the tab dirty and advances its revision. A close request guards dirty or saving tabs.
2. Save snapshots the current text and revision. A second save during a pending write is ignored. The background task writes a new sibling file, copies permissions and syncs it.
3. Recheck the relative path and compare disk bytes to the saved snapshot in 64 KiB chunks. A mismatch, including an invalid UTF-8 replacement, fails the save. Failed writes attempt to remove the temporary file. A successful rename advances the saved snapshot.
4. The completion handler checks the pending buffer instance and generation. The write returns the last saved snapshot on failure or the new one on success. Later edits stay dirty if they differ from the saved result. This also handles delayed editor change events without clearing the revision. Failure retains the live editor buffer.

The comparison and rename are separate operations. A concurrent writer can still race them. Replacement does not preserve hard-link identity or extended metadata. There is no crash recovery. The shell runs with the user's privileges. Project path checks do not sandbox it.

## Evolution

Keep a single authoritative live editor buffer. The in-process edit guard rejects stale and reopened buffers. A future adapter must bind that identity to its workspace and client session and enforce review before accepting edits.

Transport, cross-process identity, Kotlin backend and Compose renderer remain open. Keep builds, language services and rendering workers lazy, cancellable and scoped to the correct worktree.
