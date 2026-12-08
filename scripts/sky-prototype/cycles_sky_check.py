# SPDX-License-Identifier: MIT
"""Checks cycles_sky.py's atmosphere against closed forms and Blender's own
sky, with no Reference scene.

    blender -b --factory-startup --python-exit-code 1 --python cycles_sky_check.py --
        transmittance <directory> [--samples <n>] [--elevation <degrees>...]
    ... -- sky <directory> [--samples <n>] [--size <width>x<height>] [--elevation <degrees>...]

`transmittance` lights calibrate.py's white Lambertian plane, 100 m above the
ground, by the sun alone, and prints the transmittance Cycles gives the sun
per channel beside transmittance.py's integration, averaged over the sun's
disc as the Sun lamp's angle spreads it.

`sky` renders the sky from 100 m as an equirectangular panorama facing the
sun's azimuth, and prints its luminance in cd/m² at the zenith, 10° up toward
and away from the sun and 2° up toward it, and the render's time; then the
same of Blender's MULTIPLE_SCATTERING sky texture at the sun's elevation,
put in cd/m² at the same top-of-atmosphere illuminance by the illuminance its
own sun disc gives a plane through no atmosphere.
"""
import argparse
import math
import os
import sys
import time

import bpy
import numpy as np
from mathutils import Vector

sys.dont_write_bytecode = True
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "../cycles-reference"))
sys.path.insert(0, HERE)
import calibrate  # noqa: E402
import cycles_sky  # noqa: E402
import render  # noqa: E402
import transmittance  # noqa: E402

ALTITUDE = 100.0
SUN_AZIMUTH = Vector((0.0, 1.0, 0.0))
# Points across the sun's disc for its mean transmittance.
DISC_POINTS = 9
INTEGRATION_STEPS = 20_000


def read(path):
    """An EXR's colour as f64 rows, bottom first, as Blender stores them."""
    image = bpy.data.images.load(path)
    width, height = image.size
    pixels = np.empty(width * height * 4, np.float32)
    image.pixels.foreach_get(pixels)
    bpy.data.images.remove(image)
    return pixels.reshape(height, width, 4)[..., :3].astype(np.float64)


def rendered(scene, path):
    scene.render.filepath = path
    start = time.perf_counter()
    bpy.ops.render.render(write_still=True)
    return read(path), time.perf_counter() - start


def disc_mean(elevation):
    """transmittance.py's T · sin(elevation) per channel, the mean over the
    sun's disc, uniform in solid angle, centred `elevation` radians up."""
    radius = math.radians(transmittance.SUN_ANGULAR_DIAMETER) / 2.0
    total, weights = np.zeros(3), 0.0
    for index in range(DISC_POINTS):
        offset = radius * (2.0 * (index + 0.5) / DISC_POINTS - 1.0)
        # A slice of the disc at `offset` from its centre is a chord.
        weight = math.sqrt(1.0 - (offset / radius) ** 2)
        point = elevation + offset
        value = transmittance.transmittance(ALTITUDE, point, INTEGRATION_STEPS)
        total += weight * np.array(value) * max(math.sin(point), 0.0)
        weights += weight
    return total / weights


def check_transmittance(options):
    print("elevation | Cycles T (R G B) | integrated T over the disc | at its centre | Cycles / integrated - 1")
    for degrees in options.elevation:
        elevation = math.radians(degrees)
        scene = render.new_scene(16, 16, options.samples)
        calibrate.lambertian_plane(scene)
        cycles_sky.sky(scene, -ALTITUDE, cycles_sky.toward_sun(SUN_AZIMUTH, elevation), 1.0)
        pixels, seconds = rendered(scene, os.path.join(options.directory, f"transmittance-{degrees:g}.exr"))
        sine = math.sin(elevation)
        measured = pixels.reshape(-1, 3).mean(0) * math.pi / (transmittance.SUN_ILLUMINANCE * sine)
        spread = pixels.reshape(-1, 3).std(0) / math.sqrt(pixels.shape[0] * pixels.shape[1])
        spread *= math.pi / (transmittance.SUN_ILLUMINANCE * sine)
        integrated = disc_mean(elevation) / sine
        centre = np.array(transmittance.transmittance(ALTITUDE, elevation, INTEGRATION_STEPS))
        print(
            f"{degrees:6.2f} | {' '.join(f'{value:.5f}' for value in measured)}"
            f" (± {' '.join(f'{value:.5f}' for value in spread)})"
            f" | {' '.join(f'{value:.5f}' for value in integrated)}"
            f" | {' '.join(f'{value:.5f}' for value in centre)}"
            f" | {' '.join(f'{value:+.3%}' for value in measured / integrated - 1.0)} | {seconds:.1f} s"
        )


def panorama(scene):
    """An equirectangular camera at the origin looking along +Y, so the
    image's centre column faces SUN_AZIMUTH and its top row the zenith."""
    camera_data = bpy.data.cameras.new("panorama")
    camera_data.type = "PANO"
    camera_data.panorama_type = "EQUIRECTANGULAR"
    camera_data.clip_start = 0.1
    scene.camera = render.link(scene, "panorama", camera_data)
    scene.camera.rotation_euler = (math.pi / 2.0, 0.0, 0.0)


