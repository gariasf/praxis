# SPDX-License-Identifier: MIT
"""Tiles display images of one size two across, each shrunk by a whole
factor, its pixels averaged in boxes: the sky prototype's views beside
Cycles' for the resolution comment. Values pass through untouched, so
encoded sRGB is averaged as stored.

    blender -b --factory-startup --python-exit-code 1 --python montage.py --
        <output png> <factor> <png> ...
"""
import os
import sys

import bpy
import numpy as np


def load(path):
    image = bpy.data.images.load(os.path.abspath(path))
    image.colorspace_settings.name = "Non-Color"
    width, height = image.size
    pixels = np.empty(width * height * 4, np.float32)
    image.pixels.foreach_get(pixels)
    bpy.data.images.remove(image)
    return pixels.reshape(height, width, 4)[:, :, :3]


def save(rgb, path):
    height, width, _ = rgb.shape
    image = bpy.data.images.new(os.path.basename(path), width, height, alpha=False)
    image.colorspace_settings.name = "Non-Color"
    rgba = np.ones((height, width, 4), np.float32)
    rgba[:, :, :3] = np.clip(rgb, 0.0, 1.0)
    image.pixels.foreach_set(rgba.ravel())
    image.filepath_raw = os.path.abspath(path)
    image.file_format = "PNG"
    image.save()
    bpy.data.images.remove(image)


def shrunk(rgb, factor):
    height, width, _ = rgb.shape
    return rgb[: height - height % factor, : width - width % factor].reshape(
        height // factor, factor, width // factor, factor, 3
    ).mean(axis=(1, 3))


def main():
    arguments = sys.argv[sys.argv.index("--") + 1 :]
    output, factor, paths = arguments[0], int(arguments[1]), arguments[2:]
    tiles = [shrunk(load(path), factor) for path in paths]
    if len(tiles) % 2:
        tiles.append(np.zeros_like(tiles[0]))
    # Blender's rows run bottom-up: the first pair goes on top.
    rows = [np.concatenate(tiles[index : index + 2], axis=1) for index in range(0, len(tiles), 2)]
    save(np.concatenate(rows[::-1], axis=0), output)


main()
