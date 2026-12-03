# Notice

The test bed in `src/` is a port of the `examples/` app from
[simularium/simularium-viewer](https://github.com/simularium/simularium-viewer),
copied once from upstream commit `137591a` (v3.10.5). It does not track
upstream.

Copyright 2022 Allen Institute for Cell Science. Licensed under the Apache
License, Version 2.0; see [LICENSE](./LICENSE).

## Changes from upstream

- Imports the viewer from the workspace package `@simularium-rs/viewer`
  instead of `@aics/simularium-viewer`; built by this repo's Vite config
  (upstream's webpack / babel configs were dropped).
- Type fixes so the app passes `tsc` (upstream did not type-check it): a
  `ViewerProps` interface, `React.JSX`, nullable refs, and the frame slider's
  missing `handleScrubFrame` handler / `totalSteps` state in `Viewer.tsx`.
- `simulators/BindingSimulator2D.ts`: private `move` renamed to `moveBy`
  (newer `detect-collisions` gives `Circle` its own `move`).
- The local-backend switch is the `SIMULARIUM_LOCAL_BACKEND` environment
  variable (was `npm_config_localserver`).
