#!/usr/bin/env python3
"""Finds things in the behaviour specs (docs/spec), so a rule can be looked
up without reading a whole spec.

    tools/spec.py list                     each spec and what it covers
    tools/spec.py find WORD... [-s SPEC] [-t TAG]
                                           rules whose id, topic or text
                                           has every word
    tools/spec.py show REF...              a rule (spec#rule-id), a topic
                                           (spec#topic-title) or a spec's
                                           outline (spec)
    tools/spec.py open [SPEC] [--by WHO]   open questions
    tools/spec.py cited [SPEC] [--uncited] how many of each spec's rules
                                           the code cites, or which it
                                           doesn't; exits non-zero if a
                                           citation names no rule or topic

A citation is `spec#fragment` or a link to `spec.toml#fragment`, anywhere
in the repo outside docs/spec.
"""

import argparse
import re
import sys
import textwrap
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SPEC_DIR = ROOT / "docs" / "spec"
CITING_DIRS = ["crates", "data", "docs", "tools"]
CITING_SUFFIXES = {".rs", ".md", ".toml", ".py", ".txt", ".ron", ".sh"}
WIDTH = 100


def load_specs():
    specs = {}
    for path in sorted(SPEC_DIR.glob("*.toml")):
        with path.open("rb") as f:
            specs[path.stem] = tomllib.load(f)
    return specs


def anchor(title):
    """A topic's fragment: its title in kebab case, as a Markdown heading's."""
    kept = re.sub(r"[^\w\s-]", "", title.lower())
    return re.sub(r"\s", "-", kept.strip())


def rules(spec):
    for topic in spec.get("topic", []):
        for rule in topic.get("rule", []):
            yield topic, rule


def fragments(spec):
    found = {anchor(t["title"]) for t in spec.get("topic", [])}
    found.update(r["id"] for _, r in rules(spec))
    return found


def clip(text, width):
    text = " ".join(text.split())
    return text if len(text) <= width else text[: width - 1] + "…"


def wrap(text, indent=""):
    out = []
    for line in text.strip().splitlines():
        if not line.strip():
            out.append("")
            continue
        lead = re.match(r"\s*(?:[-*]|\d+\.)\s+", line)
        hang = indent + " " * (len(lead.group(0)) if lead else 0)
        out.append(
            textwrap.fill(
                line.strip(), WIDTH, initial_indent=indent, subsequent_indent=hang
            )
        )
    return "\n".join(out)


def tags_of(rule):
    return "[" + ", ".join(rule.get("tags", [])) + "]"


def cmd_list(specs, args):
    width = max(map(len, specs))
    for stem, spec in specs.items():
        count = sum(1 for _ in rules(spec))
        head = f"{stem:<{width}}  {count:>4} rules  "
        summary = spec.get("summary", "")
        if args.long:
            print(head.rstrip() + "\n" + wrap(summary, "    ") + "\n")
        else:
            print(head + clip(summary, WIDTH - len(head)))


def cmd_find(specs, args):
    words = [w.lower() for w in args.words]
    hits = []
    for stem, spec in specs.items():
        if args.spec and stem not in args.spec:
            continue
        for topic, rule in rules(spec):
            if args.tag and args.tag not in rule.get("tags", []):
                continue
            head = f"{rule['id']} {topic['title']}".lower()
            body = f"{rule.get('text', '')} {rule.get('quirk', '')}".lower()
            if all(w in head or w in body for w in words):
                in_head = sum(w in head for w in words)
                hits.append((-in_head, stem, topic, rule))
    hits.sort(key=lambda h: h[0])
    for _, stem, topic, rule in hits:
        print(f"{stem}#{rule['id']} {tags_of(rule)}  ({topic['title']})")
        print(f"    {clip(rule.get('text', ''), WIDTH - 4)}")
    if not hits:
        sys.exit(1)


def show_rule(stem, topic, rule):
    print(f"{stem}#{rule['id']} {tags_of(rule)}  ({topic['title']})\n")
    print(wrap(rule.get("text", "")))
    if "quirk" in rule:
        print("\nQuirk:\n" + wrap(rule["quirk"], "  "))
    for example in rule.get("example", []):
        print(f"\nGiven {example.get('given', {})}\n then {example.get('then', {})}")
        if "note" in example:
            print(wrap(example["note"], "  "))


def show_topic(stem, spec, topic):
    print(f"{stem}#{anchor(topic['title'])}  {topic['title']}")
    if "intro" in topic:
        print("\n" + wrap(topic["intro"]))
    for rule in topic.get("rule", []):
        print("\n" + "-" * 8)
        show_rule(stem, topic, rule)


