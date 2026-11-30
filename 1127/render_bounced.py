"""render.py's scene with light bouncing: the same build, with diffuse and
glossy bounces on, and point lights direct only where asked, as praxis's are
until #1122.

    blender ... --python render_bounced.py -- <export> <exr> <w>x<h> <samples> [--lamps-direct-only]
"""
import os
import sys

REPOSITORY = os.environ["PRAXIS_REPOSITORY"]
sys.dont_write_bytecode = True
sys.path.insert(0, os.path.join(REPOSITORY, "scripts/cycles-reference"))
import bpy
import render

render.require_blender()
directory, output, size, samples, *flags = render.arguments()
width, height = (int(value) for value in size.split("x"))
scene = render.build(os.path.abspath(directory), width, height, int(samples))
cycles = scene.cycles
cycles.max_bounces = 16
cycles.diffuse_bounces = 16
cycles.glossy_bounces = 4
cycles.sample_clamp_indirect = 10.0
if "--lamps-direct-only" in flags:
    for light in bpy.data.lights:
        if light.type == "POINT":
            light.cycles.max_bounces = 0
scene.render.filepath = os.path.abspath(output)
bpy.ops.render.render(write_still=True)
