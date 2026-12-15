"""Build FretForge's original compact GM-compatible SF2 bank (Python 3, stdlib only)."""
import math
import random
import struct
import sys
from pathlib import Path

RATE = 22050
PERIOD = 100
SHAPES = {
    "piano": [1, .31, .24, .12, .10, .04],
    "nylon": [1, .27, .12, .06, .025],
    "steel": [1, .44, .29, .19, .08, .10, .055],
    "clean": [1, .57, .17, .19, .07, .048],
    "drive": [1, .53, .37, .29, .18, .12, .09, .06],
    "distorted": [1, .55, .46, .35, .26, .20, .15, .11, .08, .06],
    "finger": [1, .37, .19, .055],
    "picked": [1, .51, .32, .18, .095],
    "organ": [1, .40, .02, .36, .23, .02],
    "strings": [1, .50, .33, .23, .16, .13, .099, .070],
    "wind": [1, .06, .29, .02, .08],
    "bright": [1, .43, .26, .17, .10, .07],
}
SAMPLE_CLASSES = list(SHAPES) + ["kick", "snare", "hat", "tom", "cymbal"]
DRUMS = {"kick": 36, "snare": 38, "hat": 42, "tom": 45, "cymbal": 49}


def pack(fmt, *values):
    return struct.pack("<" + fmt, *values)


def chunk(tag, data):
    return tag + pack("I", len(data)) + data + b"\0" * (len(data) % 2)


def listing(tag, chunks):
    return chunk(b"LIST", tag + b"".join(chunks))


def text(s):
    data = s.encode("ascii") + b"\0"
    return data + b"\0" * (len(data) % 2)


def name(s):
    return s.encode("ascii")[:20].ljust(20, b"\0")


def samples(kind):
    if kind in SHAPES:
        weights = SHAPES[kind]
        return [sum(a * math.sin(math.tau * n * (i % PERIOD) / PERIOD)
                    for n, a in enumerate(weights, 1)) / sum(weights)
                for i in range(PERIOD * 4)]
    rng = random.Random(36 + DRUMS[kind])
    values = []
    phase = 0
    last = 0
    for i in range(RATE // 2):
        t = i / RATE
        noise = rng.uniform(-1.0, 1.0)
        diff = noise - last
        last = noise
        phase += math.tau * {"kick": 47 + 80 * math.exp(-65*t),
                             "snare": 172, "hat": 4150, "tom": 101 + 105 * math.exp(-24*t),
                             "cymbal": 3220}[kind] / RATE
        tone = math.sin(phase)
        value = {
            "kick": tone * math.exp(-18*t),
            "snare": (noise * .53 + tone * .28) * math.exp(-24*t),
            "hat": diff * .34 * math.exp(-57*t),
            "tom": (tone * .72 + noise * .12) * math.exp(-17*t),
            "cymbal": (diff * .30 + tone * .13) * math.exp(-10*t),
        }[kind]
        values.append(value * min(1, i / 12))
    return values


def family(program):
    featured = {24:"nylon",25:"steel",26:"clean",27:"clean",28:"clean",29:"drive",
                30:"distorted",31:"clean",32:"finger",33:"finger",34:"picked",35:"finger"}
    if program in featured:
        return featured[program]
    return ["piano", "bright", "organ", "steel", "picked", "strings", "strings",
            "bright", "wind", "wind", "bright", "organ", "bright", "piano", "nylon", "bright"][program // 8]


def soundfont():
    info = listing(b"INFO", [chunk(b"ifil", pack("HH", 2, 1)), chunk(b"isng", text("EMU8000")),
                           chunk(b"INAM", text("FretForge Compact GM 1.0")),
                           chunk(b"IENG", text("FretForge contributors")),
                           chunk(b"ICOP", text("CC0-1.0; original synthesized PCM samples"))])
    pcm, headers = [], []
    for kind in SAMPLE_CLASSES:
        data = samples(kind)
        start, end = len(pcm), len(pcm) + len(data)
        pcm.extend(round(max(-1, min(1, v)) * 26000) for v in data)
        pcm.extend([0] * 46)
        loop_start, loop_end = (start + PERIOD, end - PERIOD) if kind in SHAPES else (start + 8, end - 8)
        headers.append(pack("20sIIIIIBbHH", name(kind), start, end, loop_start, loop_end,
                            RATE, 57 if kind in SHAPES else DRUMS[kind], -4 if kind in SHAPES else 0, 0, 1))
    headers.append(pack("20sIIIIIBbHH", name("EOS"), 0, 0, 0, 0, 0, 0, 0, 0, 0))
    sdta = listing(b"sdta", [chunk(b"smpl", pack("h"*len(pcm), *pcm))])
    ibag, igen, inst = [], [], []
    for kind in list(SHAPES) + ["drums"]:
        inst.append(pack("20sH", name(kind), len(ibag)))
        if kind == "drums":
            for key in range(0, 128):
                drum = ("kick" if key in (35, 36) else "snare" if key in (37, 38, 39, 40)
                        else "hat" if key in (42, 44, 46) else "cymbal" if key in (49, 51, 52, 53, 55, 57, 59)
                        else "tom")
                ibag.append(pack("HH", len(igen), 0))
                igen.extend([pack("HBB", 43, key, key), pack("Hh", 54, 0),
                             pack("Hh", 33, -10500),
                             pack("Hh", 58, key), pack("HH", 53, SAMPLE_CLASSES.index(drum))])
        else:
            ibag.append(pack("HH", len(igen), 0))
            decay, sustain, release = (80, 360, -2000) if kind in ("piano","nylon","steel","clean","finger","picked") else (160, 95, -1800)
            igen.extend([pack("Hh", 33, -8500), pack("Hh", 36, decay), pack("Hh", 37, sustain),
                         pack("Hh", 38, release), pack("Hh", 54, 1),
                         pack("HH", 53, SAMPLE_CLASSES.index(kind))])
    inst.append(pack("20sH", name("EOI"), len(ibag)))
    ibag.append(pack("HH", len(igen), 0))
    igen.append(pack("HH", 0, 0))

    phdr, pbag, pgen = [], [], []
    for bank, program in [(0, i) for i in range(128)] + [(128, 0)]:
        kind = "drums" if bank == 128 else family(program)
        phdr.append(pack("20sHHHIII", name(f"{kind} {program}"), program, bank, len(pbag), 0, 0, 0))
        pbag.append(pack("HH", len(pgen), 0))
        pgen.append(pack("HH", 41, (list(SHAPES) + ["drums"]).index(kind)))
    phdr.append(pack("20sHHHIII", name("EOP"), 0, 0, len(pbag), 0, 0, 0))
    pbag.append(pack("HH", len(pgen), 0))
    pgen.append(pack("HH", 0, 0))
    pdta = listing(b"pdta", [chunk(tag, b"".join(data)) for tag, data in [
        (b"phdr", phdr), (b"pbag", pbag), (b"pmod", [bytes(10)]), (b"pgen", pgen),
        (b"inst", inst), (b"ibag", ibag), (b"imod", [bytes(10)]), (b"igen", igen), (b"shdr", headers)]])
    return chunk(b"RIFF", b"sfbk" + info + sdta + pdta)


if __name__ == "__main__":
    output = Path(sys.argv[1] if len(sys.argv) > 1 else "assets/fretforge-compact-gm.sf2")
    output.write_bytes(soundfont())