def show_outline(stem, spec):
    print(f"{spec.get('subject', stem)} ({stem}.toml)\n")
    print(wrap(spec.get("summary", "")))
    children = {}
    for topic in spec.get("topic", []):
        children.setdefault(topic.get("under"), []).append(topic)

    def walk(parent, depth):
        for topic in children.get(parent, []):
            ids = ", ".join(r["id"] for r in topic.get("rule", []))
            print(f"\n{'  ' * depth}#{anchor(topic['title'])}  {topic['title']}")
            if ids:
                print(wrap(ids, "  " * depth + "    "))
            walk(topic["title"], depth + 1)

    walk(None, 0)


def cmd_show(specs, args):
    failed = shown = False
    for ref in args.refs:
        stem, _, frag = ref.removesuffix(".toml").partition("#")
        stem = stem.removesuffix(".toml")
        spec = specs.get(stem)
        rule = spec and next((r for r in rules(spec) if r[1]["id"] == frag), None)
        topic = spec and next(
            (t for t in spec.get("topic", []) if anchor(t["title"]) == frag), None
        )
        if spec is None:
            print(f"no spec {stem!r}: `list` names them", file=sys.stderr)
            failed = True
            continue
        if frag and not (rule or topic):
            print(f"{stem} has no rule or topic {frag!r}", file=sys.stderr)
            failed = True
            continue
        if shown:
            print("\n" + "=" * 8 + "\n")
        shown = True
        if not frag:
            show_outline(stem, spec)
        elif rule:
            show_rule(stem, *rule)
        else:
            show_topic(stem, spec, topic)
    if failed:
        sys.exit(1)


def cmd_open(specs, args):
    for stem, spec in specs.items():
        if args.spec and stem not in args.spec:
            continue
        for q in spec.get("open", []):
            if args.by and q.get("by") != args.by:
                continue
            print(f"{stem} (by {q.get('by', '?')}, asked {q.get('asked', '?')})")
            print(wrap(q.get("q", ""), "    ") + "\n")


def citations(specs):
    """Every (spec, fragment, file, line) cited outside docs/spec."""
    pattern = re.compile(r"(?<![\w-])([a-z][a-z0-9-]*?)(?:\.toml)?#([a-z0-9][a-z0-9-]*)")
    for top in CITING_DIRS:
        for path in sorted((ROOT / top).rglob("*")):
            if (
                path.suffix not in CITING_SUFFIXES
                or not path.is_file()
                or SPEC_DIR in path.parents
                or "target" in path.relative_to(ROOT).parts
            ):
                continue
            text = path.read_text(encoding="utf-8", errors="replace")
            for n, line in enumerate(text.splitlines(), 1):
                for m in pattern.finditer(line):
                    if m.group(1) in specs:
                        yield m.group(1), m.group(2), path.relative_to(ROOT), n


def cmd_cited(specs, args):
    cited = {stem: set() for stem in specs}
    broken = []
    for stem, frag, path, line in citations(specs):
        if frag in fragments(specs[stem]):
            cited[stem].add(frag)
        else:
            broken.append(f"{path}:{line}: {stem}#{frag} names no rule or topic")
    chosen = args.spec or list(specs)
    if args.uncited:
        for stem in chosen:
            for _, rule in rules(specs[stem]):
                if rule["id"] not in cited[stem]:
                    print(f"{stem}#{rule['id']}")
    else:
        width = max(map(len, chosen))
        for stem in chosen:
            ids = [r["id"] for _, r in rules(specs[stem])]
            hit = sum(i in cited[stem] for i in ids)
            print(f"{stem:<{width}}  {hit:>4} / {len(ids):<4} rules cited")
    for b in broken:
        print(b, file=sys.stderr)
    if broken:
        sys.exit(1)


def main():
    parser = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter
    )
    sub = parser.add_subparsers(dest="command", required=True)

    p = sub.add_parser("list")
    p.add_argument("-l", "--long", action="store_true", help="whole summaries")
    p.set_defaults(run=cmd_list)

    p = sub.add_parser("find")
    p.add_argument("words", nargs="+")
    p.add_argument("-s", "--spec", action="append", help="only this spec (repeatable)")
    p.add_argument("-t", "--tag", help="only rules with this tag (code, game, data, guess)")
    p.set_defaults(run=cmd_find)

    p = sub.add_parser("show")
    p.add_argument("refs", nargs="+", metavar="REF")
    p.set_defaults(run=cmd_show)

    p = sub.add_parser("open")
    p.add_argument("spec", nargs="*")
    p.add_argument("--by", choices=["analysis", "implementer"])
    p.set_defaults(run=cmd_open)

    p = sub.add_parser("cited")
    p.add_argument("spec", nargs="*")
    p.add_argument("--uncited", action="store_true", help="list the rules nothing cites")
    p.set_defaults(run=cmd_cited)

    args = parser.parse_args()
    specs = load_specs()
    for stem in getattr(args, "spec", None) or []:
        if stem not in specs:
            parser.error(f"no spec {stem!r}: `list` names them")
    args.run(specs, args)


if __name__ == "__main__":
    main()
