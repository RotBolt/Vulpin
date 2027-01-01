"use strict";

const byId = id => document.getElementById(id);
const tools = {
  git: ["⑂", "Git"],
  build: ["▤", "Build"],
  kotlin: ["⌁", "Kotlin"],
  devices: ["▯", "Devices"],
  preview: ["▣", "Preview"],
  terminal: ["›_", "Terminal"],
  review: ["◇", "Review"],
};
const concepts = {
  dock: ["Tool dock", "A labeled strip below the editor"],
  sidebar: ["Tool sidebar", "A right column with one tool open"],
  views: ["Workflow views", "Edit, Run and Review workspaces"],
};
const sources = {
  "Trail.kt": [
    "package trails", "", "data class Trail(val name: String, val distanceKm: Int)", "",
    "fun trailLabel(trail: Trail): String {", "    val distance = trail.distnaceKm",
    '    return "${trail.name} · $distance km"', "}", "",
    "fun shortTrail(trail: Trail): Boolean = trail.distanceKm < 5",
  ],
  "TrailTest.kt": [
    "package trails", "", "import kotlin.test.Test", "import kotlin.test.assertEquals", "",
    "class TrailTest {", "    @Test fun labelsDistance() {",
    '        assertEquals("Mirror Lake · 4 km", trailLabel(Trail("Mirror Lake", 4)))', "    }", "}",
  ],
  "MainActivity.kt": [
    "package trails.app", "", "import trails.Trail", "import trails.trailLabel", "",
    "fun demoTrails(): List<Trail> = listOf(", '    Trail("Mirror Lake", 4),', '    Trail("Cedar Loop", 7),', ")", "",
    "fun screenLabels(): List<String> = demoTrails().map(::trailLabel)",
  ],
  "build.gradle.kts": [
    "plugins {", '    kotlin("multiplatform")', '    id("com.android.library")', "}", "",
    "kotlin {", "    androidTarget()", "    jvm()", "    sourceSets.commonTest.dependencies {",
    '        implementation(kotlin("test"))', "    }", "}",
  ],
};
const paths = {
  "Trail.kt": "shared / src / commonMain / kotlin / trails",
  "TrailTest.kt": "shared / src / commonTest / kotlin / trails",
  "MainActivity.kt": "app / src / main / kotlin / trails / app",
  "build.gradle.kts": "shared",
};
const pages = {
  git: ["Changes", "History"], build: ["Tasks", "Problems", "Output"],
  kotlin: ["Inspect", "References"],
  devices: ["Targets", "Output"], preview: ["Canvas", "Output"],
  terminal: [], review: ["Proposal", "Context"],
};
const modeFor = tool => ["build", "devices", "preview", "terminal"].includes(tool) ? "Run" : ["git", "review"].includes(tool) ? "Review" : "Edit";
const initial = {
  file: "Trail.kt", tabs: ["Trail.kt", "TrailTest.kt"], project: true, tool: "build", mode: "Run",
  sub: {}, variant: "demoDebug", task: "assembleDemoDebug", build: "Failed", fixed: false,
  dirty: false, savedFix: false, synced: true, apkVariant: null, inspected: false, staged: false, committed: false, commitMessage: "",
  device: "Online", deployed: false, preview: "Ready", auto: false, proposal: "Ready for review",
  log: ["$ pwd", "/workspace/trails"], line: 6, event: "Build failed · 1 problem",
};
let state = structuredClone(initial);
let theme = "dark";
const appearanceQuery = matchMedia("(prefers-color-scheme: light)");
let layout = new URLSearchParams(location.search).get("layout") || "dock";
if (!Object.hasOwn(concepts, layout)) layout = "dock";
let timer = 0;
let previewTimer = 0;
let deployTimer = 0;
let syncTimer = 0;
let reviewTimer = 0;

const esc = value => String(value).replace(/[&<>"']/g, ch => ({
  "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;",
}[ch]));
const textButton = (label, action, kind = "outline", extra = "") =>
  `<button class="${kind}" data-action="${action}" ${extra}>${label}</button>`;
