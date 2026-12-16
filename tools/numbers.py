#!/usr/bin/env python3
"""Finds numbers in the code that may belong in the data files.

    tools/numbers.py [--data DIR]... [--all] [--inline] [CRATE...]

Looks at each crate's numeric constants (default: tgsim) and sorts them by
what their doc comment says of where the number comes from:

    spec         cites a spec rule (spec#rule-id), for a number the original
                 holds fixed
    divergence   a docs/divergences.toml entry's `see` names it (path#NAME)
    ours         a sentence of its doc comment starts "Ours:", for a number
                 that's this project's own, such as a tolerance or a layout
    unexplained  none of these: a data value missed, a guess, or an
                 unrecorded divergence

Constants sharing one doc comment, with no blank line between, share its
sort. Numbers outside constants (other than 0, 1, 2 and 0.5, and outside
tests) are counted per file, or listed with --inline.

With --data, each unexplained constant's value is looked for among the
`key = value` lines of the text files under DIR (an extracted game data
folder), as is, as a percentage and as milliseconds, and the keys holding
it are shown when there are few enough to be a lead, or that none do.
"""

import argparse
import re
import sys
import tomllib
from collections import defaultdict
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SPEC_DIR = ROOT / "docs" / "spec"
DIVERGENCES = ROOT / "docs" / "divergences.toml"
DATA_SUFFIXES = {".tgi", ".txt", ".ini", ".lst"}
TRIVIAL = {0.0, 1.0, 2.0, 0.5}
# More keys than this holding a value and it says nothing of where it's from.
MOST_LEADS = 8

NUMBER = re.compile(
    r"0x[0-9a-fA-F_]+|0b[01_]+|0o[0-7_]+"
    r"|[0-9][0-9_]*(?:\.[0-9][0-9_]*)?(?:[eE][+-]?[0-9_]+)?"
)
SUFFIX = re.compile(r"(?:_?(?:[iu](?:8|16|32|64|128|size)|f32|f64))?")
IDENT = re.compile(r"[A-Za-z_][A-Za-z0-9_]*")
CONST = re.compile(r"^\s*(?:pub(?:\([^)]*\))?\s+)?(?:const|static(?:\s+mut)?)\s+[A-Z][A-Z0-9_]*\s*:")
OURS = re.compile(r"(?:^|[.!?]\s+)Ours:")
RAW_STRING = re.compile(r'b?r(#*)"')
CHAR = re.compile(r"\\(?:x..|u\{[^}]*\}|.)'|[^\\']'", re.S)


def tokens(text):
    """The Rust source's numbers, identifiers and punctuation as
    (kind, text, line), skipping comments, strings and chars."""
    i, line, n = 0, 1, len(text)
    while i < n:
        c = text[i]
        if c == "\n":
            line += 1
            i += 1
        elif c.isspace():
            i += 1
        elif text.startswith("//", i):
            i = text.find("\n", i)
            i = n if i < 0 else i
        elif text.startswith("/*", i):
            depth, i = 1, i + 2
            while i < n and depth:
                if text.startswith("/*", i):
                    depth, i = depth + 1, i + 2
                elif text.startswith("*/", i):
                    depth, i = depth - 1, i + 2
                else:
                    line += text[i] == "\n"
                    i += 1
        elif m := RAW_STRING.match(text, i):
            end = text.find('"' + m.group(1), m.end())
            end = n if end < 0 else end + 1 + len(m.group(1))
            line += text.count("\n", i, end)
            i = end
        elif c == '"' or text.startswith('b"', i):
            i += 1 if c == '"' else 2
            while i < n and text[i] != '"':
                line += text[i] == "\n"
                i += 2 if text[i] == "\\" else 1
            i += 1
        elif c == "'" or text.startswith("b'", i):
            j = i + (1 if c == "'" else 2)
            m = CHAR.match(text, j)
            if m:
                i = m.end()
            else:  # a lifetime or label
                i = j
        elif c.isdigit():
            m = NUMBER.match(text, i)
            end = SUFFIX.match(text, m.end()).end()
            yield "num", m.group(), line
            i = end
        elif m := IDENT.match(text, i):
            yield "ident", m.group(), line
            i = m.end()
        else:
            yield "punct", c, line
            i += 1


def value(literal):
    s = literal.replace("_", "")
    try:
        if s[:2] in ("0x", "0b", "0o"):
            return float(int(s, 0))
        return float(s)
    except ValueError:
        return None


