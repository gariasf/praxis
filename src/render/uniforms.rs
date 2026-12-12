/// The light buffer's counts, its directional lights first, the scene's
/// ambient illuminance, and whether the frame has a sky.
#[repr(C)]
#[derive(Copy, Clone, Default, bytemuck::Pod, bytemuck::Zeroable)]
pub struct LightUniform {
    pub ambient_illuminance: [f32; 4], // rgb = the scene's ambient illuminance, w = unused
    pub directional_light_count: u32,
    pub point_light_count: u32,
    /// 1 on a frame whose sky pass runs, whose aerial perspective the lit
    /// pass applies, or 0.
    pub has_sky: u32,
    pub _pad: u32,
}

/// A light as the light buffer holds it, directional lights first, then point
/// lights. A point light's position reaches the GPU as an Anchor plus an f32
/// offset, which shaders compose relative to the camera (ADR 0014); a
/// directional light has no position, and its offset holds the direction it
/// shines along.
#[repr(C)]
#[derive(Copy, Clone, Default, bytemuck::Pod, bytemuck::Zeroable)]
pub struct LightData {
    pub anchor: [i32; 3],
    /// A point light's range, in metres; 0 for a directional light.
    pub range: f32,
    pub offset: [f32; 3],
    /// 1 for a point light the hits of the Probe update's rays are lit by, or 0.
    pub bounces: u32,
    /// Its colour times its intensity: candela for a point light, lux for a
    /// directional light (ADR 0023).
    pub intensity: [f32; 3],
    pub _pad_intensity: u32,
}

#[repr(C)]
#[derive(Copy, Clone, Default, bytemuck::Pod, bytemuck::Zeroable)]
pub struct CameraUniform {
    /// Projection times the view rotation: positions reach it relative to
    /// the camera (ADR 0014).
    pub view_proj: [[f32; 4]; 4],
    /// The camera's position as an anchor plus offset (`anchor_and_offset`),
    /// from which the shader composes Instances relative to the camera.
    pub anchor: [i32; 3],
    /// What the lit pass scales luminance by (`Camera::exposure`).
    pub exposure: f32,
    pub offset: [f32; 3],
    /// The LOD error, in metres, the culling pass allows a LOD it draws a
    /// metre from the camera: the LOD threshold's pixels at their size
    /// there, which the Renderer sets from its target's height.
    pub lod_error_per_metre: f32,
    /// The Anchor whose corner is the origin of the bound static TLAS's
    /// frame (ADR 0020), where shadow rays start: the Renderer sets it from
    /// the static TLAS (`StaticTlas::anchor`).
    pub tlas_anchor: [i32; 3],
    /// Entries the dynamic TLAS holds: with none, shadow rays skip it.
    pub dynamic_tlas_entries: u32,
    /// A box in the TLAS's frame that holds every triangle of the dynamic
    /// TLAS's entries, its lowest corner then its highest: shadow rays that
    /// miss it skip the dynamic TLAS (`DynamicTlas::fill`).
    pub dynamic_tlas_bounds_min: [f32; 3],
    /// What a pixel spans a metre from the camera, in metres, which the
    /// Renderer sets from its target's height.
    pub pixel_size_per_metre: f32,
    pub dynamic_tlas_bounds_max: [f32; 3],
    pub _pad_dynamic_tlas_bounds_max: u32,
}