const icon = tool => `<span class="icon" aria-hidden="true">${tools[tool][0]}</span>`;
const group = (title, content) => `<section class="group"><h3>${title}</h3>${content}</section>`;
const row = (label, detail, action = "") =>
  `<div class="row"><div class="row-text">${label}<span class="detail">${detail}</span></div><span class="spacer"></span>${action}</div>`;
const note = (title, description, kind = "", action = "") =>
  `<div class="callout ${kind}"><strong>${title}</strong><p>${description}</p>${action}</div>`;
const actions = (...buttons) => `<div class="actions">${buttons.join("")}</div>`;
const columns = (...items) => `<div class="columns">${items.join("")}</div>`;
const pill = label => `<span class="pill">${esc(label)}</span>`;
const activePage = () => state.sub[state.tool] || pages[state.tool][0];
const assembleTask = () => "assemble" + state.variant[0].toUpperCase() + state.variant.slice(1);
const taskPath = () => state.task === "jvmTest" ? ":shared:jvmTest" : ":app:" + state.task;
const count = t => {
  if (t === "build" && state.build === "Failed") return ["1", "issue"];
  if (t === "build" && state.build === "Running") return ["Running", ""];
  if (t === "git" && state.savedFix && !state.committed) return ["1", ""];
  if (t === "review" && state.proposal === "Running") return ["Running", ""];
  if (t === "review" && state.proposal === "Ready for review") return ["1", ""];
  return null;
};
function highlight(line) {
  const tokens = /("(?:[^"\\]|\\.)*"|\/\/.*|\b(?:package|import|data|class|val|fun|return|plugins|id|kotlin)\b|\b\d+\b|distnaceKm)/g;
  let cursor = 0;
  let result = "";
  for (const match of line.matchAll(tokens)) {
    const token = match[0];
    const tag = token === "distnaceKm" ? "mark" : "span";
    const style = token.startsWith('"') ? "str" : token.startsWith("//") ? "cm" : /^\d/.test(token) ? "number" : "kw";
    result += esc(line.slice(cursor, match.index)) + `<${tag} class="${style}">${esc(token)}</${tag}>`;
    cursor = match.index + token.length;
  }
  return result + esc(line.slice(cursor));
}
function selectFile(file, line = 1) {
  state.file = file;
  state.line = line;
  if (!state.tabs.includes(file)) state.tabs.push(file);
}
function treeFile(file) {
  return textButton(`<span class="file-icon" aria-hidden="true">K</span>${file}`, "file", "",
    `data-file="${file}" aria-current="${state.file === file}"`);
}
function renderEditor() {
  const content = sources[state.file].map((line, i) => {
    const text = state.file === "Trail.kt" && state.fixed ? line.replace("distnaceKm", "distanceKm") : line;
    return `<span class="line ${state.line === i + 1 ? "current" : ""}"><b>${i + 1}</b><span>${highlight(text)}</span></span>`;
  }).join("");
  byId("editor").innerHTML =
    `<nav class="tabs" aria-label="Open files">${state.tabs.map(file => textButton(`<span class="file-icon" aria-hidden="true">K</span>${file}${state.dirty && file === "Trail.kt" ? " •" : ""}`,
      "file", "", `data-file="${file}" aria-pressed="${state.file === file}"`)).join("")}</nav>
    <div class="crumbs">${paths[state.file]} / <strong>${state.file}</strong></div>
    <pre class="code" aria-label="${state.file} sample code">${content}</pre>
    <div class="editor-actions">${state.file === "Trail.kt" && !state.fixed ? textButton("Fix sample typo", "fix") : ""}
    ${textButton("Inspect expression", "inspect", "quiet")}<span class="spacer"></span>
    ${(state.dirty ? textButton("Save Trail.kt", "save") : "") + textButton("Delegate selection", "delegate", "quiet")}</div>`;
}
function git() {
  if (activePage() === "History") return columns(group("Current branch · main",
    row("Refine trail label", "2d4a830 · Today", textButton("View file", "source")) +
    row("Add demo trail data", "a107621 · Yesterday", textButton("View file", "main"))),
    group("Working tree", note("Review before committing", "Switch to Changes to stage the active diff.", "", textButton("Changes", "sub", "outline", 'data-page="Changes"'))));
  if (!state.savedFix) return note("Working tree clean", "Fix and save Trail.kt to review the change here.", "good", textButton("Back to source", "source"));
  const diff = `<pre class="diff"><span class="minus">− val distance = trail.distnaceKm</span><span class="plus">+ val distance = trail.distanceKm</span></pre>`;
  return columns(group("Working tree",
    state.committed ? note("Working tree clean", "Sample commit created.", "good") : row("Trail.kt", state.staged ? "Staged · 1 hunk" : "Unstaged · 1 hunk", textButton(state.staged ? "Unstage" : "Stage hunk", "stage", "outline"))),
    group("Diff and commit", (state.committed ? "" : diff) + (state.staged && !state.committed ?
      `<form class="actions" data-form="commit"><input name="message" placeholder="Commit message" aria-label="Commit message" required>${textButton("Commit staged", "commit", "primary", 'type="submit"')}</form>` : "")));
}
function build() {
  if (activePage() === "Problems") return state.build === "Failed"
    ? note("Unresolved reference · distnaceKm", "Trail.kt:6 · :shared:compileDemoDebugKotlin", "bad", textButton("Open at line 6", "source"))
    : note("No problems from the latest sample run", "Select Tasks to run a different Gradle task.");
  if (activePage() === "Output") return `<pre class="output">./gradlew ${state.task}\n> Task :shared:compileDemoDebugKotlin ${state.build.toUpperCase()}\n${state.build === "Failed" ? "e: Trail.kt:6 Unresolved reference: distnaceKm" : esc(state.event)}</pre>`;
  const status = {
    Failed: note("Build failed", "Trail.kt:6 · Unresolved reference distnaceKm", "bad",
      actions(textButton("Jump to problem", "source"), textButton("Output", "sub", "quiet", 'data-page="Output"'))),
    Running: note("Compiling Kotlin", `:${esc(state.variant)} · :shared:compileKotlin`, "",
      '<div class="progress"></div>' + textButton("Cancel build", "cancel")),
    Succeeded: note("Build succeeded", `${esc(taskPath())} · ${esc(state.variant)}`, "good", textButton("Open Devices", "tool", "outline", 'data-tool="devices"')),
    Cancelled: note("Build cancelled", "The last run remains available in Output."),
  }[state.build];
  return columns(group("Gradle tasks", row(":app:" + assembleTask(), "App module · Android", textButton("Run task", "run", "primary", state.build === "Running" ? "disabled" : "")) +
    row(":shared:jvmTest", "Kotlin Multiplatform · JVM", textButton("Run tests", "tests", "outline", state.build === "Running" ? "disabled" : "")) +
    actions(textButton(state.synced ? "Sync Gradle" : "Syncing…", "sync", "quiet", state.synced ? "" : "disabled"))),
    group("Latest run", status));
}
function kotlin() {
  if (activePage() === "References") return columns(group("References to trailLabel",
    row("MainActivity.kt:11", "Android · demoDebug", textButton("Open reference", "main")) +
    row("TrailTest.kt:7", "Common tests", textButton("Open test", "test-file"))),
    group("Scope", note("Selected compilation", state.variant)));
  return columns(group("Expression", row(`<code>${state.fixed ? "trail.distanceKm" : "trail.distnaceKm"}</code>`, "Trail.kt:6", textButton("Inspect with K2", "inspect", "primary"))),
    group("Result", state.inspected ? (state.fixed
      ? note("Type · kotlin.Int", "Property declared on Trail in the shared module.", "good", textButton("Find references", "sub", "outline", 'data-page="References"'))
      : note("Unresolved property", "K2 could not resolve distnaceKm in the selected compilation.", "bad", textButton("Open at line 6", "source")))
      : note("Select Inspect with K2", `Scope · ${esc(state.variant)}`)));
}
function devices() {
  if (activePage() === "Output") return `<pre class="output">${state.deployed ? "adb install — Success\nadb shell am start — Activity started" : "No deployment in this walkthrough yet."}</pre>`;
  return columns(group("ADB devices", row("Pixel 8", `emulator-5554 · ${state.device}`,
    textButton(state.device === "Online" ? "Stop emulator" : "Start emulator", "emulator"))),
    group("Deployment", state.deployed ? note("Trails is running", `Pixel 8 · ${esc(state.variant)}`, "good")
    : note("Install and launch Trails", `APK · ${esc(state.variant)} · Pixel 8`, "",
      textButton("Deploy", "deploy", "primary", state.device !== "Online" || state.apkVariant !== state.variant ? "disabled" : "")) +
      (state.apkVariant !== state.variant ? textButton("Build an APK", "tool", "quiet", 'data-tool="build"') : "")));
}
function preview() {
  if (activePage() === "Output") return `<pre class="output">Compose desktop renderer\nTrailCardPreview · ${esc(state.preview)}\n${state.dirty ? "Render source uses the last saved revision." : "Render source uses the current saved revision."}</pre>`;
  return columns(group("Compose render",
    row("TrailCardPreview", state.preview === "Rendering" ? "Rendering saved source…" : state.dirty ? "Unsaved source · prior frame shown" : "Saved source · Desktop JVM",
      textButton("Render", "render", "primary", state.preview === "Rendering" ? "disabled" : "")) +
    actions(textButton(state.auto ? "Auto refresh on" : "Auto refresh off", "auto", "outline", `aria-pressed="${state.auto}"`))),
    group("Last rendered frame", `<div class="preview"><strong>Trails</strong><div class="preview-route"><span class="route-icon" aria-hidden="true"></span><b>Mirror Lake</b><span class="spacer"></span>4 km</div><div class="preview-route"><span class="route-icon" aria-hidden="true"></span><b>Cedar Loop</b><span class="spacer"></span>7 km</div></div>`));
}
function terminal() {
  return `<pre class="output" aria-label="Sample terminal output">${esc(state.log.join("\n"))}</pre>
    <form class="actions" data-form="terminal"><span aria-hidden="true">$</span><input name="command" aria-label="Sample terminal command" placeholder="pwd, git status, or clear" autocomplete="off">
    ${textButton("Run command", "command", "outline", 'type="submit"')}</form>`;
}
function review() {
  if (activePage() === "Context") {
    return note("Scope for the Trails proposal",
      "Trail.kt:5–8 · Selected buffer on main · Review required before application.", "",
      actions(textButton("Request sample proposal", "request-review", "primary", state.proposal === "Running" ? "disabled" : ""),
        textButton("Open source", "source")));
  }
  if (state.proposal === "Running") {
    return note("Preparing proposal", "External agent · Trail.kt:5–8", "",
      '<div class="progress"></div>' + textButton("Cancel request", "cancel-review"));
  }
  const status = state.proposal;
  const diff = `<pre class="diff"><span class="minus">− val distance = trail.distnaceKm</span><span class="plus">+ val distance = trail.distanceKm</span></pre>`;
  return note("Fix distance property lookup", `Trail.kt:6 · 1 proposed change · ${esc(status)}`, status === "Stale · source changed" ? "bad" : "", diff)
    + actions(textButton("Apply proposal", "apply", "primary", status !== "Ready for review" ? "disabled" : ""),
      textButton("Reject", "reject", "outline", status !== "Ready for review" ? "disabled" : ""),
      textButton("Open source", "source"))
    + (status === "Stale · source changed" ? '<p class="detail">Review a new proposal against the current buffer revision.</p>' : "");
}
const panels = {git, build, kotlin, devices, preview, terminal, review};
function update() {
  const previous = document.activeElement;
  const control = previous?.dataset.action;
  const controlKey = ["layout", "tool", "mode", "page", "file", "theme"].find(key => previous?.dataset[key] !== undefined);
  const controlValue = controlKey && previous.dataset[controlKey];
  const light = theme === "light" || (theme === "system" && appearanceQuery.matches);
  byId("theme").textContent = light ? "Dark workspace" : "Light workspace";
  byId("appearance").innerHTML = ["System", "Light", "Dark"].map(label => {
    const option = label.toLowerCase();
    return textButton(label, "appearance", "", 'data-theme="' + option + '" aria-pressed="' + (option === theme) + '"');
  }).join("");
  byId("concepts").innerHTML = Object.entries(concepts).map(([key, item]) =>
    `<button class="concept" data-action="layout" data-layout="${key}" aria-pressed="${key === layout}"><strong>${item[0]}</strong><small>${item[1]}</small></button>`).join("");
  const workspace = byId("workspace");
  const wide = state.tool === "terminal" || (state.tool === "build" && activePage() === "Output");
  workspace.className = ["workspace", light ? "light" : "dark", layout, state.tool ? "has-panel" : "",
    wide ? "wide-tool" : "", "mode-" + state.mode.toLowerCase(), state.tool === "review" ? "review-tool" : "", state.project ? "" : "project-hidden"].join(" ");
  byId("app-header").innerHTML = `<div class="project-name"><span aria-hidden="true">T</span><strong>Trails</strong></div>
    ${textButton("⑂ main", "tool", "branch quiet", 'data-tool="git" aria-label="Source control, branch main"')}
    <span class="spacer"></span>${textButton("Commands <kbd>⌘⇧P</kbd>", "palette", "outline")}
    <label class="sr-only" for="variant">Android variant</label><select id="variant">
      <option value="demoDebug" ${state.variant === "demoDebug" ? "selected" : ""}>demoDebug</option>
      <option value="fullDebug" ${state.variant === "fullDebug" ? "selected" : ""}>fullDebug</option>
    </select>${textButton(state.build === "Running" ? "Stop build" : "Build app", state.build === "Running" ? "cancel" : "run", "primary")}`;
  byId("modes").hidden = layout !== "views";
  byId("modes").innerHTML = ["Edit", "Run", "Review"].map(mode =>
    textButton(mode, "mode", "", `data-mode="${mode}" aria-pressed="${state.mode === mode}"`)).join("");
  byId("tools").innerHTML = textButton('<span class="icon" aria-hidden="true">⊞</span>Project', "project", "", `aria-pressed="${state.project}"`) +
    Object.entries(tools).map(([key, info]) => {
      const badge = count(key);
      return textButton(`${icon(key)}${info[1]}${badge ? ` <span class="counter ${badge[1]}">${badge[0]}</span>` : ""}`,
        "tool", "", `data-tool="${key}" aria-pressed="${state.tool === key}"`);
    }).join("");
  if (!byId("project").hasChildNodes()) {
    byId("project").innerHTML = `<h2 class="section-title">Project</h2><div class="tree">
      <details open><summary>app</summary>${treeFile("MainActivity.kt")}</details>
      <details open><summary>shared</summary>
        <details open><summary>src</summary>
          <details open><summary>commonMain</summary>${treeFile("Trail.kt")}</details>
          <details open><summary>commonTest</summary>${treeFile("TrailTest.kt")}</details>
        </details>${treeFile("build.gradle.kts")}
      </details></div>`;
  }
  byId("project").querySelectorAll("[data-file]").forEach(button => {
    button.setAttribute("aria-current", String(button.dataset.file === state.file));
    if (button.dataset.file === state.file) {
      for (let parent = button.parentElement; parent && parent !== byId("project"); parent = parent.parentElement) {
        if (parent.tagName === "DETAILS") parent.open = true;
      }
    }
  });
  renderEditor();
  const panel = byId("panel");
  panel.hidden = !state.tool;
  if (state.tool) {
    panel.innerHTML = `<header class="panel-title">${icon(state.tool)}<h2 class="section-title">${tools[state.tool][1]}</h2>
      <span class="context">${state.tool === "build" || state.tool === "devices" ? state.variant : state.tool === "kotlin" || state.tool === "review" ? state.file : "Trails"}</span>
      <span class="spacer"></span>${textButton("Hide", "hide-panel", "quiet")}</header>
      ${pages[state.tool].length ? `<nav class="subnav" aria-label="${tools[state.tool][1]} sections">${pages[state.tool].map(page => textButton(page, "sub", "",
      `data-page="${page}" aria-pressed="${activePage() === page}"`)).join("")}</nav>` : ""}
      <div class="panel-body">${panels[state.tool]()}</div>`;
  }
  byId("status").innerHTML = `<span>${esc(state.event)}</span><span class="spacer"></span>${textButton("Kotlin · UTF-8", "inspect", "quiet") + textButton("Preferences", "preferences", "quiet")}`;
  byId("announcement").textContent = state.event;
  if (control) {
    const filtered = [...document.querySelectorAll(`[data-action="${control}"]`)]
      .find(el => (!controlKey || el.dataset[controlKey] === controlValue) && el.getClientRects().length);
    filtered?.focus({preventScroll:true});
  }
}

