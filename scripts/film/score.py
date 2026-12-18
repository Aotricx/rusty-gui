"""Synthesize the score on a 120 BPM grid. All cues are in beats."""

import wave

import numpy as np

RATE = 48000


def write(path, shots, transpose=0):
    beats = sum(s["beats"] for s in shots)
    mix = np.zeros((int(beats * RATE / 2), 2))
    rng = np.random.default_rng(12)

    def play(beat, length, sound, pan=0):
        t = np.arange(int(RATE * length)) / RATE
        # Wrap tails so reverb and delay carry across the loop seam.
        index = (round(beat * RATE / 2) + np.arange(len(t))) % len(mix)
        envelope = np.minimum(t * 700, 1) * np.minimum((length - t) * 50, 1)
        mix[index] += (sound(t) * envelope)[:, None] * np.sqrt([1 - pan, 1 + pan])

    def note(beat, midi, gain, pan=0, bass=False):
        w = 2 * np.pi * 440 * 2 ** ((midi + transpose - 69) / 12)

        def voice(t):
            if bass:
                return (
                    gain
                    * np.exp(-6 * t)
                    * np.tanh(1.6 * np.sin(w * t) + 0.4 * np.sin(2 * w * t))
                )
            phase = w * t + 0.65 * np.sin(2 * w * t) * np.exp(-24 * t)
            return (
                gain
                * (
                    np.sin(phase)
                    + 0.22 * np.sin(w * t * 1.003)
                    + 0.14 * np.sin(phase * 3)
                )
                * np.exp(-5 * t)
            )

        play(beat, 0.42 if bass else 1.1, voice, pan)

    chords = [
        (38, 57, 60, 64, 65),
        (34, 53, 57, 60, 64),
        (41, 57, 60, 64, 67),
        (36, 55, 58, 62, 64),
    ]
    for b in range(0, beats, 4):
        root, *keys = chords[(b // 4) % len(chords)]
        for i, k in enumerate(keys):
            note(b + i * 0.045, k, 0.082, i * 0.38 - 0.57)
        for i, step in enumerate([0, 0.75, 1.5, 2.5, 3.25, 3.75]):
            if b + step >= beats - 3:
                break
            key = keys[[1, 3, 2, 0, 1, 2][i]] + 12
            note(b + step, key, 0.085, (-1) ** i * 0.43)
            note(b + step + 0.75, key, 0.026, (-1) ** (i + 1) * 0.65)
        for step in [0, 1.5, 2.25, 3.5]:
            if b + step < beats - 3:
                note(b + step, root, 0.26, bass=True)
    for beat in range(beats):
        if beat >= beats - 3:
            break
        if beat % 4 in (0, 2) or beat % 8 == 7:
            play(
                beat,
                0.38,
                lambda t: (
                    0.58
                    * np.sin(2 * np.pi * (51 * t + 2.3 * (1 - np.exp(-65 * t))))
                    * np.exp(-12 * t)
                ),
            )
        if beat % 2:
            play(
                beat,
                0.16,
                lambda t: (
                    (0.09 * rng.normal(size=t.size) + 0.11 * np.sin(1180 * t))
                    * np.exp(-24 * t)
                ),
            )
        for dt in [0.5, 0.78] if beat % 4 == 3 else [0.5]:
            play(
                beat + dt,
                0.082,
                lambda t: (
                    0.042 * np.diff(rng.normal(size=t.size + 1)) * np.exp(-48 * t)
                ),
                0.25,
            )
    beat = 0
    for shot in shots:
        play(
            beat - 0.54,
            0.44,
            lambda t: 0.034 * rng.normal(size=t.size) * np.exp(-120 * (t - 0.26) ** 2),
        )
        play(
            beat,
            0.17,
            lambda t: (
                0.095 * np.sin(2 * np.pi * (850 * t - 1700 * t * t)) * np.exp(-35 * t)
            ),
        )
        if shot.get("side"):
            i = int(beat * RATE / 2)
            j = int((beat + shot["beats"]) * RATE / 2)
            mix[i:j] *= np.clip(np.linspace(1.45, 0.18, j - i), 0, 1)[:, None]
        beat += shot["beats"]
    data = np.tanh(1.65 * mix)
    with wave.open(str(path), "wb") as out:
        out.setparams((2, 2, RATE, 0, "NONE", "NONE"))
        out.writeframes((data * (28672 / np.abs(data).max())).astype("<i2").tobytes())
