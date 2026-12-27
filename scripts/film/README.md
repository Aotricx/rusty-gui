# Films about our repositories

[The new widgets, 31 seconds](../../docs/assets/demos/friends.mp4) · [Launch, 20 seconds](../../docs/assets/demos/launch.mp4) · [Sound Studio, 10 seconds](../../docs/assets/demos/studio.mp4) · [Agents](../../docs/assets/demos/agents.mp4)

There are three ways to make one. All of them write files and nothing else: no upload, no account, no paid service, no licensed sound.

| You want | Use | Written in |
| --- | --- | --- |
| A film with Rusty GUI widgets as actors | [An episode](#an-episode-with-live-widgets) | Rust, `examples/film/episodes/` |
| A film about any other app, from recordings | [A plan for `takes`](#a-film-about-another-app) | JSON |
| A square clip at 20 frames a second, as the first three films | [The older kit](#the-older-kit) | JSON and Python |

You need Rust and FFmpeg with libx264. The older kit needs Python too.

## Make every cut

```sh
./scripts/film/film.sh friends
./scripts/film/film.sh friends-teaser
LOOKS="x wide" ./scripts/film/film.sh takes .private/film/out -- --plan scripts/film/takes.example.json
```

This writes to `.private/film/out`: one film for each place, a cover picture beside it and the captions as `.srt`. Then it prints the size, length and loudness of each.

| Name | Picture | For |
| --- | --- | --- |
| `-x.mp4` | 1080×1350, 60 fps | X |
| `-linkedin.mp4` | 1080×1350, 30 fps, blur made for 30 | LinkedIn |
| `-square.mp4` | 1080×1080, 60 fps | anywhere |
| `-wide.mp4` | 1920×1080, 60 fps | websites, a README, YouTube |
| `-tall.mp4` | 1080×1920, 60 fps, only with `LOOKS="tall"` | stories and shorts |

Every shape is laid out by itself. Nothing is cropped from another one.

While you work, look at pictures and not at films. They take seconds:

```sh
film=target/release/examples/film    # cargo build --release --example film
$film friends --look 4x5 --size 0.4 --strip 0.5 --out .private/film/strip.png
$film friends --look 1x1 --still 9.9,17.9 --out .private/film/still.png
$film friends --out .private/film/sound.wav
$film friends-loop --look 16x9 --size 0.5 --fps 25 --out .private/film/loop.webp
```

The last one is the silent loop in the README. As WebP it is 2 MB. The same loop as a GIF was 13 MB.

`--from` and `--to` take seconds, `--rough` is quick and grainy, `--threads` leaves room for others on the machine. A minute of film needs a few minutes on a large machine and much longer on a laptop.

## What makes a film good

Taken from watching fifteen product films frame by frame (Linear, Vercel, Raycast, Arc, Figma, Framer, Cursor, ElevenLabs, Teenage Engineering, Apple, Screen Studio) and from judging our own. Numbers without a source are what we counted or what worked for us.

**Story**

1. One hero and one idea. Say it in a sentence before drawing anything. "The orb introduces its friends" was a film. "Twenty new widgets" was a catalog.
2. The first frame is the cover on X and LinkedIn. It shows the hero at full life, and something to read. No fade in, no logo.
3. The product does something within the first second, and the best three things come first.
4. One thing causes the next. The last digit opens the board, the dropped card sends the messages. A row of cards with names below drags after three.
5. 25 to 31 seconds for a feed, 10 to 15 for a teaser. The films we studied ran 21 to 86 seconds. LinkedIn repeats a film under 30 seconds [until 30 have passed](https://www.linkedin.com/help/lms/answer/a424737).
6. The name and link stand for 2 to 3 seconds at the end, and the last frame leads into the first.

**Text**

1. It must work without sound. Type in the picture carries the story.
2. Two to five words at a time. At most 17 characters a second, and at least 0.6 seconds standing still for a name, 1 second for a sentence.
3. Look at it 360 pixels wide. Text that must be read is at least 1/25 of the width of the picture high. Put widgets in a larger type scale instead of zooming into small ones.

**Movement**

1. Things arrive fast and settle softly. A widget's own answer takes under 0.3 seconds ([why](https://emilkowal.ski/ui/great-animations)), a camera move 0.5 to 0.9.
2. Neighbors start 0.07 to 0.2 seconds apart.
3. The camera is never quite still, and never moves while somebody reads.
4. Motion blur is half a frame long (a 180° shutter). It is averaged from real moments, so fast things smear and resting things are sharp. If a name smears, let it land earlier.
5. Never enlarge pixels. The engine draws widgets at the size of the shot. For recordings `takes` warns.
6. Cut or land on the beat. 120 beats a minute gives 0.5 seconds a beat, which makes sums easy.

**Light and color**

1. A color has a meaning. Red means recording or a fault, so use it for nothing else.
2. Each chapter gets a theme, and the change starts at something that was pressed.
3. Light comes from things in the picture and falls on their neighbors. That is what makes a card stand in a room instead of on a background.

**Sound**

1. Own notes only. −14 LUFS, peak below −1 dBFS.
2. Let it breathe. Our first films had a loudness range below 2 LU and tired the ear; the new one has 4 to 5.
3. A phone has no bass. Compare the loudness above 300 Hz too.
4. Every sound belongs to something that is seen.

**Honesty**

1. Real widgets and real apps doing what they do. No mock-ups.
2. Made-up data only, and no number that looks like a measurement unless you measured it.
3. Say only what a reader can check in the repository.

### What was weak in our first three films

Watch for these. Every shot had the same shape: a colored title in the middle, a floating card, a wave behind it. A pointer explained what the picture should have shown. Text in the widgets was too small for a phone. The cards were lit by nothing. There was no motion blur, at 20 frames a second. There was only a square cut, and the sound was equally loud from start to end.

## Judge a cut

Do three rounds at least. Write one line for each fault, then fix all of them, then look again.

- [ ] First frame alone: would you stop? Does it say what this is about?
- [ ] A strip with a picture every 0.5 seconds: is every picture different, and does each have one place to look?
- [ ] The frames right before and after each change: is anything cut off, empty, doubled, or named before it is there?
- [ ] Full size: edges, shadows, text over text, a finger on a label, contrast of every name.
- [ ] 360 pixels wide, at arm's length: can you read what matters?
- [ ] Without sound: can you tell the story to somebody?
- [ ] Only the sound: does it have a beginning, a middle and an end? Is a click missing?
- [ ] Every shape and every frame rate, not just the one you worked on.
- [ ] The end into the beginning.
- [ ] Beside the last film: is it better, and where is it worse?
- [ ] After a hard re-encode, see below.
- [ ] Private names, paths, accounts, real data: none, in any frame.

## The feeds

Checked in December 2026. Look again before a release, they change.

| | X | LinkedIn |
| --- | --- | --- |
| Length | from 0.5 s; 140 s without Premium, as others report | 3 s to 15 min |
| File | 512 MB, H.264 High with AAC-LC | 75 KB to 5 GB |
| Shape | 1:3 to 3:1 | 1:2.4 to 2.4:1; [4:5 is advised for ads](https://www.linkedin.com/help/lms/answer/a424737) |
| Frames a second | up to 60 | 10 to 60 |
| Bit rate | 5 Mbit/s and more advised | 192 kbit/s to 30 Mbit/s |
| Captions | `.srt`, up to 1 MB | `.srt` |
| Source | [X documentation](https://docs.x.com/x-api/media/quickstart/best-practices) | [LinkedIn help](https://www.linkedin.com/help/linkedin/answer/a548372) |

Both start films without sound, and both encode them again. We do not know their exact settings, so this is a stand-in: the 4:5 cut of the new film, encoded again and compared with the original.

| Like | Similarity (SSIM) | What was lost |
| --- | --- | --- |
| 1080 wide, 30 fps, 4.5 Mbit/s | 0.980 | nothing you see |
| 720 wide, 60 fps, 2 Mbit/s | 0.990 | nothing you see |
| 480 wide, 30 fps, 0.8 Mbit/s | 0.968 | small text in the picture of all widgets |
| 320 wide, 30 fps, 0.35 Mbit/s | 0.956 | the same; names and numbers stay readable |

Dark gradients did not break into bands, because the engine adds a little noise to them.

Before you post: check the account, the cover, the captions and the text. Post by hand, then play it once on a phone.

## An episode with live widgets

`examples/film/` is an ordinary example, so nothing is added to `Cargo.toml`. It draws the crate's own widgets, live, at the size each shot needs.

| Part | What it does |
| --- | --- |
| `kit/actor.rs` | A widget on a card: moves it on, presses it, types into it, draws it |
| `kit/card.rs` | A glance card and a fingertip as things in the room |
| `kit/stage.rs` | Room, light that spreads, rims, bloom, shadows, depth of field, blur |
| `kit/lens.rs` | Camera and perspective |
| `kit/lettering.rs` | Words in the scene, one by one |
| `kit/motion.rs` | Springs and curves |
| `kit/sound.rs` | Voices, drums, strings and bells, an exact loudness meter and a limiter |
| `make.rs` | Frames on every processor, sound, captions, film files |
| `episodes/friends/` | The film about the new widgets: `plan.rs` when, `cast.rs` who, `score.rs` sound, `mod.rs` where |
| `episodes/live/` | All 42 glance cards at once, on the beat of the drum card; `scenes.rs` holds one scene after the other |

To start one, copy `episodes/friends/plan.rs` and write down the times first. Picture and sound read the same numbers, so they cannot drift apart. An episode is one line in `episodes/mod.rs`. A shorter cut is a list of parts of the long one (`cuts`), as for `friends-teaser`.

The short side of the picture is always 1000 units, and 0, 0 is its middle. `Format` says whether the frame is tall or wide, so that a chapter can stand in rows or side by side.

Widgets hear the film: `Ears::part("voice")` is a `media::Spectrum` of the voice alone, `"all"` of everything. That is what moves the orb, the waveform and the gauge.

Everything must follow from time and nothing else, because every processor plays the film by itself and paints its own share. Do not read a clock or take a random number without a fixed seed. Actors take 60 steps a second at any frame rate, so 30 pictures a second show the same film as 60.

## A film about another app

`takes` makes a film from recordings of any app: Symbiotes, Symbiosis, the Symbiotes Extension or yours. A plan in JSON says what is shown. [`takes.example.json`](takes.example.json) is a complete one.

**1. Write the story.** One sentence, then five to eight shots. Which one shows the thing nobody else has? It goes first.

**2. Record the real app with made-up data.** Give it its own new profile and home folder, so that no name, account, chat or path of yours can be in the picture. Never record your screen. Save numbered PNG pictures in one folder for each take.

| App | How to record it |
| --- | --- |
| Uses Rusty GUI (such as Symbiotes) | A test that drives the real view in `HeadlessHost` and writes a picture for each step, as [`tests/record_demos_a.rs`](../../tests/record_demos_a.rs) does. Same input, same pictures, no window |
| A web page or browser extension | A browser without a window and with a new profile. Set the device scale factor to 2 or 3 and take a picture for each step of the page's time |
| Drives other programs (such as Symbiosis) | A virtual display with nothing on it but a sample app, and pictures taken from that display |

Record at 60 frames a second if the app moves, and at least at twice the size it is shown. Record at a large text size.

**3. Write the plan.** Paths are relative to the plan. Places are pixels of the recording.

| Field | Meaning |
| --- | --- |
| `accent`, `second` | The two colors of the room, such as `"#2bb3a8"` |
| `light` | `true` for a light room |
| `bpm` | Beats a minute, 120 if left out. Music is written to fit the shots |
| `shots` | The shots in order, each with the fields below |
| `beats` | How long it is |
| `say` | Two to five words |
| `take`, `fps` | Folder of pictures, and how many were taken a second |
| `from`, `speed` | Second of the recording where it starts, and how fast it runs |
| `camera` | Rows of [second of the shot, middle x, middle y, width that is seen]. The camera flies between them |
| `clicks` | Rows of [second of the shot, x, y] that get a ring and a sound |
| `title`, `text`, `link` | The card at the end, in a shot without `take` |

Two shots in a row with the same `take` stay in one window, and the camera flies on. A different `take` pushes the old window out.

**4. Make strips, judge, repeat.** If the program says that a shot is enlarged, record larger or let the camera see more. Then run `film.sh` as above.

A film that has to do more than show recordings, such as cards that fly out of the app, is an [episode](#an-episode-with-live-widgets). Keep episodes about other repositories in those repositories if they are private, and only the kit here.

## The older kit

The three square films are plans for this one. The recorder drives real example widgets with scripted events and fixture data. Python adds the camera moves, typography, click rings, background and score. FFmpeg makes a square 1080p file at 20 fps.

### Start a square clip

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

### Plan one interaction at a time

1. Lead with the result. Show a recognizable action in the first second and give the pointer room to move.
2. Pick one short story. For example, scroll a virtual list, filter a preset, then enable looping. Keep the surrounding UI visible long enough to establish location, then zoom to the control.
3. Cut on the beat. Leave the changed state visible for at least half a second. Use the final two seconds for the repository link.
4. Review at phone size with sound muted. Check that captions clear controls and that the pointer lands on its target. Then listen for clipping, check cuts and replay the seam. The renderer verifies frame count, size, codecs, stereo audio and duration before replacing an export.
5. Write one concrete hook, one detail a developer can verify, and the repo URL. Check the account, text, file and cover frame in the composer. Publish manually and verify playback on the resulting post. The scripts have no publishing or scheduling step.

### Edit the shot list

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
