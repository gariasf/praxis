"""Prints the ray cost tables from a turn's bench runs, so no figure is
typed by hand: `python3 bench_tables.py <turn directory>`. A row a measure, a
column a form, each cell the rounds' medians lowest to highest, then the
range of the difference from the unchanged run of the same round.
"""
import glob
import json
import os
import re
import sys

turn = sys.argv[1]
MEASURES = (
    ("GPU frame", lambda data: data["gpu_frame_microseconds"]["median"]),
    ("GPU frame p99", lambda data: data["gpu_frame_microseconds"]["p99"]),
    ("GPU frame maximum", lambda data: data["gpu_frame_microseconds"]["maximum"]),
    ("shadow_mask_pass", lambda data: data["gpu_pass_microseconds"]["shadow_mask_pass"]["median"]),
    ("probe_update", lambda data: data["gpu_pass_microseconds"]["probe_update"]["median"]),
    ("lit_pass", lambda data: data["gpu_pass_microseconds"]["lit_pass"]["median"]),
    ("CPU frame", lambda data: data["cpu_frame_microseconds"]["median"]),
    ("static_tlas_update, CPU", lambda data: data["cpu_time_microseconds"]["static_tlas_update"]["median"]),
    ("static_tlas_update, CPU maximum", lambda data: data["cpu_time_microseconds"]["static_tlas_update"]["maximum"]),
    ("acceleration structures, MiB", lambda data: data["gpu_memory_bytes_by_kind"]["acceleration_structures"] / 2**20),
    ("static Instances left out", lambda data: data["static_instances_left_out"]),
)

runs = {}
for directory in sorted(glob.glob(os.path.join(turn, "bench-*-*"))):
    match = re.fullmatch(r"bench-(.+)-(\d+)", os.path.basename(directory))
    if not match or not os.path.isdir(directory):
        continue
    for path in glob.glob(os.path.join(directory, "*.json")):
        data = json.load(open(path))
        runs.setdefault(data["scene"], {}).setdefault(match.group(1), {})[int(match.group(2))] = data

for scene, splits in sorted(runs.items()):
    names = sorted(splits, key=lambda name: (name != "none", name))
    print(f"### {scene}\n")
    print("| µs, rounds' medians | " + " | ".join(names) + " |")
    print("|---|" + "---:|" * len(names))
    for label, measure in MEASURES:
        cells = []
        for name in names:
            values = {round_: measure(data) for round_, data in splits[name].items()}
            cell = " / ".join(f"{value:,.1f}" for value in sorted(values.values()))
            if name != "none" and "none" in splits:
                differences = [
                    value - measure(splits["none"][round_])
                    for round_, value in values.items()
                    if round_ in splits["none"]
                ]
                if differences:
                    cell += f" ({min(differences):+,.1f} to {max(differences):+,.1f})"
            cells.append(cell)
        print(f"| {label} | " + " | ".join(cells) + " |")
    quiet = {name: [data["provenance"]["quiet"] for data in splits[name].values()] for name in names}
    print(f"\nquiet tags: {quiet}\n")
