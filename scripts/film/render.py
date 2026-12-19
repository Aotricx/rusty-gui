"""Build a looping 1080-square product film from real 2× headless captures."""

import argparse
import json
import math
import subprocess
import tempfile
from functools import lru_cache
from itertools import pairwise
from pathlib import Path

import numpy as np
import score
from PIL import Image, ImageChops, ImageDraw, ImageFilter, ImageFont

ROOT = Path(__file__).resolve().parents[2]
TAKES = ROOT / ".private/evidence/film-frames"
DEMOS = ROOT / "docs/assets/demos"
SIZE = 1080
FPS = 20
BEAT = FPS // 2
WHITE = "#f5fbff"
MINT = "#57efd4"
SKY = "#becfdd"
RESAMPLE = Image.Resampling.LANCZOS


@lru_cache(maxsize=48)
def font(size, style):
    mac = Path("/System/Library/Fonts")
    if (mac / "HelveticaNeue.ttc").exists():
        if style == "mono":
            return ImageFont.truetype(str(mac / "Menlo.ttc"), size)
        return ImageFont.truetype(
            str(mac / "HelveticaNeue.ttc"), size, index=int(style == "bold")
        )
    return ImageFont.truetype(
        {
            "mono": "DejaVuSansMono.ttf",
            "bold": "DejaVuSans-Bold.ttf",
            "regular": "DejaVuSans.ttf",
        }[style],
        size,
    )


def text(im, label, x, y, size, color=WHITE, style="bold", width=960):
    face = font(size, style)
    if face.getlength(label) > width:
        face = font(int(size * width / face.getlength(label)), style)
    draw = ImageDraw.Draw(im)
    draw.text((round(x), round(y)), label, font=face, anchor="mm", fill=color)


def ease(x):
    x = min(1, max(0, x))
    return x * x * (3 - 2 * x)


def tween(keys, frame, smooth=True):
    for a, b in pairwise(keys):
        if frame <= b[0]:
            t = (frame - a[0]) / (b[0] - a[0])
            t = ease(t) if smooth else max(t, 0)
            return [u + (v - u) * t for u, v in zip(a[1:], b[1:])]
    return keys[-1][1:]


def take(shot, f, n):
    keys = shot["take"]
    if isinstance(keys[0], int):
        keys = [[0, keys[0]], [n - 1, keys[1]]]
    return round(tween(keys, f, False)[0])


def source(shot, f, n):
    name = shot["source"]
    frame = take(shot, f, n)
    path = TAKES / name / f"frame_{frame:04d}.png"
    with Image.open(path) as raw:
        im = raw.convert("RGB")
    for start, x, y in shot.get("clicks", []):
        elapsed = frame - start
        if 0 <= elapsed < 10:
            radius = 18 + elapsed * 6
            ink = ImageDraw.Draw(im, "RGBA")
            ink.ellipse(
                (2 * x - radius, 2 * y - radius, 2 * x + radius, 2 * y + radius),
                outline=(240, 255, 255, round(230 * (1 - elapsed / 10))),
                width=4,
            )
    return im


