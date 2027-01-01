"use strict";

const id = name => document.getElementById(name);
const sources = {
  "Trail.kt": [
    "package trails", "", "data class Trail(val name: String, val distanceKm: Int)", "",
    "fun trailLabel(trail: Trail): String {",
    "    val distance = trail.distnaceKm",
    '    return "${trail.name} · $distance km"',
    "}", "", "fun shortTrail(trail: Trail): Boolean = trail.distanceKm < 5",
  ],
  "MainActivity.kt": ["package trails.app", "", "import trails.Trail", "", 'val demo = Trail("Mirror Lake", 4)'],
  "TrailTest.kt": ["package trails", "", "import kotlin.test.Test", "", "class TrailTest {",
    '    @Test fun label() = check(trailLabel(Trail("Lake", 4)) == "Lake · 4 km")', "}"],
  "build.gradle.kts": ["plugins {", '    kotlin("multiplatform")', '    id("com.android.library")', "}", "",
    "kotlin {", "    jvm()", "    androidTarget()", "}"],
};
const tools = {
  git: ["⑂", "Git"], build: ["▤", "Build"], kotlin: ["⌁", "Kotlin"],
  devices: ["▯", "Devices"], preview: ["▣", "Preview"], terminal: ["›_", "Terminal"],
};
const initial = {
  file: "Trail.kt", tabs: ["Trail.kt", "TrailTest.kt"], selected: true, revision: 14,
  project: true, activity: true, tool: null, light: false, codeChange: null, savedChange: null,
  agent: "idle", agentBase: null, task: "Fix the trail label", build: "failed",
  layout: "side", reviewOpen: false, inspectedPatch: false,
  variant: "demoDebug", installed: false, apk: null, emulator: true, staged: false,
  inspected: false, preview: "ready", previewChange: null, terminal: ["$ pwd", "/workspace/Trails"],
  events: [
    ["Gradle", "Build failed at Trail.kt:6", "build"],
    ["You", "Selected lines 5–8", "source"],
  ],
};
let state = structuredClone(initial);
let job = 0;
let buildJob = 0;
let renderJob = 0;
let previousAgent;
let toolMarkup = "";

const esc = input => String(input).replace(/[&<>"']/g, ch => ({
  "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;",
}[ch]));
const button = (label, action, cls = "tone", extra = "") =>
  `<button type="button" data-action="${action}" class="${cls}" ${extra}>${label}</button>`;
const row = (...items) => '<div class="button-row">' + items.join("") + "</div>";
const toolButton = (tool, label, cls = "tone") => button(label, "tool", cls, 'data-tool="' + tool + '"');
const dirty = () => state.savedChange !== state.codeChange;
const taskName = () => ":app:assemble" + state.variant[0].toUpperCase() + state.variant.slice(1);