def sky_texture_world(scene, elevation, density):
    """Blender's MULTIPLE_SCATTERING sky as the world, seen from ALTITUDE,
    the sun at `elevation` toward SUN_AZIMUTH (rotation 0 is +Y), its disc
    only when `density` is 0, which leaves no atmosphere."""
    world = bpy.data.worlds.new("sky texture")
    scene.world = world
    nodes, links = world.node_tree.nodes, world.node_tree.links
    nodes.clear()
    texture = nodes.new("ShaderNodeTexSky")
    texture.sky_type = "MULTIPLE_SCATTERING"
    texture.sun_elevation = elevation
    texture.sun_rotation = 0.0
    texture.sun_size = math.radians(transmittance.SUN_ANGULAR_DIAMETER)
    texture.altitude = ALTITUDE
    texture.air_density = texture.aerosol_density = texture.ozone_density = density
    texture.ground_albedo = transmittance.GROUND_ALBEDO
    texture.sun_disc = density == 0.0
    background = nodes.new("ShaderNodeBackground")
    links.new(texture.outputs[0], background.inputs["Color"])
    links.new(background.outputs[0], nodes.new("ShaderNodeOutputWorld").inputs[0])


def luminance(pixels):
    return pixels @ np.array(transmittance.REC709_LUMINANCE)


def windows(pixels):
    """Mean luminance at the zenith (above 88°), 10° up toward and away from
    the sun and 2° up toward it, each ±0.75° in elevation and ±3° in
    azimuth, and the peak where the sun's disc would be."""
    height, width = pixels.shape[:2]
    latitude = -90.0 + (np.arange(height) + 0.5) * 180.0 / height
    longitude = -180.0 + (np.arange(width) + 0.5) * 360.0 / width
    values = luminance(pixels)

    def mean(low, high, columns):
        return values[(latitude >= low) & (latitude <= high)][:, columns].mean()

    toward = np.abs(longitude) <= 3.0
    away = np.abs(longitude) >= 177.0
    return {
        "zenith": mean(88.0, 90.0, slice(None)),
        "10 toward": mean(9.25, 10.75, toward),
        "10 away": mean(9.25, 10.75, away),
        "2 toward": mean(1.25, 2.75, toward),
    }


def check_sky(options):
    width, height = (int(value) for value in options.size.split("x"))
    # The sky texture's unit: the luminance of a white plane lit by its
    # sun disc from the zenith through no atmosphere, times π.
    scene = render.new_scene(16, 16, 256)
    calibrate.lambertian_plane(scene)
    sky_texture_world(scene, math.pi / 2.0, 0.0)
    pixels, _ = rendered(scene, os.path.join(options.directory, "sky-texture-unit.exr"))
    texture_unit = math.pi * luminance(pixels).mean()
    print(f"sky texture: its sun gives {texture_unit:.6g} of its luminance unit at the top; scaled to {transmittance.SUN_ILLUMINANCE} lux")
    names = ["zenith", "10 toward", "10 away", "2 toward"]
    print(f"{'elevation':>9} {'model':>12} " + " ".join(f"{name:>10}" for name in names) + "  (cd/m2)  time")
    for degrees in options.elevation:
        elevation = math.radians(degrees)
        scene = render.new_scene(width, height, options.samples, diffuse_bounces=True)
        panorama(scene)
        cycles_sky.sky(scene, -ALTITUDE, cycles_sky.toward_sun(SUN_AZIMUTH, elevation), 1.0)
        pixels, seconds = rendered(scene, os.path.join(options.directory, f"sky-{degrees:g}.exr"))
        measured = windows(pixels)
        print(f"{degrees:9.2f} {'path traced':>12} " + " ".join(f"{measured[name]:10.4g}" for name in names) + f"  {seconds:.1f} s")
        # The sun's disc, where it lies in the panorama.
        values = luminance(pixels)
        row = int((degrees + 90.0) / 180.0 * height)
        if 0 <= row < height:
            print(f"{'':9} {'sun disc':>12} peak {values[max(row - 2, 0):row + 3, width // 2 - 2:width // 2 + 3].max():.4g} near its centre pixel")
        scene = render.new_scene(width, height, 64, diffuse_bounces=True)
        panorama(scene)
        sky_texture_world(scene, elevation, 1.0)
        pixels, seconds = rendered(scene, os.path.join(options.directory, f"sky-texture-{degrees:g}.exr"))
        reference = {name: value * transmittance.SUN_ILLUMINANCE / texture_unit for name, value in windows(pixels).items()}
        print(f"{'':9} {'sky texture':>12} " + " ".join(f"{reference[name]:10.4g}" for name in names) + f"  {seconds:.1f} s")
        print(f"{'':9} {'EV apart':>12} " + " ".join(f"{math.log2(measured[name] / reference[name]):+10.2f}" for name in names))


def main():
    render.require_blender()
    parser = argparse.ArgumentParser(prog="cycles_sky_check.py")
    parser.add_argument("check", choices=["transmittance", "sky"])
    parser.add_argument("directory")
    parser.add_argument("--samples", type=int, default=1024)
    parser.add_argument("--size", default="512x256")
    parser.add_argument("--elevation", type=float, nargs="+")
    options = parser.parse_args(render.arguments())
    options.directory = os.path.abspath(options.directory)
    os.makedirs(options.directory, exist_ok=True)
    if options.check == "transmittance":
        options.elevation = options.elevation or [60.0, 10.0, 2.0]
        check_transmittance(options)
    else:
        options.elevation = options.elevation or [60.0, 0.0, -3.0]
        check_sky(options)


if __name__ == "__main__":
    main()
