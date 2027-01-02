"""What each form adds over `main`, from the reports rounds.sh wrote: the median over the rounds of each row's median,
and in brackets the least and most a round's own difference from `main` came to.
Usage: python3 scripts/prototype-1308/costs.py <rounds.sh results directory>"""

import collections
import pathlib
import re
import statistics
import sys

ROWS = ["GPU frame", "Gate, rays off", "`lit_pass`", "`depth_prepass`"]


def medians(report):
    scene = None
    for line in report.read_text(encoding="utf-8").splitlines():
        if title := re.match(r"\*\*(\w[\w-]*)\*\* on (.*?), release", line):
            scene = title.group(1)
            yield scene, "adapter", title.group(2)
        cells = [cell.strip() for cell in line.split("|")]
        if scene and len(cells) > 6 and cells[1] in ROWS:
            yield scene, cells[1], float(cells[2].replace(",", ""))


for backend in sorted(path for path in pathlib.Path(sys.argv[1]).iterdir() if path.is_dir()):
    found, adapters = collections.defaultdict(dict), {}
    for report in backend.glob("*.md"):
        variant, round_number = report.stem.rsplit("-", 1)
        for scene, row, value in medians(report):
            if row == "adapter":
                adapters[scene] = value
            else:
                found[scene, row, variant].setdefault(round_number, value)
    for scene in sorted(adapters):
        print(f"\n**{scene}** on {adapters[scene]}, {backend.name}, µs\n")
        print("| Form | " + " | ".join(f"{row} | Δ" for row in ROWS) + " |\n|---|" + "---:|---:|" * len(ROWS))
        variants = sorted({variant for named, _, variant in found if named == scene}, key=lambda name: (name != "main", name))
        for variant in variants:
            cells = [variant]
            for row in ROWS:
                rounds, main = found[scene, row, variant], found[scene, row, "main"]
                differences = [value - main[number] for number, value in rounds.items() if number in main]
                cells.append(f"{statistics.median(rounds.values()):,.0f}" if rounds else "-")
                cells.append(
                    f"{statistics.median(differences):+,.0f} [{min(differences):+,.0f}, {max(differences):+,.0f}]"
                    if differences and variant != "main" else "-")
            print("| " + " | ".join(cells) + " |")
