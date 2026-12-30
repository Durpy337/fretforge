"""Writes THIRD_PARTY_NOTICES.txt, the notices for everything built into FretForge.

Run `python licenses/build_notices.py` after changing a dependency. `--check` only reports whether
the file is up to date. Texts come from the downloaded crates. A crate that ships without one uses
the copy from its own project page in `licenses/extra`.
"""

import json
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
EXTRA = ROOT / "licenses" / "extra"
OUTPUT = ROOT / "THIRD_PARTY_NOTICES.txt"
TARGET = "x86_64-pc-windows-msvc"
RULE = "=" * 80
NAMES = re.compile(r"(licen[cs]e|copying|notice|unlicense|copyright)", re.I)

# Crates that ship without a license text.
MISSING = {
    "accesskit": ["accesskit", "accesskit-chromium"],
    "accesskit_consumer": ["accesskit", "accesskit-chromium"],
    "accesskit_windows": ["accesskit", "accesskit-chromium"],
    "accesskit_winit": ["accesskit-apache"],
    "clipboard-win": ["clipboard-win"],
    "dasp_sample": ["dasp"],
    "ecolor": ["egui"],
    "eframe": ["egui"],
    "egui": ["egui"],
    "egui-winit": ["egui"],
    "egui_glow": ["egui"],
    "emath": ["egui"],
    "epaint": ["egui"],
    "epaint_default_fonts": ["egui"],
    "guitarpro": ["guitarpro"],
    "midly": ["midly"],
    "profiling": ["profiling"],
    "rustysynth": ["rustysynth"],
    "selectors": ["mpl-2.0"],
    "webview2-com": ["webview2-rs"],
    "webview2-com-macros": ["webview2-rs"],
    "webview2-com-sys": ["webview2-rs", "webview2-sdk"],
}

# Files inside a crate, beside the ones at its top level.
INSIDE = {
    "aws-lc-sys": ["aws-lc/LICENSE", "aws-lc/third_party/fiat/LICENSE"],
    "epaint_default_fonts": [
        "fonts/Hack-Regular.txt",
        "fonts/OFL.txt",
        "fonts/UFL.txt",
        "fonts/emoji-icon-font-mit-license.txt",
    ],
    "tracing-core": ["src/spin/LICENSE"],
    "zstd-sys": ["zstd/LICENSE"],
}

ASSETS = [
    ("FluidR3 GM sounds, by Frank Wen and contributors", ["libraries/FluidR3-COPYING.txt", "libraries/FluidR3-README.txt"]),
    ("FreePats guitar and bass sounds", ["libraries/FreePats-CC0.txt"]),
    ("FretForge Compact GM sounds", ["fretforge-compact-gm.LICENSE"]),
    ("Inter font", ["ui/Inter-OFL.txt"]),
    ("Noto Music font", ["ui/NotoMusic-OFL.txt"]),
    ("Noto Sans JP font", ["ui/NotoSansJP-OFL.txt"]),
    ("Lucide icons", ["ui/Lucide-LICENSE.txt"]),
    ("Feather icons", ["ui/Feather-LICENSE.txt"]),
]


def cargo(*arguments):
    return subprocess.run(
        ["cargo", *arguments, "--locked"], cwd=ROOT, check=True, stdout=subprocess.PIPE
    ).stdout.decode("utf-8")


def read(path):
    text = path.read_text(encoding="utf-8-sig", errors="replace")
    lines = [line.rstrip() for line in text.replace("\f", "\n").splitlines()]
    return "\n".join(lines).strip("\n")


def crates():
    """The crates linked into the Windows app, without build tools and test code."""
    known = {
        (package["name"], package["version"]): package
        for package in json.loads(cargo("metadata", "--format-version", "1"))["packages"]
    }
    tree = cargo("tree", "--target", TARGET, "-e", "normal", "--prefix", "none", "-f", "{p}")
    used = {tuple(line.split()[:2]) for line in tree.splitlines() if line.strip()}
    for name, version in sorted(used):
        if name != "fretforge":
            yield known[name, version.lstrip("v")]


def texts(package):
    name = package["name"]
    folder = Path(package["manifest_path"]).parent
    files = sorted(f for f in folder.iterdir() if f.is_file() and NAMES.match(f.name))
    files += [folder / inside for inside in INSIDE.get(name, [])]
    files += [EXTRA / (extra + ".txt") for extra in MISSING.get(name, [])]
    if not files:
        sys.exit("No license text for {}. Add one to licenses/extra.".format(name))
    # Of two or more choices, the shorter permissive text is enough.
    choice = package["license"] or ""
    if " AND " not in choice and re.search(r"\bMIT\b(?!-0)", choice) and len(files) > 1:
        kept = [f for f in files if "apache" not in f.name.lower()]
        files = kept or files
    return [read(f) for f in files]


def build():
    parts = [
        "Third-party notices for FretForge\n\n"
        "FretForge itself is licensed under the GNU General Public License, version 3 or later.\n"
        "It includes the sounds, fonts, icons and code libraries below, which keep their own\n"
        "licenses. Where a library offers a choice that includes the MIT license, FretForge uses\n"
        "it under that license.\n\n"
        "The source of every library is at https://crates.io/crates/ followed by its name. This\n"
        "includes the ones under the Mozilla Public License 2.0, which FretForge uses unchanged."
    ]
    for title, files in ASSETS:
        body = "\n\n".join(read(ROOT / "assets" / f) for f in files)
        parts.append("{}\n{}\n{}\n\n{}".format(RULE, title, RULE, body))
    groups = {}
    for package in crates():
        line = "{} {} ({})".format(package["name"], package["version"], package["license"])
        for text in texts(package):
            groups.setdefault(text, []).append(line)
    groups.setdefault(read(EXTRA / "rust.txt"), []).append("The Rust standard library (MIT OR Apache-2.0)")
    for text, names in sorted(groups.items(), key=lambda item: item[1][0].lower()):
        parts.append("{}\n{}\n{}\n\n{}".format(RULE, "\n".join(names), RULE, text))
    return "\n\n\n".join(parts) + "\n"


def main():
    new = build()
    if "--check" in sys.argv:
        if not OUTPUT.exists() or OUTPUT.read_text(encoding="utf-8") != new:
            sys.exit("THIRD_PARTY_NOTICES.txt is out of date. Run python licenses/build_notices.py")
        return
    with open(OUTPUT, "w", encoding="utf-8", newline="\n") as file:
        file.write(new)
    print("{} written, {} KB".format(OUTPUT.name, len(new.encode("utf-8")) // 1024))


if __name__ == "__main__":
    main()
