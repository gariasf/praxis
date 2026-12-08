//! S3 of the sky prototype: the Prague fitted sky model, its ground dataset
//! (`SkyModelDatasetGround.dat`, which `PRAXIS_PRAGUE_DATASET` names, never
//! in the repository) read on the CPU at its clearest visibility, 131.8 km.
//! Each time the sun moves, the CPU picks the coefficients of the two
//! elevations and two ground albedos around it and uploads them, and a
//! compute stage fills the sky view from them each frame, its 11 spectral
//! channels weighted into linear Rec. 709 relative to the sun's light at the
//! top of the atmosphere, channel by channel, as a white sun of the
//! prototype's illuminance would light it. The sun's light at the ground is
//! the model's transmittance toward it, on the CPU. Ported from
//! PragueSkyModel.cpp at github.com/PetrVevoda/pragueskymodel 2385c91
//! (Apache-2.0, Copyright 2022 Charles University).

use std::io::{Read, Seek, SeekFrom};

use crate::render::shaders;
use crate::render::sky_pass::{
    D2, READ_ONLY_STORAGE, Stage, StageBinding, UNIFORM, stage, written,
};
use crate::stats::{Counted, GpuMemory, GpuMemoryKind};

const CHANNELS: usize = 11;
/// The model's planet and the altitude it lifts every viewpoint by, metres.
const PLANET_RADIUS: f64 = 6_378_000.0;
const SAFETY_ALTITUDE: f64 = 50.0;
const DISTANCE_TO_EDGE: f64 = 1_571_524.413613;
const ATMOSPHERE_WIDTH: f64 = 100_000.0;
/// The ground albedo every sky model of the prototype shares.
const GROUND_ALBEDO: f64 = 0.3;

/// The sun's spectral radiance at the top of the atmosphere, W/(m² sr nm),
/// averaged over each 40 nm channel from 320 nm: the model's own table,
/// 1 nm apart.
const SUN_RADIANCE: [f64; CHANNELS] = [
    13606.71375,
    16691.365,
    24463.92875,
    28685.42125,
    27044.3275,
    26655.5675,
    25848.845,
    24024.07125,
    21919.8,
    19988.8325,
    18279.515,
];

/// Each channel's linear Rec. 709 red, green and blue: the CIE 1931 2°
/// functions of Wyman, Sloan and Shirley's multi-lobe fit (JCGT 2(2), 2013)
/// summed 1 nm apart over it, in XYZ to Rec. 709's matrix.
const CHANNEL_RGB: [[f64; 3]; CHANNELS] = [
    [-0.002165, 0.000887, 0.003203],
    [-0.090423, -0.010181, 0.575051],
    [4.883581, -4.449729, 33.516731],
    [0.037927, -2.947851, 64.194630],
    [-24.846215, 26.563656, 10.961048],
    [-18.141371, 57.483751, -5.656311],
    [62.930634, 29.434314, -4.935854],
    [82.728216, -2.952808, -1.312403],
    [19.933172, -1.664608, -0.196755],
    [0.897703, 0.076677, -0.027881],
    [0.002045, 0.010398, -0.001346],
];

/// What the sky-view stage reads, as `sky_prague.wgsl` declares it.
#[repr(C)]
#[derive(Copy, Clone, Default, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct PragueUniform {
    /// The albedo's and the elevation's interpolation factors, the sun's
    /// elevation in radians and the view correction at the viewpoint's
    /// altitude.
    pub(crate) factors: [f32; 4],
    /// The rank, and the counts of the sun, zenith and emphasis breaks.
    pub(crate) counts: [u32; 4],
    /// The zenith coefficients' offset, the stride between ranks, the
    /// emphasis coefficients' offset and the floats of one configuration.
    pub(crate) offsets: [u32; 4],
    /// Each channel's weights into red, green and blue, relative to the
    /// sun's at the top of the atmosphere.
    pub(crate) channel_weights: [[f32; 4]; CHANNELS],
}