function showTool(tool, toggle = false) {
  state.tool = toggle && state.tool === tool ? null : tool;
  state.mode = modeFor(tool);
}
function runBuild(task) {
  if (state.build === "Running") return;
  state.task = task || assembleTask();
  state.build = "Running";
  state.event = "Running " + taskPath();
  state.sub.build = "Tasks";
  state.deployed = false;
  showTool("build");
  timer = setTimeout(() => {
    state.build = state.fixed && !state.dirty ? "Succeeded" : "Failed";
    if (state.build === "Succeeded" && !task) state.apkVariant = state.variant;
    state.event = state.build === "Succeeded" ? "Build succeeded" : "Build failed · 1 problem";
    update();
  }, 1600);
}
function renderPreview() {
  clearTimeout(previewTimer);
  state.preview = "Rendering";
  state.event = "Rendering saved Compose source";
  previewTimer = setTimeout(() => {
    state.preview = "Ready";
    state.event = "Compose frame ready";
    update();
  }, 900);
}
function editSample(fromProposal = false) {
  state.fixed = true;
  state.dirty = true;
  state.committed = false;
  state.staged = false;
  selectFile("Trail.kt", 6);
  if (fromProposal) state.proposal = "Applied to buffer";
  else if (state.proposal === "Ready for review") state.proposal = "Stale · source changed";
  state.event = fromProposal ? "Proposal applied · unsaved" : "Trail.kt · unsaved";
}
function saveSample() {
  if (!state.dirty) return;
  state.dirty = false;
  state.savedFix = state.fixed;
  state.event = "Trail.kt saved";
  if (state.auto) renderPreview();
}