function announce(message) {
  id("live").textContent = message;
}
function log(actor, message, related = null) {
  state.events.push([actor, message, related]);
  state.events = state.events.slice(-6);
  announce(actor + " · " + message);
}
function selectFile(file) {
  state.file = file;
  state.selected = file === "Trail.kt";
  if (!state.tabs.includes(file)) state.tabs.push(file);
}
function showTool(tool, toggle = false) {
  state.tool = toggle && state.tool === tool ? null : tool;
}
function currentCode() {
  return sources[state.file].map(line => state.file === "Trail.kt" && state.codeChange
    ? line.replace("distnaceKm", "distanceKm") + (state.codeChange === "local" && line.includes("distnaceKm") ? " // local edit" : "")
    : line);
}
function syntax(line) {
  const pattern = /("[^"]*"|\/\/.*|\b(?:package|import|data|class|val|fun|return|plugins|id|kotlin)\b|\b\d+\b|distnaceKm)/g;
  let offset = 0;
  let text = "";
  for (const match of line.matchAll(pattern)) {
    const token = match[0];
    const type = token.startsWith('"') ? "str" : /^\d/.test(token) ? "num" : "kw";
    const tag = token === "distnaceKm" ? "mark" : "span";
    text += esc(line.slice(offset, match.index)) + `<${tag} class="${type}">${esc(token)}</${tag}>`;
    offset = match.index + token.length;
  }
  return text + esc(line.slice(offset));
}
function renderSource() {
  id("tabs").innerHTML = state.tabs.map(file => button(esc(file) + (file === "Trail.kt" && dirty() ? " •" : ""), "file", "",
    'data-file="' + file + '" aria-current="' + (state.file === file) + '"')).join("");
  id("path").textContent = "Trails  /  " +
    (state.file === "MainActivity.kt" ? "app / src / main" : state.file === "build.gradle.kts" ? "shared" :
      state.file === "TrailTest.kt" ? "shared / src / commonTest" : "shared / src / commonMain") + "  /  " + state.file;
  const selectionBar = id("selection-actions");
  selectionBar.remove();
  id("code").innerHTML = currentCode().map((line, index) => {
    const n = index + 1;
    const selected = state.selected && state.file === "Trail.kt" && n >= 5 && n <= 8;
    const number = n === 5 && state.file === "Trail.kt" ? button(n, "select", "line-num",
      'aria-label="Select lines 5 through 8" aria-pressed="' + state.selected + '"') :
      '<span class="line-num" aria-hidden="true">' + n + "</span>";
    return '<div class="line ' + (selected ? "selected" : "") + '">' + number + '<span>' + syntax(line) + '</span></div>';
  }).join("");
  if (state.layout === "inline" && state.reviewOpen && state.file === "Trail.kt") {
    id("code").children[5].insertAdjacentHTML("afterend", inlineReview());
  }
  const anchor = id("code").querySelectorAll(".line")[7];
  if (state.selected && anchor) anchor.after(selectionBar);
  else id("editor-body").append(selectionBar);
  selectionBar.hidden = !state.selected;
  selectionBar.innerHTML = '<small>Lines 5–8</small>' + toolButton("kotlin", "Inspect", "plain")
    + button("Edit locally", "local", "plain", state.codeChange === "local" ? "disabled" : "")
    + button("Delegate ↗", "delegate", state.reviewOpen ? "tone" : "accent");
  id("save").disabled = !dirty();
  id("source-status").textContent = "Revision " + state.revision + " · " + (dirty() ? "Unsaved changes" : "Saved");
}

function reviewMarkup() {
  return '<div class="diff" aria-label="Proposed change"><span class="remove">− trail.distnaceKm</span><span class="add">+ trail.distanceKm</span></div>';
}
const canReview = () => ["ready", "stale", "applied"].includes(state.agent);
const verified = () => state.agent === "applied" && state.apk === state.variant && state.savedChange === "agent" && !dirty();

function patchActions() {
  if (state.agent === "stale") {
    return row(button("Request a new patch ↗", "delegate", "accent"), button("Apply to buffer", "apply", "plain", "disabled"));
  }
  if (state.agent === "ready") {
    return row(button("Apply to buffer", "apply", "accent"), button("Reject", "reject", "plain"));
  }
  if (verified()) return row(toolButton("devices", "Open devices", "accent"), toolButton("git", "Review in Git", "plain"));
  return row(button("Save & build", "save-build", "accent", state.build === "running" ? "disabled" : ""),
    button("Undo application", "undo", "plain"));
}

function reviewState() {
  if (state.agent === "stale") return "Source changed · proposal at revision " + state.agentBase + " · buffer at " + state.revision;
  if (state.agent === "ready") return "Based on revision " + state.agentBase + " · pending your approval";
  if (verified()) return "Saved and verified · " + state.variant;
  return "Applied · " + (dirty() ? "unsaved buffer" : state.build === "running" ? "build running" : "verification pending");
}

function inlineReview() {
  return '<section class="inline-review" id="inline-review" aria-label="Inline patch" tabindex="-1">' +
    '<header><h2>Agent patch at line 6</h2>' + button("Close", "close-review", "plain") + '</header><p>' + reviewState() + '</p>' +
    (state.agent === "applied" ? "" : reviewMarkup()) + patchActions() + '</section>';
}

function renderEvidence() {
  const patch = state.agent === "applied" ? '<p>' + reviewState() + '</p>' :
    '<p>' + reviewState() + '</p>' + (state.inspectedPatch ? reviewMarkup() :
      button("Inspect proposed hunk", "inspect-patch", "accent"));
  const verdict = verified() ? 'Passed · ' + state.variant
    : state.build === "running" ? 'Running · ' + state.variant : 'Pending for this patch';
  id("evidence-review").innerHTML =
    '<header class="activity-title"><strong>Patch review</strong>' + button("Close", "close-review", "plain") +
    '</header><h2 tabindex="-1">' + esc(state.task) + '</h2><ol class="review-steps">' +
    '<li><strong>Original problem</strong><p>Gradle could not resolve <code>distnaceKm</code> in Trail.kt:6.</p>' +
    row(toolButton("build", "Open Build"), button("Show in editor", "source", "plain")) + '</li>' +
    '<li><strong>Proposed change</strong>' + patch +
    (state.inspectedPatch || state.agent === "applied" ? patchActions() : '') + '</li>' +
    '<li><strong>Verification</strong><p>' + esc(verdict) + '</p>' +
    (state.agent === "applied" ? toolButton("build", "Open build output", "plain") : '') + '</li></ol>';
}

