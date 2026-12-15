"""Build the recorded GM bank from the pinned upstream SF2 files documented in assets/libraries."""
import argparse
import array
import mmap
import struct
from pathlib import Path
from build_soundfont import chunk, listing, name, pack, text

FORMATS = {
    b"phdr": "20sHHHIII", b"pbag": "HH", b"pgen": "HH", b"pmod": "HHhHH",
    b"inst": "20sH", b"ibag": "HH", b"igen": "HH", b"imod": "HHhHH",
    b"shdr": "20sIIIIIBbHH",
}
ORDER = (b"phdr", b"pbag", b"pmod", b"pgen", b"inst", b"ibag", b"imod", b"igen", b"shdr")


def chunks(source, start, end):
    while start < end:
        tag, size = struct.unpack_from("<4sI", source, start)
        end_chunk = start + 8 + size
        if end_chunk > end:
            raise ValueError("Invalid upstream chunk length")
        yield tag, start + 8, size
        start = end_chunk + size % 2


class Bank:
    def __init__(self, source):
        self.wave = bytearray()
        self.tables = {tag: [] for tag in ORDER}
        if source is None:
            return
        self.source = source
        for tag, offset, size in chunks(source, 12, len(source)):
            if tag != b"LIST":
                continue
            for child, start, length in chunks(source, offset + 4, offset + size):
                if child == b"smpl":
                    self.pcm = start
                elif child in FORMATS:
                    self.tables[child] = list(struct.iter_unpack("<" + FORMATS[child], source[start:start + length]))

    def read_sample(self, start, end, factor):
        data = array.array("h")
        data.frombytes(self.source[self.pcm + 2 * start:self.pcm + 2 * end])
        if factor == 1:
            return data
        return array.array("h", (sum(points) // factor for points in zip(*(data[i::factor] for i in range(factor)))))

    def append(self, bank, factor, replace=None, key_floor=None):
        if replace is not None:
            presets = [replace]
        else:
            presets = None
        offsets = {tag: len(self.tables[tag]) for tag in ORDER}
        for tag in ORDER:
            if tag == b"shdr":
                continue
            for row in bank.tables[tag][:-1]:
                row = list(row)
                if tag == b"phdr":
                    if presets is None and (row[2] == 0 and row[1] in OVERRIDES):
                        continue
                    if presets is not None:
                        row[1], row[2] = presets[0], 0
                    row[3] += offsets[b"pbag"]
                    # Skipping headers alone would extend the preceding preset into the skipped bags.
                    # Prune preset bags and their generators separately before this append.
                elif tag == b"inst":
                    row[1] += offsets[b"ibag"]
                elif tag == b"pbag":
                    row[0] += offsets[b"pgen"]
                    row[1] += offsets[b"pmod"]
                elif tag == b"ibag":
                    row[0] += offsets[b"igen"]
                    row[1] += offsets[b"imod"]
                elif tag in (b"pgen", b"igen"):
                    op = row[0]
                    if op == 41:
                        row[1] += offsets[b"inst"]
                    elif op == 53:
                        row[1] += offsets[b"shdr"]
                    elif op in (0, 1, 2, 3, 4, 12, 45, 50):
                        signed = struct.unpack("<h", pack("H", row[1]))[0]
                        row[1] = (round(signed / factor)) & 65535
                    elif op == 43 and key_floor is not None:
                        low, high = row[1] & 255, row[1] >> 8
                        if low == key_floor[0]:
                            row[1] = key_floor[1] | (high << 8)
                self.tables[tag].append(tuple(row))
        for row in bank.tables[b"shdr"][:-1]:
            tag, start, end, loop_start, loop_end, rate, root, correction, link, kind = row
            data = bank.read_sample(start, end, factor)
            offset = len(self.wave) // 2
            self.wave.extend(data.tobytes())
            self.wave.extend(bytes(92))
            self.tables[b"shdr"].append((tag, offset, offset + len(data),
                offset + max(0, (loop_start - start) // factor),
                offset + max(0, (loop_end - start) // factor), round(rate / factor),
                root, correction, link + offsets[b"shdr"] if kind in (2, 4, 8) else 0, kind))

    def remove_replaced(self):
        old = self.tables
        phdr, pbag, pgen, pmod = [], [], [], []
        for header, next_header in zip(old[b"phdr"], old[b"phdr"][1:]):
            if header[2] == 0 and header[1] in OVERRIDES:
                continue
            phdr.append((*header[:3], len(pbag), *header[4:]))
            for index in range(header[3], next_header[3]):
                bag, nxt = old[b"pbag"][index:index + 2]
                pbag.append((len(pgen), len(pmod)))
                pgen.extend(old[b"pgen"][bag[0]:nxt[0]])
                pmod.extend(old[b"pmod"][bag[1]:nxt[1]])
        phdr.append((name("EOP"), 0, 0, len(pbag), 0, 0, 0))
        pbag.append((len(pgen), len(pmod)))
        old.update({b"phdr": phdr, b"pbag": pbag, b"pgen": pgen + [(0, 0)],
                    b"pmod": pmod + [(0, 0, 0, 0, 0)]})

    def distortion(self, source):
        headers = source.tables[b"shdr"][:-1]
        variants = {
            (row[6], b"_soft_" in row[0]): row
            for row in reversed(headers) if b"_01_L" in row[0]
        }
        for program, label in [(29, "FSBS Overdrive"), (30, "FSBS Distortion")]:
            roots = sorted(root for root, soft in variants if soft == (program == 29))
            t = self.tables
            t[b"phdr"].append((name(label), program, 0, len(t[b"pbag"]), 0, 0, 0))
            t[b"pbag"].append((len(t[b"pgen"]), len(t[b"pmod"])))
            t[b"pgen"].append((41, len(t[b"inst"])))
            t[b"inst"].append((name(label), len(t[b"ibag"])))
            for i, root in enumerate(roots):
                low = (roots[i-1] + root) // 2 + 1 if i else 28
                high = (roots[i+1] + root) // 2 if i + 1 < len(roots) else 96
                _, start, end, _, _, rate, _, correction, _, _ = variants[root, program == 29]
                data = source.read_sample(start, min(end, start + rate * 7), 2)
                # Taper the end of long clips cut from the original recordings.
                if end - start > rate * 7:
                    fade = min(len(data), rate // 16)
                    for j in range(fade):
                        data[len(data)-fade+j] = int(data[len(data)-fade+j] * (fade-1-j) / fade)
                offset = len(self.wave) // 2
                self.wave.extend(data.tobytes())
                self.wave.extend(bytes(92))
                t[b"ibag"].append((len(t[b"igen"]), len(t[b"imod"])))
                t[b"igen"].extend([(43, low | high << 8), (33, -11500 & 65535), (38, -2500 & 65535),
                                   (48, 25 if program == 29 else 10), (53, len(t[b"shdr"]))])
                t[b"shdr"].append((name(f"FSBS {program} {root}"), offset, offset+len(data),
                    offset+8, offset+len(data)-8, rate//2, root, correction, 0, 1))

    def muted_clean(self, clean_program=27):
        t = self.tables
        header = next(row for row in t[b"phdr"] if row[1:3] == (clean_program, 0))
        first_gen = t[b"pbag"][header[3]][0]
        instrument = next(value for op, value in t[b"pgen"][first_gen:] if op == 41)
        _, bag = t[b"inst"][instrument]
        end_bag = t[b"inst"][instrument+1][1] if instrument+1 < len(t[b"inst"]) else len(t[b"ibag"])
        t[b"phdr"].append((name("FSBS Muted Clean"), 28, 0, len(t[b"pbag"]), 0, 0, 0))
        t[b"pbag"].append((len(t[b"pgen"]), len(t[b"pmod"])))
        t[b"pgen"].append((41, len(t[b"inst"])))
        t[b"inst"].append((name("FSBS Muted Clean"), len(t[b"ibag"])))
        for index in range(bag, end_bag):
            start = t[b"ibag"][index][0]
            end = t[b"ibag"][index+1][0]
            source = [(op, value) for op, value in t[b"igen"][start:end] if op not in (8, 36, 37, 38)]
            if source and source[-1][0] == 53:
                source[-1:-1] = [(8, 8700), (36, -1200 & 65535), (37, 720), (38, -3400 & 65535)]
            t[b"ibag"].append((len(t[b"igen"]), len(t[b"imod"])))
            t[b"igen"].extend(source)

    def write(self, output):
        t = self.tables
        t[b"phdr"].append((name("EOP"), 0, 0, len(t[b"pbag"]), 0, 0, 0))
        t[b"inst"].append((name("EOI"), len(t[b"ibag"])))
        t[b"pbag"].append((len(t[b"pgen"]), len(t[b"pmod"])))
        t[b"ibag"].append((len(t[b"igen"]), len(t[b"imod"])))
        for key in (b"pgen", b"igen"):
            t[key].append((0, 0))
        for key in (b"pmod", b"imod"):
            t[key].append((0, 0, 0, 0, 0))
        t[b"shdr"].append((name("EOS"), 0, 0, 0, 0, 0, 0, 0, 0, 0))
        def even(s):
            data = text(s)
            return data + bytes(len(data) % 2)
        info = listing(b"INFO", [chunk(b"ifil", pack("HH",2,1)), chunk(b"isng", even("EMU8000")),
            chunk(b"INAM", even("FretForge Recorded GM 1.0")),
            chunk(b"ICOP", even("FluidR3 MIT and FreePats CC0; see accompanying notices"))])
        pdta = listing(b"pdta", [chunk(tag, b"".join(pack(FORMATS[tag], *row) for row in t[tag])) for tag in ORDER])
        with output.open("wb") as file:
            file.write(b"RIFF" + pack("I", 4 + len(info) + 20 + len(self.wave) + len(pdta)) + b"sfbk")
            file.write(info)
            file.write(b"LIST" + pack("I", 12 + len(self.wave)) + b"sdta" + b"smpl" + pack("I", len(self.wave)))
            file.write(self.wave)
            file.write(pdta)


OVERRIDES = {24, 27, 28, 29, 30, 33, 34}


def use(path, action):
    with path.open("rb") as file, mmap.mmap(file.fileno(), 0, access=mmap.ACCESS_READ) as source:
        bank = Bank(source)
        action(bank)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("sources", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    out = Bank(None)
    def fluid(bank):
        bank.remove_replaced()
        out.append(bank, 3)
    use(args.sources / "FluidR3_GM.sf2", fluid)
    for folder, program, factor, floor in [
        ("clean", 27, 1, (35,28)), ("bass", 33, 1, None), ("picked",34,1,None), ("nylon",24,2,None),
    ]:
        use(next((args.sources / folder).rglob("*.sf2")), lambda bank: out.append(bank, factor, program, floor))
    use(next((args.sources / "dist").rglob("*.sf2")), out.distortion)
    out.muted_clean()
    out.write(args.output)


if __name__ == "__main__":
    main()

