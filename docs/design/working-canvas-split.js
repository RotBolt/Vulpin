"use strict";

window.canvasSplit = (() => {
  const canvas = document.getElementById("canvas");
  const divider = document.getElementById("tool-divider");
  const wide = matchMedia("(min-width: 900px)");
  const fractions = {horizontal: .43, vertical: .49};
  let axis;
  let drag;
  let frame = 0;
  let pending;

  function bounds() {
    const rect = canvas.getBoundingClientRect();
    const horizontal = axis === "horizontal";
    const size = horizontal ? rect.height : rect.width;
    const project = horizontal || document.getElementById("files").hidden ? 0 : document.getElementById("files").offsetWidth;
    const available = size - project;
    const min = Math.min(horizontal ? 155 : 250, available * .42);
    const editor = Math.min(horizontal ? 125 : 216, available * .37);
    return {size, min, max: Math.max(min, available - editor - 8), edge: horizontal ? rect.bottom : rect.right};
  }

  function paint(size, limits) {
    if (!limits.size) return;
    const value = Math.max(limits.min, Math.min(limits.max, size));
    canvas.style.setProperty("--tool-size", value + "px");
    const percentage = pixels => Math.round(pixels / limits.size * 100);
    divider.setAttribute("aria-valuemin", percentage(limits.min));
    divider.setAttribute("aria-valuemax", percentage(limits.max));
    divider.setAttribute("aria-valuenow", percentage(value));
    divider.setAttribute("aria-valuetext", Math.round(value) + " pixels");
    return value / limits.size;
  }

  function followTail() {
    const output = document.querySelector("#tool-sheet .output-scroll");
    const nearEnd = output && output.scrollHeight - output.scrollTop - output.clientHeight <= 4;
    return () => { if (nearEnd && output.isConnected) output.scrollTop = output.scrollHeight; };
  }

  function finish() {
    if (!drag) return;
    cancelAnimationFrame(frame);
    frame = 0;
    if (pending !== undefined) fractions[axis] = paint(pending, drag.limits);
    pending = undefined;
    drag.follow();
    drag.listeners.abort();
    drag = undefined;
    canvas.classList.remove("resizing");
  }

  function sync(open) {
    const study = document.body.dataset.study;
    const next = study === "split" && wide.matches ? "vertical" : "horizontal";
    const visible = open && (study === "stack" || study === "split");
    if (drag && (!visible || axis !== next)) finish();
    divider.hidden = !visible;
    if (!visible || drag) return;
    axis = next;
    divider.setAttribute("aria-orientation", axis);
    const limits = bounds();
    paint(fractions[axis] * limits.size, limits);
  }

  function pointerSize(event) {
    return drag.limits.edge - (axis === "horizontal" ? event.clientY : event.clientX) + drag.offset;
  }

  divider.addEventListener("pointerdown", event => {
    if (!event.isPrimary || event.button !== 0 || drag) return;
    event.preventDefault();
    divider.focus({preventScroll: true});
    const limits = bounds();
    const size = parseFloat(canvas.style.getPropertyValue("--tool-size"));
    const position = axis === "horizontal" ? event.clientY : event.clientX;
    const listeners = new AbortController();
    drag = {pointer: event.pointerId, limits, offset: size - (limits.edge - position), follow: followTail(), listeners};
    divider.setPointerCapture(event.pointerId);
    canvas.classList.add("resizing");
    window.addEventListener("pointermove", pointerMove, {signal: listeners.signal});
    window.addEventListener("pointerup", pointerUp, {signal: listeners.signal});
    window.addEventListener("pointercancel", finish, {signal: listeners.signal});
  });

  function pointerMove(event) {
    if (drag?.pointer !== event.pointerId) return;
    pending = pointerSize(event);
    if (!frame) frame = requestAnimationFrame(() => {
      frame = 0;
      fractions[axis] = paint(pending, drag.limits);
      pending = undefined;
    });
  }

  function pointerUp(event) {
    if (drag?.pointer !== event.pointerId) return;
    pending = pointerSize(event);
    finish();
  }
  divider.addEventListener("lostpointercapture", finish);

  divider.addEventListener("keydown", event => {
    const limits = bounds();
    const size = parseFloat(canvas.style.getPropertyValue("--tool-size"));
    const increase = axis === "horizontal" ? "ArrowUp" : "ArrowLeft";
    const decrease = axis === "horizontal" ? "ArrowDown" : "ArrowRight";
    const step = event.shiftKey ? 70 : 24;
    let next;
    if (event.key === increase) next = size + step;
    else if (event.key === decrease) next = size - step;
    else if (event.key === "Home") next = limits.min;
    else if (event.key === "End") next = limits.max;
    else return;
    event.preventDefault();
    const follow = followTail();
    fractions[axis] = paint(next, limits);
    follow();
  });

  window.addEventListener("resize", () => {
    if (!divider.hidden) sync(true);
  });
  wide.addEventListener("change", () => document.dispatchEvent(new Event("canvaslayout")));

  return {sync, isWide: () => wide.matches};
})();