def panel(canvas, src, crop, pose):
    x, y, w, angle = pose
    box = tuple(i * 2 for i in crop)
    if not (0 <= box[0] < box[2] <= src.width and 0 <= box[1] < box[3] <= src.height):
        raise ValueError(f"Crop {crop} outside {src.size} capture")
    w = round(w)
    h = round(w * (box[3] - box[1]) / (box[2] - box[0]))
    tile = src.resize((w, h), RESAMPLE, box=box)
    r = min(38, h // 5, w // 5)
    mask = Image.new("L", (w * 2, h * 2))
    ImageDraw.Draw(mask).rounded_rectangle(
        (0, 0, w * 2 - 1, h * 2 - 1), radius=2 * r, fill=255, outline=190, width=3
    )
    tile.putalpha(mask.resize((w, h), RESAMPLE))
    ImageDraw.Draw(tile).rounded_rectangle(
        (0, 0, w - 1, h - 1), radius=r, outline="#60666f", width=1
    )
    if abs(angle) > 0.05:
        tile = tile.rotate(angle, resample=Image.Resampling.BICUBIC, expand=True)
    p = (round(x - tile.width / 2), round(y - tile.height / 2))
    shade = Image.new("L", (270, 270))
    shade.paste(
        tile.getchannel("A").resize((tile.width // 4, tile.height // 4)),
        (p[0] // 4, p[1] // 4 + 7),
    )
    shade = shade.filter(ImageFilter.GaussianBlur(7)).point(lambda v: v * 0.66)
    canvas.paste((0, 0, 4), (0, 0, SIZE, SIZE), shade.resize(canvas.size))
    canvas.paste(tile, p, tile)


# Moving ribbons are drawn parametrically, so a new edit can loop at any length.
Y, X = np.mgrid[-1:1:270j, -1:1:270j].astype("f")
grain = Image.fromarray(
    np.random.default_rng(11).integers(0, 6, (SIZE, SIZE), dtype=np.uint8)
)
u = np.linspace(0, 1, 301)
ramp = np.array(
    [[46, 239, 198], [44, 166, 244], [119, 100, 251], [245, 112, 183], [255, 143, 54]]
)


def backdrop(i, total, amp=1):
    t = math.tau * i / total
    p = t * 3
    a = np.exp(-2.5 * ((X + 0.85 * np.cos(t)) ** 2 + (Y - 0.75 * np.sin(t)) ** 2))
    b = np.exp(-2.2 * ((X - 0.76 * np.cos(t)) ** 2 + (Y + 0.6 * np.sin(t)) ** 2))
    rgb = [6 + a * 2 + b * 33, 10 + a * 42 + b * 8, 18 + a * 46 + b * 55]
    base = Image.fromarray(np.stack(rgb, axis=-1).astype("uint8")).resize((SIZE, SIZE))
    wave = Image.new("RGB", (SIZE * 2, SIZE * 2))
    d = ImageDraw.Draw(wave)
    for j in range(65):
        s = j / 64
        k = min(3, int(4 * s))
        col = ramp[k] + (ramp[k + 1] - ramp[k]) * (s * 4 - k)
        z = 2 * math.pi * (u * 0.79 + s * 0.38) + p
        x = u * 1150 - 35 + 32 * np.sin(z + 0.8)
        y = (
            686
            + 167 * np.sin(z)
            + 115 * np.cos(8 * u - p + 3 * s)
            + 220 * (s - 0.5)
            + 52 * np.sin(2 * p)
        )
        lum = (0.14 + 0.47 * (0.5 + 0.5 * math.sin(s * 16 + p)) ** 3) * amp
        d.line(
            list(zip(x * 2, y * 2)),
            fill=tuple(np.minimum(255, col * lum).astype(int)),
            width=3,
        )
    wave = wave.resize(base.size, RESAMPLE)
    fade = np.minimum(1, np.maximum(0.08, (np.arange(SIZE) - 298) / 225))
    wave = ImageChops.multiply(
        wave,
        Image.fromarray((255 * fade).astype("uint8")[:, None])
        .resize(base.size)
        .convert("RGB"),
    )
    halo = wave.resize((180, 180)).filter(ImageFilter.GaussianBlur(6)).resize(base.size)
    base = ImageChops.add(base, ImageChops.add(wave, ImageChops.add(halo, halo)))
    return ImageChops.add(base, grain.convert("RGB"), offset=-2)


def brand(im, x, y, w):
    # Window emblem from docs/assets/banner.svg
    d = ImageDraw.Draw(im)

    def box(a, b, c, h, r, color):
        d.rounded_rectangle(
            (x + a * w, y + b * w, x + c * w, y + h * w), radius=w * r, fill=color
        )

    box(0, 0, 1, 1, 0.18, MINT)
    box(0.17, 0.17, 0.47, 0.42, 0.058, "#0b1824")
    box(0.55, 0.17, 0.83, 0.42, 0.058, "#1c756e")
    box(0.17, 0.5, 0.83, 0.83, 0.069, "#0b2633")
    box(0.27, 0.61, 0.38, 0.72, 0.055, MINT)
    box(0.46, 0.63, 0.72, 0.70, 0.035, MINT)


def hero(im, job, s, f, n, phase):
    src = source(s, f, n)
    # Fan the cards out from a single stack on the downbeat.
    for j, (x, y, w, r) in enumerate(
        [(245, 711, 399, 10), (835, 711, 399, -10), (540, 652, 476, 0)]
    ):
        e = 0.50 + 0.50 * ease((f - j * 1.4) / 12)
        lift = math.sin(phase + 2 * j) * 14
        panel(
            im,
            src,
            s["cards"][j],
            (
                540 + (x - 540) * e,
                670 + (y + lift - 670) * e,
                w * (0.84 + 0.16 * e),
                r * e,
            ),
        )
    text(im, job["title"], 540, 212, round(174 + 10 * ease(f / 14)))
    text(im, job["subtitle"], 540, 368, 54, SKY, "regular")
    text(im, s["caption"], 540, 969 - 24 * ease(f / 12), 43, MINT, "mono")


def draw(job, i):
    total = sum(s["beats"] * BEAT for s in job["shots"])
    f = i
    for s in job["shots"]:
        n = s["beats"] * BEAT
        if f < n:
            break
        f -= n
    kind = s.get("kind", "demo")
    im = backdrop(i, total, 1.25 if kind != "demo" else 0.67)
    enter = ease(f / 7)
    if kind == "hero":
        hero(im, job, s, f, n, math.tau * i / total * 9)
    elif kind == "close":
        brand(im, 480, 199 - 36 * enter, 120)
        text(im, job["title"], 540, 419, round(144 + 22 * enter))
        text(im, job["subtitle"], 540, 579, 50, WHITE, "regular")
        y = 882 - 30 * enter
        ImageDraw.Draw(im).rounded_rectangle(
            (126, y - 55, 954, y + 55), 55, fill="#0b1724", outline="#346163", width=2
        )
        text(im, job["url"], 540, y, 45, MINT, "mono", 770)
        if job["shots"][0].get("kind") != "close" and f >= n - 7:
            im = Image.blend(im, draw(job, 0), ease((f - n + 7) / 6))
    elif kind == "number":
        # Concentric strokes converge into a single glyph.
        for j in range(9, 0, -1):
            size = round(
                530 + j * (16 + 38 * (1 - enter) + 4 * math.sin(0.3 * f + 0.25 * j))
            )
            text(
                im,
                s["number"],
                540,
                385,
                size,
                ("#11536a", "#153246", "#0d1a29")[j % 3],
            )
        text(im, s["number"], 540, 385, 530, MINT)
        text(im, s["caption"], 540, 852, 89)
    else:
        src = source(s, f, n)
        for layer in s["layers"]:
            panel(im, src, layer["crop"], tween(layer["camera"], f))
        brand(im, 62, 56, 44)
        text(im, job["title"], 204, 75, 36)
        color = s["color"]
        for start, tint in s.get("accents", []):
            if take(s, f, n) >= start:
                color = tint
        if s.get("side"):
            text(im, s["caption"], 307, 465, 145, width=516)
            text(im, s["label"], 307, 591, 39, color, "mono", 510)
        else:
            # Reveal words on staggered frames without shifting the baseline.
            caption = s["caption"]
            face = font(84, "bold")
            if face.getlength(caption) > 960:
                face = font(int(84 * 960 / face.getlength(caption)), "bold")
            x = (SIZE - face.getlength(caption)) / 2
            for j, word in enumerate(caption.split()):
                rise = ease((f - j) / 5)
                w = face.getlength(word)
                text(im, word, x + w / 2, 159 + 29 * (1 - rise), face.size, color)
                x += w + face.getlength(" ")
            text(im, s["label"], 540, 238 + 21 * (1 - enter), 33, SKY, "mono")
        # Progress in the top margin, outside the captured interface.
        d = ImageDraw.Draw(im)
        for j in range(24):
            h = 8 + 18 * (0.5 + 0.5 * math.sin(i * 0.54 + j * 0.77))
            x = 758 + j * 11
            d.rounded_rectangle(
                (x, 78 - h / 2, x + 5, 78 + h / 2),
                3,
                fill=color if j * total < 24 * i else "#586375",
            )
    return im


def capture(job):
    import os

    env = dict(os.environ, RUSTY_GUI_LOCAL="1", RUSTY_GUI_FILM="1")
    names = sorted(
        {s["source"].replace("-", "_") for s in job["shots"] if "source" in s}
    )
    if not names:
        return
    subprocess.run(
        [
            "./scripts/dev.sh",
            "test",
            "--release",
            "--test",
            "record_demos_a",
            "--",
            "--ignored",
            "--exact",
            "--nocapture",
            *names,
        ],
        cwd=ROOT,
        env=env,
        check=True,
    )
    for name in names:
        if not (TAKES / name.replace("_", "-") / "frame_0000.png").is_file():
            raise ValueError(f"Missing take for {name}")


def render(job, target, preview):
    shots = job["shots"]
    frames = sum(s["beats"] * BEAT for s in shots)
    if preview:
        cols = 4
        samples = [i for i in range(0, frames, BEAT)]
        sheet = Image.new(
            "RGB", (cols * 320, ((len(samples) + cols - 1) // cols) * 320)
        )
        for j, i in enumerate(samples):
            sheet.paste(
                draw(job, i).resize((320, 320), RESAMPLE),
                (j % cols * 320, j // cols * 320),
            )
        sheet.save(target, quality=95)
        return
    with tempfile.TemporaryDirectory(dir=target.parent) as folder:
        audio = Path(folder) / "score.wav"
        video = Path(folder) / "cut.mp4"
        score.write(audio, shots, job.get("transpose", 0))
        cmd = [
            "ffmpeg",
            "-loglevel",
            "error",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgb24",
            "-s",
            "1080x1080",
            "-r",
            str(FPS),
            "-i",
            "-",
            "-i",
            str(audio),
            "-vf",
            "scale=out_color_matrix=bt709,format=yuv420p",
            "-colorspace",
            "bt709",
            "-color_primaries",
            "bt709",
            "-color_trc",
            "bt709",
            "-c:v",
            "libx264",
            "-threads",
            "6",
            "-crf",
            "16",
            "-preset",
            "medium",
            "-g",
            "40",
            "-c:a",
            "aac",
            "-b:a",
            "192k",
            "-movflags",
            "+faststart",
            str(video),
        ]
        with subprocess.Popen(cmd, stdin=subprocess.PIPE) as proc:
            for i in range(frames):
                proc.stdin.write(draw(job, i).tobytes())
            proc.stdin.close()
            if proc.wait():
                raise RuntimeError("Encoding failed")
        probe = json.loads(
            subprocess.check_output(
                [
                    "ffprobe",
                    "-v",
                    "error",
                    "-count_frames",
                    "-show_streams",
                    "-of",
                    "json",
                    video,
                ]
            )
        )
        v, a = probe["streams"]
        if (
            v["codec_name"],
            v["pix_fmt"],
            v["width"],
            v["height"],
            v["r_frame_rate"],
            int(v["nb_read_frames"]),
            a["codec_name"],
            a["channels"],
        ) != ("h264", "yuv420p", SIZE, SIZE, "20/1", frames, "aac", 2):
            raise ValueError(probe)
        if abs(float(a["duration"]) - frames / FPS) > 0.05:
            raise ValueError("Audio/video duration mismatch")
        video.replace(target)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("plan", type=Path)
    parser.add_argument("--capture", action="store_true")
    parser.add_argument("--preview", action="store_true")
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    plan = json.loads(args.plan.read_text())
    if args.capture:
        capture(plan)
    default = (
        ROOT / ".private/evidence" / (args.plan.stem + ".jpg")
        if args.preview
        else DEMOS / (args.plan.stem + ".mp4")
    )
    output = args.output or default
    output.parent.mkdir(parents=True, exist_ok=True)
    render(plan, output, args.preview)
    print(output)