/// The radiance coefficients of the dataset's clearest visibility, and its
/// transmittance.
struct Dataset {
    albedos: Vec<f64>,
    elevations: Vec<f64>,
    rank: usize,
    sun_breaks: Vec<f64>,
    zenith_breaks: Vec<f64>,
    emphasis_breaks: Vec<f64>,
    /// Per configuration, `floats_per_configuration`, channel fastest, then
    /// elevation, then albedo.
    radiance: Vec<f32>,
    floats_per_configuration: usize,
    distance_count: usize,
    transmittance_altitude_count: usize,
    transmittance_rank: usize,
    transmittance_altitudes: Vec<f64>,
    transmittance_visibility_count: usize,
    transmittance_u: Vec<f32>,
    transmittance_v: Vec<f32>,
}

struct Reader<R> {
    inner: R,
}

impl<R: Read + Seek> Reader<R> {
    fn bytes<const N: usize>(&mut self) -> [u8; N] {
        let mut bytes = [0; N];
        if let Err(error) = self.inner.read_exact(&mut bytes) {
            panic!("the Prague dataset ended early: {error}");
        }
        bytes
    }
    fn int(&mut self) -> usize {
        i32::from_le_bytes(self.bytes()) as usize
    }
    fn double(&mut self) -> f64 {
        f64::from_le_bytes(self.bytes())
    }
    fn doubles(&mut self) -> Vec<f64> {
        let count = self.int();
        (0..count).map(|_| self.double()).collect()
    }
    fn half(&mut self) -> f32 {
        half_to_f32(u16::from_le_bytes(self.bytes()))
    }
    fn float(&mut self) -> f32 {
        f32::from_le_bytes(self.bytes())
    }
    fn skip(&mut self, bytes: u64) {
        if let Err(error) = self.inner.seek(SeekFrom::Current(bytes as i64)) {
            panic!("seeking in the Prague dataset failed: {error}");
        }
    }
}

/// IEEE 754 binary16 to f32, subnormals included.
fn half_to_f32(bits: u16) -> f32 {
    let sign = if bits & 0x8000 != 0 { -1.0 } else { 1.0 };
    let exponent = i32::from((bits >> 10) & 0x1f);
    let mantissa = f32::from(bits & 0x3ff);
    match exponent {
        0 => sign * mantissa * 2f32.powi(-24),
        31 => sign * f32::INFINITY,
        _ => sign * (1.0 + mantissa / 1024.0) * 2f32.powi(exponent - 15),
    }
}

