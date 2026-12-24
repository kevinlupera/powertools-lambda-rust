"""Checks that the feature flags inline in examples/shop-core/template.yaml are the same as
examples/shop-core/config/features.json, so the SAM deploy and local runs use one document."""

import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TEMPLATE = ROOT / "examples" / "shop-core" / "template.yaml"
FEATURES = ROOT / "examples" / "shop-core" / "config" / "features.json"

lines = TEMPLATE.read_text().splitlines()
try:
    start = next(i for i, line in enumerate(lines) if line.strip() == "Content: |")
except StopIteration:
    sys.exit(f"{TEMPLATE}: no 'Content: |' block with the feature flags")
indent = len(lines[start]) - len(lines[start].lstrip()) + 2
block = []
for line in lines[start + 1 :]:
    if line.strip() and len(line) - len(line.lstrip()) < indent:
        break
    block.append(line[indent:])
inline = json.loads("\n".join(block))
bundled = json.loads(FEATURES.read_text())
if inline != bundled:
    sys.exit(
        "examples/shop-core/template.yaml and config/features.json have different feature "
        "flags; copy config/features.json into the template's FlagsVersion Content"
    )
print("shop template: feature flags match config/features.json")
