"""Prepare a release: set the version and date the changelog.

Edits Cargo.toml, Cargo.lock and CHANGELOG.md in place and writes the release
notes to a file. It never commits, tags or pushes; the Release workflow does.

    python scripts/release.py --bump minor
    python scripts/release.py --version 0.4.0
"""

import argparse
import datetime
import os
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
CARGO_VERSION = re.compile(r'(\[workspace\.package\][^\[]*?^version\s*=\s*")([^"]+)(")', re.M)
# Workspace crates are the lock file's packages without a `source` line.
LOCK_VERSION = re.compile(r'(\[\[package\]\]\nname = "[^"]+"\nversion = ")([^"]+)("\n)(?!source = )')
UNRELEASED = re.compile(r"^## \[Unreleased\][ \t]*\n(.*?)(?=^## |\Z)", re.M | re.S)


def parse(version: str) -> tuple[int, ...]:
    """Split a plain X.Y.Z version; the MSI installer accepts nothing else."""
    if not re.fullmatch(r"(0|[1-9]\d*)(\.(0|[1-9]\d*)){2}", version):
        sys.exit(f"Version must look like 1.2.3, not {version!r}")
    return tuple(int(part) for part in version.split("."))


def bumped(version: str, bump: str) -> str:
    major, minor, patch = parse(version)
    if bump == "major":
        return f"{major + 1}.0.0"
    if bump == "minor":
        return f"{major}.{minor + 1}.0"
    return f"{major}.{minor}.{patch + 1}"


def read(name: str) -> str:
    return (ROOT / name).read_text(encoding="utf-8")


def write(path: Path, text: str) -> None:
    path.write_text(text, encoding="utf-8", newline="\n")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--bump", choices=["patch", "minor", "major"], default="patch")
    parser.add_argument("--version", default="", help="exact version, instead of --bump")
    parser.add_argument("--notes", type=Path, default=ROOT / "target" / "release-notes.md")
    args = parser.parse_args()

    cargo, lock, changelog = read("Cargo.toml"), read("Cargo.lock"), read("CHANGELOG.md")

    found = CARGO_VERSION.search(cargo)
    if not found:
        sys.exit("No [workspace.package] version in Cargo.toml")
    current = found[2]
    version = args.version.strip().removeprefix("v") or bumped(current, args.bump)
    if parse(version) < parse(current):
        sys.exit(f"Version {version} is older than the current {current}")
    tag = f"v{version}"
    if subprocess.run(["git", "tag", "--list", tag], cwd=ROOT, capture_output=True, text=True, check=True).stdout:
        sys.exit(f"{tag} is already released")

    section = UNRELEASED.search(changelog)
    if not section:
        sys.exit('No "## [Unreleased]" section in CHANGELOG.md')
    notes = section[1].strip()
    # Headings and comments alone are not release notes.
    if not re.sub(r"<!--.*?-->|^#+ [^\n]*$", "", notes, flags=re.M | re.S).strip():
        sys.exit('Nothing under "Unreleased" in CHANGELOG.md; add release notes first')

    today = datetime.datetime.now(datetime.timezone.utc).date().isoformat()
    dated = f"## [Unreleased]\n\n## [{version}] - {today}\n\n{notes}\n"
    rest = changelog[section.end() :]
    write(ROOT / "CHANGELOG.md", changelog[: section.start()] + dated + (f"\n{rest}" if rest else ""))
    write(ROOT / "Cargo.toml", CARGO_VERSION.sub(rf"\g<1>{version}\g<3>", cargo, count=1))
    write(ROOT / "Cargo.lock", LOCK_VERSION.sub(rf"\g<1>{version}\g<3>", lock))
    args.notes.parent.mkdir(parents=True, exist_ok=True)
    write(args.notes, notes + "\n")

    print(f"{current} -> {version}\n\n{notes}")
    if output := os.environ.get("GITHUB_OUTPUT"):
        with open(output, "a", encoding="utf-8") as file:
            file.write(f"version={version}\n")


if __name__ == "__main__":
    main()
