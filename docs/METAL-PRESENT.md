# Measuring Metal presentation

Run the release probe in a visible window. The second command enters full screen on a 1920 × 1080 point display. Check the physical size in the frame lines, since AppKit may constrain a window to the available space.

```sh
RUSTY_GUI_FRAME_STATS=1 ./scripts/dev.sh preview frame_probe 1515 876
RUSTY_GUI_FRAME_STATS=1 ./scripts/dev.sh preview frame_probe 1920 1080 --fullscreen
```

The probe warms up for one second, then drives hover, a button transition, text input and scrolling in a populated editor. The editor keeps scrolling measurable even if all gallery sections fit. Each scenario requests 100 frames. The tables include only submitted Metal frames (100 per phase except 92 for animation). Eight animation samples were unchanged in both runs. The four final unchanged frames also skipped submission. Setup, warmup and the separate readback checks are excluded.

`scene_pace` shows one moving scene and nothing else, at a rate below that of the display. Its `fps` should be the number asked for, with `interval p95` close to `p50`:

```sh
RUSTY_GUI_FRAME_STATS=1 ./scripts/dev.sh preview scene_pace 30 6
```

## What the counters measure

- `total_us` measures CPU wall time from the start of rendering through submission. `present_us` excludes recording and CPU rasterization. It includes layer bookkeeping and telemetry overhead.
- `acquire_us` measures obtaining a drawable. The baseline calls `nextDrawable` on the main thread. On macOS 14 and later the display link supplies a ready update and the renderer retrieves its drawable after encoding the retained target. Earlier systems request a drawable on a dispatch queue. So does macOS in a virtual machine, whose window server is not woken by frames of a `CAMetalDisplayLink`.
- `encode_us` covers preparation, uploads, render commands and blits. `wait_us` covers explicit GPU waits and baseline completion bookkeeping. `schedule_us` measures `presentDrawable:` and `commit_us` measures command buffer commit.
- `blit_px` counts pixels copied to the drawable. The median scroll copy fell from 5,308,560 and 8,294,400 pixels respectively to 83,520 at both sizes. A new surface, an unexpected IOSurface seed, or a change in backing geometry requires a full copy. A reused surface needs the union of damage since its previous presentation.

## Release measurements

The baseline used `086d865` with phase timers and the same probe. Both runs used macOS on Apple silicon, the dark desktop gallery and 2× backing. The display ran at 60 Hz. These measurements exclude time awaiting a display callback, GPU execution after submission and scanout. They measure the CPU budget only. Sustained 120 Hz delivery needs a 120 Hz display.

Each entry is **median / p95 / maximum in microseconds**, rounded to whole microseconds. The p95 uses nearest rank. Individual phase percentiles need not sum to the corresponding frame percentile.

### 1515 × 876 (3030 × 1752 pixels)

| Scenario | Build | Total | Present | Acquire | Encode | Wait | Schedule | Commit |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| Scroll | Before | 5009/14004/29996 | 4858/13631/29846 | 4385/13334/29519 | 183/233/248 | 34/45/3410 | 3/5/5 | 8/11/23 |
| Scroll | After | 1101/1513/1571 | 687/938/991 | 2/3/3 | 486/707/738 | 0/0/0 | 10/15/35 | 20/31/261 |
| Hover | Before | 3384/10578/21468 | 3207/10451/21339 | 2765/9025/20997 | 175/225/376 | 32/61/2459 | 3/5/6 | 7/13/23 |
| Hover | After | 827/1159/1211 | 495/701/814 | 1/3/3 | 351/523/613 | 0/0/0 | 7/13/17 | 14/21/55 |
| Typing | Before | 553/6175/28059 | 328/5980/27888 | 32/5701/27643 | 186/257/486 | 34/43/2682 | 3/5/9 | 9/21/27 |
| Typing | After | 1098/1566/1652 | 604/888/972 | 2/3/3 | 429/641/764 | 0/0/0 | 8/14/19 | 18/26/45 |
| Animation | Before | 833/18766/30020 | 704/18629/29895 | 250/18349/29656 | 163/437/545 | 36/3828/15439 | 3/5/5 | 7/13/30 |
| Animation | After | 686/1288/1441 | 414/794/912 | 1/2/3 | 315/574/741 | 0/0/0 | 6/12/16 | 10/22/30 |

### 1920 × 1080 full screen (3840 × 2160 pixels)

| Scenario | Build | Total | Present | Acquire | Encode | Wait | Schedule | Commit |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| Scroll | Before | 4174/14633/17362 | 4041/14477/17193 | 3803/14142/16857 | 198/242/413 | 30/44/53 | 4/5/11 | 10/24/45 |
| Scroll | After | 996/1317/1456 | 607/815/895 | 1/3/17 | 472/613/691 | 0/0/0 | 7/13/27 | 16/27/84 |
| Hover | Before | 5008/14103/18227 | 4880/13994/18097 | 4632/13776/17837 | 154/179/337 | 29/40/504 | 3/4/4 | 6/7/8 |
| Hover | After | 1151/1452/1814 | 677/930/1267 | 2/3/19 | 490/625/932 | 0/0/0 | 9/15/28 | 17/37/100 |
| Typing | Before | 4498/17110/23383 | 4324/16937/23214 | 4098/16665/22968 | 159/185/245 | 25/36/47 | 2/3/4 | 7/10/13 |
| Typing | After | 1241/1580/2331 | 658/862/1003 | 2/3/3 | 503/633/802 | 0/0/0 | 8/12/13 | 17/25/33 |
| Animation | Before | 399/446/553 | 270/306/360 | 22/30/33 | 155/172/210 | 34/44/53 | 3/3/4 | 7/10/12 |
| Animation | After | 1175/1462/2512 | 703/922/1125 | 2/3/20 | 506/666/716 | 0/0/0 | 10/15/25 | 16/25/38 |

## Memory of a window

`footprint PID` names what a window holds. Three parts matter on macOS:

- The system sets memory aside for the kinds of GPU work a program does, on one large Mac 170 MB for render passes and 129 MB for blits, whatever the size of the window. It takes it back after about a second without work of that kind. So the renderer uses render passes only, and a window that has nothing to show must not draw.
- The layer keeps up to five drawables of the window's size, whatever `maximumDrawableCount` says. After ten seconds without a frame the renderer marks all but the shown one as empty and drops its own render target. `vmmap` lists them with `PURGE=E`.
- A view that implements `drawRect:` gets a picture from AppKit, which nobody sees behind the Metal layer. The view answers `wantsUpdateLayer` with yes while Metal shows it, so AppKit makes none.