function taskCard() {
  const title = state.agent === "idle" ? "Fix the trail label." : state.task;
  const content = {
    idle: ["Build problem", "The build stopped on an unresolved property in Trail.kt. Inspect the line, edit it yourself, or send the selected scope to an agent.",
      row(toolButton("build", "View problem"))],
    running: ["Agent working", "Reading Trail.kt:5–8 and the last build problem. Your editor remains available.",
      row(button("Cancel request", "cancel-agent", "tone"))],
    ready: ["Your review", "One proposed edit in Trail.kt · based on revision " + state.agentBase + ".",
      reviewMarkup() + row(button("Apply to buffer", "apply", "accent"), button("Reject", "reject", "plain"), button("Open source", "source", "plain"))],
    stale: ["Source changed", "This proposal was based on revision " + state.agentBase + ". The current buffer is at revision " + state.revision + ".",
      reviewMarkup() + row(button("Request a new patch ↗", "delegate", "accent"), button("Apply to buffer", "apply", "plain", "disabled"))],
    applied: verified()
      ? ["Verified · build passed", "The saved patch compiled for " + state.variant + ". The APK is ready to deploy.",
        row(toolButton("devices", "Open devices", "accent"), toolButton("git", "Review in Git", "plain"))]
      : ["Applied to your buffer", "You own the next step. Save the edit and rerun the original build to verify it.",
        row(button("Save & build", "save-build", "accent", state.build === "running" ? "disabled" : ""),
          button("Undo application", "undo", "plain"))],
    rejected: ["Proposal rejected", "Trail.kt remains available for local edits.", row(button("Delegate again ↗", "delegate", "tone"))],
    cancelled: ["Request cancelled", "The task stopped and delivered no patch.", row(button("Delegate again ↗", "delegate", "tone"))],
  }[state.agent];
  if (state.layout !== "side" && canReview()) {
    content[1] = reviewState();
    content[2] = button("Open patch review", "review", "accent");
  }
  const transition = previousAgent !== state.agent ? " state-change" : "";
  previousAgent = state.agent;
  return '<section class="agent-card' + transition + '"><span class="status-label ' + (state.agent === "stale" ? "error" : "") + '">' +
    content[0] + '</span><h1>' + esc(title) + '</h1><p>' + content[1] + '</p>' + content[2] + '</section>';
}
function renderActivity() {
  const evidence = [
    ["Trail.kt:6 · Selected source", "source", ""],
    [state.build === "passed" ? "Build passed · APK available" : state.build === "running" ? "Build running · " + state.variant : "Build result · " + state.variant,
      "tool", 'data-tool="build"'],
  ];
  if (state.installed) evidence.push(["Trails running on Pixel 8", "tool", 'data-tool="devices"']);
  id("activity").innerHTML = '<div class="activity-title"><strong>Task &amp; activity</strong>' +
    button("Hide", "activity", "plain") + '</div>' + taskCard() +
    '<div class="activity-title"><strong>Evidence</strong></div><div class="evidence">' +
    evidence.map(([label, action, extra]) => button(esc(label) + " ↗", action, "", extra)).join("") +
    '</div><div class="activity-title"><strong>Recent activity</strong></div><ol class="events">' +
    state.events.slice().reverse().map(([actor, message, related]) =>
      '<li><header>' + esc(actor) + '</header><p>' + esc(message) + '</p>' +
      (related === "source" ? button("Open source", "source", "plain") :
      tools[related] ? toolButton(related, "Open " + tools[related][1], "plain") : "") + '</li>').join("") + '</ol>';
}
function renderTools() {
  id("tool-bar").innerHTML = Object.entries(tools).map(([key, [symbol, label]]) => {
    const badge = key === "build" && state.build === "failed" ? ' <span class="badge" aria-label="1 problem">1</span>' : "";
    return button('<span class="symbol" aria-hidden="true">' + symbol + "</span>" + label + badge, "tool", "",
      'data-tool="' + key + '" aria-pressed="' + (state.tool === key) + '"');
  }).join("");
}
function buildPanel() {
  const result = {
    failed: '<strong>1 problem</strong> · unresolved reference <code>distnaceKm</code> ' + button("Open Trail.kt:6", "source", "plain"),
    running: "Compiling shared Kotlin…", passed: "Build passed · APK available", cancelled: "Build cancelled",
  }[state.build];
  const variants = '<label>Variant <select id="variant">' + ["demoDebug", "fullDebug"].map(
    name => '<option ' + (state.variant === name ? "selected" : "") + '>' + name + '</option>').join("") + '</select></label>';
  return '<p>' + result + '</p><pre>./gradlew ' + taskName() + '</pre>' +
    row(variants, state.build === "running" ? button("Cancel build", "cancel-build") :
      button("Build APK", "build", "accent"), state.apk ? toolButton("devices", "Open devices", "plain") : "");
}
function gitPanel() {
  if (!state.savedChange) return '<p>Working tree clean. Save the change to review a hunk.</p>';
  return '<p>main · Trail.kt · ' + (state.staged ? "1 staged hunk" : "1 unstaged hunk") + '</p>' +
    reviewMarkup() + row(button(state.staged ? "Unstage hunk" : "Stage hunk", "stage"), button("Open source", "source", "plain"));
}
function kotlinPanel() {
  return '<p>Trail.kt:6 · ' + (state.inspected ? state.codeChange ? "Kotlin Int · property on Trail" :
    "Unresolved property · check the spelling" : "Inspect the expression between the selected lines.") + '</p>' +
    row(button("Inspect with K2", "inspect", "accent"), button("Open source", "source", "plain"));
}
function devicePanel() {
  return '<p>Pixel 8 · ' + (state.emulator ? "Online" : "Stopped") +
    (state.installed ? " · Trails is running" : "") + '</p>' +
    row(button(state.emulator ? "Stop emulator" : "Start emulator", "emulator"),
      button("Install & launch", "install", "accent", state.emulator && state.apk === state.variant ? "" : "disabled"),
      state.apk !== state.variant ? toolButton("build", "Build an APK", "plain") : "");
}
function previewPanel() {
  const message = state.preview === "running" ? "Rendering saved source…" :
    state.previewChange !== state.savedChange ? "Out of date · last rendered frame shown" : "Last rendered sample · TrailCardPreview";
  return '<p>' + message + '</p><div class="mock-preview"><strong>Trails</strong><span>Mirror Lake · 4 km</span></div>' +
    row(button("Render saved source", "render-preview", "accent", state.preview === "running" ? "disabled" : ""));
}
function terminalPanel() {
  return '<pre>' + esc(state.terminal.join("\n")) + '</pre>' +
    '<form id="terminal-form" class="button-row"><input name="command" aria-label="Sample terminal command" placeholder="pwd or git status" autocomplete="off"><button class="tone">Run</button></form>';
}
const panels = {build: buildPanel, git: gitPanel, kotlin: kotlinPanel, devices: devicePanel, preview: previewPanel, terminal: terminalPanel};

