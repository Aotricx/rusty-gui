# Scene3d measurements

The generated plate uses 40 by 40 openings, eight face IDs per wall, six outer faces, 211,212 triangles and 70,412 explicit segments. There are no imported models. The smaller interactive example uses the same generator with more samples per opening.

## Browser

Headless Chromium on the same busy Apple silicon computer, 800 × 560 logical window at 2×, with WebGL 2 using ANGLE over Metal. Timings are milliseconds. Each entry is the median across three runs of the indicated statistic. Each run used 24 horizontal turns and 80 pointer queries. These are observations on a shared machine, not frame budgets.

| Drawing path | First picture | Turn median / p95 | CPU submission median / p95 | Pick median / p95 | Memory measured |
| --- | ---: | ---: | ---: | ---: | --- |
| Scene3d WebGL 2 | 1,022 | 40.5 / 144.8 | 1.7 / 11.8 | 0.2 / 0.6 | 92 MiB Wasm memory |
| Scene3d software in Wasm | 551 | 129.1 / 174.5 | 120.6 / 173.6 | 0.2 / 0.3 | 99.1 MiB Wasm memory |
| Existing Three.js view | 200 | 68.0 / 146.2 | 0.3 / 1.1 | 26.2 / 56.4 | 19.3 MiB input arrays |

The first picture is elapsed time through three animation callbacks after drawing starts, a proxy for presentation. The module was already compiled. Scene3d includes mount, geometry generation, spatial indexing, controls and initial drawing. The reference starts with the same geometry already converted to its typed arrays and uses the existing view and candidate functions with no application features. It excludes UI and mesh generation. The first-picture samples ranged from 643 to 2,353 ms for WebGL, 312 to 1,528 ms for software and 133 to 313 ms for the reference. The turn column includes waiting for the next animation callback. The CPU column stops on submission. Neither measures physical display latency. The pointer paths include different application work and use the same region of the plate.

Memory figures describe different allocations and must not be compared as totals. Wasm memory is the allocated linear memory after the run. The reference uses a flat vertex stream with sequential indices for comparison. Its input count excludes renderer and JS overhead. Scene3d's WebGL geometry, masks and indices account for another 26.9 MiB of buffer payload by byte count. Neither figure includes attachments, driver memory or a browser process high-water mark. Browser WebGL via ANGLE is separate from a native Metal backend.

## Native software

The optimized test profile on a Linux build machine drew an 800 × 560 logical window at 2×. The first image including generation and indexing took 183 ms. Over 30 turns, median and p95 were 72.0 and 76.3 ms. Over 300 queries the corresponding times were 0.296 and 0.412 ms. Peak process resident memory was 98.4 MiB. Repeat with `./scripts/dev.sh test --example scene3d -- --ignored --nocapture`. The benchmark checks the plate counts and reports timing without a machine-dependent pass threshold.

## Recovery

Build `scene3d_web` as a release example for `wasm32-unknown-unknown`. Run `node tests/browser-scene3d.mjs <module> chromium` and repeat with `webkit` using the optional browser test driver. The journey checks camera motion, an anchored field, grouped selection, the object list over the model, synthetic two-finger input, context loss and restoration, and editing after recovery. Across the complete 2× picture, the mean absolute difference between WebGL and the fallback after loss was 0.161 levels per 8-bit channel in Chromium and 0.160 in WebKit. This compares one pose with its overlays. It cannot establish accuracy at every zoom or replace a physical touch test.
