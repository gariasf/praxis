"""One PNG a place: 2x crops of each variant's HDR view and, last, of Cycles, three to a row, in reading order as named,
each brightened by its place's gain and put through the display transform.
Usage: blender -b --factory-startup --python-exit-code 1 --python crops.py --
       <kept Cycles directory> <captures directory> <output directory> <variant>..."""
import os
import sys

import numpy as np

PLACES = {
    "car": ("town", 300, 1780, 960, 320, 240, 1.0),
    "tree-wall": ("town", 59, 300, 460, 320, 300, 4.0),
    "room-b-box": ("house", 1320, 2060, 560, 320, 300, 4.0),
    "room-b-corner": ("house", 1320, 560, 440, 320, 300, 1.0),
    "far-background": ("town", 300, 1660, 260, 320, 300, 1.0),
}
arguments = sys.argv[sys.argv.index("--") + 1:]
kept, captures, output, variants = arguments[0], arguments[1], arguments[2], arguments[3:]
root = os.path.abspath(f"{os.path.dirname(os.path.abspath(__file__))}/../..")
compare_path = f"{root}/scripts/cycles-reference/compare.py"
compare = {"__name__": "compare", "__file__": compare_path}
exec(compile(open(compare_path).read().split('if __name__ == "__main__"')[0], compare_path, "exec"), compare)
os.makedirs(output, exist_ok=True)
loaded = {}
for place, (scene, frame, x, y, width, height, gain) in PLACES.items():
    crops = []
    for variant in [*variants, None]:
        path = f"{captures}/{variant}/{scene}-frame-{frame}.png" if variant else f"{kept}/{scene}-frame-{frame}/cycles.exr"
        if path not in loaded:
            loaded[path] = compare["load"](path)
        crop = loaded[path][y:y + height, x:x + width]
        linear = np.clip(gain * (compare["srgb_decode"](crop) if variant else crop), 0.0, 1.0)
        crops.append(np.pad(compare["display"](linear).repeat(2, 0).repeat(2, 1), ((0, 8), (0, 8), (0, 0)), constant_values=1.0))
    while len(crops) % 3:
        crops.append(np.ones_like(crops[0]))
    rows = [np.concatenate(crops[start:start + 3], 1) for start in range(0, len(crops), 3)]
    compare["save"](np.concatenate(rows, 0), f"{output}/{place}.png")
