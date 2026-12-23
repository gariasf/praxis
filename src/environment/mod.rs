use bevy_ecs::prelude::*;

/// The light a Scene's surroundings give: the illuminance a surface
/// receives from all around with nothing hiding it, and the luminance of the
/// background, seen wherever nothing is drawn (ADR 0023). A Probe's ray that
/// hits nothing takes the illuminance as the sky's light, and a surface past
/// the last Cascade, or any with the Probes off, receives it unhidden as its
/// ambient (ADR 0020). With `sky` on and a directional light, its sun, the
/// atmosphere's sky is drawn in place of the background, a Probe's ray that
/// hits nothing reads that sky in its direction, and the sky's illuminance at
/// the ground replaces the ambient illuminance, as the sun's there replaces
/// the sun's intensity (ADR 0028).
/// The default is dark.
#[derive(Resource, Clone, Copy, Default)]
pub struct Environment {
    pub ambient_illuminance: glam::Vec3,
    pub background_luminance: glam::Vec3,
    pub sky: bool,
}
