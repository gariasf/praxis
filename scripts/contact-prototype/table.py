"""Medians per variant and round from rounds.sh's results, and each form's
difference from main's in the same round: table.py <results directory>."""
import json
import pathlib
import statistics
import sys

results = pathlib.Path(sys.argv[1])
PASSES = ["contact_pass", "lit_pass", "shadow_mask_pass", "probe_update"]


def figures(path):
    data = json.loads(path.read_text())
    passes = data["gpu_pass_microseconds"]
    row = {"gpu_frame": data["gpu_frame_microseconds"]["median"], "gate": data["gate_microseconds"]["median"]}
    for name in PASSES:
        row[name] = (passes.get(name) or {}).get("median", 0.0)
    row["quiet"] = data["provenance"].get("quiet")
    return row


rows = {}
for scene_file in sorted(results.glob("*/*/*.json")):
    round_name, variant, scene = scene_file.parts[-3], scene_file.parts[-2], scene_file.stem
    rows[(scene, variant, round_name)] = figures(scene_file)

columns = ["gpu_frame", "gate", *PASSES]
for scene in sorted({key[0] for key in rows}):
    print(f"\n{scene}: medians in µs per run; delta is the GPU frame over main's in the same round")
    print("| variant | round | " + " | ".join(columns) + " | quiet | delta |")
    print("|---|---|" + "---:|" * (len(columns) + 2))
    deltas = {}
    for (row_scene, variant, round_name), row in sorted(rows.items()):
        if row_scene != scene:
            continue
        main = rows.get((scene, "main", round_name))
        delta = row["gpu_frame"] - main["gpu_frame"] if main else float("nan")
        if variant != "main" and main:
            deltas.setdefault(variant, []).append(delta)
        cells = " | ".join(f"{row[column]:,.0f}" for column in columns)
        print(f"| {variant} | {round_name} | {cells} | {row['quiet']} | {delta:+,.0f} |")
    for variant, values in sorted(deltas.items()):
        print(f"{scene} {variant}: GPU frame over main, median of {len(values)} rounds {statistics.median(values):+,.0f} µs (range {min(values):+,.0f} to {max(values):+,.0f})")
