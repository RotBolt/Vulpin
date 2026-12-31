# Vulpin workbench direction

**Shared workbench is the selected direction.** Keep the file on screen as work moves between the human editor and an agent. Show a compact review entry when a decision is pending. Bring in the relevant controls beside the file, then give the space back when the task is done.

Open the [interactive comparison](workbench.html) or see the [review screenshot](workbench-preview.png). It starts with a review so the handoff is visible. Choose **Edit** to see the everyday layout, **Delegate** to see the context handoff, or **Stale proposal** to see how the editor handles a changed buffer. The demo uses a sample Trails change and runs locally without contacting an agent or modifying files. Chrome verification covered the three layouts, keyboard commands, both themes, a 390 px viewport, and the proposal states.

## Options

| Direction | Primary surface | Benefit | Trade-off |
| --- | --- | --- | --- |
| Focus editor | A single full-width file, with review below the code | Maximum room for reading and direct editing | Long reviews compete with code for vertical space |
| Shared workbench | Code plus a contextual side panel that opens for the current task | Maintains file, caret, and visual context during a handoff | Panel sizing and keyboard focus need careful design |
| Task desk | Task queue first, with code beside the active task | Good visibility when several agents are doing independent work | Everyday editing lives in a narrower column |

Shared workbench is the default direction. Use focus behavior within that design when the side panel is closed. A task queue can later serve people who supervise several agents, inside the same workbench.

## Daily interaction

| I want to… | Where it lives |
| --- | --- |
| Open a file or jump to a symbol | Keep the current shortcuts and palette. Keep the active file and breadcrumbs visible. |
| Compare two files or keep project structure in view | Keep splits and a pinnable project tree. An unpinned tree opens on request. |
| Inspect Kotlin, sync Gradle, run tests, or use an emulator | Open the matching tool from the shelf or palette. While a command runs, keep progress and cancellation reachable. |
| Stage, inspect history, or fix a conflict | Open source control from the shelf. Keep the diff or conflict editor in the main canvas. |
| Give the agent a task | Delegate the current selection or choose files and diagnostics. Show the target and scope before submission. |
| Decide what to apply | Present file, range, diff, validation evidence, and status together. Keep Apply, Dismiss, and revision conflicts close to the diff. |

Use named destinations and visible keyboard focus. Avoid moving the caret when an agent changes state. On narrow windows, put review under the file and keep the active file readable. Use the same semantic colors for pending, inserted, removed, and stale states in both themes, with text labels alongside colors.

## What an agent can work with

The [current workspace adapter](../adapter.md) already offers opt-in live snapshots, single-range proposals, cancellation, and revision checks. The first native slice can surface those operations without starting a new process.

The proposed task model adds a target workspace or worktree, attached references with revisions, requested capabilities, and review status. A skill should be an explicit attachment with a visible source and version. It supplies instructions and context. The workspace independently decides what the agent may read, propose, or run. Useful built-in recipes would be *Explain selected code*, *Investigate the last failed build*, and *Prepare a focused patch*. Each names its input and the evidence expected back. A multi-file patch or build-capable agent requires additional native adapter work. [Agent Skills format](https://agentskills.io/specification), [Zed skills UX](https://zed.dev/docs/ai/skills), [ACP tool calls](https://agentclientprotocol.com/protocol/v1/tool-calls)

## Research applied

- Linear reduced chrome and aligned navigation across views. Here that means one stable header, flat structural dividers, and a shelf for tools on demand. iA Writer's focus modes informed the quiet editing state. [Linear redesign](https://linear.app/now/how-we-redesigned-the-linear-ui), [iA Writer Focus Mode](https://ia.net/writer/support/editor/focus-mode)
- Zed ties context and review to files and hunks. Codex makes worktree isolation and review visible. Here the primary object is a proposal attached to a source location. Conversation and tool detail are secondary surfaces. [Zed Agent Panel](https://zed.dev/docs/ai/agent-panel), [Codex desktop](https://openai.com/index/introducing-the-codex-app/)
- Microsoft's human–AI interaction guidance informed the obvious Apply, Dismiss, and Undo actions and a stale state with an explicit recovery. [Guidelines for Human–AI Interaction](https://www.microsoft.com/en-us/research/publication/guidelines-for-human-ai-interaction/)
- Anthropic's frontend-design skill informed the restrained palette, purposeful typography, and use of actual Trails code. Its design-system skill informed the palette tokens and the default, pending, stale, applied, and dismissed review states. [Frontend design skill](https://github.com/anthropics/skills/blob/main/skills/frontend-design/SKILL.md), [Design system skill](https://github.com/anthropics/knowledge-work-plugins/blob/main/design/skills/design-system/SKILL.md)

## Native implementation

Shared workbench replaces the previous shell with a compact header, contextual review panel, and on-demand tools. Agents connect through the existing opt-in local adapter. Task orchestration and importing skills are follow-up work.

### Project Explorer and Git assistance

Project Explorer remains an optional left pane. Opening it reveals the active file, and it stays open until dismissed. The command palette and breadcrumbs keep file and symbol navigation available with the pane closed.

Git opens from Tools into the bottom dock. The separate Project folder tree stays on the left. Diffs, history, conflicts, and worktrees keep their dedicated views. For a future Git assistant, attach the relevant diff or selected hunks to a task and show the response beside that context. An explanation is read-only. A proposed patch or draft commit message is reviewable before the user applies it. Stage and commit remain explicit actions. The review surface can also host a GitHub Copilot integration once a connector is implemented.

Compare the previous and current layouts on the same Trails checkout. Check that a human can open a file, find usages, inspect a failed build, and stage a hunk entirely from the keyboard. Check that an agent proposal can be reviewed, dismissed, applied, undone, or refreshed after a buffer edit, with focus returning to the relevant location. Measure first window, input response, and app-plus-helper RSS before and after. Keep the comparison native so it measures the actual shell, renderer, and worker behavior.
