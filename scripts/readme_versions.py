#!/usr/bin/env python3
"""Refresh only the generated source-version blocks in the fork's READMEs."""
import argparse
import json
from pathlib import Path
import re
import tomllib

START = "<!-- vodka-source-version:start -->"
END = "<!-- vodka-source-version:end -->"
READMES = {"README.md": "", "README-LINUX-AMD.md": "", "linux/README.md": "../"}
SHA = re.compile(r"[0-9a-f]{40}\Z")
VERSION = re.compile(r"[0-9]+\.[0-9]+\.[0-9]+(?:-[0-9A-Za-z.-]+)?(?:\+[0-9A-Za-z.-]+)?\Z")


def release_info(read):
    versions = [json.loads(read("launcher/package.json"))["version"],
                json.loads(read("launcher/src-tauri/tauri.conf.json"))["version"],
                tomllib.loads(read("launcher/src-tauri/Cargo.toml"))["package"]["version"]]
    if not all(isinstance(v, str) and VERSION.fullmatch(v) for v in versions) or len(set(versions)) != 1:
        raise ValueError("Launcher version manifests disagree or contain an invalid version")
    version = versions[0]
    headings = re.findall(r"^## (.+)$", read("CHANGELOG.md"), re.MULTILINE)
    heading = next((h for h in headings if VERSION.fullmatch(h.split(" - ", 1)[0])), None)
    if heading is None or not heading.startswith(version + " - "):
        raise ValueError(f"CHANGELOG.md's latest release heading does not match {version}")
    # GitHub's heading slug: preserve hyphens, remove punctuation, space -> hyphen.
    anchor = re.sub(r"[^\w\- ]", "", heading.lower()).replace(" ", "-")
    return version, heading.split(" - ", 1)[1], anchor


def block(readme, branch, upstream, info):
    version, title, anchor = info
    return (f"{START}\n"
            f"**Current source on `{branch}`: VODKA v{version}** — {title}.\n\n"
            f"Upstream snapshot: [`{upstream[:12]}`](https://github.com/skuza-oss/vodka/commit/{upstream}). "
            f"[v{version} changelog]({READMES[readme]}CHANGELOG.md#{anchor}). "
            "The native launcher uses the same version.\n\n"
            "This describes the source checkout, not a published binary. "
            "Older archive examples and benchmark versions below retain their original versions.\n"
            f"{END}")


def updates(read, branch, upstream=None):
    if branch not in ("main", "zen3"):
        raise ValueError("Choose the destination branch: main or zen3")
    info = release_info(read)
    documents = {path: read(path) for path in READMES}
    for path, text in documents.items():
        if text.count(START) != 1 or text.count(END) != 1 or text.index(START) > text.index(END):
            raise ValueError(f"{path}: expected one complete source-version block")
    if upstream is None:
        current = documents["README.md"].split(START, 1)[1].split(END, 1)[0]
        match = re.search(r"https://github.com/skuza-oss/vodka/commit/([0-9a-f]{40})\)", current)
        if not match:
            raise ValueError("README.md: missing full upstream snapshot SHA")
        upstream = match[1]
    if not SHA.fullmatch(upstream):
        raise ValueError("Upstream snapshot must be a full Git commit SHA")
    changed = {}
    for path, text in documents.items():
        before, rest = text.split(START, 1)
        _, after = rest.split(END, 1)
        updated = before + block(path, branch, upstream, info) + after
        if updated != text:
            changed[path] = updated
    return changed


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--branch", required=True, choices=("main", "zen3"))
    parser.add_argument("--upstream", help="Full SHA of the upstream snapshot included in this branch")
    parser.add_argument("--check", action="store_true")
    parser.add_argument("--root", type=Path, default=Path(__file__).resolve().parents[1])
    args = parser.parse_args()
    try:
        changed = updates(lambda path: (args.root / path).read_text(encoding="utf-8"),
                          args.branch, args.upstream)
    except (ValueError, KeyError, OSError) as error:
        raise SystemExit(str(error)) from error
    if args.check and changed:
        raise SystemExit("Stale README source versions: " + ", ".join(changed) +
                         ". Refresh with scripts/readme_versions.py; sync PRs are refreshed automatically.")
    for path, text in changed.items():
        (args.root / path).write_text(text, encoding="utf-8")
        print(f"Updated {path}")


if __name__ == "__main__":
    main()
