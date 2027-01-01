# Working canvas

[Try the interactive Trails prototype](working-canvas.html). [Editing](working-canvas-editing.png) · [Reviewing a returned patch](working-canvas-review.png)

Switch between **Bottom split** and **Side split** in the prototype header, or open the [workspace design study](working-canvas-study.html) for the comparison. Drag the divider to size the active tool, or focus the divider and use the arrow keys. Home and End move to the nearest size limit. The [earlier review experiments](review-experiments.md) preserve the evidence that led to inline review for small patches.

Terminal places its prompt at the end of the scrollback. Type and press Enter in the terminal surface. The browser prototype uses sample commands. The macOS app runs a workspace-scoped PTY shell.

## Decision

The three previous options answered where the tools should sit. They offered different space trade-offs, applied the same visual grammar, and kept the same tool-by-tool interaction. Tool dock is the safest incremental improvement, Tool sidebar is useful for inspection, and Workflow views suits long runs. Preserve the one-click named tool destinations from those options. Test a different interaction model before replacing the native shell.

The design unit here is **a piece of work with attached evidence**. A developer can edit the source, hand off the selected range, or run their own tool. The same source range connects the original Gradle problem, the scope shared with the agent, the proposed patch, and the eventual verification result. Task activity can recede to a labeled indicator while the person edits. Bringing it back restores the pending decision. There is no assumption that using an agent should be the first step.

## How the references changed the design

- **Material 3 Expressive** groups related controls and uses shape, color, and motion to make the important action easier to recognize. Google also tested floating toolbars for noticeability and usability. Here, a compact bar appears by the selected source and highlights one action, **Delegate**. It also offers Inspect and Edit locally. Its reserved line keeps it out of the source text. [Google Design research](https://design.google/library/expressive-material-design-google-research) · [Material 3 toolbar specifications](https://m3.material.io/components/toolbars/specs)
- **Liquid Glass** separates the control layer from the content layer. The persistent tool bar and the selection controls use restrained translucency, visible labels, and a solid alternative when reduced transparency is requested. Code, logs, and patches use opaque surfaces. Changes in task state carry explicit labels as well as a brief transition. [Apple materials guidance](https://developer.apple.com/design/human-interface-guidelines/materials)
- **Human–AI interaction** guidance calls for relevant context, clear expectations, efficient dismissal and correction, and understandable consequences. The scope dialog states what will be read, what the agent can do, and what it returns. Cancel, reject, stale-patch recovery, and undo act at separate points of the workflow. The review item carries the source revision. [Microsoft Research guidelines](https://www.microsoft.com/en-us/research/uploads/prod/2019/01/AI-Guidelines-poster_PrintQuality.pdf)

## Walk the same task as a human and with an agent

1. The workspace opens to the failing Trails line. Use the nearby **Inspect** or **Edit locally** action to take over. The labeled floating bar has one-click Git, Build, Kotlin, Devices, Preview, and Terminal. The Project folder tree stays in its own left area.
2. Choose **Delegate**. Check the disclosed files, capability limits, and expected patch before starting. Hide Activity while the sample agent works, then open another tool. **Activity · review** restores the returned patch.
3. Open the patch from Activity or the review button when Activity is hidden. Review it at the affected line. Apply to the unsaved buffer, reject, or edit locally during the task to see the stale guard. **Save & build** is a separate action. The task records the passing build and links to the device or Git.
4. Open the device, stage the hunk, render a saved Compose preview, or reopen the persistent sample terminal. Those tools remain directly usable throughout.

This is a browser concept with simulated inputs and outputs. The activity states, patch acceptance, save, build, target selection, and device controls exercise the interaction design. Native integrations require the normal services and permissions.

## Native comparison gate

Build one reversible slice behind a preview toggle after the direction is selected. Use Trails and a real Kotlin diagnostic, keep every available tool reachable by its label and shortcut, delegate a selected range through the current local adapter, and return to a revision-checked patch with build evidence. At 1180 × 760, compare the same actions in the current shell and the preview. Check keyboard-only focus return, long diagnostics, a running build with Activity folded away, rejection or cancellation, stale source, light/dark contrast, and reduced motion. Prototype flat surfaces in GPUI before measuring the cost of live blur or animation. Keep the native shell's existing editing and startup performance budgets in the evaluation.
