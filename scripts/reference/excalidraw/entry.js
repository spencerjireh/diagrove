// Runs in the browser page: the published package's own export functions.
import { exportToBlob, exportToSvg, restoreElements, serializeAsJSON } from "@excalidraw/excalidraw";

window.exportScene = async (scene) => {
  const elements = restoreElements(scene.elements, null);
  const appState = { ...(scene.appState || {}), exportEmbedScene: true, exportBackground: true };
  const files = scene.files || {};
  const json = serializeAsJSON(elements, appState, files, "local");
  const svg = await exportToSvg({ elements, appState, files });
  const blob = await exportToBlob({ elements, appState, files, mimeType: "image/png" });
  const bytes = new Uint8Array(await blob.arrayBuffer());
  let png = "";
  for (const b of bytes) {
    png += String.fromCharCode(b);
  }
  return { json, svg: svg.outerHTML, png: btoa(png) };
};
