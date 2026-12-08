# SPDX-License-Identifier: MIT
"""Summarises rounds.sh's results: each variant's figures as the median of
its rounds, then each option's cost from the differences rounds.sh's header
names. Microseconds of GPU time, bytes of GPU memory.

    python3 summary.py <results directory>
"""
import json
import os
import statistics
import sys


def figures(path):
    with open(path) as file:
        record = json.load(file)
    passes = record["gpu_pass_microseconds"]

    def median(name):
        return passes[name]["median"] if name in passes else 0.0

    return {
        "gpu_frame": record["gpu_frame_microseconds"]["median"],
        "gpu_frame_p95": record["gpu_frame_microseconds"]["p95"],
        "sky_tables": median("sky_tables"),
        "sky_rebuild": median("sky_rebuild"),
        "sky_rebuild_p95": passes.get("sky_rebuild", {}).get("p95", 0.0),
        "sky_rebuild_maximum": passes.get("sky_rebuild", {}).get("maximum", 0.0),
        "lit_pass": median("lit_pass"),
        "probe_update": median("probe_update"),
        "gpu_memory_bytes": record["gpu_memory_bytes"],
        "adapter": record["adapter"],
        "backend": record["backend"],
        "commit": record["provenance"]["commit"],
    }


def main():
    results = sys.argv[1]
    runs = {}
    for round_name in sorted(os.listdir(results)):
        round_directory = os.path.join(results, round_name)
        if not round_name.startswith("round-") or not os.path.isdir(round_directory):
            continue
        for variant in sorted(os.listdir(round_directory)):
            path = os.path.join(round_directory, variant, "world.json")
            if os.path.exists(path):
                runs.setdefault(variant, []).append(figures(path))

    variants = {}
    for variant, records in runs.items():
        summary = {key: statistics.median(record[key] for record in records) for key in records[0] if key not in ("adapter", "backend", "commit")}
        summary["rounds"] = len(records)
        variants[variant] = summary
    adapters = {(record["adapter"], record["backend"]) for records in runs.values() for record in records}
    commits = {record["commit"] for variant, records in runs.items() if variant != "main" for record in records}
    print(f"adapters {sorted(adapters)}; branch commits {sorted(commits)}")

    keys = ["rounds", "gpu_frame", "gpu_frame_p95", "sky_tables", "sky_rebuild", "sky_rebuild_p95", "sky_rebuild_maximum", "lit_pass", "probe_update", "gpu_memory_bytes"]
    print("variant " + " ".join(keys))
    for variant, summary in sorted(variants.items()):
        print(variant, " ".join(f"{summary[key]:.1f}" if isinstance(summary[key], float) else str(summary[key]) for key in keys))

    def get(variant, key):
        return variants[variant][key] if variant in variants else None

    def difference(first, second, key):
        a, b = get(first, key), get(second, key)
        return None if a is None or b is None else a - b

    print()
    print("cost (median of rounds; differences of medians)")
    rows = []
    for model in ("s1", "s2", "s3"):
        rows += [
            (f"{model} tables, every frame", get(f"{model}-tables", "sky_tables")),
            (f"{model} sky draw (lit_pass, draw less tables)", difference(f"{model}-draw", f"{model}-tables", "lit_pass")),
            (f"{model} sky draw and A1, sky filling the frame (lit_pass, up less off-up)", difference(f"{model}-up", "off-up", "lit_pass")),
            (f"{model} whole frame (gpu frame, model less off)", difference(model, "off", "gpu_frame")),
            (f"{model} memory bytes (model less off)", difference(model, "off", "gpu_memory_bytes")),
        ]
    rows += [
        ("s2 rebuild slice median", get("s2-rebuild", "sky_rebuild")),
        ("s2 rebuild slice p95", get("s2-rebuild", "sky_rebuild_p95")),
        ("s2 rebuild slice maximum", get("s2-rebuild", "sky_rebuild_maximum")),
        ("A1 aerial perspective (lit_pass, s1-aerial less s1-tables)", difference("s1-aerial", "s1-tables", "lit_pass")),
        ("P1 Probe misses (probe_update, s1-probes less s1-tables)", difference("s1-probes", "s1-tables", "probe_update")),
        ("sky off on the branch against main (gpu frame)", difference("off", "main", "gpu_frame")),
    ]
    for name, value in rows:
        print(f"{name}: {'n/a' if value is None else f'{value:.1f}'}")


if __name__ == "__main__":
    main()