def code_tokens(text):
    """tokens(), less test modules and test functions, and the names of
    test modules kept in files of their own."""
    toks = list(tokens(text))
    out, elsewhere, i = [], [], 0
    while i < len(toks):
        # #![cfg(test)]: the whole file is tests.
        if [t[1] for t in toks[i : i + 7]] == ["#", "!", "[", "cfg", "(", "test", ")"]:
            return [], []
        # #[cfg(test)] or #[test] before an item: skip to the end of its block.
        if toks[i][1] == "#" and i + 2 < len(toks) and toks[i + 1][1] == "[":
            j = i + 2
            while j < len(toks) and toks[j][1] != "]":
                j += 1
            attr = " ".join(t[1] for t in toks[i + 2 : j])
            if attr in ("cfg ( test )", "test"):
                while j < len(toks) and toks[j][1] not in "{;":
                    j += 1
                if j < len(toks) and toks[j][1] == ";" and toks[j - 2][1] == "mod":
                    elsewhere.append(toks[j - 1][1])
                if j < len(toks) and toks[j][1] == "{":
                    depth = 0
                    while j < len(toks):
                        depth += {"{": 1, "}": -1}.get(toks[j][1], 0)
                        if toks[j][1] in "{}" and depth == 0:
                            break
                        j += 1
                i = j + 1
                continue
        out.append(toks[i])
        i += 1
    return out, elsewhere


def doc_above(lines, n):
    """The comment and attribute lines above line n (1-based), or, for a
    constant with none, those of the constants it's grouped under."""
    doc, j = [], n - 2
    while j >= 0:
        s = lines[j].strip()
        if s.startswith(("//", "#[")):
            doc.append(s)
        elif CONST.match(lines[j]) and s.endswith(";") and not any(
            d.startswith("//") for d in doc
        ):
            doc.append(s)
        else:
            break
        j -= 1
    return " ".join(reversed(doc))


def spec_stems():
    return {p.stem for p in SPEC_DIR.glob("*.toml")}


def divergence_symbols():
    with DIVERGENCES.open("rb") as f:
        data = tomllib.load(f)
    seen = set()
    for group in data.get("group", []):
        for d in group.get("divergence", []):
            for see in d.get("see", []):
                if "#" in see:
                    seen.add(tuple(see.split("#", 1)))
    return seen


def scan(path, stems, diverging):
    """The file's constants as (line, name, expression, sort), its other
    non-trivial numbers as (line, literal), and the files of its test
    modules."""
    text = path.read_text(encoding="utf-8", errors="replace")
    lines = text.splitlines()
    rel = str(path.relative_to(ROOT))
    cite = re.compile(r"(?<![\w-])([a-z][a-z0-9-]*?)(?:\.toml)?#[a-z0-9][a-z0-9-]*")
    consts, loose = [], []
    toks, elsewhere = code_tokens(text)
    home = path.parent if path.stem in ("lib", "main", "mod") else path.with_suffix("")
    tests = [home / f"{m}.rs" for m in elsewhere] + [home / m for m in elsewhere]
    i = 0
    while i < len(toks):
        kind, tok, line = toks[i]
        if (
            kind == "ident"
            and tok in ("const", "static")
            and (at := i + 2 if toks[i + 1 : i + 2] == [("ident", "mut", line)] else i + 1)
            and at + 1 < len(toks)
            and toks[at][0] == "ident"
            and toks[at + 1][1] == ":"
            and toks[at][1].isupper()
        ):
            name = toks[at][1]
            j, depth = at + 2, 0
            while j < len(toks):
                t = toks[j][1]
                if depth == 0 and t in ("=", ";", ">", ",", "{"):
                    break
                depth += (t in "[(<") - (t in "])>")
                j += 1
            if j == len(toks) or toks[j][1] != "=":  # declared, not defined
                i = j
                continue
            k = j
            while k < len(toks) and toks[k][1] != ";":
                k += 1
            expr = toks[j + 1 : k]
            if any(t[0] == "num" for t in expr):
                doc = doc_above(lines, line)
                if any(m.group(1) in stems for m in cite.finditer(doc)):
                    sort = "spec"
                elif (rel, name) in diverging:
                    sort = "divergence"
                elif OURS.search(re.sub(r"\s*//[/!]?", " ", doc).strip()):
                    sort = "ours"
                else:
                    sort = "unexplained"
                consts.append((line, name, source_of(expr), sort))
            i = k + 1
            continue
        if kind == "num":
            prev = toks[i - 1][1] if i else ""
            prev2 = toks[i - 2][1] if i > 1 else ""
            tuple_field = prev == "." and prev2 != "."
            v = value(tok)
            if not tuple_field and v not in TRIVIAL:
                loose.append((line, tok))
        i += 1
    return consts, loose, tests


