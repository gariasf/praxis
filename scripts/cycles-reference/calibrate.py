# SPDX-License-Identifier: MIT
"""Checks what render.py builds against figures Cycles has no part in. The
light units, against their closed forms: the luminance of a white Lambertian
plane facing each light, seen from above, is E/π for the illuminance E the
light gives it. The sky, against an integral of its medium: the light that
the air scatters once toward the ground, near the sun, in each channel.
Prints a line per figure and exits non-zero unless each lands within 1%.

    blender -b --factory-startup --python-exit-code 1 --python calibrate.py -- [--wrong-unit]

`--wrong-unit` builds point lights as if Cycles' power were their
intensity, which the check must fail: a test of the check itself.
"""
import math
import os
import sys
import tempfile

import bpy
import numpy as np
from mathutils import Vector

# render.py is imported from beside this script, writing no bytecode there.
sys.dont_write_bytecode = True
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import render  # noqa: E402

TOLERANCE = 0.01
WHITE = (1.0, 1.0, 1.0)
# The scenes' atmosphere at the time of writing, in metres. Any whose Rayleigh
# scattering is coloured and whose Mie scattering is grey serves the check.
ATMOSPHERE = {
    "planet_radius": 6.36e6,
    "top_radius": 6.46e6,
    "rayleigh_scattering": (5.802e-6, 13.558e-6, 33.1e-6),
    "rayleigh_scale_height": 8000.0,
    "mie_scattering": 75.0e-6,
    "mie_extinction": 83.33333e-6,
    "mie_scale_height": 1200.0,
    "mie_asymmetry": 0.8,
    "ozone_absorption": (0.65e-6, 1.881e-6, 0.085e-6),
    "ozone_centre": 25000.0,
    "ozone_half_width": 15000.0,
    "ground_albedo": 0.3,
}
SUN_ELEVATION = math.radians(37.0)
# Where Mie's forward peak outshines Rayleigh's scattering, and where it fades.
DEGREES_ABOVE_THE_SUN = (1.5, 8.5)
SKY_SAMPLES = 1024


def lambertian_plane(scene):
    """A white Lambertian plane on z = 0, filling an orthographic camera's
    view from half a metre above it, and no other light."""
    render.world(scene, (0.0, 0.0, 0.0), (0.0, 0.0, 0.0))
    plane_data = bpy.data.meshes.new("plane")
    plane_data.from_pydata([(-50, -50, 0), (50, -50, 0), (50, 50, 0), (-50, 50, 0)], [], [(0, 1, 2, 3)])
    material = bpy.data.materials.new("lambertian")
    nodes = material.node_tree.nodes
    nodes.clear()
    diffuse = nodes.new("ShaderNodeBsdfDiffuse")
    diffuse.inputs["Color"].default_value = (1.0, 1.0, 1.0, 1.0)
    material.node_tree.links.new(diffuse.outputs[0], nodes.new("ShaderNodeOutputMaterial").inputs[0])
    plane_data.materials.append(material)
    render.link(scene, "plane", plane_data)
    camera_data = bpy.data.cameras.new("camera")
    camera_data.type = "ORTHO"
    camera_data.ortho_scale = 0.01
    scene.camera = render.link(scene, "camera", camera_data)
    scene.camera.location = (0.0, 0.0, 0.5)


def sky_above_the_sun(scene, degrees):
    """The sky `degrees` above a sun of illuminance 1 outside the atmosphere,
    filling a narrow camera's view from the ground, of direct light only: the
    light scattered once. Returns the directions to the sun and of the view."""
    towards_sun, view = (
        Vector((math.cos(elevation), 0.0, math.sin(elevation)))
        for elevation in (SUN_ELEVATION, SUN_ELEVATION + math.radians(degrees))
    )
    camera_data = bpy.data.cameras.new("camera")
    camera_data.angle = math.radians(0.1)
    scene.camera = render.link(scene, "camera", camera_data)
    scene.camera.rotation_mode = "QUATERNION"
    scene.camera.rotation_quaternion = view.to_track_quat("-Z", "Y")
    render.sky(scene, ATMOSPHERE, -1.0)
    render.sun(scene, -towards_sun, WHITE, 1.0)
    return np.array(towards_sun), np.array(view)


