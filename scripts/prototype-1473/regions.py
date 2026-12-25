"""EV of each variant's HDR views over Cycles, per region of scripts/gallery.sh, as a markdown table.
Usage: blender -b --factory-startup --python-exit-code 1 --python regions.py --
       <kept Cycles directory> <captures directory> <variant>...
A variant is a directory of <scene>-frame-<n>.png HDR views; a frame it lacks reads as a dash."""
import json
import os
import re
import sys

import numpy as np

arguments = sys.argv[sys.argv.index("--") + 1:]
kept, captures, variants = arguments[0], arguments[1], arguments[2:]
root = os.path.abspath(f"{os.path.dirname(os.path.abspath(__file__))}/../..")
compare_path = f"{root}/scripts/cycles-reference/compare.py"
compare = {"__name__": "compare", "__file__": compare_path}
exec(compile(open(compare_path).read().split('if __name__ == "__main__"')[0], compare_path, "exec"), compare)
table = re.search(r'regions="\\\n(.*?)"', open(f"{root}/scripts/gallery.sh").read(), re.S).group(1)
regions = [line.split() for line in table.splitlines()]

cache_path = f"{captures}/cycles-means.json"
cycles_means = json.load(open(cache_path)) if os.path.exists(cache_path) else {}
missing = [region for region in regions if " ".join(region[:6]) not in cycles_means]
for frame in sorted({(region[0], region[1]) for region in missing}):
    image = compare["load"](f"{kept}/{frame[0]}-frame-{frame[1]}/cycles.exr") @ compare["REC709_LUMINANCE"]
    for region in missing:
        if (region[0], region[1]) == frame:
            x, y, width, height = map(int, region[2:6])
            cycles_means[" ".join(region[:6])] = float(image[y:y + height, x:x + width].mean())
json.dump(cycles_means, open(cache_path, "w"))

readings = {}
for variant in variants:
    for scene, frame in sorted({(region[0], region[1]) for region in regions}):
        path = f"{captures}/{variant}/{scene}-frame-{frame}.png"
        if not os.path.exists(path):
            continue
        image = compare["srgb_decode"](compare["load"](path)) @ compare["REC709_LUMINANCE"]
        for region in regions:
            if (region[0], region[1]) == (scene, frame):
                x, y, width, height = map(int, region[2:6])
                mean = image[y:y + height, x:x + width].mean()
                readings[variant, " ".join(region[:6])] = np.log2(mean / cycles_means[" ".join(region[:6])])
print("ROW | Patch | " + " | ".join(variants) + " |")
print("ROW |---|" + "---:|" * len(variants))
for region in regions:
    key = " ".join(region[:6])
    cells = [f"{readings[variant, key]:+.2f}" if (variant, key) in readings else "-" for variant in variants]
    print(f"ROW | `{region[0]}` {region[1]} {region[7]} | " + " | ".join(cells) + " |")
