# SPDX-License-Identifier: MIT
"""The sky prototype's error in EV: a Praxis capture of the `hdr-log` buffer
view, exposed luminance as log2 + 40 over 64 in red, green and blue's 24 bits,
against a Cycles render of the same view, exposed linear Rec. 709 colour in
an OpenEXR file, over named rectangles of pixels. For each, the mean exposed
luminance of both and the error, log2 of Praxis's over Cycles'. Prints one
JSON object per region.

    blender -b --factory-startup --python-exit-code 1 --python ev_regions.py --
        <praxis hdr-log png> <cycles exr> <name>:<x>,<y>,<width>,<height> ...

Rectangles count from the top-left pixel. Both images are the same size.
"""

import json
import sys

import bpy
import numpy as np

LUMINANCE = np.array([0.2126, 0.7152, 0.0722])


def pixels(path):
    """The image at `path` as rows from the top, RGBA floats, unconverted."""
    image = bpy.data.images.load(path)
    image.colorspace_settings.name = "Non-Color"
    width, height = image.size
    values = np.empty(width * height * 4, dtype=np.float32)
    image.pixels.foreach_get(values)
    return values.reshape(height, width, 4)[::-1]


def praxis_luminance(path):
    rgba = np.rint(pixels(path)[..., :3].astype(np.float64) * 255.0)
    level = rgba[..., 0] * 65536.0 + rgba[..., 1] * 256.0 + rgba[..., 2]
    unit = level / 16777215.0
    luminance = np.exp2(unit * 64.0 - 40.0)
    return np.where(level == 0, 0.0, luminance)


def cycles_luminance(path):
    return pixels(path)[..., :3].astype(np.float64) @ LUMINANCE


def main():
    argv = sys.argv[sys.argv.index("--") + 1 :]
    praxis = praxis_luminance(argv[0])
    cycles = cycles_luminance(argv[1])
    if praxis.shape != cycles.shape:
        sys.exit(f"sizes differ: {praxis.shape} and {cycles.shape}")
    for region in argv[2:]:
        name, rectangle = region.split(":")
        x, y, width, height = (int(value) for value in rectangle.split(","))
        ours = praxis[y : y + height, x : x + width]
        theirs = cycles[y : y + height, x : x + width]
        mean_ours, mean_theirs = float(ours.mean()), float(theirs.mean())
        error = float(np.log2(mean_ours / mean_theirs)) if mean_ours > 0 and mean_theirs > 0 else None
        print(
            json.dumps(
                {
                    "region": name,
                    "rectangle": [x, y, width, height],
                    "praxis_exposed_luminance": mean_ours,
                    "cycles_exposed_luminance": mean_theirs,
                    "error_ev": error,
                }
            )
        )


main()
