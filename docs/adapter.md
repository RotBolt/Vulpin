# Local workspace adapter v1

Open a trusted project and file. In **Delegate**, choose **Enable sharing** and **Copy path**. Each window gets a private Unix socket under a randomly named, owner-only directory in /tmp. Programs running as your user can find it. The endpoint grants project reads, including unsaved text. There is no per-client authorization or remote listener. Use **Stop sharing** to withdraw access, discard pending proposals, cancel searches and clear history. Re-enabling creates a new session.

## Example client

From the Vulpin checkout on macOS, select a word in a disposable editor buffer. Copy the socket path in Delegate, then run this example. It proposes an uppercase replacement for that selection. Click **Review 1** to open the proposal while keeping the file visible.

```sh
export VULPIN_SOCKET="$(pbpaste)"
python3 - <<'PY'
import os, runpy
call = runpy.run_path("scripts/vulpin-agent.py")["call"]

def send(op, **args):
    reply = call(os.environ["VULPIN_SOCKET"], {"op": op, **args})
    if not reply["ok"]:
        raise RuntimeError(reply["error"])
    return reply["result"]

snapshot = send("snapshot")
span = snapshot["selection"]
selected = snapshot["text"].encode()[span["start"]:span["end"]].decode()
if selected == selected.upper():
    raise SystemExit("Select text containing a lowercase letter")
print(send("propose", revision=snapshot["revision"], **span, text=selected.upper()))
PY
```

The returned ID works with `{"op":"result","id":"…"}`. Type in the target editor before accepting to exercise the stale edit guard. A refused edit leaves the new text intact. Only the desktop UI can accept or reject. Accepted changes enter undo history and remain unsaved.

## Wire format

Use one UTF-8 JSON object terminated by LF per connection. Send `{"v":1,"op":"workspace"}`. A successful response contains `v`, `ok: true` and `result`. Failures contain `v`, `ok: false` and a human-readable `error`. The [Python client](../scripts/vulpin-agent.py) adds the version and accepts one JSON argument or a stream of JSON lines. Send paths relative to the project root. All ranges are zero-based, half-open UTF-8 **byte** offsets. Line numbers start at 1.

| Operation | Arguments | Result |
| --- | --- | --- |
| `workspace` | None | Root, name, up to 500 tabs with active, modified and saving flags, and recent request IDs and statuses |
| `tree` | Optional `path`, default root | Up to 500 children of a directory using the explorer rules |
| `snapshot` | Optional open `path`, default active tab | Current text up to 512 KiB, modified flag, cursor, active selection and single-use revision |
| `search` | `query` | Up to 100 case-sensitive literal matches with previews, skipped count and truncation flag. Open buffers shadow disk |
| `git_status` | None | Branch and up to 200 changes with porcelain v2 codes |
| `diff` | `path`, optional boolean `staged` | Saved working or staged patch within the desktop diff limits |
| `worktrees` | None | Up to 200 checkouts with branch, absolute path, current and managed flags |
| `propose` | `revision`, `start`, `end`, replacement `text` | Pending ID. One range up to 4,096 bytes per side. Empty ranges insert and empty replacements delete |
| `scan` | `query` | ID for a cancellable background literal search in this window's Vulpin-managed worktree |
| `result` | `id` | Pending or running status, or one of the last eight finished outcomes. Completed scans include hits under `output` |
| `cancel` | `id` | Withdraw a pending proposal or cancel a running scan |

A window retains one unused snapshot, one proposal and one scan. A new snapshot supersedes the previous unused revision. An already submitted proposal keeps its own snapshot. The editor checks the buffer instance, generation and live text both when proposing and when accepting. Request a fresh snapshot after an edit, close, reopen or session change.

Use queries of 1–1,024 bytes. The server handles one connection at a time, limits input to 64 KiB and responses to 4 MiB, and times out incomplete input after three seconds. A synchronous search occupies that connection worker. For cancellable work, create a managed checkout in Git → Branches, enable sharing in its own window, then use `scan`. The adapter has no shell, direct save, Git write, build or semantic analysis operation.
