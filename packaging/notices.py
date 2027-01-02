#!/usr/bin/env python3
"""Writes the notices of everything inside a package of Astreo, and fails if something in it can't
go with GPL-3.0.

    python3 packaging/notices.py --target aarch64-apple-darwin --out notices.txt
    python3 packaging/notices.py --target x86_64-unknown-linux-gnu --check

Only what ends up in the program counts: the dependencies of `astreo`, without those of its tests
or of its build, plus what is copied into it (our GPUI, the fonts, the marks of the agents).
"""

import argparse
import hashlib
import json
import pathlib
import re
import subprocess
import sys
import textwrap

ROOT = pathlib.Path(__file__).resolve().parent.parent

# What GPL-3.0 can be combined with (https://www.gnu.org/licenses/license-list.html).
COMPATIBLE = {
    "0BSD", "Apache-2.0", "BSD-2-Clause", "BSD-3-Clause", "BSL-1.0", "CC0-1.0",
    "GPL-2.0-or-later", "GPL-3.0-only", "GPL-3.0-or-later", "ISC", "LGPL-2.1-or-later",
    "LGPL-3.0-only", "LGPL-3.0-or-later", "MIT", "MIT-0", "MPL-2.0", "Unicode-3.0",
    "Unicode-DFS-2016", "Unlicense", "Zlib",
}

MIT = """Permission is hereby granted, free of charge, to any person obtaining a copy of this
software and associated documentation files (the "Software"), to deal in the Software without
restriction, including without limitation the rights to use, copy, modify, merge, publish,
distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the
Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or
substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING
BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND
NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM,
DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE."""

LICENSE_FILE = re.compile(r"^(licen[sc]e|copying|notice|unlicense|copyright)", re.IGNORECASE)
SKIPPED_FOLDERS = {"target", "tests", "test", "examples", "benches", "node_modules", ".git"}


def compatible(expression):
    """Whether one of the ways of an SPDX expression is all compatible. `OR` binds less."""
    tokens = re.findall(r"\(|\)|[^\s()]+", expression.replace("/", " OR "))

    def either(at):
        ok, at = both(at)
        while at < len(tokens) and tokens[at] == "OR":
            other, at = both(at + 1)
            ok = ok or other
        return ok, at

    def both(at):
        ok, at = one(at)
        while at < len(tokens) and tokens[at] == "AND":
            other, at = one(at + 1)
            ok = ok and other
        return ok, at

    def one(at):
        if tokens[at] == "(":
            ok, at = either(at + 1)
            return ok, at + 1
        ok, at = tokens[at] in COMPATIBLE, at + 1
        # An exception only gives more freedom than the license it is added to.
        if at < len(tokens) and tokens[at] == "WITH":
            at += 2
        return ok, at

    ok, at = either(0)
    return ok and at == len(tokens)


def dependencies(target):
    """The packages that are built into `astreo` for `target`."""
    metadata = json.loads(subprocess.run(
        ["cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", target],
        cwd=ROOT, check=True, capture_output=True, text=True,
    ).stdout)
    packages = {package["id"]: package for package in metadata["packages"]}
    nodes = {node["id"]: node for node in metadata["resolve"]["nodes"]}
    waiting = [p["id"] for p in metadata["packages"] if p["name"] == "astreo"]
    seen = set()
    while waiting:
        this = waiting.pop()
        if this in seen:
            continue
        seen.add(this)
        waiting.extend(
            dep["pkg"] for dep in nodes[this]["deps"]
            if any(kind["kind"] is None for kind in dep["dep_kinds"])
        )
    return sorted((packages[i] for i in seen), key=lambda p: (p["name"], p["version"]))


def license_files(folder, depth=0):
    found = []
    for entry in sorted(folder.iterdir()):
        if entry.is_file() and LICENSE_FILE.match(entry.name) and entry.suffix not in (".rs", ".py"):
            found.append(entry)
        elif entry.is_dir() and depth < 3 and entry.name.lower() not in SKIPPED_FOLDERS:
            found.extend(license_files(entry, depth + 1))
    return found