impl Dataset {
    /// The dataset at `path`, its last visibility's radiance alone.
    fn read(path: &str) -> Dataset {
        let file = std::fs::File::open(path)
            .unwrap_or_else(|error| panic!("the Prague dataset {path} did not open: {error}"));
        let mut reader = Reader {
            inner: std::io::BufReader::with_capacity(1 << 20, file),
        };
        let visibilities = reader.doubles();
        let albedos = reader.doubles();
        let altitudes = reader.doubles();
        let elevations = reader.doubles();
        let channels = reader.int();
        assert_eq!(channels, CHANNELS, "the Prague dataset's channels");
        assert_eq!(altitudes.len(), 1, "the ground dataset's one altitude");
        let _channel_start = reader.double();
        let _channel_width = reader.double();
        let rank = reader.int();
        let sun_breaks = reader.doubles();
        let zenith_breaks = reader.doubles();
        let emphasis_breaks = reader.doubles();
        let configurations_per_visibility = channels * elevations.len() * albedos.len();
        let configuration_bytes =
            ((sun_breaks.len() + zenith_breaks.len()) * 2 + 8) * rank + emphasis_breaks.len() * 2;
        reader.skip(
            ((visibilities.len() - 1) * configurations_per_visibility * configuration_bytes) as u64,
        );
        let floats_per_configuration =
            rank * (sun_breaks.len() + zenith_breaks.len()) + emphasis_breaks.len();
        let mut radiance =
            Vec::with_capacity(configurations_per_visibility * floats_per_configuration);
        for _ in 0..configurations_per_visibility {
            for _ in 0..rank {
                for _ in 0..sun_breaks.len() {
                    radiance.push(reader.half());
                }
                let zenith_scale = reader.double();
                for _ in 0..zenith_breaks.len() {
                    radiance.push((f64::from(reader.half()) / zenith_scale) as f32);
                }
            }
            for _ in 0..emphasis_breaks.len() {
                radiance.push(reader.half());
            }
        }
        let distance_count = reader.int();
        let transmittance_altitude_count = reader.int();
        let transmittance_visibility_count = reader.int();
        let altitude_count = reader.int();
        let transmittance_rank = reader.int();
        let transmittance_altitudes: Vec<f64> = (0..altitude_count)
            .map(|_| f64::from(reader.float()))
            .collect();
        for _ in 0..transmittance_visibility_count {
            reader.float();
        }
        let u_count =
            distance_count * transmittance_altitude_count * transmittance_rank * altitude_count;
        let v_count =
            transmittance_visibility_count * transmittance_rank * channels * altitude_count;
        let transmittance_u: Vec<f32> = (0..u_count).map(|_| reader.float()).collect();
        let transmittance_v: Vec<f32> = (0..v_count).map(|_| reader.float()).collect();
        // What the model keeps in CPU memory: its radiance and transmittance.
        let held_bytes =
            size_of::<f32>() * (radiance.len() + transmittance_u.len() + transmittance_v.len());
        tracing::info!(
            path,
            visibility_km = visibilities[visibilities.len() - 1],
            floats = radiance.len(),
            held_bytes,
            "read the Prague dataset"
        );
        Dataset {
            albedos,
            elevations,
            rank,
            sun_breaks,
            zenith_breaks,
            emphasis_breaks,
            radiance,
            floats_per_configuration,
            distance_count,
            transmittance_altitude_count,
            transmittance_rank,
            transmittance_altitudes,
            transmittance_visibility_count,
            transmittance_u,
            transmittance_v,
        }
    }

    /// The channel-fastest coefficients of the configuration at `elevation`
    /// and `albedo`, all 11 channels.
    fn configuration(&self, elevation: usize, albedo: usize) -> &[f32] {
        let first = CHANNELS * (elevation + self.elevations.len() * albedo);
        let floats = self.floats_per_configuration;
        &self.radiance[first * floats..(first + CHANNELS) * floats]
    }

    /// The transmittance from a viewpoint `altitude` metres up along a ray
    /// `theta` from its zenith to the atmosphere's edge or the ground, in
    /// `channel`, at the clearest visibility.
    fn transmittance(&self, theta: f64, altitude: f64, channel: usize) -> f64 {
        let (altitude_index, altitude_factor) =
            interpolation(altitude, &self.transmittance_altitudes);
        let (altitude_parameter, distance_parameter) =
            self.transmittance_parameters(theta, altitude);
        let visibility = self.transmittance_visibility_count - 1;
        let low = self.reconstruct_transmittance(
            visibility,
            altitude_index,
            altitude_parameter,
            distance_parameter,
            channel,
        );
        let value = if altitude_factor > 0.0 {
            let high = self.reconstruct_transmittance(
                visibility,
                altitude_index + 1,
                altitude_parameter,
                distance_parameter,
                channel,
            );
            low + (high - low) * altitude_factor
        } else {
            low
        };
        value * value
    }

    fn transmittance_parameters(&self, theta: f64, altitude: f64) -> ((usize, f64), (usize, f64)) {
        let (direction_x, direction_y) = (theta.sin(), theta.cos());
        let position_y = PLANET_RADIUS + altitude;
        let edge = PLANET_RADIUS + ATMOSPHERE_WIDTH;
        let distance = if altitude < 0.3 {
            if theta <= 0.5 * std::f64::consts::PI {
                circle_distance(direction_x, direction_y, position_y, edge)
            } else {
                0.0
            }
        } else {
            let ground = circle_distance(direction_x, direction_y, position_y, PLANET_RADIUS);
            if ground < 0.0 {
                circle_distance(direction_x, direction_y, position_y, edge)
            } else {
                ground
            }
        };
        let (x, y) = (direction_x * distance, direction_y * distance + position_y);
        let from_centre = (x * x + y * y).sqrt();
        let altitude_unit = ((from_centre - PLANET_RADIUS).clamp(0.0, ATMOSPHERE_WIDTH)
            / ATMOSPHERE_WIDTH)
            .powf(1.0 / 3.0);
        let distance_unit = ((y / from_centre).acos() * PLANET_RADIUS / DISTANCE_TO_EDGE)
            .sqrt()
            .sqrt()
            .min(1.0);
        (
            transmittance_interpolation(altitude_unit, self.transmittance_altitude_count, 3.0),
            transmittance_interpolation(distance_unit, self.distance_count, 4.0),
        )
    }

