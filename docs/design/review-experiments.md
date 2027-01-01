# Working canvas review experiments

[Open the interactive Trails prototype](working-canvas.html). Use **Review layout** to switch between the three treatments. The selected layout changes the review presentation in the current sample session. You can compare the same pending proposal before deciding what to do with it.

## Design skills used

| Public resource | Practice to reuse | Application in Trails |
| --- | --- | --- |
| [Humbleteam Design Review skill](https://github.com/humbleteam/design-review/blob/main/SKILL.md) | Compare the same task across variants using observable differences. Pick a direction and state what evidence could reverse the decision. | Compare the location of the decision, the interruption when a patch arrives, and the visibility of the original failure and verification. |
| [Paul Bakaus’s Impeccable critique rubric](https://github.com/pbakaus/impeccable/blob/main/skill/reference/critique-rubric.md) | Walk a realistic workflow and look for controls that compete for attention or ask the user to reconstruct context. | Keep review closed while the developer is working in another tool. Put the single approval action alongside the patch. |
| [Matt D. Smith’s Shift Nudge design principles](https://shiftnudge.com/skill) | Describe the visible problem, explain what it costs the user, then make one small change to test it. | The Activity feed mixes chronology with evidence. Try a review ordered by original failure, proposed hunk, and verification. The public outline is readable. The complete skill is delivered by email. |
| [Microsoft HAX on efficient correction](https://www.microsoft.com/en-us/haxtoolkit/guideline/support-efficient-correction/) | Make it easy for people to recover when a proposal is wrong or out of date. | Show both revisions on a stale proposal. Block Apply and put the next available action next to the hunk. |

## Compare the same patch

Leave the local change pending and switch the layout picker after the sample agent returns a patch.

| Layout | Where the decision happens | Cost to look for |
| --- | --- | --- |
| [Side-by-side](working-canvas-side.png) | A standing Activity panel mixes the proposed hunk with work history and linked evidence. | Uses editor width while waiting. The user connects the patch to its location across two columns. |
| [Inline patch](working-canvas-inline.png) | A labeled **Review patch** control appears when the task finishes. Opening it brings the actual diff and decision to line 6. | Opening review moves the following lines down. A long or multi-file patch would need a different review surface. |
| [Evidence first](working-canvas-evidence.png) | The same review control opens a sequence from the compiler problem to the proposed change and verification. The developer explicitly opens the hunk before approval. | Adds an action for a one-line fix. The ordered evidence gives a reviewer starting outside the changed file a place to begin. |

**Recommendation:** Try Inline patch first for a one-hunk change and test the evidence sequence for longer tasks and handoffs. The inline treatment preserves the original editing layout while work runs, then brings the decision to the exact changed line. If a real Trails review routinely requires opening external evidence before deciding, promote the evidence sequence to the first review surface for that workflow.

## Repeat the critique

Give a developer this task without naming the controls. A Trails build failed. Ask a coding agent for a fix, use Terminal while it works, then decide whether the proposed change solves the problem and verify the result. Repeat with a local edit made after delegation. Record where they first look when the patch arrives, whether they can name its source and revision before approval, whether the terminal draft survives, and whether they can explain the verification result. Counterbalance the layout order when observing multiple developers. [Nielsen Norman Group on writing realistic usability tasks](https://www.nngroup.com/articles/task-scenarios-usability-testing/)

When reviewing another iteration, document one visible fact, its consequence for the task, and one small prototype change. Compare from the same starting state. Use browser behavior checks for focus and rendering, participant observation for discoverability, and a real GPUI implementation for native performance.

## Evidence and limits

The prototype uses scripted Trails data. Chrome checks covered review layout switching during a pending task, keyboard entry and exit, unchanged source geometry on arrival, terminal draft and focus preservation, stale revision gating, apply and simulated build and deploy, and light appearance at a narrow width. All three screenshots use the same pending patch at 1180 × 760. A native performance comparison and participant usability study remain future work.
