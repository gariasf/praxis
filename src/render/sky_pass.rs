//! The atmosphere ADR 0028's sky is drawn from, and the sizes of the tables
//! that hold it, which the shaders' assembly declares to WGSL.

/// Earth's atmosphere as Hillaire's reference code sets it, in kilometres
/// [ref:hillaire-2020-earth-atmosphere].
pub const PLANET_RADIUS_KM: f32 = 6360.0;
pub const TOP_RADIUS_KM: f32 = 6460.0;
pub const RAYLEIGH_SCATTERING_PER_KM: [f32; 3] = [5.802e-3, 13.558e-3, 33.1e-3];
pub const RAYLEIGH_SCALE_HEIGHT_KM: f32 = 8.0;
pub const MIE_SCATTERING_PER_KM: f32 = 3.996e-3;
pub const MIE_EXTINCTION_PER_KM: f32 = 4.44e-3;
pub const MIE_SCALE_HEIGHT_KM: f32 = 1.2;
pub const MIE_ASYMMETRY: f32 = 0.8;
pub const OZONE_ABSORPTION_PER_KM: [f32; 3] = [0.650e-3, 1.881e-3, 0.085e-3];
pub const OZONE_CENTRE_KM: f32 = 25.0;
pub const OZONE_HALF_WIDTH_KM: f32 = 15.0;

pub const TRANSMITTANCE_SIZE: [u32; 2] = [256, 64];
pub const SKY_VIEW_SIZE: [u32; 2] = [192, 108];
/// Steps along a ray of the transmittance table.
pub const TRANSMITTANCE_SAMPLES: u32 = 64;
