# Notice

`@simularium-rs/viewer` is a fork of
[simularium/simularium-viewer](https://github.com/simularium/simularium-viewer)
(`@aics/simularium-viewer`), copied once from upstream commit `137591a`
(v3.10.5). It does not track upstream.

Copyright 2022 Allen Institute for Cell Science. Licensed under the Apache
License, Version 2.0; see [LICENSE](./LICENSE).

## Changes from upstream

- `src/` (including `src/test/`) is upstream's `src/`, consumed directly as
  TypeScript source by Vite; upstream's babel / webpack / postcss / husky /
  lint-staged tooling was dropped. `./style/style.css` now maps to
  `src/viewport/index.css` (plain CSS, no postcss step needed).
- React 19, TypeScript 7 and vitest 5 type fixes: nullable `RefObject` in
  `viewport/index.tsx`, a typed-array cast in
  `visGeometry/rendering/CompositePass.ts`, helper types in
  `test/BinaryFile.test.ts`.
- `visGeometry/PDBModel.ts`: the worker URL names `KMeansWorker.ts` explicitly
  so Vite can bundle it.
- `uuid` is declared as a dependency (upstream imported it undeclared).
- Removed `src/visGeometry/workers/tsconfig.json` (the package tsconfig covers
  the workers).
