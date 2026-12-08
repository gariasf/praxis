# SPDX-License-Identifier: MIT
"""A Reference scene that `praxis export-scene` wrote under a sky model,
rendered in Cycles under Blender's Sky Texture (multiple scattering, with its
sun disc) in place of the scene's sun and ambient world: the sun where the
export's directional light puts it, the sky at the camera's altitude, scaled
so its sun gives praxis's illuminance above the atmosphere, exposed as the
export's camera. Blender's sky has no aerial perspective. Writes the exposed
linear colour, Rec. 709, to an OpenEXR file.

    blender -b --factory-startup --python-exit-code 1 --python cycles.py --
        <export directory> <exr> <width>x<height> [<samples>]
"""
import json
import math
import os
import re
import sys

import bpy
import numpy as np

sys.dont_write_bytecode = True
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "../cycles-reference"))
import render  # noqa: E402

# What the Sky Texture's sun disc lays on a plane facing it at 100 km, in
# Blender's units as relative luminance, measured on a white plane in Blender
# 5.2.3.
SUN_DISC_UNITS = 166.7313
with open(os.path.join(HERE, "../../src/render/sky/mod.rs")) as sky_module:
    SUN_ILLUMINANCE_LUX = float(
        re.search(r"const SUN_ILLUMINANCE_LUX: f64 = ([0-9_.]+);", sky_module.read()).group(1).replace("_", "")
    )


def sky_world(scene, toward_sun, altitude_metres, exposure):
    """The Sky Texture as the world, its sun along `toward_sun`, in Blender's
    axes: at rotation 0 its sun stands toward +Y, and turns toward +X."""
    world = bpy.data.worlds.new("sky")
    scene.world = world
    world.use_nodes = True
    nodes, links = world.node_tree.nodes, world.node_tree.links
    nodes.clear()
    sky = nodes.new("ShaderNodeTexSky")
    sky.sky_type = "MULTIPLE_SCATTERING"
    sky.sun_disc = True
    sky.sun_elevation = math.asin(toward_sun[2])
    sky.sun_rotation = math.atan2(toward_sun[0], toward_sun[1])
    sky.altitude = max(altitude_metres, 0.0)
    background = nodes.new("ShaderNodeBackground")
    background.inputs["Strength"].default_value = SUN_ILLUMINANCE_LUX / SUN_DISC_UNITS * exposure
    output = nodes.new("ShaderNodeOutputWorld")
    links.new(sky.outputs[0], background.inputs["Color"])
    links.new(background.outputs[0], output.inputs["Surface"])


if __name__ == "__main__":
    render.require_blender()
    directory, output, size, *rest = render.arguments()
    samples = [int(value) for value in rest]
    width, height = (int(value) for value in size.split("x"))
    directory = os.path.abspath(directory)
    scene = render.build(directory, width, height, samples[0] if samples else render.DEFAULT_SAMPLES, True)
    for instance in list(scene.objects):
        if instance.type == "LIGHT" and instance.data.type == "SUN":
            bpy.data.objects.remove(instance)
    with open(os.path.join(directory, "scene.json")) as file:
        exported = json.load(file)
    camera = exported["camera"]
    exposure = 1.0 / (1.2 * 2.0 ** camera["ev100"])
    travel = np.array(exported["directional_lights"][0]["direction"], np.float64)
    toward_sun = render.to_blender(-travel / np.linalg.norm(travel))
    sky_world(scene, toward_sun, camera["position"][1], exposure)
    print(f"sky: sun elevation {math.degrees(math.asin(toward_sun[2])):.2f} degrees, exposure {exposure:.3e}")
    scene.render.filepath = os.path.abspath(output)
    bpy.ops.render.render(write_still=True)
