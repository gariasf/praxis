"""Medians per variant and round from rounds.sh's results, and each
variant's difference from the sky off in the same round: table.py <results directory>."""
import json
import pathlib
import re
import statistics
import sys

results = pathlib.Path(sys.argv[1])
PASSES = ["lit_pass", "probe_update"]


def figures(path):
    data = json.loads(path.read_text())
    passes = data["gpu_pass_microseconds"]
    row = {"gpu_frame": data["gpu_frame_microseconds"]["median"], "gate": data["gate_microseconds"]["median"]}
    for name in PASSES:
        row[name] = (passes.get(name) or {}).get("median", 0.0)
    row["quiet"] = data["provenance"].get("quiet")
    row["render_targets_bytes"] = data["gpu_memory_bytes_by_kind"]["render_targets"]
    precompute = re.search(r"precompute_ms=([0-9.]+)", (path.parent / "log.txt").read_text())
    row["precompute_ms"] = float(precompute.group(1)) if precompute else None
    return row


rows = {}
for scene_file in sorted(results.glob("round-*/*/world.json")):
    round_name, variant = scene_file.parts[-3], scene_file.parts[-2]
    rows[(variant, round_name)] = figures(scene_file)

columns = ["gpu_frame", "gate", *PASSES]
print("world: medians in µs per run; delta is the GPU frame over the sky off in the same round")
print("| variant | round | " + " | ".join(columns) + " | quiet | delta |")
print("|---|---|" + "---:|" * (len(columns) + 2))
deltas, memory, precomputes = {}, {}, {}
for (variant, round_name), row in sorted(rows.items()):
    off = rows.get(("off", round_name))
    delta = row["gpu_frame"] - off["gpu_frame"] if off else float("nan")
    if variant != "off" and off:
        deltas.setdefault(variant, []).append(delta)
        memory[variant] = row["render_targets_bytes"] - off["render_targets_bytes"]
    if row["precompute_ms"] is not None:
        precomputes.setdefault(variant, []).append(row["precompute_ms"])
    cells = " | ".join(f"{row[column]:,.0f}" for column in columns)
    print(f"| {variant} | {round_name} | {cells} | {row['quiet']} | {delta:+,.0f} |")
print()
for variant, values in sorted(deltas.items()):
    line = (
        f"{variant}: GPU frame over the sky off, median of {len(values)} rounds {statistics.median(values):+,.0f} µs"
        f" (range {min(values):+,.0f} to {max(values):+,.0f}); tables {memory[variant]:,} bytes"
    )
    if variant in precomputes:
        line += f"; precompute {statistics.median(precomputes[variant]):,.0f} ms"
    print(line)

print()
print("tables alone, µs for a frame's, one submission of 200 repeats: median of the rounds (each round's)")
timed = {}
for timing in sorted(results.glob("round-*/tables-*.txt")):
    model = timing.stem.removeprefix("tables-")
    for line in timing.read_text().splitlines():
        name = re.sub(r" ?(table=\S+ )?(repeats=\d+ )?(microseconds|precompute_ms)=[0-9.]+", "", line).strip()
        table = re.search(r'table="(\w+)"', line)
        figure = re.search(r"(microseconds|precompute_ms)=([0-9.]+)", line)
        label = table.group(1) if table else f"{name} ({figure.group(1)})"
        timed.setdefault((model, label), []).append(float(figure.group(2)))
for (model, label), values in timed.items():
    print(f"{model} {label}: {statistics.median(values):,.1f} ({', '.join(f'{value:,.1f}' for value in values)})")
