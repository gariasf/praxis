# SPDX-License-Identifier: MIT
"""A Reference scene that `praxis export-scene` wrote, rendered in Cycles
under a path-traced atmosphere: the sky prototype's reference for its
real-time sky models. The scene is render.py's, light bouncing off diffuse
lobes, with render.py's world and directional lights replaced by a black
space, an opaque planet of albedo 0.3, an atmosphere of Rayleigh and Mie
scattering and ozone absorption as a heterogeneous volume, and one sun of
128,000 lux at the top of the atmosphere, which the volume attenuates and
colours on every path, the planet's shadow included. The constants are
transmittance.py's. Writes the exposed linear colour, Rec. 709, to an
OpenEXR file, as render.py does.

    blender -b --factory-startup --python-exit-code 1 --python cycles_sky.py --
        <export directory> <exr> <width>x<height> <samples> --sun-elevation <degrees>
        [--pitch <degrees>] [--yaw-to-sun] [--no-scene]

`--sun-elevation` keeps the exported sun's azimuth and sets its elevation.
`--yaw-to-sun` turns the camera about world up to face the sun's azimuth,
then `--pitch` turns it up about its own right axis. `--no-scene` leaves the
scene's renderables and point lights out: sky, planet and sun only.

Cycles renders the volume by null scattering, unbiased against a majorant
baked into a per-object octree of at most 128 cells a side, from 16 shader
evaluations per cell. Cells of this atmosphere are ~100 km, so those samples
would miss the dense bottom of a cell and bake a majorant below the density
there, which Cycles meets with a biased correction. The bake shades with a
zero ray direction, so the material adds, only where Geometry > Incoming is
zero, an extinction of MAJORANT_PER_METRE at a random half of the samples:
every cell bakes a maximum of at least that, above the density anywhere, and
a range about as wide, so shadow rays take ~MAJORANT_PER_METRE · length
samples of the extinction.
"""
import argparse
import json
import math
import os
import sys
import tempfile

import bmesh
import bpy
import numpy as np
from mathutils import Matrix, Vector

# render.py and transmittance.py are imported from where they lie, writing
# no bytecode there.
sys.dont_write_bytecode = True
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "../cycles-reference"))
sys.path.insert(0, HERE)
import render  # noqa: E402
from transmittance import (  # noqa: E402
    GROUND_ALBEDO,
    GROUND_RADIUS,
    MIE_ABSORPTION,
    MIE_ANISOTROPY,
    MIE_SCALE_HEIGHT,
    MIE_SCATTERING,
    OZONE_ABSORPTION,
    OZONE_CENTRE,
    OZONE_HALF_WIDTH,
    RAYLEIGH_SCALE_HEIGHT,
    RAYLEIGH_SCATTERING,
    SUN_ANGULAR_DIAMETER,
    SUN_ILLUMINANCE,
    TOP_RADIUS,
)

# Under a sun on the horizon, the sky's mean radiance gains 26% from 0 to 2
# volume bounces, 1% from 2 to 4, 0.07% from 4 to 8 and under 0.005% past 8.
VOLUME_BOUNCES = 32
# Just above the densest extinction, blue at the ground, 3.754e-5 per metre:
# every evaluation along a ray costs time, and shadow rays' samples ~26 km
# apart already hold transmittance within 0.1%.
MAJORANT_PER_METRE = 3.8e-5
# Cornette–Shanks is Draine's phase function with α = 1.
DRAINE_ALPHA = 1.0
# This icosphere's 20,480 faces sit at most 1.84 km inside its vertices,
# where the density is e^-12.3 of the ground's: an optical depth of ~1e-6
# above them.
ATMOSPHERE_SUBDIVISIONS = 6


def planet_centre(ground_z):
    """The planet's centre under a ground at Blender height `ground_z`,
    rounded down to f32, as Blender holds it, so the planet's top never
    stands above that ground."""
    centre = np.float32(ground_z - GROUND_RADIUS)
    if float(centre) > ground_z - GROUND_RADIUS:
        centre = np.nextafter(centre, np.float32(-np.inf))
    return Vector((0.0, 0.0, float(centre)))


