// SPDX-License-Identifier: MIT
// Bakes the Prague sky model into the sky-view table's texels, as
// src/render/sky/atmosphere.wgsl's sky_view_direction lays them out, for a
// camera `height` metres up: luminance in linear Rec. 709 per unit of the
// model's own sun's illuminance above the atmosphere. The model's
// ground-level dataset holds the sky above the horizon only, so a texel
// under it takes the horizon's value. Writes 200x100 RGBA texels of f32.
//
//     bake <dataset> <sun elevation, degrees> <camera height, metres> <output> <lighting output>
//
// The lighting output is one line of text: the sun's illuminance at the
// ground on a plane facing it, then the sky's on level ground, each as
// linear Rec. 709 per unit of the sun's illuminance above the atmosphere.
//
// bake.sh builds it against the model's source (Apache-2.0), which is not
// part of this repository, and writes response.inc from its test harness.
#include <algorithm>
#include <array>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <iterator>
#include <limits>
#include <vector>

#include "PragueSkyModel.h"

using Vector3 = PragueSkyModel::Vector3;
#include "response.inc"

const int WIDTH = 200;
const int HEIGHT = 100;
const double GROUND_RADIUS_KM = 6360.0;
const double VISIBILITY_KM = 131.8;
const double GROUND_ALBEDO = 0.3;
const double SUN_ANGULAR_RADIUS = 0.004654793;
const double LUMENS_PER_WATT = 683.0;
const double CHANNEL_STEP_NM = 40.0;
const double FIRST_CHANNEL_NM = 380.0;
const int CHANNELS = 11;
const double PI = 3.14159265358979323846;

// The tristimulus values of a spectrum sampled at the model's channels.
template <typename Sample> Vector3 tristimulus(Sample sample) {
    Vector3 xyz;
    for (int channel = 0; channel < CHANNELS; channel++) {
        const double wavelength = FIRST_CHANNEL_NM + channel * CHANNEL_STEP_NM;
        const int index = int((wavelength - SPECTRAL_RESPONSE_START) / SPECTRAL_RESPONSE_STEP);
        if (index >= 0 && index < int(std::size(SPECTRAL_RESPONSE))) {
            xyz = xyz + SPECTRAL_RESPONSE[index] * sample(wavelength);
        }
    }
    return xyz * CHANNEL_STEP_NM;
}

Vector3 rec709(Vector3 xyz) {
    return Vector3(
        3.2404542 * xyz.x - 1.5371385 * xyz.y - 0.4985314 * xyz.z,
        -0.9692660 * xyz.x + 1.8760108 * xyz.y + 0.0415560 * xyz.z,
        0.0556434 * xyz.x - 0.2040259 * xyz.y + 1.0572252 * xyz.z);
}

double unit_range(double coordinate, int size) {
    return std::clamp((coordinate - 0.5 / size) / (1.0 - 1.0 / size), 0.0, 1.0);
}

