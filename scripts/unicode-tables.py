#!/usr/bin/env python3
"""Writes src/text/unicode_tables.rs from the Unicode Character Database.

    scripts/unicode-tables.py <folder with the files> > src/text/unicode_tables.rs

The folder holds these files of https://www.unicode.org/Public/<version>/ucd/ :
UnicodeData.txt, BidiMirroring.txt, BidiBrackets.txt, extracted/DerivedBidiClass.txt and
extracted/DerivedJoiningType.txt. Run rustfmt on the result.
"""

import re
import sys
from pathlib import Path

FOLDER = Path(sys.argv[1])
# The order of `Class` in src/text/bidi.rs.
CLASSES = "L R AL EN ES ET AN CS NSM BN B S WS ON LRE LRO RLE RLO PDF LRI RLI FSI PDI".split()
LONG = {
    "Left_To_Right": "L",
    "Right_To_Left": "R",
    "Arabic_Letter": "AL",
    "European_Terminator": "ET",
    "Boundary_Neutral": "BN",
}
# The order of `Joining` in src/text/arabic.rs. Everything else does not join.
JOINING = " RLDCT"


def rows(name):
    for line in (FOLDER / name).read_text(encoding="utf-8").splitlines():
        line = line.split("#")[0].strip()
        if line:
            yield [part.strip() for part in line.split(";")]


def span(text):
    first, _, last = text.partition("..")
    return int(first, 16), int(last or first, 16)


def runs(values, bits):
    """The places where the value changes, each packed as `first << bits | value`."""
    out, last = [], None
    for at, value in enumerate(values):
        if value != last:
            out.append(at << bits | value)
            last = value
    return out


def bidi_classes():
    values = [0] * 0x110000
    whole = (FOLDER / "DerivedBidiClass.txt").read_text(encoding="utf-8")
    for area, name in re.findall(r"^# @missing: (\S+); (\w+)", whole, re.M):
        first, last = span(area)
        values[first : last + 1] = [CLASSES.index(LONG[name])] * (last - first + 1)
    for area, name in rows("DerivedBidiClass.txt"):
        first, last = span(area)
        values[first : last + 1] = [CLASSES.index(name)] * (last - first + 1)
    return runs(values, 5)


def joining():
    values = [0] * 0x110000
    for area, name in rows("DerivedJoiningType.txt"):
        first, last = span(area)
        values[first : last + 1] = [JOINING.index(name)] * (last - first + 1)
    return runs(values, 3)


def presentation_forms():
    kinds = ["<isolated>", "<final>", "<initial>", "<medial>"]
    letters, ligatures = {}, {}
    for row in rows("UnicodeData.txt"):
        code, parts = int(row[0], 16), row[5].split()
        if not (0xFB50 <= code <= 0xFEFF) or not parts or parts[0] not in kinds:
            continue
        base = [int(p, 16) for p in parts[1:]]
        table = letters if len(base) == 1 else ligatures
        # Only lam with alef is a ligature that every reader expects.
        if len(base) == 2 and base[0] != 0x644 or len(base) > 2 or code < 0xFEF5 and len(base) == 2:
            continue
        table.setdefault(base[-1], [0] * 4)[kinds.index(parts[0])] = code
    return (
        [(base, *forms) for base, forms in sorted(letters.items())],
        [(base, *forms[:2]) for base, forms in sorted(ligatures.items())],
    )


def pointed():
    out = []
    for row in rows("UnicodeData.txt"):
        code, parts = int(row[0], 16), row[5].split()
        if 0xFB1D <= code <= 0xFB4E and len(parts) == 2 and parts[0][0] != "<":
            out.append((int(parts[0], 16), int(parts[1], 16), code))
    return sorted(out)


def table(doc, name, kind, items):
    print(f"\n/// {doc}\n#[rustfmt::skip]\npub(super) static {name}: [{kind}; {len(items)}] = [")
    line = "   "
    for item in items:
        text = f" {item}," if isinstance(item, int) else f" ({','.join(map(hex, item))}),"
        if len(line) + len(text) > 100:
            print(line)
            line = "   "
        line += text
    print(line + "\n];")


version = re.search(r"DerivedBidiClass-([\d.]+)\.txt", (FOLDER / "DerivedBidiClass.txt").read_text())
letters, ligatures = presentation_forms()
print(f"""//! Character properties of Unicode {version[1]} for text that runs from right to left.
//!
//! Written by `scripts/unicode-tables.py`; do not edit. The data is © Unicode, Inc. and used under
//! the Unicode License V3, <https://www.unicode.org/license.txt>.""")
table("Where the bidirectional class changes, as `first << 5 | class`.", "BIDI", "u32", bidi_classes())
table("Characters and their mirror image.", "MIRRORED", "(u16, u16)",
      [(int(a, 16), int(b, 16)) for a, b in rows("BidiMirroring.txt")])
table("Opening brackets and what closes them.", "BRACKETS", "(u16, u16)",
      [(int(a, 16), int(b, 16)) for a, b, kind in rows("BidiBrackets.txt") if kind == "o"])
table("Where the joining type changes, as `first << 3 | type`.", "JOINING", "u32", joining())
table("Arabic letters with their isolated, final, initial and medial forms, 0 for none.",
      "FORMS", "(u16, u16, u16, u16, u16)", letters)
table("Alefs with the isolated and final ligature they form after a lam.",
      "LAM_ALEF", "(u16, u16, u16)", ligatures)
table("Hebrew letters with a point and the character that is both.",
      "POINTED", "(u16, u16, u16)", pointed())