def atmosphere_material(centre):
    """The atmosphere's volume: densities from the altitude of the shading
    point above a planet at `centre`, held at 0 below its surface, times
    each component's coefficients."""
    material = bpy.data.materials.new("atmosphere")
    nodes, links = material.node_tree.nodes, material.node_tree.links
    nodes.clear()

    def connect(socket, value):
        if isinstance(value, bpy.types.NodeSocket):
            links.new(value, socket)
        else:
            socket.default_value = value

    def math_node(operation, *values):
        node = nodes.new("ShaderNodeMath")
        node.operation = operation
        for socket, value in zip(node.inputs, values):
            connect(socket, value)
        return node.outputs[0]

    def scaled(vector, factor):
        node = nodes.new("ShaderNodeVectorMath")
        node.operation = "SCALE"
        node.inputs[0].default_value = vector
        connect(node.inputs["Scale"], factor)
        return node.outputs["Vector"]

    def coefficients(phase, scatter, absorption):
        node = nodes.new("ShaderNodeVolumeCoefficients")
        node.phase = phase
        connect(node.inputs["Scatter Coefficients"], scatter)
        connect(node.inputs["Absorption Coefficients"], absorption)
        node.inputs["Emission Coefficients"].default_value = (0.0, 0.0, 0.0)
        return node

    geometry = nodes.new("ShaderNodeNewGeometry")
    relative = nodes.new("ShaderNodeVectorMath")
    relative.operation = "SUBTRACT"
    links.new(geometry.outputs["Position"], relative.inputs[0])
    relative.inputs[1].default_value = centre
    radius = nodes.new("ShaderNodeVectorMath")
    radius.operation = "LENGTH"
    links.new(relative.outputs["Vector"], radius.inputs[0])
    altitude = math_node("MAXIMUM", math_node("SUBTRACT", radius.outputs["Value"], GROUND_RADIUS), 0.0)

    rayleigh_density = math_node("EXPONENT", math_node("MULTIPLY", altitude, -1.0 / RAYLEIGH_SCALE_HEIGHT))
    mie_density = math_node("EXPONENT", math_node("MULTIPLY", altitude, -1.0 / MIE_SCALE_HEIGHT))
    ozone_offset = math_node("ABSOLUTE", math_node("SUBTRACT", altitude, OZONE_CENTRE))
    ozone_density = math_node(
        "MAXIMUM", math_node("MULTIPLY_ADD", ozone_offset, -1.0 / OZONE_HALF_WIDTH, 1.0), 0.0
    )

    zero = (0.0, 0.0, 0.0)
    rayleigh = coefficients("RAYLEIGH", scaled(RAYLEIGH_SCATTERING, rayleigh_density), zero)
    mie = coefficients("DRAINE", scaled((MIE_SCATTERING,) * 3, mie_density), scaled((MIE_ABSORPTION,) * 3, mie_density))
    mie.inputs["Anisotropy"].default_value = MIE_ANISOTROPY
    mie.inputs["Alpha"].default_value = DRAINE_ALPHA
    ozone = coefficients("HENYEY_GREENSTEIN", zero, scaled(OZONE_ABSORPTION, ozone_density))

    # Only the octree's bake shades with a zero ray direction.
    incoming = nodes.new("ShaderNodeVectorMath")
    incoming.operation = "LENGTH"
    links.new(geometry.outputs["Incoming"], incoming.inputs[0])
    baking = math_node("LESS_THAN", incoming.outputs["Value"], 0.5)
    noise = nodes.new("ShaderNodeTexWhiteNoise")
    noise.noise_dimensions = "3D"
    links.new(geometry.outputs["Position"], noise.inputs["Vector"])
    half = math_node("GREATER_THAN", noise.outputs["Value"], 0.5)
    majorant = coefficients(
        "HENYEY_GREENSTEIN", zero, scaled((MAJORANT_PER_METRE,) * 3, math_node("MULTIPLY", baking, half))
    )

    def added(first, second):
        node = nodes.new("ShaderNodeAddShader")
        links.new(first.outputs[0], node.inputs[0])
        links.new(second.outputs[0], node.inputs[1])
        return node

    output = nodes.new("ShaderNodeOutputMaterial")
    links.new(added(added(rayleigh, mie), added(ozone, majorant)).outputs[0], output.inputs["Volume"])
    return material


