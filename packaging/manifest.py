#!/usr/bin/env python3
"""Writes latest.json, what an installed Astreo reads to update itself, from the files of a
release. It still has to be signed (docs/releasing.md).

    python3 packaging/manifest.py VERSION FOLDER
"""

import hashlib
import json
import pathlib
import sys

# The name of each file that can replace an installed copy, as packaging makes it.
UPDATES = {
    "macos-aarch64": "Astreo-{}-macos-aarch64.app.tar.gz",
    "macos-x86_64": "Astreo-{}-macos-x86_64.app.tar.gz",
    "linux-aarch64": "astreo-{}-linux-aarch64.tar.gz",
    "linux-x86_64": "astreo-{}-linux-x86_64.tar.gz",
}


def manifest(version, folder):
    files = {}
    for platform, name in UPDATES.items():
        path = folder / name.format(version)
        if not path.is_file():
            sys.exit(f"{path} is missing: a release has every platform or none")
        data = path.read_bytes()
        files[platform] = {
            "name": path.name,
            "sha256": hashlib.sha256(data).hexdigest(),
            "size": len(data),
        }
    return {"version": version, "files": files}


def main():
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    version, folder = sys.argv[1], pathlib.Path(sys.argv[2])
    (folder / "latest.json").write_text(json.dumps(manifest(version, folder), indent="\t") + "\n")


if __name__ == "__main__":
    main()