    fn reconstruct_transmittance(
        &self,
        visibility: usize,
        altitude: usize,
        (a_index, a_factor): (usize, f64),
        (d_index, d_factor): (usize, f64),
        channel: usize,
    ) -> f64 {
        let rank = self.transmittance_rank;
        let altitude_count = self.transmittance_altitudes.len();
        let coefficients = &self.transmittance_v
            [((visibility * altitude_count + altitude) * CHANNELS + channel) * rank..];
        let mut values = [0.0f64; 4];
        let mut index = 0;
        for a in a_index..=a_index + 1 {
            if a >= self.transmittance_altitude_count {
                continue;
            }
            for d in d_index..=d_index + 1 {
                if d >= self.distance_count {
                    continue;
                }
                let base = &self.transmittance_u[altitude
                    * self.transmittance_altitude_count
                    * self.distance_count
                    * rank
                    + (d * self.transmittance_altitude_count + a) * rank..];
                values[index] = (0..rank)
                    .map(|i| f64::from(base[i]) * f64::from(coefficients[i]))
                    .sum();
                index += 1;
            }
        }
        if d_factor > 0.0 {
            values[0] += (values[1] - values[0]) * d_factor;
            values[1] = values[2] + (values[3] - values[2]) * d_factor;
        }
        values[0] = values[0].max(0.0);
        if a_factor > 0.0 {
            values[1] = values[1].max(0.0);
            values[0] += (values[1] - values[0]) * a_factor;
        }
        values[0]
    }
}

/// The reference's ray-circle distance from (0, `position_y`).
fn circle_distance(direction_x: f64, direction_y: f64, position_y: f64, radius: f64) -> f64 {
    let a = direction_x * direction_x + direction_y * direction_y;
    let b = 2.0 * position_y * direction_y;
    let c = position_y * position_y - radius * radius;
    let discriminant = b * b - 4.0 * a * c;
    if discriminant <= 0.0 {
        return -1.0;
    }
    let root = discriminant.sqrt();
    let (near, far) = ((-b + root) / (2.0 * a), (-b - root) / (2.0 * a));
    if near > 0.0 && far > 0.0 {
        near.min(far)
    } else {
        near.max(far)
    }
}

/// The reference's index and factor of `value` among sorted `breaks`.
fn interpolation(value: f64, breaks: &[f64]) -> (usize, f64) {
    let clamped = value.clamp(breaks[0], breaks[breaks.len() - 1]);
    let next = 1 + breaks[1..].partition_point(|&each| each <= clamped);
    let index = next - 1;
    if next == breaks.len() {
        (index, 0.0)
    } else {
        (
            index,
            (clamped - breaks[index]) / (breaks[next] - breaks[index]),
        )
    }
}

fn transmittance_interpolation(value: f64, count: usize, power: f64) -> (usize, f64) {
    let index = ((value * count as f64) as usize).min(count - 1);
    if index >= count - 1 {
        return (index, 0.0);
    }
    let (low, high) = (
        index as f64 / count as f64,
        (index + 1) as f64 / count as f64,
    );
    let factor = (value.powf(power) - low.powf(power)) / (high.powf(power) - low.powf(power));
    (index, factor.clamp(0.0, 1.0))
}

pub struct PragueSky {
    dataset: Dataset,
    uniform: Counted<wgpu::Buffer>,
    breaks: Counted<wgpu::Buffer>,
    coefficients: Counted<wgpu::Buffer>,
    sky_uniform: wgpu::Buffer,
    sky_view: wgpu::TextureView,
    /// The sun the coefficients were last picked for, toward it.
    picked_for: Option<glam::Vec3>,
}