function update(focusAction) {
  const last = document.activeElement;
  const oldAction = last?.dataset.action;
  const oldTool = last?.dataset.tool;
  const oldFile = last?.dataset.file;
  document.body.classList.toggle("light", state.light);
  id("theme").textContent = state.light ? "Dark mode" : "Light mode";
  id("canvas").classList.toggle("no-files", !state.project);
  const evidenceOpen = state.layout === "evidence" && state.reviewOpen;
  const activityVisible = state.activity && !evidenceOpen;
  id("canvas").classList.toggle("no-activity", !activityVisible && !evidenceOpen);
  id("files").hidden = !state.project;
  id("activity").hidden = !activityVisible;
  id("evidence-review").hidden = !evidenceOpen;
  id("review-layout").value = state.layout;
  document.querySelector(".top [data-action=project]").setAttribute("aria-expanded", state.project);
  id("activity-toggle").setAttribute("aria-expanded", activityVisible);
  id("activity-toggle").dataset.state = state.layout !== "side" && state.agent === "ready" ? "" : state.agent;
  id("activity-toggle").textContent = state.agent === "running" ? "Activity · running" : state.layout === "side" && state.agent === "ready" ? "Activity · review" : "Activity";
  const review = id("review-toggle");
  review.hidden = state.layout === "side" || !canReview();
  review.dataset.state = state.agent;
  review.setAttribute("aria-expanded", state.reviewOpen && (state.layout !== "inline" || state.file === "Trail.kt"));
  review.textContent = state.agent === "ready" ? "Review patch" : state.agent === "stale" ? "Patch · source changed" : "Patch · applied";
  id("files").querySelectorAll("[data-file]").forEach(node => node.setAttribute("aria-current", node.dataset.file === state.file));
  renderSource();
  renderActivity();
  if (evidenceOpen) renderEvidence();
  renderTools();
  const tool = id("tool-sheet");
  tool.hidden = !state.tool;
  const nextToolMarkup = state.tool ? '<header><div><strong>' + tools[state.tool][1] + '</strong> <small>Trails</small></div>' +
    button("Close", "close-tool", "plain") + '</header>' + panels[state.tool]() : "";
  if (nextToolMarkup !== toolMarkup) {
    tool.innerHTML = nextToolMarkup;
    toolMarkup = nextToolMarkup;
  }
  if (focusAction) {
    document.querySelector(focusAction)?.focus();
  } else if (!id("scope").open && oldAction) {
    Array.from(document.querySelectorAll("[data-action]")).find(b => b.dataset.action === oldAction &&
      b.dataset.tool === oldTool && b.dataset.file === oldFile && b.getClientRects().length)?.focus({preventScroll: true});
  }
}