def source_of(expr):
    out = ""
    for kind, tok, _ in expr:
        if out and (kind != "punct" or tok in "+-*/") and not out.endswith(("(", "[", "-")):
            out += " "
        out += tok
    return out


def data_index(dirs):
    """Each value found in a data file's `key = value` lines, with the
    (section, key) pairs and files holding it."""
    index = defaultdict(lambda: defaultdict(set))
    entry = re.compile(r"^\s*(?:\w+\s+)?(\w+)\s*=\s*(-?[0-9]*\.?[0-9]+)(%?)\s*(?:;.*)?$")
    header = re.compile(r"^\s*\[(\w+)")
    for top in dirs:
        for path in Path(top).rglob("*"):
            if path.suffix.lower() not in DATA_SUFFIXES or not path.is_file():
                continue
            section = ""
            for line in path.read_text(encoding="latin-1").splitlines():
                if m := header.match(line):
                    section = m.group(1)
                elif m := entry.match(line):
                    key, v = m.group(1), float(m.group(2))
                    forms = [v / 100] if m.group(3) else [v]
                    if re.search(r"(?:MS|Ms|_ms)$", key):
                        forms.append(v / 1000)
                    for f in forms:
                        index[round(f, 6)][(section, key)].add(path.name)
    return index


def leads(index, expr):
    """What the data holds a constant's value under, if it's one number."""
    m = re.fullmatch(r"(-\s*)?([0-9][0-9_.eE+-]*)(?:_?[iuf][0-9a-z]+)?", expr)
    v = value(m.group(2)) if m else None
    if v is None:  # not one number, or a bit pattern
        return None
    v = -v if m.group(1) else v
    keys = index.get(round(v, 6), {})
    if not keys:
        return "not in the data"
    if len(keys) > MOST_LEADS:
        return None
    shown = sorted(keys.items(), key=lambda kv: -len(kv[1]))
    return ", ".join(
        f"{s + '.' if s else ''}{k} ({len(files)} file{'s' * (len(files) > 1)})"
        for (s, k), files in shown
    )


def main():
    p = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter
    )
    p.add_argument("crates", nargs="*", default=["tgsim"], metavar="CRATE")
    p.add_argument("--data", action="append", default=[], metavar="DIR",
                   help="an extracted data folder to look values up in")
    p.add_argument("--all", action="store_true", help="list every constant, not just unexplained")
    p.add_argument("--inline", action="store_true", help="list each number outside constants")
    args = p.parse_args()

    stems, diverging = spec_stems(), divergence_symbols()
    index = data_index(args.data) if args.data else None
    for crate in args.crates:
        src = ROOT / "crates" / crate / "src"
        if not src.is_dir():
            sys.exit(f"no crate {crate}")
        scanned = {path: scan(path, stems, diverging) for path in sorted(src.rglob("*.rs"))}
        tests = [t for _, _, ts in scanned.values() for t in ts]
        consts, loose = [], defaultdict(list)
        for path, (c, l, _) in scanned.items():
            if any(path == t or t in path.parents for t in tests):
                continue
            rel = path.relative_to(ROOT)
            consts += [(rel, *x) for x in c]
            if l:
                loose[rel] = l

        counts = defaultdict(int)
        for c in consts:
            counts[c[4]] += 1
        sorts = ", ".join(f"{counts[s]} {s}" for s in ("spec", "divergence", "ours", "unexplained"))
        print(f"{crate}: {len(consts)} constants ({sorts}), "
              f"{sum(map(len, loose.values()))} numbers outside them")

        for rel, line, name, expr, sort in consts:
            if args.all or sort == "unexplained":
                tag = f"  [{sort}]" if args.all else ""
                print(f"  {rel}:{line}  {name} = {expr}{tag}")
                if index is not None and sort == "unexplained":
                    if found := leads(index, expr):
                        print(f"      data: {found}")

        if args.inline:
            for rel, found in loose.items():
                for line, tok in found:
                    print(f"  {rel}:{line}  {tok}")
        else:
            print("  most numbers outside constants (--inline lists them):")
            for rel, found in sorted(loose.items(), key=lambda kv: -len(kv[1]))[:10]:
                print(f"  {len(found):>6}  {rel}")


if __name__ == "__main__":
    main()
