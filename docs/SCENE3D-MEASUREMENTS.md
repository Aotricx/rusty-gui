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

Build `scene3d_web` as a release example for `wasm32-unknown-unknown`. Run `node tests/browser-scene3d.mjs <module> chromium` and repeat with `webkit` using the optional browser test driver. The journey checks camera motion, an anchored field, grouped selection, the object list over the model, synthetic two-finger input, context loss and restoration, and editing after recovery. Across the complete 2× picture, the mean absolute difference between WebGL and the fallback after loss was 0.110 levels per 8-bit channel in Chromium and 0.118 in WebKit. This compares one pose with its overlays. It cannot establish accuracy at every zoom or replace a physical touch test.

## Startup follow-up

On a second visit to the same machine the original first-picture median was 456 ms (379–645), compared with 1,022 ms in the earlier session. The machine load and shader startup vary considerably. The measurements below are a fresh before/after comparison of the same plate in headless Chromium. Each value is a median of three runs. Temporary timing imports marked generation, validation, object indexing, tree construction, placing the model and building the controls. The browser timed the host calls, including packing from the first upload request through the final chunk. CPU times exclude asynchronous GPU execution.

| Stage | Original | Revised |
| --- | ---: | ---: |
| Plate generation | 11.9 ms | See below |
| Validation and normals | 6.9 ms | See below |
| Object IDs and preparation for indexing | 31.3 ms | 6.7 ms |
| Spatial index | 137.7 ms | 25.4 ms |
| Install and build controls | 7.0 ms | See below |
| WebGL setup and grid | 47.5 ms | 18.1 ms |
| Pack and upload | 56.9 ms | 16.3 ms |
| First picture, including three animation callbacks | 456 ms | 148 ms |
| Wasm linear memory after first draw | 92 MiB | 44 MiB |

The revised trace grouped startup, generation and validation (11 ms), and placement, controls and initial layout (13.6 ms). The first picture ranged from 125 to 199 ms. Median turn time was 33.4 ms, p95 133.5 ms and median picking 0.2 ms. The stage medians need not add up to total latency. These desktop timings are insufficient to predict phone performance.

The hierarchy now sorts compact Morton keys, with full precision bounds and intersections. Example arrays reserve their final sizes. Uploads reuse a 336 KiB block. Instanced edge quads replace four copies of every segment and six indices. Geometry and masks now take about 19.5 MiB of WebGL buffers for this plate, separate from Wasm and framebuffer memory.

## Native Mac follow-up

Same Apple silicon computer and 800 × 560 logical viewport at 2×. The test draws the generated plate, including geometry creation, indexing and the first completed command buffer. Each turn waits for the device. The numbers exclude presentation to a window. Run `./scripts/dev.sh test --example scene3d native_plate -- --ignored --nocapture` on a Mac with a Metal device. The test fails if the viewport fell back to software.

| Path | First picture | Turn median / p95 | Pick median / p95 | Peak resident memory |
| --- | ---: | ---: | ---: | ---: |
| Metal | 186 ms | 2.99 / 30.28 ms | 0.240 / 0.378 ms | 90.1 MiB |
| CPU headless | 473 ms | 241.59 / 422.29 ms | 0.237 / 0.349 ms | 97.8 MiB |

The Metal row reports medians of three timed processes. First pictures varied from 80 to 314 ms. The CPU row is a single run under load and includes the headless host and its frame copy. Resident memory comes from the test process, including subsequent comparisons. The system also reported a median peak memory footprint of 345 MiB for Metal. The two memory measures have different accounting and neither isolates GPU allocations. Browser timings above include animation callbacks and were collected in separate sessions.

On a smaller plate the mean absolute differences from software per 8-bit channel were 0.048 for opaque drawing with hidden edges, 0.007 for a hatched section and 0.018 for a translucent removal with a section.

## Desktop OpenGL

On a Linux hardware driver with a surfaceless EGL context, one run of the same large plate at 2× took 208 ms through the initial transfer. Median and p95 turns took 44.46 and 45.04 ms, including the RGBA transfer to the CPU compositor. Median and p95 queries took 0.186 and 0.281 ms. The smaller plate differed from software by 0.050, 0.008 and 0.141 levels per 8-bit channel in the opaque, cut and removal cases. A separate four-mode regression also checks selection on an added volume. Windows uses WGL and still needs a run on actual Windows hardware.
