# SPDX-License-Identifier: MIT
"""The atmosphere the sky prototype's models share, as constants, and its
transmittance from a point to the top of the atmosphere, integrated in f64
along the ray: Rayleigh and Mie extinction and ozone absorption, per Rec. 709
channel. A ray that meets the ground first is fully shadowed.

    python -I transmittance.py [--altitude <metres>] [--elevation <degrees>...]
        [--illuminance <lux>] [--ev100 <ev>] [--steps <n>]

Prints, for each elevation, the optical depth and transmittance per channel,
and the exposed luminance of a horizontal white Lambertian plane lit by the
sun alone at that elevation, E0 · T · sin(elevation) / π · exposure, with
exposure = 1 / (1.2 · 2^ev100), Rec. 709 luminance weights. cycles_sky.py
imports the constants.
"""
import argparse
import math

# Metres.
GROUND_RADIUS = 6_360_000.0
TOP_RADIUS = 6_460_000.0

# Per metre, (R, G, B).
RAYLEIGH_SCATTERING = (5.802e-6, 13.558e-6, 33.100e-6)
RAYLEIGH_SCALE_HEIGHT = 8000.0
MIE_SCATTERING = 3.996e-6
MIE_EXTINCTION = 4.440e-6
MIE_ABSORPTION = MIE_EXTINCTION - MIE_SCATTERING
MIE_SCALE_HEIGHT = 1200.0
MIE_ANISOTROPY = 0.8
OZONE_ABSORPTION = (0.650e-6, 1.881e-6, 0.085e-6)
# Ozone's density is a tent: 1 at its centre, 0 past its half width.
OZONE_CENTRE = 25_000.0
OZONE_HALF_WIDTH = 15_000.0

GROUND_ALBEDO = 0.3
# Lux at the top of the atmosphere, white.
SUN_ILLUMINANCE = 128_000.0
# Degrees.
SUN_ANGULAR_DIAMETER = 0.545

REC709_LUMINANCE = (0.2126, 0.7152, 0.0722)


def densities(altitude):
    """Rayleigh, Mie and ozone densities at `altitude`, held at 0 below
    the ground."""
    altitude = max(altitude, 0.0)
    rayleigh = math.exp(-altitude / RAYLEIGH_SCALE_HEIGHT)
    mie = math.exp(-altitude / MIE_SCALE_HEIGHT)
    ozone = max(0.0, 1.0 - abs(altitude - OZONE_CENTRE) / OZONE_HALF_WIDTH)
    return rayleigh, mie, ozone


def extinction(altitude):
    """The extinction coefficient per channel at `altitude`, per metre."""
    rayleigh, mie, ozone = densities(altitude)
    return tuple(
        RAYLEIGH_SCATTERING[channel] * rayleigh + MIE_EXTINCTION * mie + OZONE_ABSORPTION[channel] * ozone
        for channel in range(3)
    )


def ray_span(altitude, elevation):
    """The distance along a ray from `altitude`, at `elevation` radians
    above the local horizontal, to the top of the atmosphere, or None when
    it meets the ground first."""
    radius = GROUND_RADIUS + altitude
    # |P + t d|² = r² + 2 t r sin(e) + t²
    b = radius * math.sin(elevation)
    if elevation < 0.0:
        ground = b * b - (radius * radius - GROUND_RADIUS * GROUND_RADIUS)
        if ground >= 0.0:
            return None
    return -b + math.sqrt(b * b - (radius * radius - TOP_RADIUS * TOP_RADIUS))


def optical_depth(altitude, elevation, steps=200_000):
    """The optical depth per channel from `altitude` to the top of the
    atmosphere at `elevation` radians, by the midpoint rule over `steps`
    equal steps; None when the ray meets the ground."""
    span = ray_span(altitude, elevation)
    if span is None:
        return None
    radius = GROUND_RADIUS + altitude
    sine = math.sin(elevation)
    step = span / steps
    depth = [0.0, 0.0, 0.0]
    for index in range(steps):
        t = (index + 0.5) * step
        height = math.sqrt(radius * radius + 2.0 * t * radius * sine + t * t) - GROUND_RADIUS
        coefficients = extinction(height)
        for channel in range(3):
            depth[channel] += coefficients[channel]
    return tuple(value * step for value in depth)


def transmittance(altitude, elevation, steps=200_000):
    """exp(−optical depth) per channel; zero when the ground is in the way."""
    depth = optical_depth(altitude, elevation, steps)
    return (0.0, 0.0, 0.0) if depth is None else tuple(math.exp(-value) for value in depth)


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("--altitude", type=float, default=100.0, help="metres above the ground")
    parser.add_argument("--elevation", type=float, nargs="+", default=[60.0, 10.0, 2.0], help="degrees")
    parser.add_argument("--illuminance", type=float, default=SUN_ILLUMINANCE, help="lux at the top")
    parser.add_argument("--ev100", type=float, default=None, help="exposure; luminance in cd/m² when absent")
    parser.add_argument("--steps", type=int, default=200_000)
    options = parser.parse_args()
    exposure = 1.0 if options.ev100 is None else 1.0 / (1.2 * 2.0 ** options.ev100)
    unit = "cd/m2" if options.ev100 is None else "exposed"
    print(f"altitude {options.altitude} m, E0 {options.illuminance} lux, exposure {exposure:.6g}")
    for degrees in options.elevation:
        elevation = math.radians(degrees)
        depth = optical_depth(options.altitude, elevation, options.steps)
        transmitted = transmittance(options.altitude, elevation, options.steps)
        plane = [
            options.illuminance * value * max(math.sin(elevation), 0.0) / math.pi * exposure
            for value in transmitted
        ]
        luminance = sum(weight * value for weight, value in zip(REC709_LUMINANCE, plane))
        depth_text = "ground" if depth is None else " ".join(f"{value:.6f}" for value in depth)
        print(
            f"elevation {degrees:7.3f}  tau {depth_text}  T {' '.join(f'{value:.6f}' for value in transmitted)}"
            f"  plane {' '.join(f'{value:.6g}' for value in plane)} {unit} (Y {luminance:.6g})"
        )


if __name__ == "__main__":
    main()
