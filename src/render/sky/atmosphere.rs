//! The atmosphere on the CPU, as `tables.wgsl` marches it: what the sun's
//! light keeps on its way down, and what the sky lays on level ground. In
//! kilometres from the planet's centre, per unit of the sun's illuminance.
//! The medium and the multiple scattering approximation are adapted from
//! Sébastien Hillaire's UnrealEngineSkyAtmosphere (MIT).

use std::f64::consts::PI;

use glam::DVec3;

pub const GROUND_RADIUS_KM: f64 = 6360.0;
pub const TOP_RADIUS_KM: f64 = 6460.0;
pub const RAYLEIGH_SCATTERING_PER_KM: DVec3 = DVec3::new(5.802e-3, 13.558e-3, 33.1e-3);
pub const RAYLEIGH_SCALE_HEIGHT_KM: f64 = 8.0;
pub const MIE_SCATTERING_PER_KM: f64 = 3.996e-3;
pub const MIE_EXTINCTION_PER_KM: f64 = 4.44e-3;
pub const MIE_SCALE_HEIGHT_KM: f64 = 1.2;
pub const MIE_ASYMMETRY: f64 = 0.8;
pub const OZONE_ABSORPTION_PER_KM: DVec3 = DVec3::new(0.650e-3, 1.881e-3, 0.085e-3);
pub const OZONE_CENTRE_KM: f64 = 25.0;
pub const OZONE_HALF_WIDTH_KM: f64 = 15.0;
pub const GROUND_ALBEDO: f64 = 0.3;

/// The sun's angular radius, half of Blender's default sun size.
pub const SUN_ANGULAR_RADIUS: f64 = 0.004756;

const TRANSMITTANCE_STEPS: u32 = 64;
const MARCH_STEPS: u32 = 48;
const MULTIPLE_SCATTERING_GRID: usize = 16;
const HEMISPHERE_STEPS: u32 = 16;

struct Medium {
    rayleigh_scattering: DVec3,
    mie_scattering: f64,
    extinction: DVec3,
}

fn medium_at(radius_km: f64) -> Medium {
    let altitude_km = (radius_km - GROUND_RADIUS_KM).max(0.0);
    let rayleigh_density = (-altitude_km / RAYLEIGH_SCALE_HEIGHT_KM).exp();
    let mie_density = (-altitude_km / MIE_SCALE_HEIGHT_KM).exp();
    let ozone_density =
        (1.0 - (altitude_km - OZONE_CENTRE_KM).abs() / OZONE_HALF_WIDTH_KM).max(0.0);
    let rayleigh_scattering = RAYLEIGH_SCATTERING_PER_KM * rayleigh_density;
    Medium {
        rayleigh_scattering,
        mie_scattering: MIE_SCATTERING_PER_KM * mie_density,
        extinction: rayleigh_scattering
            + DVec3::splat(MIE_EXTINCTION_PER_KM * mie_density)
            + OZONE_ABSORPTION_PER_KM * ozone_density,
    }
}

fn rayleigh_phase(cos_angle: f64) -> f64 {
    3.0 / (16.0 * PI) * (1.0 + cos_angle * cos_angle)
}

fn mie_phase(cos_angle: f64) -> f64 {
    let asymmetry = MIE_ASYMMETRY;
    let scale = 3.0 / (8.0 * PI) * (1.0 - asymmetry * asymmetry) / (2.0 + asymmetry * asymmetry);
    scale * (1.0 + cos_angle * cos_angle)
        / (1.0 + asymmetry * asymmetry - 2.0 * asymmetry * cos_angle).powf(1.5)
}

fn ray_hits_ground(radius: f64, cos_zenith: f64) -> bool {
    cos_zenith < 0.0
        && radius * radius * (cos_zenith * cos_zenith - 1.0) + GROUND_RADIUS_KM * GROUND_RADIUS_KM
            >= 0.0
}

fn distance_to_boundary(radius: f64, cos_zenith: f64) -> f64 {
    let discriminant = |boundary: f64| {
        (radius * radius * (cos_zenith * cos_zenith - 1.0) + boundary * boundary).max(0.0)
    };
    if ray_hits_ground(radius, cos_zenith) {
        (-radius * cos_zenith - discriminant(GROUND_RADIUS_KM).sqrt()).max(0.0)
    } else {
        (-radius * cos_zenith + discriminant(TOP_RADIUS_KM).sqrt()).max(0.0)
    }
}

