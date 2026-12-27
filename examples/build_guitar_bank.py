"""Build the raw electric guitar bank from the FreePats direct recording documented in assets/libraries.

The recordings have no amplifier. FretForge adds one during playback. Presets 0 and 1 are two takes of
open notes. Presets 2 and 3 are the punchy palm mute and 4 and 5 the heavy one, on the same samples.
"""
import argparse
import array
import math
import mmap
import re
from pathlib import Path
from build_recorded_bank import Bank
from build_soundfont import name

SECONDS = 8
TAKES = 2
SOFT_BELOW = 92


def timecents(seconds):
    return round(1200 * math.log2(seconds)) & 65535


def cents(hertz):
    return round(1200 * math.log2(hertz / 8.176))


def muted(decay, start, end, fall, resonance):
    """The filter opens for the pick, then closes while the note dies away over its full length."""
    return [
        (8, cents(end)), (9, resonance), (11, cents(start) - cents(end)),
        (26, timecents(0.001)), (28, timecents(fall)), (29, 1000), (30, timecents(fall)),
        (34, timecents(0.001)), (36, timecents(decay)), (37, 1440), (38, timecents(0.09)),
    ]


STYLES = [
    ("Open", [(38, timecents(0.2))]),
    ("Chug", muted(0.60, 2700, 240, 0.14, 35)),
    ("Heavy", muted(1.05, 3500, 380, 0.24, 30)),
]


def recordings(source):
    """Map each (root, soft) pair to its first takes."""
    found = {}
    for row in source.tables[b"shdr"][:-1]:
        label = row[0].rstrip(b"\0").decode("ascii")
        take = int(re.search(r"_(\d\d)$", label).group(1))
        if take <= TAKES:
            found.setdefault((row[6], "_soft_" in label), {})[take] = row
    return found


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("source", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    out = Bank(None)
    t = out.tables
    with args.source.open("rb") as file, mmap.mmap(file.fileno(), 0, access=mmap.ACCESS_READ) as data:
        source = Bank(data)
        found = recordings(source)
        samples = {}
        for (root, soft), takes in sorted(found.items()):
            for take, row in sorted(takes.items()):
                _, start, end, _, _, rate, _, correction, _, _ = row
                pcm = source.read_sample(start, min(end, start + SECONDS * rate), 1)
                fade = min(len(pcm), rate // 4)
                for i in range(fade):
                    at = len(pcm) - fade + i
                    pcm[at] = int(pcm[at] * (fade - 1 - i) / fade)
                offset = len(out.wave) // 2
                out.wave.extend(pcm.tobytes())
                out.wave.extend(bytes(92))
                samples[root, soft, take] = len(t[b"shdr"])
                label = f"Direct {root} {'soft' if soft else 'hard'} {take}"
                t[b"shdr"].append((name(label), offset, offset + len(pcm), offset + 8,
                                   offset + len(pcm) - 8, rate, root, correction, 0, 1))
    roots = sorted({root for root, _ in found})
    for style, (label, shape) in enumerate(STYLES):
        for take in range(1, TAKES + 1):
            t[b"phdr"].append((name(f"{label} {take}"), 2 * style + take - 1, 0, len(t[b"pbag"]), 0, 0, 0))
            t[b"pbag"].append((len(t[b"pgen"]), len(t[b"pmod"])))
            t[b"pgen"].append((41, len(t[b"inst"])))
            t[b"inst"].append((name(f"{label} {take}"), len(t[b"ibag"])))
            t[b"ibag"].append((len(t[b"igen"]), len(t[b"imod"])))
            t[b"igen"].extend(shape)
            for i, root in enumerate(roots):
                low = (roots[i - 1] + root) // 2 + 1 if i else 0
                high = (roots[i + 1] + root) // 2 if i + 1 < len(roots) else 127
                layers = [soft for soft in (True, False) if (root, soft, take) in samples]
                for soft in layers:
                    quiet = 0 if soft or len(layers) == 1 else SOFT_BELOW
                    loud = SOFT_BELOW - 1 if soft and len(layers) == 2 else 127
                    t[b"ibag"].append((len(t[b"igen"]), len(t[b"imod"])))
                    t[b"igen"].extend([(43, low | high << 8), (44, quiet | loud << 8),
                                       (53, samples[root, soft, take])])
    out.write(args.output, "FretForge Raw Guitar 1.0", "FreePats FSBS Electric Guitar Direct, CC0")


if __name__ == "__main__":
    main()
