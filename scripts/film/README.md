# Weekly rusty-gui films

[Watch the launch on X](https://x.com/Aotricx/status/2133998837014405353) · [20-second launch edit](../../docs/assets/demos/launch.mp4) · [10-second Sound Studio edit](../../docs/assets/demos/studio.mp4)

The two JSON files are editable cuts. The recorder drives real example widgets with scripted events and fixture data. Python adds the camera moves, typography, click rings, background and original score. FFmpeg makes a square 1080p H.264/AAC file at 20 fps. The closing shot returns to frame zero for players set to repeat.

## Start a new episode

Use macOS with the Rust toolchain, Python 3.12 or later, FFmpeg with libx264 and ffprobe. The first run installs Pillow and NumPy into an isolated environment under `.private/`. No Cargo dependencies or service accounts are needed. Allow about 10 GB for the launch captures or 2 GB for the studio cut.

From the repository root, copy a plan and give it a unique name. Edit the new JSON before recording.

```sh
cp scripts/film/studio.json scripts/film/week-03.json
./scripts/film/run.sh week-03 --capture --preview
open .private/evidence/week-03.jpg
```

The preview samples each beat. Adjust the plan and rerun with just `--preview` to reuse the same footage. Add `--capture` when changing examples or refreshing their code. Captures use the project's local release test driver. Avoid simultaneous captures of the same source. After approval, render the full cut.

```sh
./scripts/film/run.sh week-03
open docs/assets/demos/week-03.mp4
```

A successful render replaces the same-named MP4. Use `--output .private/alternate.mp4` for a variant. To rebuild the launch in one pass use `./scripts/film/run.sh launch --capture`. Only the raw takes under `.private/evidence/film-frames/` are needed for re-edits. They can be discarded after export and regenerated.

## Plan one interaction at a time

1. Lead with the result. Show a recognizable action in the first second and give the pointer room to move.
2. Pick one short story. For example, scroll a virtual list, filter a preset, then enable looping. Keep the surrounding UI visible long enough to establish location, then zoom to the control.
3. Cut on the beat. Leave the changed state visible for at least half a second. Use the final two seconds for the repository link.
4. Review at phone size with sound muted. Check that captions clear controls and that the pointer lands on its target. Then listen for clipping, check cuts and replay the seam. The renderer verifies frame count, size, codecs, stereo audio and duration before replacing an export.
5. Write one concrete hook, one detail a developer can verify, and the repo URL. Check the account, text, file and cover frame in the composer. Publish manually and verify playback on the resulting post. The scripts have no publishing or scheduling step.

## Edit the shot list

Start with `studio.json` for a short feature, or `launch.json` for a montage. Sources from [the recorder](../../tests/record_demos_a.rs) include `animations`, `dashboard`, `gallery-themes`, `gallery-controls`, `gallery-overlays`, `composable-workspace`, `desktop-features` and `hello`. Check the recorder log for frame numbers and inspect the matching `frame_0000.png` sequence. A new example needs a named recording test with interaction assertions.

| Field | Meaning |
| --- | --- |
| `beats` | Positive integer. Each beat lasts 10 frames or 0.5 seconds at 120 BPM. |
| `take` | Inclusive source frame pair or ordered pairs of [shot frame, source frame] starting at zero. Adjacent shot frames with a jump in source time skip a pause. |
| `layers` | One or more crops of the same frame, painted in order. |
| `crop` | [left, top, right, bottom] in logical example coordinates. Divide physical PNG measurements by two. |
| `camera` | Ordered [shot frame, center x, center y, width, degrees] keys in a 1080-square composition. Start at frame zero. The renderer eases between poses and preserves aspect ratio. Reserve the top 290 pixels for the header. |
| `caption`, `label`, `color` | Short action, widget names and title color. `accents` can switch the title color on specific source frames. |
| `clicks` | Optional [source frame, logical x, logical y] rings. Match the recorded cursor. |
| `side` | Places text at left and dips the mix for the gain slider shot. |
| `kind` | Omit for a normal shot. Use `hero` with three card crops, `number` for a single large statistic or `close` for the final link. |
| `transpose` | Optional top-level pitch shift in semitones. For a different groove, change the chord sequence and percussion in `score.py`. |

Ideas for later episodes include keyboard and pointer navigation in the gallery, a dialog that opens and dismisses, and dragging a project into a new position. Verify each claim against the example and keep sample data distinct from performance measurements.
