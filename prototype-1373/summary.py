"""One table of stability.sh's results: each path and variant's held part and,
where scored, its moving part against the converged reference.
Usage: python3 prototype-1373/summary.py <stability.sh output directory>..."""

import csv
import pathlib
import statistics
import sys

STEP_SIZE = 0.01
print("| path | variant | held largest | last held step | off settled | last off settled | moving rmse | worst p99 | largest | pairs over 0.05 | median pair's largest |")
print("|---|---|---:|---|---:|---|---:|---:|---:|---:|---:|")
for root in map(pathlib.Path, sys.argv[1:]):
    for table in sorted(root.glob("*/*/table.md")):
        variant_directory = table.parent
        motion_path, variant = variant_directory.parent.name, variant_directory.name
        lines = table.read_text().splitlines()
        held_lines = [line for line in lines if "| held |" in line]
        if not held_lines:
            continue
        held = held_lines[0].strip("|").split("|")
        held_largest, last_step = held[5].strip(), held[6].strip()
        settling = [line.strip("|").split("|") for line in lines if "| held, off settled |" in line]
        off_settled, last_off = (settling[0][5].strip(), settling[0][6].strip()) if settling else ("", "")
        converged = [line for line in lines if "converged reference" in line]
        moving = ["", "", "", "", ""]
        if converged:
            cells = converged[0].strip("|").split("|")
            series = variant_directory / f"{motion_path}-converged.csv"
            with series.open() as file:
                largest = [float(row["largest"]) for row in csv.DictReader(file)]
            moving = [
                cells[3].strip(),
                cells[4].strip(),
                cells[5].strip(),
                str(sum(value > 0.05 for value in largest)),
                f"{statistics.median(largest):.6f}",
            ]
        print(f"| {motion_path} | {variant} | {held_largest} | {last_step} | {off_settled} | {last_off} | " + " | ".join(moving) + " |")