def scattered_once(towards_sun, view):
    """The luminance of `sky_above_the_sun` in each channel, by the midpoint
    rule along the view and from each of its points toward the sun."""

    def midpoints(positions, direction, count):
        """`count` points along `direction` from each position to the top of
        the atmosphere, and the length each stands for."""
        along = positions @ direction
        outside = np.sum(positions**2, -1) - ATMOSPHERE["top_radius"] ** 2
        step = (np.sqrt(along**2 - outside) - along) / count
        distances = (np.arange(count) + 0.5) * step[..., None]
        return positions[..., None, :] + distances[..., None] * direction, step

    def medium(positions):
        """Rayleigh's and Mie's scattering and the extinction there."""
        altitude = np.linalg.norm(positions, axis=-1)[..., None] - ATMOSPHERE["planet_radius"]
        mie_density = np.exp(-altitude / ATMOSPHERE["mie_scale_height"])
        ozone_density = np.maximum(
            1.0 - np.abs(altitude - ATMOSPHERE["ozone_centre"]) / ATMOSPHERE["ozone_half_width"], 0.0
        )
        rayleigh = np.exp(-altitude / ATMOSPHERE["rayleigh_scale_height"]) * ATMOSPHERE["rayleigh_scattering"]
        extinction = (
            rayleigh + ATMOSPHERE["mie_extinction"] * mie_density + ozone_density * ATMOSPHERE["ozone_absorption"]
        )
        return rayleigh, ATMOSPHERE["mie_scattering"] * mie_density, extinction

    points, step = midpoints(np.array((0.0, 0.0, ATMOSPHERE["planet_radius"] + 1.0)), view, 2000)
    rayleigh, mie, extinction = medium(points)
    depth_to_camera = (np.cumsum(extinction, 0) - 0.5 * extinction) * step
    points_to_sun, step_to_sun = midpoints(points, towards_sun, 500)
    depth_to_sun = medium(points_to_sun)[2].sum(1) * step_to_sun[:, None]
    cosine, asymmetry = view @ towards_sun, ATMOSPHERE["mie_asymmetry"]
    rayleigh_phase = 3.0 / (16.0 * math.pi) * (1.0 + cosine**2)
    # Cornette and Shanks's.
    mie_phase = (
        3.0 / (8.0 * math.pi) * (1.0 - asymmetry**2) / (2.0 + asymmetry**2)
        * (1.0 + cosine**2) / (1.0 + asymmetry**2 - 2.0 * asymmetry * cosine) ** 1.5
    )
    scattered = rayleigh * rayleigh_phase + mie * mie_phase
    return (scattered * np.exp(-depth_to_camera - depth_to_sun)).sum(0) * step


def measured(scene, directory, name):
    """The mean of `scene`'s render in each channel."""
    scene.render.filepath = os.path.join(directory, f"{name}.exr")
    bpy.ops.render.render(write_still=True)
    image = bpy.data.images.load(scene.render.filepath)
    pixels = np.empty(len(image.pixels), np.float32)
    image.pixels.foreach_get(pixels)
    return pixels.reshape(-1, 4)[:, :3].mean(0, dtype=np.float64)


def lands(name, luminance, expected):
    error = abs(luminance / expected - 1.0)
    verdict = "FAIL" if error > TOLERANCE else "ok"
    print(f"{verdict:<5} {name:<30} {luminance:.6f}, expected {expected:.6f} ({error:.2%} off)")
    return error <= TOLERANCE


def main():
    render.require_blender()
    if "--wrong-unit" in render.arguments():
        render.POINT_POWER_PER_INTENSITY = 1.0
    directory = tempfile.mkdtemp(prefix="praxis-calibration-")
    # Each case: its name, what it adds to the plane's scene, and the
    # illuminance that gives the plane.
    cases = [
        ("point at 1 m", lambda scene: render.point_light(
            scene, Vector((0, 0, 1)), WHITE, 1.0, render.UNBOUNDED_RANGE), 1.0),
        ("point at 10 m", lambda scene: render.point_light(
            scene, Vector((0, 0, 10)), WHITE, 1.0, render.UNBOUNDED_RANGE), 1.0 / 100.0),
        # KHR_lights_punctual's window, 1 − (10 / 20)⁴ = 0.9375.
        ("point at 10 m of range 20 m", lambda scene: render.point_light(
            scene, Vector((0, 0, 10)), WHITE, 1.0, 20.0), 0.9375 / 100.0),
        ("sun head-on", lambda scene: render.sun(scene, Vector((0, 0, -1)), WHITE, 1.0), 1.0),
        ("ambient", lambda scene: render.world(scene, WHITE, (0.0, 0.0, 0.0)), 1.0),
    ]
    passed = True
    for name, add_light, illuminance in cases:
        scene = render.new_scene(16, 16, 64)
        lambertian_plane(scene)
        add_light(scene)
        luminance = measured(scene, directory, name.replace(" ", "-")).mean()
        passed &= lands(name, luminance, illuminance / math.pi)
    for degrees in DEGREES_ABOVE_THE_SUN:
        scene = render.new_scene(16, 16, SKY_SAMPLES)
        directions = sky_above_the_sun(scene, degrees)
        luminance = measured(scene, directory, f"sky-{degrees}")
        for channel, *figures in zip(("red", "green", "blue"), luminance, scattered_once(*directions)):
            passed &= lands(f"sky {degrees}° above the sun, {channel}", *figures)
    sys.exit(0 if passed else 1)


if __name__ == "__main__":
    main()
