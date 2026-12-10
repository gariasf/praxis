use crate::assets::{MaterialPool, MeshPool};
use crate::render::{InstanceData, NO_MATERIAL, NO_MESH};

/// The one diffuse colour and emissive a ray's hit reads for an Instance, in
/// linear light, the emissive in cd/m².
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct BounceColour {
    pub diffuse_colour: glam::Vec3,
    pub emissive: glam::Vec3,
}

/// A Bounce colour as the GPU holds it, which WGSL's `unpack_bounce_colour`
/// reads: the diffuse colour as unorms of 11, 11 and 10 bits, lowest first; and
/// the emissive as three 9-bit mantissas, lowest first, of one 5-bit exponent
/// whose bias is 15 (RGB9E5).
pub type PackedBounceColour = [u32; 2];

impl BounceColour {
    /// The mean of `colours`, each weighed by its weight, black when the
    /// weights sum to zero.
    pub fn weighted_mean(colours: impl Iterator<Item = (Self, f32)>) -> Self {
        let mut sum = Self::default();
        let mut total_weight = 0.0;
        for (colour, weight) in colours {
            sum.diffuse_colour += colour.diffuse_colour * weight;
            sum.emissive += colour.emissive * weight;
            total_weight += weight;
        }
        if total_weight <= 0.0 {
            return Self::default();
        }
        let share = 1.0 / total_weight;
        Self {
            diffuse_colour: sum.diffuse_colour * share,
            emissive: sum.emissive * share,
        }
    }

    pub fn packed(self) -> PackedBounceColour {
        let steps = glam::vec3(2047.0, 2047.0, 1023.0);
        let [red, green, blue] = (self.diffuse_colour.clamp(glam::Vec3::ZERO, glam::Vec3::ONE)
            * steps)
            .round()
            .as_uvec3()
            .to_array();
        let diffuse_colour = red | (green << 11) | (blue << 22);
        [diffuse_colour, shared_exponent(self.emissive)]
    }
}

/// `colour` in RGB9E5 [ref:ext-texture-shared-exponent].
fn shared_exponent(colour: glam::Vec3) -> u32 {
    let scale = |exponent: i32| f32::exp2((exponent - 24) as f32);
    let colour = colour.clamp(glam::Vec3::ZERO, glam::Vec3::splat(65_408.0));
    let largest = colour.max_element();
    if largest == 0.0 {
        return 0;
    }
    let mut exponent = (largest.log2().floor() as i32).max(-16) + 16;
    if (largest / scale(exponent)).round() > 511.0 {
        exponent += 1;
    }
    let [red, green, blue] = (colour / scale(exponent)).round().as_uvec3().to_array();
    red | (green << 9) | (blue << 18) | ((exponent as u32) << 27)
}

/// The Bounce colour of the Material that overrides `instance`'s Mesh's, else
/// of its Mesh, black for a slot that draws nothing.
pub fn packed_bounce_colour(
    instance: &InstanceData,
    meshes: &MeshPool,
    materials: &MaterialPool,
) -> PackedBounceColour {
    if instance.mesh == NO_MESH {
        PackedBounceColour::default()
    } else if instance.material_id != NO_MATERIAL {
        materials.packed_bounce_colour(instance.material_id)
    } else {
        meshes.bounce_colour(instance.mesh, materials)
    }
}
