// Diagrove viewer: a stopgap static page around the CPU renderer. It shows the PNG or
// SVG that the diagrove-web WebAssembly module produces; it does not draw, pan or edit.

import init, { Diagram } from "./pkg/diagrove_web.js";

const ZOOM_STEPS = [0.1, 0.25, 0.5, 0.75, 1, 1.5, 2, 3, 4, 6, 8];
const ZOOM_MIN = ZOOM_STEPS[0];
const ZOOM_MAX = ZOOM_STEPS[ZOOM_STEPS.length - 1];
// Raster limits: the renderer refuses more than 16384 pixels a side, and a very large
// bitmap is slow to encode. Beyond these the display falls back to a lower density.
const MAX_SIDE = 16384;
const MAX_PIXELS = 48e6;

const $ = (id) => document.getElementById(id);
const el = {
  open: $("open"), file: $("file"), filename: $("filename"),
  zoomOut: $("zoom-out"), zoomIn: $("zoom-in"), zoomFit: $("zoom-fit"),
  zoomReset: $("zoom-reset"), zoomLevel: $("zoom-level"),
  viewPng: $("view-png"), viewSvg: $("view-svg"),
  downloadPng: $("download-png"), downloadSvg: $("download-svg"),
  notesToggle: $("notes-toggle"), notesCount: $("notes-count"), notes: $("notes"),
  notesClose: $("notes-close"), notesSummary: $("notes-summary"), notesList: $("notes-list"),
  pages: $("pages"), stage: $("stage"), empty: $("empty"), error: $("error"),
  errorText: $("error-text"), sheet: $("sheet"), render: $("render"), drop: $("drop"),
  sample: $("sample"),
};

const state = {
  ready: false,
  diagram: null,
  fileName: "",
  pageNames: [],
  page: 0,
  zoom: 1,
  view: "png",
  size: [0, 0],
  renderable: false,
  imageUrl: null,
  frame: 0,
  timer: 0,
};

function messageOf(error) {
  return error instanceof Error ? error.message : String(error);
}

function showOnly(target) {
  for (const node of [el.empty, el.error, el.sheet]) node.hidden = node !== target;
}

function showError(text, title = "This file could not be shown") {
  el.error.querySelector(".message-title").textContent = title;
  el.errorText.textContent = text;
  showOnly(el.error);
}

function setImage(blob) {
  if (state.imageUrl) URL.revokeObjectURL(state.imageUrl);
  state.imageUrl = blob ? URL.createObjectURL(blob) : null;
  if (state.imageUrl) el.render.src = state.imageUrl;
  else el.render.removeAttribute("src");
}

function updateControls() {
  const loaded = state.diagram !== null;
  const ok = loaded && state.renderable;
  el.zoomOut.disabled = !ok || state.zoom <= ZOOM_MIN;
  el.zoomIn.disabled = !ok || state.zoom >= ZOOM_MAX;
  el.zoomFit.disabled = !ok;
  el.zoomReset.disabled = !ok;
  el.viewPng.disabled = !ok;
  el.viewSvg.disabled = !ok;
  el.downloadPng.disabled = !ok;
  el.downloadSvg.disabled = !ok;
  el.notesToggle.disabled = !loaded;
  el.zoomLevel.textContent = `${Math.round(state.zoom * 100)}%`;
  el.viewPng.setAttribute("aria-pressed", String(state.view === "png"));
  el.viewSvg.setAttribute("aria-pressed", String(state.view === "svg"));
}

// Pixel density for the on-screen raster: the device's, lowered if the bitmap would
// pass the limits above.
function rasterScale(zoom) {
  const [w, h] = state.size;
  let scale = zoom * (window.devicePixelRatio || 1);
  scale = Math.min(scale, MAX_SIDE / w, MAX_SIDE / h, Math.sqrt(MAX_PIXELS / (w * h)));
  return scale;
}

function draw() {
  cancelAnimationFrame(state.frame);
  clearTimeout(state.timer);
  state.frame = 0;
  if (!state.diagram || !state.renderable) return;
  const [w, h] = state.size;
  try {
    if (state.view === "svg") {
      const svg = state.diagram.renderSvg(state.page);
      setImage(new Blob([svg], { type: "image/svg+xml" }));
    } else {
      const png = state.diagram.renderPng(state.page, rasterScale(state.zoom));
      setImage(new Blob([png], { type: "image/png" }));
    }
  } catch (error) {
    showError(messageOf(error), "This page could not be rendered");
    return;
  }
  el.render.style.width = `${w * state.zoom}px`;
  el.render.style.height = `${h * state.zoom}px`;
  el.render.alt = `Render of ${state.pageNames[state.page] || "the page"}`;
  showOnly(el.sheet);
}

function scheduleDraw() {
  updateControls();
  // Coalesce bursts (wheel zoom) into one render per frame. A tab that is not being
  // painted gets no frames, so a timer backs the frame request up.
  if (state.frame) return;
  state.frame = requestAnimationFrame(draw);
  state.timer = setTimeout(draw, 100);
}