/// What the sun's light keeps down to `radius`, where the sun's zenith
/// cosine is `cos_sun_zenith`: none past the horizon.
pub fn sun_transmittance(radius: f64, cos_sun_zenith: f64) -> DVec3 {
    if ray_hits_ground(radius, cos_sun_zenith) {
        return DVec3::ZERO;
    }
    let step_km = distance_to_boundary(radius, cos_sun_zenith) / f64::from(TRANSMITTANCE_STEPS);
    let optical_depth: DVec3 = (0..=TRANSMITTANCE_STEPS)
        .map(|index| {
            let distance_km = f64::from(index) * step_km;
            let sample_radius = (distance_km * distance_km
                + 2.0 * radius * cos_sun_zenith * distance_km
                + radius * radius)
                .sqrt();
            let weight = if index == 0 || index == TRANSMITTANCE_STEPS {
                0.5
            } else {
                1.0
            };
            medium_at(sample_radius).extinction * weight * step_km
        })
        .sum();
    (-optical_depth).exp()
}

/// Every order of scattering past the first, as isotropic luminance, over a
/// grid of the sun's zenith cosine and the radius.
struct MultipleScattering {
    grid: Vec<DVec3>,
}

impl MultipleScattering {
    fn new() -> MultipleScattering {
        let size = MULTIPLE_SCATTERING_GRID;
        let unit = |index: usize| index as f64 / (size - 1) as f64;
        let grid = (0..size * size)
            .map(|index| {
                let cos_sun_zenith = unit(index % size) * 2.0 - 1.0;
                let radius =
                    GROUND_RADIUS_KM + unit(index / size) * (TOP_RADIUS_KM - GROUND_RADIUS_KM);
                every_order(radius, cos_sun_zenith)
            })
            .collect();
        MultipleScattering { grid }
    }

    fn at(&self, radius: f64, cos_sun_zenith: f64) -> DVec3 {
        let size = MULTIPLE_SCATTERING_GRID;
        let scale = (size - 1) as f64;
        let across = ((cos_sun_zenith * 0.5 + 0.5) * scale).clamp(0.0, scale);
        let height = (radius - GROUND_RADIUS_KM) / (TOP_RADIUS_KM - GROUND_RADIUS_KM);
        let up = (height * scale).clamp(0.0, scale);
        let (column, row) = ((across as usize).min(size - 2), (up as usize).min(size - 2));
        let (column_weight, row_weight) = (across - column as f64, up - row as f64);
        let texel = |column: usize, row: usize| self.grid[row * size + column];
        texel(column, row)
            .lerp(texel(column + 1, row), column_weight)
            .lerp(
                texel(column, row + 1).lerp(texel(column + 1, row + 1), column_weight),
                row_weight,
            )
    }
}

fn every_order(radius: f64, cos_sun_zenith: f64) -> DVec3 {
    const PER_AXIS: u32 = 8;
    const STEPS: u32 = 20;
    let origin = DVec3::new(0.0, radius, 0.0);
    let sun_direction = DVec3::new(
        (1.0 - cos_sun_zenith * cos_sun_zenith).max(0.0).sqrt(),
        cos_sun_zenith,
        0.0,
    );
    let mut second_order = DVec3::ZERO;
    let mut transfer = DVec3::ZERO;
    for index in 0..PER_AXIS * PER_AXIS {
        let azimuth = 2.0 * PI * (f64::from(index % PER_AXIS) + 0.5) / f64::from(PER_AXIS);
        let cos_polar = 1.0 - 2.0 * (f64::from(index / PER_AXIS) + 0.5) / f64::from(PER_AXIS);
        let sin_polar = (1.0 - cos_polar * cos_polar).max(0.0).sqrt();
        let direction = DVec3::new(
            azimuth.cos() * sin_polar,
            cos_polar,
            azimuth.sin() * sin_polar,
        );
        let reach_km = distance_to_boundary(radius, cos_polar);
        let step_km = reach_km / f64::from(STEPS);
        let mut throughput = DVec3::ONE;
        for step_index in 0..STEPS {
            let position = origin + direction * ((f64::from(step_index) + 0.3) * step_km);
            let sample_radius = position.length();
            let medium = medium_at(sample_radius);
            let scattering = medium.rayleigh_scattering + DVec3::splat(medium.mie_scattering);
            let sunlight =
                sun_transmittance(sample_radius, position.dot(sun_direction) / sample_radius);
            let step_transmittance = (-medium.extinction * step_km).exp();
            let integral = (DVec3::ONE - step_transmittance) / medium.extinction;
            second_order += throughput * sunlight * scattering / (4.0 * PI) * integral;
            transfer += throughput * scattering * integral;
            throughput *= step_transmittance;
        }
        if ray_hits_ground(radius, cos_polar) {
            let ground = origin + direction * reach_km;
            let cos_ground_sun = ground.dot(sun_direction) / ground.length();
            second_order += throughput
                * sun_transmittance(GROUND_RADIUS_KM, cos_ground_sun)
                * cos_ground_sun.max(0.0)
                * GROUND_ALBEDO
                / PI;
        }
    }
    let directions = f64::from(PER_AXIS * PER_AXIS);
    second_order / directions / (DVec3::ONE - transfer / directions)
}

