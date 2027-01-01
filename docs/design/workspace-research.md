# Tools in reach

[Compare the three interactive workspace concepts](workspace-concepts.html). These are design proposals for review. The preview uses a disposable Trails scenario and sample outcomes. It runs locally and does not start Gradle, an emulator, a shell, or an agent.

## Research and the skills to reuse

JetBrains describes two related decisions. Its **New UI** changed navigation and tool access, which required testing with developers and attention to learned shortcuts. **Islands** later focused on visual organization. Olga Berdnikova's team compared One Island and Many Islands in light and dark, then combined mockup surveys, in-product A/B tests, interviews, and usage data. Their decision emphasized boundaries, resize affordances, and immediate recognition of the active tab. For Vulpin, compare the same development task across layouts, and treat tab visibility and tool access as observable outcomes. [JetBrains design team interview](https://blog.jetbrains.com/team/2021/07/16/the-big-question-i-like-to-ask-is-what-can-we-create-that-would-be-helpful-to-a-million-of-people/) · [One Island and Many Islands](https://blog.jetbrains.com/platform/2025/06/testing-a-fresh-look-for-jetbrains-ides/) · [Islands research and outcome](https://blog.jetbrains.com/platform/2025/09/islands-theme-the-new-look-coming-to-jetbrains-ides/) · [Developer walkthrough at 04:35](https://www.youtube.com/watch?v=YdAgkSNljTk&t=275s)

