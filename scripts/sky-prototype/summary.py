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

STAGES = ["sky_transmittance", "sky_multiple_scattering", "sky_view", "sky_aerial_perspective", "sky_lighting"]
PASSES = STAGES + ["sky_rebuild", "lit_pass", "probe_update", "tonemapping_pass"]
REPEATS = 8


def figures(path):
    with open(path) as file:
        record = json.load(file)
    passes = record["gpu_pass_microseconds"]
    values = {name: passes.get(name, {}).get("median", 0.0) for name in PASSES}
    rebuild = passes.get("sky_rebuild", {})
    values.update(
        gpu_frame=record["gpu_frame_microseconds"]["median"],
        sky_rebuild_p95=rebuild.get("p95", 0.0),
        sky_rebuild_maximum=rebuild.get("maximum", 0.0),
        gpu_memory_bytes=float(record["gpu_memory_bytes"]),
    )
    identity = (record["adapter"], record["backend"], record["provenance"]["commit"])
    return values, identity


def main():
    results = sys.argv[1]
    runs = {}
    identities = set()
    for round_name in sorted(os.listdir(results)):
        round_directory = os.path.join(results, round_name)
        if not round_name.startswith("round-") or not os.path.isdir(round_directory):
            continue
        for variant in sorted(os.listdir(round_directory)):
            path = os.path.join(round_directory, variant, "world.json")
            if os.path.exists(path):
                values, identity = figures(path)
                runs.setdefault(variant, []).append(values)
                if variant != "main":
                    identities.add(identity)
    print("adapter, backend, branch commit:", sorted(identities))

    variants = {
        variant: {key: statistics.median(record[key] for record in records) for key in records[0]}
        for variant, records in runs.items()
    }
    keys = ["gpu_frame"] + PASSES + ["sky_rebuild_p95", "sky_rebuild_maximum", "gpu_memory_bytes"]
    print("variant rounds " + " ".join(keys))
    for variant in sorted(variants):
        print(variant, len(runs[variant]), " ".join(f"{variants[variant][key]:.1f}" for key in keys))

    def get(variant, key):
        return variants[variant][key] if variant in variants else None

    def difference(first, second, key, divisor=1):
        a, b = get(first, key), get(second, key)
        return None if a is None or b is None else (a - b) / divisor

    rows = []
    for model in ("s1", "s2", "s3"):
        for stage in STAGES:
            rows.append((f"{model} {stage}", get(model, stage)))
        stages = [get(model, stage) for stage in STAGES]
        rows += [
            (f"{model} tables, every frame (the stages' sum)", None if None in stages else sum(stages)),
            (f"{model} whole frame (gpu frame, {model} less off)", difference(model, "off", "gpu_frame")),
            (f"{model} GPU memory bytes ({model} less off)", difference(model, "off", "gpu_memory_bytes")),
        ]
    rows += [
        ("sky draw, sky view per pixel, as s1 and s3 (lit_pass, s1-draw-x8 less s1-tables, over 8)", difference("s1-draw-x8", "s1-tables", "lit_pass", REPEATS)),
        ("sky draw, Bruneton's table per pixel, s2 (lit_pass, s2-draw-x8 less s1-tables, over 8)", difference("s2-draw-x8", "s1-tables", "lit_pass", REPEATS)),
        ("A1 lookup (lit_pass, s1-aerial-x8 less s1-tables, over 8)", difference("s1-aerial-x8", "s1-tables", "lit_pass", REPEATS)),
        ("P1 Probe misses (probe_update, s1-probes-x8 less s1-tables, over 8)", difference("s1-probes-x8", "s1-tables", "probe_update", REPEATS)),
        ("a full-screen pass, for A2: the tonemapping pass (s1-tables)", get("s1-tables", "tonemapping_pass")),
        ("s1 draw and A1, sky filling the frame (lit_pass, s1-up less off-up)", difference("s1-up", "off-up", "lit_pass")),
        ("s2 draw and A1, sky filling the frame (lit_pass, s2-up less off-up)", difference("s2-up", "off-up", "lit_pass")),
        ("s2 rebuild slice, median (s2-rebuild)", get("s2-rebuild", "sky_rebuild")),
        ("s2 rebuild slice, p95 (s2-rebuild)", get("s2-rebuild", "sky_rebuild_p95")),
        ("s2 rebuild slice, maximum (s2-rebuild)", get("s2-rebuild", "sky_rebuild_maximum")),
        ("s2 whole frame while rebuilding (gpu frame, s2-rebuild less off)", difference("s2-rebuild", "off", "gpu_frame")),
        ("s2 whole rebuild in one frame (s2-whole)", get("s2-whole", "sky_rebuild")),
        ("the prototype with the sky off, against main (gpu frame, off less main)", difference("off", "main", "gpu_frame")),
    ]
    print()
    print("cost: medians of rounds, then their differences")
    for name, value in rows:
        print(f"{name}: {'n/a' if value is None else f'{value:.1f}'}")


if __name__ == "__main__":
    main()
