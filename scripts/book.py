"""Builds the mdBook sources in docs/src from README.md, one chapter per "## " section, so the
README stays the single source of the guide. Run it before `mdbook build docs`."""

import re
import shutil
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SRC = ROOT / "docs" / "src"
LANDING = ROOT / "docs" / "site" / "index.html"
INTRO = {"Goal", "Status"}
REPO = "https://github.com/kevinlupera/powertools-lambda-rust/blob/main/"


def slug(title: str) -> str:
    return re.sub(r"[^a-z0-9]+", "-", title.lower()).strip("-")


def fix_links(text: str) -> str:
    # Links to files in the repository point to GitHub, since the book holds only the README.
    return re.sub(r"\]\((?!https?://|#|mailto:)([^)]+)\)", lambda m: f"]({REPO}{m.group(1)})", text)


def main() -> None:
    readme = (ROOT / "README.md").read_text()
    parts = re.split(r"^## (.+)$", readme, flags=re.MULTILINE)
    head, sections = parts[0], list(zip(parts[1::2], parts[2::2]))
    if SRC.exists():
        shutil.rmtree(SRC)
    SRC.mkdir(parents=True)
    intro = head
    chapters = []
    for title, body in sections:
        if title in INTRO:
            intro += f"## {title}\n{body}"
        else:
            name = f"{slug(title)}.md"
            (SRC / name).write_text(fix_links(f"# {title}\n{body}"))
            chapters.append((title, name))
    (SRC / "introduction.md").write_text(fix_links(intro))
    summary = ["# Summary", "", "[Introduction](introduction.md)", ""]
    summary += [f"- [{title}]({name})" for title, name in chapters]
    (SRC / "SUMMARY.md").write_text("\n".join(summary) + "\n")
    # mdBook copies non-Markdown files last, so this replaces its generated front page.
    shutil.copy(LANDING, SRC / "index.html")
    print(f"docs/src: {len(chapters) + 1} chapters")


if __name__ == "__main__":
    main()
