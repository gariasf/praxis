"""The wall beside `town` 59's tree, by distance from the tree's edge: each variant's EV over Cycles, so that a halo
reads as a dip near the edge. Cycles' fireflies, over ten times the band's median, are left out.
Usage: blender -b --factory-startup --python-exit-code 1 --python halo.py -- <kept Cycles directory> <captures directory> <variant>..."""
import os
import sys

import numpy as np

arguments = sys.argv[sys.argv.index("--") + 1:]
kept, captures, variants = arguments[0], arguments[1], arguments[2:]
root = os.path.abspath(f"{os.path.dirname(os.path.abspath(__file__))}/../..")
compare_path = f"{root}/scripts/cycles-reference/compare.py"
compare = {"__name__": "compare", "__file__": compare_path}
exec(compile(open(compare_path).read().split('if __name__ == "__main__"')[0], compare_path, "exec"), compare)

ROWS = range(614, 642)
BANDS = [(3, 8), (8, 15), (15, 25), (25, 40), (40, 60)]


def tree_edge(row):
    return 444.0 - (row - 603) * 0.876


def band_mean(image, nearest, furthest):
    pixels = np.concatenate([image[row, int(tree_edge(row)) - furthest:int(tree_edge(row)) - nearest] for row in ROWS])
    return pixels[pixels < 10 * np.median(pixels)].mean()


reference = compare["load"](f"{kept}/town-frame-59/cycles.exr") @ compare["REC709_LUMINANCE"]
print("ROW | Pixels from the tree's edge | " + " | ".join(f"{nearest} to {furthest}" for nearest, furthest in BANDS) + " |")
print("ROW |---|" + "---:|" * len(BANDS))
for variant in variants:
    image = compare["srgb_decode"](compare["load"](f"{captures}/{variant}/town-frame-59.png")) @ compare["REC709_LUMINANCE"]
    cells = [f"{np.log2(band_mean(image, *band) / band_mean(reference, *band)):+.2f}" for band in BANDS]
    print(f"ROW | {variant} | " + " | ".join(cells) + " |")
