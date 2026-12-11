"""Prints the traversal tables from probed `praxis traverse` CSVs, so no figure
is typed by hand: `python3 tables.py <label>=<csv>...`, a column per run in the
order given.
"""
import csv
import statistics
import sys

WARM_UP_FRAMES = 248
FRAME_BOUND_US = 16_667.0
PLACED_ABOVE_US = 12_000.0
NEIGHBOURS = 15
BUILD_SIZE_BOUNDS_MIB = (0, 8, 12, 16, 64)
BUILD_ENTRY_BOUNDS = (0, 10_000, 50_000, 100_000, 200_000, 10**9)
RAY_PASSES = ("probe_update", "shadow_mask_pass", "lit_pass")


def pairs_of(text):
    return {name: float(value) for name, value in (pair.split("=") for pair in text.split())}


def percentile(values, fraction):
    ordered = sorted(values)
    return ordered[min(len(ordered) - 1, int(fraction * len(ordered)))]


class Run:
    def __init__(self, label, path):
        self.label = label
        self.rows = list(csv.DictReader(open(path)))
        self.gpu = [float(row["gpu_frame_us"]) for row in self.rows]
        self.cpu = [float(row["cpu_frame_us"]) for row in self.rows]
        self.build_time = [float(row["static_tlas_build_us"]) for row in self.rows]
        self.measured = range(WARM_UP_FRAMES, len(self.rows))
        self.judged = range(WARM_UP_FRAMES, len(self.rows) - NEIGHBOURS - 1)
        self.builds = [index for index in self.judged if self.build_time[index] > 0]
        self.build_set = set(self.builds)
        self.entries = [int(row["static_tlas_build_entries"]) for row in self.rows]
        self.merged = [int(row["merged_blas_geometries"]) for row in self.rows]
        self.merged_set = {index for index in self.judged if self.merged[index] > 0}
        self.slow = [index for index in self.measured if self.gpu[index] > PLACED_ABOVE_US]

    def excess(self, index):
        return self.gpu[index] - statistics.median(self.gpu[index - NEIGHBOURS : index + NEIGHBOURS + 1])

    def passes(self, index):
        return pairs_of(self.rows[index]["passes"])

    def span_maximum(self, column):
        frames = [index for index in self.measured if self.rows[index][column] == "true"]
        return max(self.gpu[index] for index in frames) if frames else None

    def placement(self):
        before = sum(index + 1 in self.build_set for index in self.slow)
        own = sum(index in self.build_set and index + 1 not in self.build_set for index in self.slow)
        beside = set(self.build_set) | {index - 1 for index in self.build_set}
        merged = sum(
            index not in beside and any(index + step in self.merged_set for step in (-1, 0, 1))
            for index in self.slow
        )
        return before, own, merged, len(self.slow) - before - own - merged


def table(header, lines, runs):
    print("| " + header + " | " + " | ".join(run.label for run in runs) + " |")
    print("|---|" + "---:|" * len(runs))
    for name, cell in lines:
        print(f"| {name} | " + " | ".join(cell(run) for run in runs) + " |")
    print()


def microseconds(value):
    return "—" if value is None else f"{value:,.1f}"


runs = [Run(*argument.split("=", 1)) for argument in sys.argv[1:]]

table(
    "`praxis traverse`",
    [
        ("CPU frame p99, µs", lambda run: microseconds(percentile([run.cpu[index] for index in run.measured], 0.99))),
        ("CPU frame maximum, µs", lambda run: microseconds(max(run.cpu[index] for index in run.measured))),
        ("GPU frame p99, µs", lambda run: microseconds(percentile([run.gpu[index] for index in run.measured], 0.99))),
        ("GPU frame maximum, µs", lambda run: microseconds(max(run.gpu[index] for index in run.measured))),
        ("Its frame", lambda run: str(max(run.measured, key=lambda index: run.gpu[index]))),
        ("Frames past 12 ms of GPU", lambda run: str(len(run.slow))),
        ("Frames past 16,667 µs of GPU", lambda run: str(sum(run.gpu[index] > FRAME_BOUND_US for index in run.measured))),
        ("Largest GPU frame of the hold, µs", lambda run: microseconds(run.span_maximum("holding"))),
        ("Of the Far field's fill, µs", lambda run: microseconds(run.span_maximum("far_field_filling"))),
        ("Of the Probes' fill, µs", lambda run: microseconds(run.span_maximum("probes_filling"))),
    ],
    runs,
)