const dialog = byId("commands");
function commandResults() {
  const term = byId("command-query").value.toLowerCase();
  const options = [
    ...Object.entries(tools).map(([name, value]) => [value[1], "tool", 'data-tool="' + name + '"']),
    ["Preferences", "preferences", ""],
    ...Object.keys(sources).map(name => [name, "file", 'data-file="' + name + '"']),
  ];
  byId("command-results").innerHTML = options.filter(row => row[0].toLowerCase().includes(term))
    .map(row => textButton(row[0], row[1], "", row[2])).join("") || '<p>No matching commands or files.</p>';
}
function openPalette() {
  if (dialog.open) return;
  byId("command-query").value = "";
  commandResults();
  dialog.showModal();
  byId("command-query").focus();
}
byId("command-query").addEventListener("input", commandResults);

const actionsMap = {
  theme() { theme = byId("workspace").classList.contains("light") ? "dark" : "light"; },
  preferences() { byId("preferences").showModal(); },
  appearance(button) { theme = button.dataset.theme; },
  layout(button) {
    layout = button.dataset.layout;
    history.replaceState(null, "", "?layout=" + layout);
  },
  mode(button) {
    state.mode = button.dataset.mode;
    state.tool = {Edit: "kotlin", Run: "build", Review: "review"}[state.mode];
  },
  project() { state.project = !state.project; },
  tool(button) { showTool(button.dataset.tool, button.closest("#tools") !== null); },
  sub(button) { state.sub[state.tool] = button.dataset.page; },
  file(button) { selectFile(button.dataset.file); },
  source() { selectFile("Trail.kt", 6); },
  main() { selectFile("MainActivity.kt", 11); },
  "test-file"() { selectFile("TrailTest.kt", 7); },
  palette: openPalette,
  run() { runBuild(); },
  tests() { runBuild("jvmTest"); },
  sync() {
    state.synced = false;
    state.event = "Syncing Gradle model";
    syncTimer = setTimeout(() => {
      state.synced = true;
      state.event = "Gradle model synced · demoDebug, fullDebug";
      update();
    }, 900);
  },
  cancel() {
    clearTimeout(timer);
    state.build = "Cancelled";
    state.event = "Build cancelled";
  },
  fix() { editSample(); },
  save: saveSample,
  stage() {
    state.staged = !state.staged;
    state.event = state.staged ? "1 hunk staged" : "1 hunk unstaged";
  },
  inspect() {
    state.inspected = true;
    showTool("kotlin");
    state.sub.kotlin = "Inspect";
    selectFile("Trail.kt", 6);
    state.event = "Kotlin inspection complete";
  },
  emulator() {
    state.device = state.device === "Online" ? "Stopped" : "Online";
    state.deployed = false;
    state.event = "Pixel 8 · " + state.device;
  },
  deploy() {
    clearTimeout(deployTimer);
    state.event = "Deploying to Pixel 8";
    deployTimer = setTimeout(() => {
      if (state.device === "Online" && state.apkVariant === state.variant) {
        state.deployed = true;
        state.event = "Trails launched on Pixel 8";
        update();
      }
    }, 900);
  },
  render: renderPreview,
  auto() { state.auto = !state.auto; },
  delegate() {
    showTool("review");
    state.sub.review = "Context";
    state.event = "Delegation context · Trail.kt:5–8";
  },
  "request-review"() {
    const currentSource = state.fixed;
    state.proposal = "Running";
    state.sub.review = "Proposal";
    state.event = "Sample agent is preparing a proposal";
    reviewTimer = setTimeout(() => {
      state.proposal = currentSource === state.fixed ? "Ready for review" : "Stale · source changed";
      state.event = state.proposal;
      update();
    }, 1100);
  },
  "cancel-review"() {
    clearTimeout(reviewTimer);
    state.proposal = "Cancelled";
    state.event = "Sample agent request cancelled";
  },
  apply() { if (state.proposal === "Ready for review") editSample(true); },
  reject() {
    state.proposal = "Rejected";
    state.event = "Proposal rejected";
  },
  reset() {
    [timer, previewTimer, deployTimer, syncTimer, reviewTimer].forEach(clearTimeout);
    state = structuredClone(initial);
    byId("project").replaceChildren();
  },
};
function closePanel() {
  const previousTool = state.tool;
  state.tool = null;
  update();
  byId("tools").querySelector('[data-tool="' + previousTool + '"]')?.focus({preventScroll: true});
}
document.addEventListener("click", event => {
  const button = event.target.closest("[data-action]");
  if (!button || button.disabled || (button.type === "submit" && button.closest("[data-form]"))) return;
  if (button.dataset.action === "hide-panel") {
    closePanel();
    return;
  }
  const action = actionsMap[button.dataset.action];
  if (!action) return;
  if (dialog.open) dialog.close();
  action(button);
  update();
});
document.addEventListener("change", event => {
  if (event.target.id !== "variant") return;
  state.variant = event.target.value;
  if (state.build === "Running") actionsMap.cancel();
  state.task = assembleTask();
  state.build = "Cancelled";
  state.deployed = false;
  state.event = "Target changed · " + state.variant + " · run build";
  update();
  byId("variant").focus();
});
document.addEventListener("submit", event => {
  const type = event.target.dataset.form;
  if (!type) return;
  event.preventDefault();
  const fields = new FormData(event.target);
  if (type === "commit" && state.staged && String(fields.get("message")).trim()) {
    state.staged = false;
    state.committed = true;
    state.event = "Sample commit created";
  }
  if (type === "terminal") {
    const command = String(fields.get("command")).trim();
    if (!command) return;
    const gitStatus = state.committed ? "nothing to commit, working tree clean"
      : "modified: shared/src/commonMain/kotlin/trails/Trail.kt";
    if (command === "clear") state.log = [];
    else {
      const response = command === "pwd" ? "/workspace/trails" : command === "git status"
        ? "On branch main\n" + gitStatus : "Sample commands: pwd, git status, clear";
      state.log.push("$ " + command, response);
      state.log = state.log.slice(-16);
    }
  }
  update();
  if (type === "terminal") document.querySelector('[name="command"]')?.focus();
});
document.addEventListener("keydown", event => {
  if (event.key === "Escape" && state.tool && byId("panel").contains(event.target)) {
    event.preventDefault();
    closePanel();
    return;
  }
  if (!(event.metaKey || event.ctrlKey) || byId("preferences").open) return;
  if (event.shiftKey && event.key.toLowerCase() === "p") {
    event.preventDefault();
    openPalette();
  } else if (!dialog.open && event.key.toLowerCase() === "s") {
    event.preventDefault();
    saveSample();
    update();
  }
});
appearanceQuery.addEventListener("change", () => { if (theme === "system") update(); });
update();