def without_files(package):
    """The text for a package that ships none: its authors and the license it names."""
    expression = package["license"] or ""
    holders = ", ".join(re.sub(r"\s*<[^>]*>", "", a) for a in package["authors"])
    holders = holders or f"the authors of {package['name']}"
    if re.search(r"\bMIT\b", expression):
        return f"Copyright (c) {holders}\n\n{MIT}"
    if "Apache-2.0" in expression:
        apache = (ROOT / "vendor/gpui/LICENSE-APACHE").read_text()
        return f"Copyright (c) {holders}\n\n{apache}"
    sys.exit(f"{package['name']} ships no license file and there is no text for {expression!r}")


def wrapped(text):
    lines = []
    for line in text.replace("\r\n", "\n").expandtabs(4).split("\n"):
        line = line.rstrip()
        indent = line[: len(line) - len(line.lstrip())]
        lines.extend(
            textwrap.wrap(line, 92, subsequent_indent=indent, break_on_hyphens=False) or [""]
        )
    return "\n".join(lines).strip("\n")


def notices(target):
    packages = dependencies(target)
    wrong = [
        f"{p['name']} {p['version']}: {p['license'] or 'no license declared'}"
        for p in packages
        if not p["license"] or not compatible(p["license"])
    ]
    if wrong:
        sys.exit("Not compatible with GPL-3.0:\n  " + "\n  ".join(wrong))

    ours = {"astreo", "astreo-ui", "astreo-engine", "astreo-syntax"}
    others = [p for p in packages if p["name"] not in ours]
    texts = {}
    for package in others:
        folder = pathlib.Path(package["manifest_path"]).parent
        found = [f.read_text(errors="replace") for f in license_files(folder)]
        for text in found or [without_files(package)]:
            text = wrapped(text)
            key = hashlib.sha256(" ".join(text.split()).encode()).hexdigest()
            texts.setdefault(key, (text, []))[1].append(f"{package['name']} {package['version']}")

    rule = "=" * 92
    out = []

    def section(title, body):
        out.extend([rule, title, rule, "", body, ""])

    section("Astreo", wrapped(
        "Astreo is free software under the GNU General Public License, version 3. Its source is "
        "at https://github.com/Ross-cripto/astreo.\n\n" + (ROOT / "LICENSE").read_text()
    ))
    section("GPUI", wrapped(
        "GPUI, by Zed Industries, is under the Apache License 2.0. Astreo carries its own copy "
        "with changes, in the folder vendor of its source."
    ))
    for font, name in (("Geist", "Geist-OFL.txt"), ("Ioskeley Mono", "IoskeleyMono-OFL.txt")):
        section(f"The font {font}", wrapped((ROOT / "crates/ui/assets/fonts" / name).read_text()))
    section("Marks of the agents", wrapped(
        "The marks of Claude, Codex and Cursor are trademarks of Anthropic, OpenAI and Anysphere. "
        "They are shown only to say which agent is which; they are not part of Astreo's license, "
        "and none of those companies endorses it."
    ))
    section("SQLite", "SQLite is in the public domain: https://sqlite.org/copyright.html")
    section("The Rust standard library", wrapped(
        "Astreo is built with the Rust standard library, by the Rust project developers, under "
        "the MIT license or the Apache License 2.0."
    ))
    section("Libraries", "\n".join(
        f"{p['name']} {p['version']}  ({p['license']})" for p in others
    ))
    for text, users in sorted(texts.values(), key=lambda pair: pair[1][0]):
        section(wrapped("For " + ", ".join(dict.fromkeys(users))), text)
    return "\n".join(out)


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("--target", required=True, action="append")
    how = parser.add_mutually_exclusive_group(required=True)
    how.add_argument("--out", type=pathlib.Path)
    how.add_argument("--check", action="store_true")
    arguments = parser.parse_args()
    written = [notices(target) for target in arguments.target]
    if arguments.out:
        arguments.out.parent.mkdir(parents=True, exist_ok=True)
        arguments.out.write_text(written[0])


if __name__ == "__main__":
    main()