def atmosphere(scene, centre):
    """An icosphere of the atmosphere's top radius around `centre`, filled
    with its volume and no surface, so cameras inside it see through it."""
    mesh = bpy.data.meshes.new("atmosphere")
    shell = bmesh.new()
    bmesh.ops.create_icosphere(shell, subdivisions=ATMOSPHERE_SUBDIVISIONS, radius=TOP_RADIUS)
    shell.to_mesh(mesh)
    shell.free()
    mesh.materials.append(atmosphere_material(centre))
    render.link(scene, "atmosphere", mesh).location = centre


def planet(scene, centre):
    """The ground: one point of a point cloud, which Cycles renders as an
    exact sphere, of the planet's radius around `centre`, Lambertian grey."""
    cloud = bpy.data.pointclouds.new("planet")
    cloud.resize(1)
    cloud.attributes["position"].data[0].vector = (0.0, 0.0, 0.0)
    radius = cloud.attributes.get("radius") or cloud.attributes.new("radius", "FLOAT", "POINT")
    radius.data[0].value = GROUND_RADIUS
    material = bpy.data.materials.new("ground")
    nodes = material.node_tree.nodes
    nodes.clear()
    diffuse = nodes.new("ShaderNodeBsdfDiffuse")
    diffuse.inputs["Color"].default_value = (GROUND_ALBEDO, GROUND_ALBEDO, GROUND_ALBEDO, 1.0)
    material.node_tree.links.new(diffuse.outputs[0], nodes.new("ShaderNodeOutputMaterial").inputs["Surface"])
    cloud.materials.append(material)
    render.link(scene, "planet", cloud).location = centre


def toward_sun(azimuth, elevation):
    """The unit vector toward a sun `elevation` radians above the horizon
    in the horizontal direction of `azimuth`, in Blender's axes."""
    horizontal = Vector((azimuth.x, azimuth.y, 0.0)).normalized()
    return Vector((horizontal.x * math.cos(elevation), horizontal.y * math.cos(elevation), math.sin(elevation)))


def sky(scene, ground_z, sun_direction, exposure):
    """Replaces `scene`'s world and suns with black space, the planet whose
    top is the ground at Blender height `ground_z`, its atmosphere and a sun
    toward `sun_direction` of the top-of-atmosphere illuminance at
    `exposure`, seen as its disc by the camera; adds the volume's bounces
    to a scene whose light bounces."""
    render.world(scene, (0.0, 0.0, 0.0), (0.0, 0.0, 0.0))
    for instance in list(scene.objects):
        if instance.type == "LIGHT" and instance.data.type == "SUN":
            bpy.data.objects.remove(instance)
    before = set(scene.objects)
    render.sun(scene, -sun_direction, (1.0, 1.0, 1.0), SUN_ILLUMINANCE * exposure)
    (sun,) = set(scene.objects) - before
    sun.data.angle = math.radians(SUN_ANGULAR_DIAMETER)
    sun.visible_camera = True
    centre = planet_centre(ground_z)
    planet(scene, centre)
    atmosphere(scene, centre)
    # The scene's ground is flat, and its far ground hundreds of kilometres
    # across: once the sun is below the horizon it would shade the high
    # atmosphere the planet's curve leaves lit, darkening twilight's sky
    # about 6 EV. The planet under it casts the ground's shadows instead.
    for instance in scene.objects:
        if instance.name.startswith("ground "):
            instance.visible_shadow = False
    if scene.camera is not None:
        # Past the far side of the atmosphere, so no camera ray stops in it.
        scene.camera.data.clip_end = 2.0 * TOP_RADIUS
    cycles = scene.cycles
    # Null scattering, unbiased; the step rate and step count are ray
    # marching's, which this leaves off.
    cycles.volume_biased = False
    cycles.volume_bounces = VOLUME_BOUNCES
    # A scene of direct light only stays so: the sun through the volume.
    if cycles.max_bounces:
        cycles.max_bounces += VOLUME_BOUNCES
    return sun


