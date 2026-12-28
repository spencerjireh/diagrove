# Reference export with Excalidraw

Writes the judge's own scenes (`scenes/*.json`, written by hand) as Excalidraw itself
writes them, with the published `@excalidraw/excalidraw` package (MIT) running in a
headless Chromium: for each scene its JSON form (`serializeAsJSON`), an SVG
(`exportToSvg`) and a PNG (`exportToBlob`), both with the scene embedded. The files
go to `corpus/judge/excalidraw/reference` and are kept there, so the judge does not
need Node or a browser.

```
npm install
node export.mjs --chromium <path to a Chromium or Chrome binary>
```

Without `--chromium`, the browser that `npx playwright install chromium` installs is
used. Nothing here is part of the product or of its build; `node_modules` is not kept.