fn sky_luminance(
    origin: DVec3,
    direction: DVec3,
    sun_direction: DVec3,
    multiple_scattering: &MultipleScattering,
) -> DVec3 {
    let origin_radius = origin.length();
    let reach_km = distance_to_boundary(origin_radius, origin.dot(direction) / origin_radius);
    let cos_view_sun = direction.dot(sun_direction);
    let (rayleigh, mie) = (rayleigh_phase(cos_view_sun), mie_phase(cos_view_sun));
    let mut luminance = DVec3::ZERO;
    let mut throughput = DVec3::ONE;
    for index in 0..MARCH_STEPS {
        let start = f64::from(index) / f64::from(MARCH_STEPS);
        let end = f64::from(index + 1) / f64::from(MARCH_STEPS);
        let start_km = start * start * reach_km;
        let step_km = end * end * reach_km - start_km;
        let position = origin + direction * (start_km + 0.3 * step_km);
        let radius = position.length();
        let medium = medium_at(radius);
        let cos_sun_zenith = position.dot(sun_direction) / radius;
        let scattering = medium.rayleigh_scattering + DVec3::splat(medium.mie_scattering);
        let source = sun_transmittance(radius, cos_sun_zenith)
            * (medium.rayleigh_scattering * rayleigh + DVec3::splat(medium.mie_scattering * mie))
            + multiple_scattering.at(radius, cos_sun_zenith) * scattering;
        let step_transmittance = (-medium.extinction * step_km).exp();
        luminance += throughput * source * (DVec3::ONE - step_transmittance) / medium.extinction;
        throughput *= step_transmittance;
    }
    luminance
}

/// What the sky lays on level ground at `radius` with the sun
/// `sun_direction` away, the sun's own light left out.
pub fn sky_illuminance(radius: f64, sun_direction: DVec3) -> DVec3 {
    let multiple_scattering = MultipleScattering::new();
    let origin = DVec3::new(0.0, radius, 0.0);
    let polar_step = PI / 2.0 / f64::from(HEMISPHERE_STEPS);
    let azimuth_step = 2.0 * PI / f64::from(4 * HEMISPHERE_STEPS);
    let mut illuminance = DVec3::ZERO;
    for polar_index in 0..HEMISPHERE_STEPS {
        let polar = (f64::from(polar_index) + 0.5) * polar_step;
        for azimuth_index in 0..4 * HEMISPHERE_STEPS {
            let azimuth = (f64::from(azimuth_index) + 0.5) * azimuth_step;
            let direction = DVec3::new(
                azimuth.cos() * polar.sin(),
                polar.cos(),
                azimuth.sin() * polar.sin(),
            );
            illuminance += sky_luminance(origin, direction, sun_direction, &multiple_scattering)
                * polar.cos()
                * polar.sin()
                * polar_step
                * azimuth_step;
        }
    }
    illuminance
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_zenith_sun_keeps_what_the_optical_depths_leave() {
        let optical_depth = RAYLEIGH_SCATTERING_PER_KM * RAYLEIGH_SCALE_HEIGHT_KM
            + DVec3::splat(MIE_EXTINCTION_PER_KM * MIE_SCALE_HEIGHT_KM)
            + OZONE_ABSORPTION_PER_KM * OZONE_HALF_WIDTH_KM;
        let kept = sun_transmittance(GROUND_RADIUS_KM, 1.0);
        assert!(
            (kept - (-optical_depth).exp()).abs().max_element() < 2e-3,
            "{kept}"
        );
    }

    #[test]
    fn a_high_sun_lays_a_blue_sky_on_the_ground() {
        let sun_direction = DVec3::new(0.5, 0.86, 0.0).normalize();
        let sky = sky_illuminance(GROUND_RADIUS_KM + 0.001, sun_direction);
        assert!(sky.z > sky.y && sky.y > sky.x, "{sky}");
        assert!((0.02..0.3).contains(&sky.y), "{sky}");
    }
}