function edit(value) {
  state.codeChange = value;
  state.revision++;
  if (state.agent === "ready" || state.agent === "running") {
    if (state.agent === "ready") state.agent = "stale";
  }
}
function save() {
  if (!dirty()) return;
  state.savedChange = state.codeChange;
  state.apk = null;
  state.installed = false;
  state.staged = false;
  log("You", "Saved Trail.kt", "source");
}
function build() {
  if (state.build === "running") return;
  state.apk = null;
  state.build = "running";
  state.installed = false;
  const input = state.savedChange;
  const target = state.variant;
  log("Gradle", "Started " + taskName(), "build");
  buildJob = setTimeout(() => {
    state.build = input ? "passed" : "failed";
    state.apk = input && input === state.savedChange ? target : null;
    log("Gradle", input ? "Build passed · " + target : "Build failed at Trail.kt:6", "build");
    update();
  }, 1500);
}
const actions = {
  file(b) { selectFile(b.dataset.file); },
  select() { state.selected = !state.selected; },
  activity() {
    if (state.layout === "evidence" && state.reviewOpen) {
      state.reviewOpen = false;
      state.activity = true;
    } else state.activity = !state.activity;
    return "#activity-toggle";
  },
  review(b) {
    if (!canReview()) return;
    if (b.id === "review-toggle" && b.getAttribute("aria-expanded") === "true") return actions["close-review"]();
    state.reviewOpen = true;
    if (state.layout === "evidence") return "#evidence-review h2";
    selectFile("Trail.kt");
    return "#inline-review";
  },
  "close-review"() { state.reviewOpen = false; return "#review-toggle"; },
  "inspect-patch"() { state.inspectedPatch = true; return "#evidence-review [data-action=apply], #evidence-review [data-action=delegate]"; },
  project() { state.project = !state.project; },
  theme() { state.light = !state.light; },
  tool(b) { showTool(b.dataset.tool, b.closest("#tool-bar") !== null); },
  "close-tool"() {
    const current = state.tool;
    state.tool = null;
    return '#tool-bar [data-tool="' + current + '"]';
  },
  source() { selectFile("Trail.kt"); return "#code button"; },
  delegate() {
    if (state.agent === "running") {
      state.activity = true;
      return "#activity [data-action=cancel-agent]";
    }
    selectFile("Trail.kt");
    return "scope";
  },
  "close-scope"() { id("scope").close(); return "#selection-actions [data-action=delegate]"; },
  "cancel-agent"() {
    clearTimeout(job);
    state.agent = "cancelled";
    log("You", "Cancelled the agent request");
  },
  apply() {
    if (state.agent !== "ready" || state.revision !== state.agentBase) return;
    edit("agent");
    state.agent = "applied";
    selectFile("Trail.kt");
    log("You", "Applied the patch to the unsaved buffer", "source");
    if (state.layout !== "side") return '[aria-label="Inline patch"] [data-action=save-build], #evidence-review [data-action=save-build]';
  },
  reject() {
    if (state.agent !== "ready") return;
    state.agent = "rejected";
    state.reviewOpen = false;
    log("You", "Rejected the patch");
    if (state.layout !== "side") return "#selection-actions [data-action=delegate]";
  },
  local() {
    edit("local");
    log("You", "Edited Trail.kt locally", "source");
  },
  undo() {
    if (state.codeChange !== "agent") return;
    edit(null);
    state.agent = "stale";
    log("You", "Undid the patch in Trail.kt", "source");
  },
  save,
  build,
  "save-build"() { save(); build(); showTool("build"); return '#tool-bar [data-tool="build"]'; },
  "cancel-build"() {
    clearTimeout(buildJob);
    state.build = "cancelled";
    log("You", "Cancelled the build", "build");
  },
  inspect() { state.inspected = true; log("Kotlin", "Inspected Trail.kt:6", "kotlin"); },
  stage() {
    state.staged = !state.staged;
    log("You", state.staged ? "Staged the Trail.kt hunk" : "Unstaged the Trail.kt hunk", "git");
  },
  emulator() { state.emulator = !state.emulator; if (!state.emulator) state.installed = false; },
  install() {
    if (!state.emulator || state.apk !== state.variant) return;
    state.installed = true;
    log("ADB", "Trails launched on Pixel 8", "devices");
  },
  "render-preview"() {
    const input = state.savedChange;
    state.preview = "running";
    renderJob = setTimeout(() => {
      state.previewChange = input;
      state.preview = "ready";
      log("Compose", "Rendered TrailCardPreview", "preview");
      update();
    }, 900);
  },
  reset() {
    [job, buildJob, renderJob].forEach(clearTimeout);
    state = structuredClone(initial);
    id("files").querySelectorAll("details").forEach(details => { details.open = true; });
  },
};
document.addEventListener("click", event => {
  const target = event.target.closest("[data-action]");
  const action = target && actions[target.dataset.action];
  if (!action || target.disabled) return;
  const focus = action(target);
  update(focus === "scope" ? null : focus);
  if (focus === "scope") {
    id("scope-revision").textContent = "Revision " + state.revision;
    id("scope").showModal();
  }
});
id("scope").addEventListener("close", () => {
  if (document.activeElement === document.body || id("scope").contains(document.activeElement)) {
    id("selection-actions").querySelector("[data-action=delegate]")?.focus({preventScroll: true});
  }
});
document.addEventListener("submit", event => {
  if (event.target.id === "scope-form") {
    event.preventDefault();
    const instruction = id("instruction").value.trim();
    if (!instruction) return;
    state.agent = "running";
    state.agentBase = state.revision;
    if (state.layout === "side") state.activity = true;
    state.reviewOpen = false;
    state.inspectedPatch = false;
    state.task = instruction;
    id("scope").close();
    log("You", "Delegated Trail.kt:5–8 to the sample agent", "source");
    job = setTimeout(() => {
      state.agent = state.agentBase === state.revision ? "ready" : "stale";
      log("Agent", state.agent === "ready" ? "Returned one proposed hunk" : "Returned a patch for an older revision");
      update();
    }, 1300);
    update();
  }
  if (event.target.id === "terminal-form") {
    event.preventDefault();
    const command = String(new FormData(event.target).get("command")).trim();
    if (!command) return;
    const status = state.staged ? "1 staged change" : state.savedChange ? "1 unstaged change" : "Working tree clean";
    if (command === "clear") state.terminal = [];
    else state.terminal.push("$ " + command, command === "pwd" ? "/workspace/Trails" :
      command === "git status" ? "On branch main · " + status : "Sample commands: pwd, git status, clear");
    state.terminal = state.terminal.slice(-12);
    event.target.reset();
    update("#terminal-form input");
  }
});
document.addEventListener("change", event => {
  if (event.target.id === "review-layout") {
    state.layout = event.target.value;
    state.activity = state.layout === "side";
    state.reviewOpen = false;
    update("#review-layout");
    return;
  }
  if (event.target.id !== "variant") return;
  if (state.build === "running") actions["cancel-build"]();
  state.variant = event.target.value;
  state.apk = null;
  state.installed = false;
  update("#variant");
});
document.addEventListener("keydown", event => {
  if (id("scope").open) return;
  if (event.key === "Escape" && event.target.closest("#inline-review, #evidence-review")) {
    event.preventDefault();
    update(actions["close-review"]());
  }
  if (event.key === "Escape" && state.tool && id("tool-sheet").contains(event.target)) {
    event.preventDefault();
    update(actions["close-tool"]());
  }
  if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "s") {
    event.preventDefault();
    save();
    update();
  }
});
update();