def face_azimuth(camera, direction):
    """Turns `camera` about world up until it looks along `direction`'s
    horizontal heading."""
    rotation = camera.matrix_world.to_3x3()
    forward = rotation @ Vector((0.0, 0.0, -1.0))
    if forward.xy.length < 1e-6:
        forward = rotation @ Vector((0.0, 1.0, 0.0))
    turn = math.atan2(direction.y, direction.x) - math.atan2(forward.y, forward.x)
    camera.matrix_world = Matrix.Rotation(turn, 4, "Z") @ camera.matrix_world


def pitch_up(camera, degrees):
    """Turns `camera` up by `degrees` about its own right axis."""
    camera.matrix_world = camera.matrix_world @ Matrix.Rotation(math.radians(degrees), 4, "X")


def parse(argv):
    parser = argparse.ArgumentParser(prog="cycles_sky.py")
    parser.add_argument("directory")
    parser.add_argument("output")
    parser.add_argument("size")
    parser.add_argument("samples", type=int)
    parser.add_argument("--sun-elevation", type=float, required=True)
    parser.add_argument("--pitch", type=float, default=0.0)
    parser.add_argument("--yaw-to-sun", action="store_true")
    parser.add_argument("--no-scene", action="store_true")
    return parser.parse_args(argv)


def prepared(options):
    """The scene `options` describe, ready to render."""
    directory = os.path.abspath(options.directory)
    with open(os.path.join(directory, "scene.json")) as file:
        exported = json.load(file)
    if not exported["directional_lights"]:
        sys.exit("the export has no directional light to take the sun's azimuth from")
    # The direction toward the sun is opposite the one its light travels.
    azimuth = Vector(render.to_blender(-np.array(exported["directional_lights"][0]["direction"])))
    width, height = (int(value) for value in options.size.split("x"))
    if options.no_scene:
        # build() reads the scene from a directory: one without renderables.
        exported.update(renderables=[], meshes={}, materials={}, point_lights=[])
        with tempfile.TemporaryDirectory(prefix="praxis-sky-") as temporary:
            with open(os.path.join(temporary, "scene.json"), "w") as file:
                json.dump(exported, file)
            scene = render.build(temporary, width, height, options.samples, diffuse_bounces=True)
    else:
        scene = render.build(directory, width, height, options.samples, diffuse_bounces=True)
    camera = exported["camera"]
    exposure = 1.0 / (1.2 * 2.0 ** camera["ev100"])
    # build() puts the camera at the origin, the scene's ground, y = 0 in
    # glTF, at Blender height −y of the camera.
    sun_direction = toward_sun(azimuth, math.radians(options.sun_elevation))
    sky(scene, -camera["position"][1], sun_direction, exposure)
    if options.yaw_to_sun:
        face_azimuth(scene.camera, sun_direction)
    if options.pitch:
        pitch_up(scene.camera, options.pitch)
    print(
        f"sky: sun elevation {options.sun_elevation} deg, toward {tuple(round(value, 4) for value in sun_direction)},"
        f" exposure {exposure:.6g}, camera altitude {camera['position'][1]} m"
    )
    return scene


def main():
    render.require_blender()
    options = parse(render.arguments())
    scene = prepared(options)
    scene.render.filepath = os.path.abspath(options.output)
    bpy.ops.render.render(write_still=True)


if __name__ == "__main__":
    main()