function setZoom(zoom) {
  state.zoom = Math.min(ZOOM_MAX, Math.max(ZOOM_MIN, zoom));
  scheduleDraw();
}

function stepZoom(direction) {
  const current = state.zoom;
  const next = direction > 0
    ? ZOOM_STEPS.find((z) => z > current * 1.001)
    : [...ZOOM_STEPS].reverse().find((z) => z < current * 0.999);
  if (next) setZoom(next);
}

function fitZoom() {
  const [w, h] = state.size;
  if (!(w > 0 && h > 0)) return 1;
  const style = getComputedStyle(el.stage);
  const pad = (side) => parseFloat(style[`padding${side}`]) || 0;
  // 32 is the sheet's own padding on both sides.
  const availW = el.stage.clientWidth - pad("Left") - pad("Right") - 32;
  const availH = el.stage.clientHeight - pad("Top") - pad("Bottom") - 32;
  const zoom = Math.min(availW / w, availH / h);
  return Math.min(ZOOM_MAX, Math.max(ZOOM_MIN, Math.floor(zoom * 100) / 100));
}

function renderNotes() {
  const d = state.diagram;
  el.notesList.replaceChildren();
  if (!d) return;

  let notes = [];
  try {
    notes = d.notes(state.page).map((n) => {
      const plain = { element: n.element, message: n.message };
      n.free();
      return plain;
    });
  } catch {
    notes = [];
  }
  const warnings = d.warnings();

  for (const text of warnings) {
    const li = document.createElement("li");
    li.className = "warning";
    li.textContent = `Import warning, ${text}`;
    el.notesList.append(li);
  }

  // The same message often applies to many cells; list it once with its cells.
  const groups = new Map();
  for (const n of notes) {
    if (!groups.has(n.message)) groups.set(n.message, []);
    groups.get(n.message).push(n.element);
  }
  for (const [message, cells] of groups) {
    const li = document.createElement("li");
    li.append(message);
    const sub = document.createElement("span");
    sub.className = "cells";
    sub.textContent = `${cells.length === 1 ? "cell" : `${cells.length} cells:`} ${cells.join(", ")}`;
    li.append(sub);
    el.notesList.append(li);
  }

  const total = notes.length + warnings.length;
  el.notesCount.textContent = String(total);
  el.notesCount.classList.toggle("some", total > 0);
  el.notesSummary.textContent = total === 0
    ? "Nothing to report for this page: every feature it uses is rendered."
    : `${notes.length} note${notes.length === 1 ? "" : "s"} for this page. `
      + "These features are approximated or left out of the render.";
}

function renderPageTabs() {
  el.pages.replaceChildren();
  el.pages.hidden = state.pageNames.length < 2;
  state.pageNames.forEach((name, i) => {
    const button = document.createElement("button");
    button.type = "button";
    const index = document.createElement("span");
    index.className = "index";
    index.textContent = String(i + 1);
    button.append(index, name || `Page ${i + 1}`);
    if (i === state.page) button.setAttribute("aria-current", "page");
    button.addEventListener("click", () => selectPage(i));
    el.pages.append(button);
  });
}

function selectPage(index) {
  const d = state.diagram;
  state.page = index;
  for (const [i, button] of [...el.pages.children].entries()) {
    if (i === index) button.setAttribute("aria-current", "page");
    else button.removeAttribute("aria-current");
  }
  renderNotes();

  state.size = d.pageSize(index);
  state.renderable = state.size[0] > 0 && state.size[1] > 0;
  const background = d.pageBackground(index);
  el.sheet.style.background = background && /^#[0-9a-f]{3,8}$/i.test(background) ? background : "";

  if (!state.renderable) {
    setImage(null);
    showError(
      "Nothing to render: this page has no visible content.",
      `Page ${index + 1} is empty`,
    );
    updateControls();
    return;
  }
  // Start at actual size, or smaller if the page does not fit the window.
  state.zoom = Math.min(1, fitZoom());
  el.stage.scrollTo(0, 0);
  scheduleDraw();
}

function closeDiagram() {
  if (state.diagram) state.diagram.free();
  state.diagram = null;
  state.pageNames = [];
  state.renderable = false;
  setImage(null);
}

function openText(name, text) {
  if (!state.ready) return;
  closeDiagram();
  state.fileName = name;
  el.filename.textContent = name;
  el.filename.title = name;
  document.title = `${name} - Diagrove viewer`;
  try {
    state.diagram = new Diagram(text);
  } catch (error) {
    renderPageTabs();
    renderNotes();
    el.notesCount.textContent = "0";
    el.notesCount.classList.remove("some");
    showError(`${name}: ${messageOf(error)}`);
    updateControls();
    return;
  }
  state.pageNames = state.diagram.pageNames();
  state.page = 0;
  renderPageTabs();
  selectPage(0);
}

async function openFile(file) {
  if (!file) return;
  let text;
  try {
    text = await file.text();
  } catch (error) {
    showError(`${file.name}: the file could not be read (${messageOf(error)}).`);
    return;
  }
  openText(file.name, text);
}