int main(int count, char** arguments) {
    if (count != 6) {
        std::fprintf(stderr, "bake <dataset> <sun elevation, degrees> <camera height, metres> <output> <lighting output>\n");
        return 1;
    }
    const double sun_elevation = std::atof(arguments[2]) * PI / 180.0;
    const double radius = GROUND_RADIUS_KM + std::atof(arguments[3]) / 1000.0;
    PragueSkyModel model;
    model.initialize(arguments[1], VISIBILITY_KM);
    const Vector3 viewpoint(0.0, 0.0, 0.0);

    // The sun's illuminance above the atmosphere: its radiance at the zenith
    // over what the atmosphere lets through, times its disc's solid angle.
    const auto overhead = model.computeParameters(viewpoint, Vector3(0.0, 0.0, 1.0), PI / 2.0, 0.0, VISIBILITY_KM, GROUND_ALBEDO);
    const Vector3 sun = tristimulus([&](double wavelength) {
        const double kept = model.transmittance(overhead, wavelength, std::numeric_limits<double>::max());
        return kept > 0.0 ? model.sunRadiance(overhead, wavelength) / kept : 0.0;
    });
    const double sun_illuminance = sun.y * LUMENS_PER_WATT * PI * SUN_ANGULAR_RADIUS * SUN_ANGULAR_RADIUS;
    std::printf("sun illuminance above the atmosphere: %.0f lux\n", sun_illuminance);

    const double below = std::acos(std::clamp(std::sqrt(radius * radius - GROUND_RADIUS_KM * GROUND_RADIUS_KM) / radius, 0.0, 1.0));
    const double above = PI - below;
    std::vector<float> texels(size_t(WIDTH) * HEIGHT * 4, 1.0f);
    for (int row = 0; row < HEIGHT; row++) {
        for (int column = 0; column < WIDTH; column++) {
            const double across = unit_range((column + 0.5) / WIDTH, WIDTH);
            const double down = unit_range((row + 0.5) / HEIGHT, HEIGHT);
            const double from_horizon = down < 0.5 ? 1.0 - 2.0 * down : 2.0 * down - 1.0;
            double zenith_angle = down < 0.5 ? above * (1.0 - from_horizon * from_horizon) : above + below * from_horizon * from_horizon;
            zenith_angle = std::min(zenith_angle, PI / 2.0);
            const double cos_azimuth = 1.0 - 2.0 * across * across;
            const double sin_azimuth = std::sqrt(std::max(1.0 - cos_azimuth * cos_azimuth, 0.0));
            const Vector3 direction(std::sin(zenith_angle) * cos_azimuth, std::sin(zenith_angle) * sin_azimuth, std::cos(zenith_angle));
            const auto parameters = model.computeParameters(viewpoint, direction, sun_elevation, 0.0, VISIBILITY_KM, GROUND_ALBEDO);
            const Vector3 xyz = tristimulus([&](double wavelength) { return model.skyRadiance(parameters, wavelength); });
            const double scale = LUMENS_PER_WATT / sun_illuminance;
            float* texel = &texels[(size_t(row) * WIDTH + column) * 4];
            const Vector3 colour = rec709(xyz) * scale;
            texel[0] = float(colour.x);
            texel[1] = float(colour.y);
            texel[2] = float(colour.z);
        }
    }
    FILE* output = std::fopen(arguments[4], "wb");
    if (!output || std::fwrite(texels.data(), sizeof(float), texels.size(), output) != texels.size()) {
        std::fprintf(stderr, "%s: not written\n", arguments[4]);
        return 1;
    }
    std::fclose(output);

    // The sky's illuminance on level ground, and the sun's on a plane facing
    // it, the part of its disc above the horizon, both per unit of its
    // illuminance above the atmosphere.
    const int STEPS = 64;
    Vector3 sky;
    for (int ring = 0; ring < STEPS; ring++) {
        const double zenith_angle = (ring + 0.5) / STEPS * PI / 2.0;
        for (int turn = 0; turn < STEPS; turn++) {
            const double azimuth = (turn + 0.5) / STEPS * PI;
            const Vector3 direction(std::sin(zenith_angle) * std::cos(azimuth), std::sin(zenith_angle) * std::sin(azimuth), std::cos(zenith_angle));
            const auto parameters = model.computeParameters(viewpoint, direction, sun_elevation, 0.0, VISIBILITY_KM, GROUND_ALBEDO);
            const double weight = std::sin(zenith_angle) * std::cos(zenith_angle) * (PI / 2.0 / STEPS) * (2.0 * PI / STEPS);
            sky = sky + tristimulus([&](double wavelength) { return model.skyRadiance(parameters, wavelength); }) * weight;
        }
    }
    const double disc_above_horizon = std::clamp(0.5 + sun_elevation / (2.0 * SUN_ANGULAR_RADIUS), 0.0, 1.0);
    const double seen_elevation = std::max(sun_elevation, SUN_ANGULAR_RADIUS / 2.0);
    const Vector3 toward_sun(std::cos(seen_elevation), 0.0, std::sin(seen_elevation));
    const auto facing = model.computeParameters(viewpoint, toward_sun, seen_elevation, 0.0, VISIBILITY_KM, GROUND_ALBEDO);
    const Vector3 disc = tristimulus([&](double wavelength) { return model.sunRadiance(facing, wavelength); })
        * (PI * SUN_ANGULAR_RADIUS * SUN_ANGULAR_RADIUS * disc_above_horizon);
    std::printf("sun at the ground %.1f lux, sky on level ground %.1f lux\n", disc.y * LUMENS_PER_WATT, sky.y * LUMENS_PER_WATT);
    const Vector3 sun_colour = rec709(disc) * (LUMENS_PER_WATT / sun_illuminance);
    const Vector3 sky_colour = rec709(sky) * (LUMENS_PER_WATT / sun_illuminance);
    FILE* lighting = std::fopen(arguments[5], "w");
    if (!lighting) {
        std::fprintf(stderr, "%s: not written\n", arguments[5]);
        return 1;
    }
    std::fprintf(lighting, "%.9g %.9g %.9g %.9g %.9g %.9g\n", sun_colour.x, sun_colour.y, sun_colour.z, sky_colour.x, sky_colour.y, sky_colour.z);
    std::fclose(lighting);
    return 0;
}
