# Sketch files draw.io does not render the same way twice

`comic=1` and `sketch=1;sketchStyle=comic` use draw.io's older hand-jiggle canvas,
which offsets every line with an unseeded `Math.random()`. Two renders of the same
file differ, so these three files cannot be compared strictly: each reference is one
sample of what draw.io draws. They show what the comic style looks like (wavy
straight segments, curves left alone, plain solid fills, clean arrowheads) and can be
compared by eye or with the tolerant diff.

`.no-viewer-parity` keeps them out of the judge tier's numbers. To measure them on
their own:

```bash
cargo run --release -p diagrove-cli -- parity corpus/judge/sketch/unstable --out parity-out/judge-sketch-unstable
```

With `jiggle=0` the comic canvas has nothing to vary and renders the same every time;
that file (`comic-jiggle-zero`) is in the folder above.