function downloadName(extension) {
  const base = state.fileName.replace(/\.(drawio|xml)$/i, "") || "diagram";
  const page = state.pageNames.length > 1
    ? `-${(state.pageNames[state.page] || `page-${state.page + 1}`).replace(/[^\w.-]+/g, "_")}`
    : "";
  return `${base}${page}.${extension}`;
}

function download(blob, name) {
  const url = URL.createObjectURL(blob);
  const a = document.createElement("a");
  a.href = url;
  a.download = name;
  document.body.append(a);
  a.click();
  a.remove();
  setTimeout(() => URL.revokeObjectURL(url), 10_000);
}

function downloadCurrent(kind) {
  if (!state.diagram || !state.renderable) return;
  try {
    if (kind === "svg") {
      const svg = state.diagram.renderSvg(state.page);
      download(new Blob([svg], { type: "image/svg+xml" }), downloadName("svg"));
    } else {
      // Transparent background, one image pixel per diagram unit at 100%, as
      // `diagrove render --scale <zoom>` writes it.
      const [w, h] = state.size;
      const scale = Math.min(state.zoom, MAX_SIDE / w, MAX_SIDE / h);
      const png = state.diagram.renderPng(state.page, scale);
      download(new Blob([png], { type: "image/png" }), downloadName("png"));
    }
  } catch (error) {
    showError(messageOf(error), "The download could not be made");
  }
}

function setNotesOpen(open) {
  el.notes.hidden = !open;
  el.notesToggle.setAttribute("aria-expanded", String(open));
}

function wire() {
  el.open.addEventListener("click", () => el.file.click());
  el.file.addEventListener("change", () => {
    openFile(el.file.files[0]);
    el.file.value = "";
  });

  el.zoomIn.addEventListener("click", () => stepZoom(1));
  el.zoomOut.addEventListener("click", () => stepZoom(-1));
  el.zoomReset.addEventListener("click", () => setZoom(1));
  el.zoomFit.addEventListener("click", () => setZoom(fitZoom()));
  el.viewPng.addEventListener("click", () => { state.view = "png"; scheduleDraw(); });
  el.viewSvg.addEventListener("click", () => { state.view = "svg"; scheduleDraw(); });
  el.downloadPng.addEventListener("click", () => downloadCurrent("png"));
  el.downloadSvg.addEventListener("click", () => downloadCurrent("svg"));
  el.notesToggle.addEventListener("click", () => setNotesOpen(el.notes.hidden));
  el.notesClose.addEventListener("click", () => setNotesOpen(false));

  el.sample.addEventListener("click", async () => {
    try {
      const response = await fetch("samples/two-pages.drawio");
      if (!response.ok) throw new Error(`HTTP ${response.status}`);
      openText("two-pages.drawio", await response.text());
    } catch (error) {
      showError(`The sample could not be loaded (${messageOf(error)}).`);
    }
  });

  // Ctrl or Cmd with the wheel (and trackpad pinch) zooms; a plain wheel scrolls.
  el.stage.addEventListener("wheel", (event) => {
    if (!(event.ctrlKey || event.metaKey) || !state.renderable) return;
    event.preventDefault();
    setZoom(state.zoom * Math.exp(-event.deltaY / 300));
  }, { passive: false });

  window.addEventListener("keydown", (event) => {
    if (event.ctrlKey || event.metaKey || event.altKey) return;
    if (/^(INPUT|TEXTAREA|SELECT)$/.test(event.target.tagName)) return;
    if (!state.renderable) return;
    if (event.key === "+" || event.key === "=") stepZoom(1);
    else if (event.key === "-") stepZoom(-1);
    else if (event.key === "0") setZoom(1);
    else if (event.key === "f" || event.key === "F") setZoom(fitZoom());
    else return;
    event.preventDefault();
  });

  // Drag and drop anywhere on the page.
  let depth = 0;
  const hasFiles = (event) => [...(event.dataTransfer?.types || [])].includes("Files");
  window.addEventListener("dragenter", (event) => {
    if (!hasFiles(event)) return;
    event.preventDefault();
    depth += 1;
    el.drop.hidden = false;
  });
  window.addEventListener("dragover", (event) => {
    if (!hasFiles(event)) return;
    event.preventDefault();
    event.dataTransfer.dropEffect = "copy";
  });
  window.addEventListener("dragleave", (event) => {
    if (!hasFiles(event)) return;
    depth = Math.max(0, depth - 1);
    if (depth === 0) el.drop.hidden = true;
  });
  window.addEventListener("drop", (event) => {
    if (!hasFiles(event)) return;
    event.preventDefault();
    depth = 0;
    el.drop.hidden = true;
    openFile(event.dataTransfer.files[0]);
  });

  // A change of display density (moving between screens) needs a sharper raster.
  window.addEventListener("resize", () => {
    if (state.renderable && state.view === "png") scheduleDraw();
  });
}

wire();
updateControls();
try {
  await init();
  state.ready = true;
} catch (error) {
  el.open.disabled = true;
  showError(
    `${messageOf(error)}. Build the viewer with scripts/build-web.sh and serve the dist folder over HTTP.`,
    "The renderer could not be loaded",
  );
}
