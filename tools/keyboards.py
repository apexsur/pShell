#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-or-later
"""Writes data/keyboards.txt from the layouts of xkeyboard-config:

    tools/keyboards.py /usr/share/X11/xkb/symbols /usr/include/X11/keysymdef.h

For each layout a line with its id and name, then four lines: what each key writes alone, with Shift, with AltGr and
with both. The keys are in the order of KEYS, and a space is nothing. A dead key is the combining character. At the end,
what each of those makes of a letter: the mark, then pairs."""
import re, sys, unicodedata
from pathlib import Path

LAYOUTS = [("us(intl)", "American, international"), ("gb", "British"), ("ca", "Canadian French"), ("de", "German"),
    ("at", "Austrian"), ("ch", "Swiss German"), ("ch(fr)", "Swiss French"), ("fr", "French"), ("be", "Belgian"),
    ("es", "Spanish"), ("latam", "Latin American"), ("pt", "Portuguese"), ("br", "Brazilian"), ("it", "Italian"),
    ("dk", "Danish"), ("no", "Norwegian"), ("se", "Swedish"), ("fi", "Finnish"), ("is", "Icelandic"),
    ("pl", "Polish"), ("cz", "Czech"), ("sk", "Slovak"), ("hu", "Hungarian"), ("ro", "Romanian"), ("hr", "Croatian"),
    ("si", "Slovenian"), ("rs(latin)", "Serbian, Latin"), ("rs", "Serbian"), ("ee", "Estonian"), ("lv", "Latvian"),
    ("lt", "Lithuanian"), ("tr", "Turkish"), ("gr", "Greek"), ("bg", "Bulgarian"), ("ru", "Russian"),
    ("ua", "Ukrainian")]
KEYS = ["TLDE"] + [f"AE{i:02}" for i in range(1, 13)] + [f"AD{i:02}" for i in range(1, 13)] + ["BKSL"] \
    + [f"AC{i:02}" for i in range(1, 12)] + ["LSGT"] + [f"AB{i:02}" for i in range(1, 11)]
MARKS = {"grave": 0x300, "acute": 0x301, "circumflex": 0x302, "tilde": 0x303, "macron": 0x304, "breve": 0x306,
    "abovedot": 0x307, "diaeresis": 0x308, "abovering": 0x30a, "doubleacute": 0x30b, "caron": 0x30c, "cedilla": 0x327,
    "ogonek": 0x328, "belowdot": 0x323, "belowcomma": 0x326, "perispomeni": 0x303}
# What a mark is by itself, with a space or pressed twice.
ALONE = {0x300: "`", 0x301: "´", 0x302: "^", 0x303: "~", 0x304: "¯", 0x306: "˘", 0x307: "˙", 0x308: "¨", 0x30a: "°",
    0x30b: "˝", 0x30c: "ˇ", 0x327: "¸", 0x328: "˛"}

folder, header = Path(sys.argv[1]), Path(sys.argv[2])
names = {}
for m in re.finditer(r"#define XK_(\w+)\s+0x([0-9a-f]+)(?:\s*/\*[ (]*U\+([0-9A-F]+))?", header.read_text()):
    code = int(m[2], 16)
    if m[3]:
        names[m[1]] = int(m[3], 16)
    elif 0x20 <= code <= 0xff:
        names[m[1]] = code

def char(sym):
    sym = sym.strip()
    if sym.startswith("dead_"):
        return chr(MARKS.get(sym[5:], 0x20))
    if m := re.fullmatch(r"U([0-9A-Fa-f]{3,6})", sym):
        c = chr(int(m[1], 16))
    elif re.fullmatch(r"0x100[0-9A-Fa-f]{4}", sym):
        c = chr(int(sym, 16) & 0xffffff)
    elif sym in names:
        c = chr(names[sym])
    elif re.fullmatch(r"\d", sym):
        c = sym
    else:
        return " "
    # Nothing that can't be seen, and no mark that isn't a dead key.
    return " " if unicodedata.category(c)[0] in "CMZ" else c

def sections(name):
    text = re.sub(r"//[^\n]*|#[^\n]*", "", (folder / name).read_text())
    out, first, chosen = {}, None, None
    for m in re.finditer(r"([\w\s]*?)xkb_symbols\s+\"([^\"]+)\"\s*\{", text):
        depth, i = 1, m.end()
        while depth:
            depth += {"{": 1, "}": -1}.get(text[i], 0)
            i += 1
        out[m[2]] = text[m.end():i - 1]
        first = first or m[2]
        if "default" in m[1].split():
            chosen = chosen or m[2]
    return out, chosen or first

def keys(what, into):
    m = re.fullmatch(r"([\w/]+)(?:\(([^)]+)\))?(?::\d)?", what)
    if m[1] in ("level3", "level5", "kpdl", "keypad", "eurosign", "nbsp", "compose", "capslock", "shift"):
        if m[1] != "eurosign":
            return into
    all, usual = sections(m[1])
    body = all[m[2] or usual]
    for m in re.finditer(r"include\s+\"([^\"]+)\"|key\s*<(\w+)>\s*\{(.*?)\}\s*;", body, re.S):
        if m[1]:
            for part in re.split(r"[+|]", m[1]):
                keys(part, into)
            continue
        lists = re.findall(r"\[([^\]]*)\]", re.sub(r"\w+\s*\[\s*\w+\s*\]\s*=\s*(?!\s*\[)", "", m[3]))
        lists = [l for l in lists if "Action" not in l and "(" not in l]
        if lists:
            new = [s.strip() for s in lists[0].split(",")]
            old = into.get(m[2], [])
            # NoSymbol leaves what was there.
            new = [old[i] if s in ("NoSymbol", "any") and i < len(old) else s for i, s in enumerate(new)]
            into[m[2]] = new if '"TWO_LEVEL"' in m[3] else new + old[len(new):]
    return into

out, marks = [], set()
for id, name in LAYOUTS:
    k = keys("us", {"LSGT": ["less", "greater", "bar", "brokenbar"]}) | keys(id, {})
    # On a key with two signs AltGr changes nothing.
    k = {key: v * 2 if len(v) == 2 else v for key, v in k.items()}
    rows = ["".join(char(k[key][level]) if key in k and level < len(k[key]) else " " for key in KEYS) for level in range(4)]
    marks |= {c for r in rows for c in r if unicodedata.combining(c)}
    out += [f"{id}\t{name}"] + rows
out.append("")
letters = [chr(c) for c in range(0x21, 0x2000) if unicodedata.category(chr(c)).startswith("L")]
for m in sorted(marks):
    pairs = [(l, c) for l in letters if len(c := unicodedata.normalize("NFC", l + m)) == 1]
    # Greek has its own sign for this.
    pairs = [(l, unicodedata.normalize("NFC", l + "\u0342") if m == "\u0303" and "α" <= l.lower() <= "ω"
        and len(unicodedata.normalize("NFC", l + "\u0342")) == 1 else c) for l, c in pairs]
    out.append(m + ALONE.get(ord(m), " ") + "".join(a + b for a, b in pairs))
Path(__file__).parent.parent.joinpath("data/keyboards.txt").write_text("\n".join(out) + "\n")