Direct Instagram Reels pages for [Matt D. Smith](https://www.instagram.com/mds/reels/) and [Flux Academy](https://www.instagram.com/flux.academy/reels/) were inaccessible in web fetch. The short-form material below uses accessible video metadata, published transcripts, and companion articles. The public [UI Collective Short](https://www.youtube.com/shorts/otrqcZo0ZHI) was indexed through [Designed.org](https://prism.designed.org/videos/help-caro-choose-the-right-landing-page-design-uxdesign-ui-ux-uidesign-figma). It is an example of presenting alternatives for critique, with no claim here about frames or narration beyond the listing. The design techniques come from the accessible material described below.

| Skill | What the source demonstrates | Exercise for Vulpin |
| --- | --- | --- |
| Visual hierarchy | Start with content priority, then use proximity, weight, and contrast to guide scanning. [uxable's short lesson and synopsis](https://prism.designed.org/videos/visual-hierarchy-one-of-the-important-design-principles) | Put the target, primary action, last result, and recovery link in predictable places. Select a file or tool through both contrast and a clear boundary. |
| Optical alignment and component consistency | Matt D. Smith's before-and-after critique changes uneven spacing, variable row heights, and weak selected states. Flux Academy's tutorial pairs typesetting with a repeatable spacing system. [MDS critique transcript](https://www.linkedin.com/videos/mdsbot_its-easy-to-overcomplicate-things-most-activity-7371202906051588096-NUny) · [Flux Academy at 06:23](https://www.youtube.com/watch?v=_V7HAKjyYrw&t=383s) | Compare the File tree, Gradle task list, Devices, diagnostics, and staged changes at the same scale. Align row starts and actions. Use spacing for grouping and a divider for real boundaries. |
| Shared component states | Figma's short on design tokens covers reusable values. The Design Systems House short uses buttons to introduce how those values combine into a component. [Figma Short synopsis](https://prism.designed.org/videos/what-are-design-tokens) · [Button components Short synopsis](https://prism.designed.org/videos/design-systems-button-components-explained-simply-shorts) | Give the tool buttons one shared set of selected, hovered, focused, and disabled states. Use the same semantic accent, error, and boundary roles in both appearances. |
| Recognition and progressive disclosure | JetBrains treated discoverability and attention cost as explicit criteria. Figma restored docked panels after testing and restored frequent controls that gained an extra click. [JetBrains on attention economy](https://blog.jetbrains.com/team/2021/07/16/the-big-question-i-like-to-ask-is-what-can-we-create-that-would-be-helpful-to-a-million-of-people/) · [Figma UI3 design process](https://www.figma.com/blog/our-approach-to-designing-ui3/) | Keep Project, Git, Build, Kotlin, Devices, Preview, Terminal, and Review labeled and reachable in one click. Put configuration inside each tool. |
| Design in the running product | Linear used an in-app dev toolbar and theme controls to iterate where people actually use the product. [Linear's design refresh](https://linear.app/now/behind-the-latest-design-refresh) | Review the browser concepts, then place a native build beside the chosen prototype at matching dimensions. Evaluate real output, long names, keyboard focus, resize behavior, and both appearances before shipping. |
| Design continuous workflows | Nova links project tasks to repeatable commands. Zed keeps dock contents and connects diagnostics back to their exact source. Its agent threads make in-progress work visible. [Nova tasks](https://help.panic.com/nova/incorporating-tasks/) · [Zed's panel system](https://zed.dev/blog/new-panel-system) · [Zed parallel agents](https://zed.dev/blog/parallel-agents) | Give builds, preview rendering, emulator operations, and proposals remembered state. A failed task links to code, and a stale proposal offers a clear recovery route. |

The cross-source pattern is distinct surfaces, compact text-labeled controls, and a clear hierarchy that survives real data. Vulpin can adopt those ideas with its own neutral work surfaces, restrained green selection, and task-specific views. The visible tool labels in all three prototypes directly address the extra step in the current native **Tools** menu.

## Compare the options

| Option | What you see | Best for | Trade-off |
| --- | --- | --- | --- |
| **Tool dock** | Left Project tree, full editor width, and a permanent labeled strip. Each tool opens directly below it. Agent review opens beside the file. | Editing while switching among tasks, logs, and diagnostics on a laptop. | An open dock takes vertical space, especially with long output. |
| **Tool sidebar** | Left Project tree and a labeled rail on the right. The selected tool opens in a dedicated inspector. Terminal and full Build output use the bottom. | Inspecting Kotlin, selecting targets, and reviewing Git while keeping tall source visible. | Project and inspector compete for width. The narrow layout moves the inspector below the editor. |
| **Workflow views** | Edit, Run, and Review are dedicated views. Run and Review move the active tool into the main workspace while keeping source at the side. The same labeled tool destinations remain available. | Longer build, deploy, and review sessions that need a larger surface. | Switching views moves the position of the source, so tab and caret restoration matter more. |

**Recommendation for native evaluation: Tool dock.** It preserves the familiar left folder tree and keeps tool discovery one click away at a laptop width. Tool sidebar is the strongest alternative for short Kotlin and Git inspections. Workflow views are worth evaluating when Build and Review have enough work to justify a dedicated surface.

## Tool experience across the three layouts

| Surface | Workflow illustrated |
| --- | --- |
| Project, tabs, and commands | Expand the native-style tree, switch to the second Kotlin file, find a file or tool by name, return to the original file. |
| Git | Review the saved source change, stage one hunk, commit with a message, switch to history. |
| Build and Kotlin | Pick a Gradle variant, sync, run or cancel a task, jump from the problem to the source, fix and save, then run again. Inspect the expression and navigate to references. |
| Devices and Preview | Distinguish a stopped emulator from an online target, deploy a built APK, and open deployment output. Render a named Compose preview, see when it is stale, and enable automatic refresh on save. |
| Terminal | Run sample commands in a persistent project-scoped session and reopen its output after switching tools. |
| Human and agent review | See selection and revision context. Apply or reject a diff. Edit the source while a proposal is pending and inspect the stale state. |
| Shared controls | Keep the selected variant and recent run state visible. Switch light or dark, collapse the Project tree or the tool body, and return from a tool to source. |

### Compare using one task

1. From the initial failed build, find **Build → Jump to problem**. Fix the sample typo, save, run, and deploy to **Pixel 8**.
2. Reopen Git and stage the saved change. Switch to Terminal, enter `pwd`, and return to Git. Check where the result and selection appeared.
3. Reset; apply the pending proposal. Reset again, fix the typo manually, and check what **Review** says about the old proposal.

### What the native comparison should establish

Use the identical Trails fixture and the same action sequence in the browser concept and GPUI. Check at the default 1180 × 760 window and a constrained laptop size in light and dark. Count clicks from the editor to a tool and from a failed build to the affected line. Check focus return, persisted scroll or selected tab on reopening a tool, overflow with a long Gradle task, and keyboard access. Run these checks against real Gradle, K2, Git, ADB, and terminal outputs before adopting a design. Keep startup, idle memory, and input timing under their existing measurement methods.

The prototype shows sample hunk staging, shell commands, and proposal states. Native service ownership, animation, and performance need verification in GPUI.

Verified in Chrome at desktop and 390 px widths. The checks exercised layout switching, labeled destinations with a closed panel, a failed build through repair and deployment, a Compose refresh, hunk staging and commit, terminal command persistence, stale proposal protection and cancellation, command search, and light and dark appearance. [Dock](workspace-dock.png) · [Sidebar](workspace-sidebar.png) · [Run view](workspace-run.png) · [Review view](workspace-review.png)