impl PragueSky {
    pub fn new(
        device: &wgpu::Device,
        memory: &GpuMemory,
        sky_uniform: &wgpu::Buffer,
        sky_view: &wgpu::TextureView,
    ) -> PragueSky {
        let path = std::env::var("PRAXIS_PRAGUE_DATASET")
            .unwrap_or_else(|_| panic!("PRAXIS_PRAGUE_DATASET names no Prague dataset"));
        let dataset = Dataset::read(&path);
        let buffer = |label, size, usage| {
            memory.create_buffer(
                device,
                GpuMemoryKind::SceneAndPassBuffers,
                &wgpu::BufferDescriptor {
                    label: Some(label),
                    size,
                    usage: usage | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                },
            )
        };
        let float = size_of::<f32>() as u64;
        let break_count =
            dataset.sun_breaks.len() + dataset.zenith_breaks.len() + dataset.emphasis_breaks.len();
        PragueSky {
            uniform: buffer(
                "Prague Uniform",
                size_of::<PragueUniform>() as u64,
                wgpu::BufferUsages::UNIFORM,
            ),
            breaks: buffer(
                "Prague Breaks",
                break_count as u64 * float,
                wgpu::BufferUsages::STORAGE,
            ),
            coefficients: buffer(
                "Prague Coefficients",
                (4 * CHANNELS * dataset.floats_per_configuration) as u64 * float,
                wgpu::BufferUsages::STORAGE,
            ),
            dataset,
            sky_uniform: sky_uniform.clone(),
            sky_view: sky_view.clone(),
            picked_for: None,
        }
    }

