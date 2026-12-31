# Design skills for Vulpin tools

The [interactive walkthrough](tools.html) follows a real Trails file through sample tool states. Use Project, Git, Build, Kotlin, Devices, Preview and Terminal in any order. The browser preview uses sample outcomes, including a failed build and a stopped emulator. The native implementation is the verification surface for real tools.

## A repeatable design method

1. **Name the person’s next decision.** Write down the primary action and keep advanced configuration available on request. Use distinct destinations when the objects differ, such as a source expression, Gradle compilation, or connected device. [Jakob Nielsen on progressive disclosure](https://www.nngroup.com/articles/progressive-disclosure/)
2. **Make context and controls predictable.** Put the active file, target, or device in the same place within each tool. Give the primary action the strongest visual weight. Include keyboard access and a compact path back into the editor. [Charlie Aufmann and Maxime Heckel on Linear’s interface](https://linear.app/now/behind-the-latest-design-refresh), [Apple guidance on toolbars](https://developer.apple.com/design/human-interface-guidelines/toolbars)
3. **Show the result next to what produced it.** Pair the Kotlin expression with its type and source links. Make the exact Gradle task visible at the moment of execution. Present failure output and diagnostics where the developer can act on them. [Bret Victor’s Learnable Programming](https://worrydream.com/LearnableProgramming/), [Panic’s task workflow](https://help.panic.com/nova/incorporating-tasks/)
4. **Separate decision, execution and recovery.** Show an online device independently from a saved emulator configuration. Keep agent proposals scoped to source and revision, with a human decision before applying edits, staging, or committing. [Android Device Manager](https://developer.android.com/studio/run/managing-avds), [Saleema Amershi and colleagues on human–AI interaction](https://www.microsoft.com/en-us/research/publication/guidelines-for-human-ai-interaction/)

## Native acceptance

| Tool | Main decision | Real verification |
| --- | --- | --- |
| Project | Browse the familiar tree next to the editor | Expand nested folders and open a file without changing the bottom tool. |
| Git | Review the current change, then stage what is ready | Open the actual working or staged diff and stage or unstage a fixture hunk |
| Build | Choose the compilation and run its task | Sync demoDebug, run its Gradle selector and inspect the actual output |
| Kotlin | Inspect the current expression or find a source link | Resolve a Trails call with K2 and open its declaration or references |
| Devices | Pick an online target or start a configured AVD | Discover actual ADB targets and AVDs and expose deployment for a valid app variant |
| Preview | Render the saved source for a configured workspace | Use the existing Compose renderer and report its actual status |
| Terminal | Work in a persistent project shell | Open the PTY and show the project directory |

Project keeps the folder tree in the left sidebar. **Find file** and **Open files** remain temporary pickers. Git, Build, Kotlin, Devices, Preview, and Terminal use the bottom dock. Agent proposal review stays beside the source. [Apple’s sidebar guidance](https://developer.apple.com/design/human-interface-guidelines/sidebars)