table(
    "Static TLAS builds",
    [
        ("Builds submitted", lambda run: str(len(run.builds))),
        ("Most entries a build holds / median", lambda run: f"{max(run.entries[index] for index in run.builds):,} / {statistics.median([run.entries[index] for index in run.builds]):,.0f}"),
        ("Merged BLASes' geometries built: frames / geometries / most in a frame", lambda run: f"{len(run.merged_set)} / {sum(run.merged):,} / {max(run.merged):,}"),
        ("Frames past 12 ms: the frame before a build's submit / the frame that submits it / beside a merged BLAS's build / none", lambda run: " / ".join(str(count) for count in run.placement())),
        (
            "GPU frame before a build's submit, over the median of the 31 frames around it: median / p90 / most, µs",
            lambda run: " / ".join(
                f"{value:,.0f}"
                for value in (
                    statistics.median([run.excess(index - 1) for index in run.builds]),
                    percentile([run.excess(index - 1) for index in run.builds], 0.9),
                    max(run.excess(index - 1) for index in run.builds),
                )
            ),
        ),
        (
            "The same for the frame that submits it",
            lambda run: " / ".join(
                f"{value:,.0f}"
                for value in (
                    statistics.median([run.excess(index) for index in run.builds]),
                    percentile([run.excess(index) for index in run.builds], 0.9),
                    max(run.excess(index) for index in run.builds),
                )
            ),
        ),
        (
            "Frames more than 2 ms over that median / of them beside a build",
            lambda run: (lambda lone: f"{len(lone)} / {sum(index in run.build_set or index + 1 in run.build_set for index in lone)}")(
                [index for index in run.judged if run.excess(index) > 2000]
            ),
        ),
        (
            "Frames whose `dynamic_tlas_build` reads over 2 ms / of them submitting a static build",
            lambda run: (lambda long: f"{len(long)} / {sum(index in run.build_set for index in long)}")(
                [index for index in run.judged if run.passes(index).get("dynamic_tlas_build", 0.0) > 2000]
            ),
        ),
    ],
    runs,
)


def size_cell(run, low, high):
    found = [index for index in run.builds if low <= int(run.rows[index]["uploaded_bytes"]) / 2**20 < high]
    if not found:
        return "—"
    values = [run.excess(index - 1) for index in found]
    return f"{len(found)}: {statistics.median(values):,.0f} / {max(values):,.0f}"


def entries_cell(run, low, high):
    found = [index for index in run.builds if low <= run.entries[index] < high]
    if not found:
        return "—"
    values = [run.excess(index - 1) for index in found]
    return f"{len(found)}: {statistics.median(values):,.0f} / {max(values):,.0f}"


table(
    "Entries the build holds: builds, and the frame before over its neighbours, median / most, µs",
    [
        (f"{low:,} to {high:,}" if high < 10**9 else f"{low:,} and over", lambda run, low=low, high=high: entries_cell(run, low, high))
        for low, high in zip(BUILD_ENTRY_BOUNDS, BUILD_ENTRY_BOUNDS[1:])
    ],
    runs,
)

table(
    "Bytes the build's frame uploads, MiB: builds, and the frame before over its neighbours, median / most, µs",
    [
        (f"{low} to {high}" if high < 64 else f"{low} and over", lambda run, low=low, high=high: size_cell(run, low, high))
        for low, high in zip(BUILD_SIZE_BOUNDS_MIB, BUILD_SIZE_BOUNDS_MIB[1:])
    ],
    runs,
)


def pass_cell(run, name):
    before = [run.passes(index - 1).get(name, 0.0) for index in run.builds]
    calm = [run.passes(index - 8).get(name, 0.0) for index in run.builds]
    if not any(before):
        return "—"
    return f"{statistics.median(before):,.0f} / {max(before):,.0f} against {statistics.median(calm):,.0f} / {max(calm):,.0f}"


table(
    "Pass, the frame before a build's submit against eight frames before it: median / most, µs",
    [(f"`{name}`", lambda run, name=name: pass_cell(run, name)) for name in RAY_PASSES],
    runs,
)

print("Frames past 12 ms in every run:", sorted(set.intersection(*(set(run.slow) for run in runs))) if runs else [])
for run in runs:
    worst = max(run.measured, key=lambda index: run.gpu[index])
    passes, before = run.passes(worst), run.passes(worst - 1)
    stages = pairs_of(run.rows[worst]["stages"])
    print(
        f"{run.label}: frame {worst} GPU {run.gpu[worst]:,.1f}, passes' sum {sum(passes.values()):,.1f}, CPU {run.cpu[worst]:,.1f}; "
        + ", ".join(f"{name} {passes.get(name, 0.0):,.1f} against {before.get(name, 0.0):,.1f} the frame before" for name in RAY_PASSES)
        + f"; Chunks loaded {run.rows[worst]['chunks_loaded']}, largest stages "
        + ", ".join(f"{name} {value:,.0f}" for name, value in sorted(stages.items(), key=lambda item: -item[1])[:3])
    )
    cpu_of_slow = [run.cpu[index] for index in run.slow]
    if cpu_of_slow:
        print(f"  CPU frame of the frames past 12 ms: {min(cpu_of_slow):,.1f} to {max(cpu_of_slow):,.1f}; Chunks loaded in them: {sum(int(run.rows[index]['chunks_loaded']) for index in run.slow)}")
    print(f"  acceleration structures, most MiB: {max(int(row['acceleration_structure_bytes']) for row in run.rows) / 2**20:,.1f}")