    pub fn sky_view_stage(&self, device: &wgpu::Device) -> Stage {
        let module = device.create_shader_module(shaders::SKY_PRAGUE.descriptor());
        let [width, height] = crate::render::sky_pass::SKY_VIEW_SIZE;
        let bindings: Vec<StageBinding<'_>> = vec![
            (0, UNIFORM, self.sky_uniform.as_entire_binding()),
            (1, UNIFORM, self.uniform.as_entire_binding()),
            (2, READ_ONLY_STORAGE, self.breaks.as_entire_binding()),
            (3, READ_ONLY_STORAGE, self.coefficients.as_entire_binding()),
            (
                4,
                written(D2),
                wgpu::BindingResource::TextureView(&self.sky_view),
            ),
        ];
        stage(
            device,
            &module,
            "build_prague_sky_view",
            bindings,
            [width.div_ceil(8), height.div_ceil(8), 1],
        )
    }

    /// The sun's illuminance at the ground toward `toward_sun`, lux, per
    /// Rec. 709 channel: the prototype's at the top of the atmosphere times
    /// the model's transmittance, weighted by the sun's spectrum.
    pub fn sun_at_ground(&self, toward_sun: glam::Vec3) -> glam::Vec3 {
        let theta = f64::from(toward_sun.y.clamp(-1.0, 1.0)).acos();
        let mut through = [0.0f64; 3];
        let mut top = [0.0f64; 3];
        for channel in 0..CHANNELS {
            let transmittance = self.dataset.transmittance(theta, SAFETY_ALTITUDE, channel);
            for colour in 0..3 {
                let weight = SUN_RADIANCE[channel] * CHANNEL_RGB[channel][colour];
                through[colour] += weight * transmittance;
                top[colour] += weight;
            }
        }
        let illuminance = f64::from(crate::render::sky_pass::TOP_OF_ATMOSPHERE_ILLUMINANCE);
        glam::DVec3::from_array(std::array::from_fn(|colour| {
            illuminance * (through[colour] / top[colour]).max(0.0)
        }))
        .as_vec3()
    }

    /// Uploads the coefficients around the sun toward `toward_sun`, if it
    /// moved, and the breaks on the first call.
    pub fn update(&mut self, queue: &wgpu::Queue, toward_sun: glam::Vec3) {
        if self.picked_for == Some(toward_sun) {
            return;
        }
        let dataset = &self.dataset;
        if self.picked_for.is_none() {
            let breaks: Vec<f32> = dataset
                .sun_breaks
                .iter()
                .chain(&dataset.zenith_breaks)
                .chain(&dataset.emphasis_breaks)
                .map(|&value| value as f32)
                .collect();
            queue.write_buffer(&self.breaks, 0, bytemuck::cast_slice(&breaks));
        }
        self.picked_for = Some(toward_sun);
        let elevation = f64::from(toward_sun.y.clamp(-1.0, 1.0)).asin();
        let (elevation_index, elevation_factor) =
            interpolation(elevation.to_degrees(), &dataset.elevations);
        let (albedo_index, albedo_factor) = interpolation(GROUND_ALBEDO, &dataset.albedos);
        let floats = CHANNELS * dataset.floats_per_configuration;
        for corner in 0..4 {
            let elevation = (elevation_index + corner % 2).min(dataset.elevations.len() - 1);
            let albedo = (albedo_index + corner / 2).min(dataset.albedos.len() - 1);
            let offset = (corner * floats * size_of::<f32>()) as u64;
            queue.write_buffer(
                &self.coefficients,
                offset,
                bytemuck::cast_slice(dataset.configuration(elevation, albedo)),
            );
        }
        let top: [f64; 3] = std::array::from_fn(|colour| {
            (0..CHANNELS)
                .map(|channel| SUN_RADIANCE[channel] * CHANNEL_RGB[channel][colour])
                .sum::<f64>()
        });
        // The sun's disc as the model takes it: 0.2667° across its radius.
        let solid_angle = 2.0 * std::f64::consts::PI * (1.0 - 0.004_654_793f64.cos());
        let channel_weights = std::array::from_fn(|channel| {
            let [red, green, blue] = std::array::from_fn(|colour| {
                (CHANNEL_RGB[channel][colour] / (solid_angle * top[colour])) as f32
            });
            [red, green, blue, 0.0]
        });
        let altitude = SAFETY_ALTITUDE;
        let distance = PLANET_RADIUS + altitude;
        let correction = (altitude * (2.0 * PLANET_RADIUS + altitude)).sqrt() / distance;
        let sun_count = dataset.sun_breaks.len() as u32;
        let stride = sun_count + dataset.zenith_breaks.len() as u32;
        let uniform = PragueUniform {
            factors: [
                albedo_factor as f32,
                elevation_factor as f32,
                elevation as f32,
                correction as f32,
            ],
            counts: [
                dataset.rank as u32,
                sun_count,
                dataset.zenith_breaks.len() as u32,
                dataset.emphasis_breaks.len() as u32,
            ],
            offsets: [
                sun_count,
                stride,
                dataset.rank as u32 * stride,
                dataset.floats_per_configuration as u32,
            ],
            channel_weights,
        };
        queue.write_buffer(&self.uniform, 0, bytemuck::bytes_of(&uniform));
        tracing::info!(
            elevation_degrees = elevation.to_degrees(),
            elevation_index,
            elevation_factor,
            albedo_factor,
            "picked the Prague coefficients"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn halves_convert_as_ieee_754_does() {
        assert_eq!(half_to_f32(0x3c00), 1.0);
        assert_eq!(half_to_f32(0xc000), -2.0);
        assert_eq!(half_to_f32(0x7bff), 65504.0);
        assert_eq!(half_to_f32(0x0001), 2f32.powi(-24));
        assert_eq!(half_to_f32(0x3555), 0.333_251_95);
    }

    #[test]
    fn interpolation_matches_the_reference_at_and_between_breaks() {
        let breaks = [0.0, 1.0, 3.0];
        assert_eq!(interpolation(-1.0, &breaks), (0, 0.0));
        assert_eq!(interpolation(0.5, &breaks), (0, 0.5));
        assert_eq!(interpolation(1.0, &breaks), (1, 0.0));
        assert_eq!(interpolation(2.0, &breaks), (1, 0.5));
        assert_eq!(interpolation(3.0, &breaks), (2, 0.0));
        assert_eq!(interpolation(9.0, &breaks), (2, 0.0));
    }
}
