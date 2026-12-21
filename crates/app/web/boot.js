// Starts the editor. Everything the user sees after this is drawn by the
// WebAssembly module on the canvas; this script only loads it.
//
// Page parameters:
//   renderer=webgl2   use WebGL2 even where WebGPU is available
//   file=<url>        open a same-origin .drawio file at start
//   doc=<id>          open a document from the server (needs a server)
//
// The page is also served at /s/<link> (a view link) and /auth/refused (a
// refused sign-in); the editor reads its location to act on both. Scripts are
// loaded by absolute path so the page works at any path.
const started = performance.now();
const params = new URLSearchParams(location.search);
const boot = document.getElementById("boot");

try {
  const { default: init, WebHandle } = await import("./pkg/diagrove_app.js");
  await init();
  const loaded = performance.now();
  const handle = new WebHandle();
  await handle.start(document.getElementById("diagrove"), params.get("renderer") ?? undefined);
  boot.remove();
  // The editor's shortcuts that the browser would otherwise act on itself
  // (bookmark, find next, history, view source). The editor still receives them.
  window.addEventListener(
    "keydown",
    (event) => {
      if (!(event.ctrlKey || event.metaKey) || event.altKey) return;
      const key = event.key.toLowerCase();
      const plain = ["d", "g", "y", "a", "j", "s"];
      const shifted = ["u", "b", "f", "g", "h", "i", "e", "p", "k", "a"];
      if ((event.shiftKey ? shifted : plain).includes(key)) event.preventDefault();
    },
    true,
  );
  // For automated checks of the page; the interface does not use it.
  window.diagrove = handle;
  window.diagroveBoot = { moduleMs: loaded - started, startMs: performance.now() - started };
  requestAnimationFrame(() => {
    window.diagroveBoot.firstFrameMs = performance.now() - started;
  });
  const file = params.get("file");
  if (file) handle.command(`open-url ${file}`);
} catch (error) {
  console.error(error);
  boot.textContent =
    "The editor could not start. It needs a browser with WebGPU or WebGL2. " + String(error);
}
