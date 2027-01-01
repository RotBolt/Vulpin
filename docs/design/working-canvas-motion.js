"use strict";

window.canvasMotion = (() => {
  const byId = name => document.getElementById(name);
  const studies = {lift: "Lift tray", follow: "Follow dock", rail: "Tool column"};
  let study;
  const reduced = matchMedia("(prefers-reduced-motion: reduce)");
  const desktop = matchMedia("(min-width: 821px)");
  const tray = byId("tool-sheet");
  const marker = byId("dock-focus");
  const dock = byId("tool-bar");
  const springs = new Map();
  let frame = 0;
  let previous;
  let toolMarkup = "";
  let dockPosition;
  let trayPosition;
  let trayHome = 0;

  const enabled = () => desktop.matches && !reduced.matches;
  const clamp = (x, low, high) => Math.min(Math.max(x, low), high);

  // Exact solution of a unit-mass, underdamped spring. Retargeting samples the
  // previous position and velocity at the new event time before changing the goal.
  function sample(axis, seconds) {
    const decay = 18;
    const frequency = 13;
    const distance = axis.from - axis.to;
    const sineTerm = (axis.velocity + decay * distance) / frequency;
    const envelope = Math.exp(-decay * seconds);
    const sin = Math.sin(frequency * seconds);
    const cos = Math.cos(frequency * seconds);
    const offset = distance * cos + sineTerm * sin;
    return {
      value: axis.to + envelope * offset,
      velocity: envelope * (frequency * (sineTerm * cos - distance * sin) - decay * offset),
    };
  }

  function tick(now) {
    frame = 0;
    for (const [node, spring] of springs) {
      if (!node.isConnected || node.hidden) {
        springs.delete(node);
        continue;
      }
      const age = Math.max(0, (now - spring.start) / 1000);
      const values = spring.axes.map(axis => sample(axis, age));
      const settled = age >= .55 || values.every(({value, velocity}, index) =>
        Math.abs(value - spring.axes[index].to) < .15 && Math.abs(velocity) < 2);
      if (settled) {
        springs.delete(node);
        spring.finish();
      } else {
        spring.paint(values.map(axis => axis.value));
      }
    }
    if (springs.size) frame = requestAnimationFrame(tick);
  }

  function move(node, from, to, paint, finish = () => paint(to)) {
    const now = performance.now();
    const old = springs.get(node);
    const axes = to.map((goal, i) => {
      const current = old && sample(old.axes[i], Math.max(0, (now - old.start) / 1000));
      return {from: current ? current.value : from[i], to: goal, velocity: current?.velocity ?? 0};
    });
    springs.set(node, {axes, paint, finish, start: now});
    paint(axes.map(axis => axis.from));
    if (!frame) frame = requestAnimationFrame(tick);
  }

  function paintTray([x, y]) {
    tray.style.translate = x || y ? `${x}px ${y}px` : "";
    tray.style.opacity = y > 0 ? clamp(1 - y / 52, 0, 1) : "";
  }

  function hideTray() {
    tray.hidden = true;
    delete tray.dataset.closing;
    tray.replaceChildren();
    toolMarkup = "";
    trayPosition = undefined;
    tray.style.removeProperty("translate");
    tray.style.removeProperty("opacity");
  }

  function updateTray(markup, animate) {
    if (!markup) {
      tray.inert = true;
      if (tray.hidden) return;
      if (!animate || !trayPosition) {
        springs.delete(tray);
        hideTray();
      } else if (!tray.dataset.closing) {
        tray.dataset.closing = "true";
        move(tray, trayPosition, [trayPosition[0], 43], paintTray, hideTray);
      }
      return;
    }
    delete tray.dataset.closing;
    const wasHidden = tray.hidden;
    tray.inert = false;
    tray.hidden = false;
    if (toolMarkup !== markup) {
      tray.innerHTML = markup;
      toolMarkup = markup;
    }
    const to = [trayHome, 0];
    if (animate) {
      const from = trayPosition ?? [trayHome, study === "lift" ? 38 : 27];
      move(tray, wasHidden ? [trayHome, from[1] || 27] : from, to, paintTray);
    } else {
      springs.delete(tray);
      paintTray(to);
    }
    trayPosition = to;
  }

  function aimDock(tool, animate) {
    const button = dock.querySelector('[aria-pressed="true"]');
    if (!button || !desktop.matches) {
      springs.delete(marker);
      marker.hidden = true;
      dockPosition = undefined;
      trayHome = 0;
      return;
    }
    const buttonRect = button.getBoundingClientRect();
    const dockRect = dock.getBoundingClientRect();
    const canvasRect = byId("canvas").getBoundingClientRect();
    const offset = buttonRect.left - dockRect.left - dock.clientLeft;
    const to = [offset, buttonRect.width];
    const paint = ([x, width]) => {
      marker.style.translate = x + "px";
      marker.style.scale = width / 72 + " 1";
    };
    marker.hidden = false;
    if (animate && dockPosition) move(marker, dockPosition, to, paint);
    else {
      springs.delete(marker);
      paint(to);
    }
    dockPosition = to;
    const halfRange = Math.max(0, (canvasRect.width - 424) / 2);
    trayHome = study === "follow" && tool && !tray.classList.contains("expanded")
      ? clamp(buttonRect.left + buttonRect.width / 2 - canvasRect.left - canvasRect.width / 2, -halfRange, halfRange)
      : 0;
  }

  function enter(node, x, y) {
    if (!node || node.hidden) return;
    move(node, [x, y], [0, 0], ([dx, dy]) => {
      node.style.translate = `${dx}px ${dy}px`;
    }, () => node.style.removeProperty("translate"));
  }

  function render(markup, state, geometryChanged = false) {
    const prior = previous;
    const switchedTool = prior?.tool !== state.tool;
    const dockChanged = prior?.dockMarkup !== state.dockMarkup;
    const expandedChanged = prior?.expanded !== state.expanded;
    tray.classList.toggle("expanded", state.expanded);
    const animate = Boolean(prior) && enabled() && !geometryChanged && !expandedChanged;
    const oldHome = trayHome;
    if (switchedTool || dockChanged || geometryChanged || expandedChanged) {
      aimDock(state.tool, animate);
    }
    if (switchedTool || geometryChanged || expandedChanged || (state.tool && oldHome !== trayHome)) {
      updateTray(markup, animate);
    } else if (markup && markup !== toolMarkup) {
      tray.innerHTML = markup;
      toolMarkup = markup;
    }
    if (animate) {
      if (state.project && !prior.project) enter(byId("files"), -18, 0);
      if (state.activity && !prior.activity) enter(byId("activity"), 18, 0);
      if (state.selection && !prior.selection) enter(byId("selection-actions"), 0, 9);
      if (state.agent === "ready" && prior.agent === "running") {
        const target = state.activity ? byId("activity").querySelector(".agent-card") :
          byId("review-toggle").hidden ? byId("activity-toggle") : byId("review-toggle");
        enter(target, state.activity ? 12 : 0, state.activity ? 0 : -5);
      }
      if (state.review && !prior.review) enter(byId("inline-review"), 0, 10);
    }
    previous = {...state, markup};
  }

  function stop() {
    for (const [node] of springs) node.style.removeProperty("translate");
    springs.clear();
    if (frame) cancelAnimationFrame(frame);
    frame = 0;
  }

  function reflow() {
    if (!previous) return;
    stop();
    render(previous.markup, previous, true);
  }

  function readStudy() {
    const requested = location.hash.slice(1);
    study = Object.hasOwn(studies, requested) ? requested : "lift";
    document.body.dataset.study = study;
    byId("study-label").textContent = studies[study] + " · Design prototype";
    document.querySelectorAll('.study-nav a[href^="#"]').forEach(link => {
      if (link.hash === "#" + study) link.setAttribute("aria-current", "page");
      else link.removeAttribute("aria-current");
    });
    reflow();
  }

  readStudy();
  window.addEventListener("hashchange", readStudy);
  window.addEventListener("resize", reflow);
  reduced.addEventListener("change", reflow);
  return {render};
})();
