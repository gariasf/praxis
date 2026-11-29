use bevy_ecs::prelude::*;

use crate::components::InteriorVolume;
use crate::render::instance::padded_columns;
use crate::transform::WorldTransform;

/// The boxes of Interior volumes a frame holds.
pub(crate) const INTERIOR_BOX_CAPACITY: u32 = 64;

/// One of an Interior volume's boxes (ADR 0020), its centre relative to the
/// camera (ADR 0014): `to_box` takes an offset from it, in metres, to where
/// the box's faces lie at ±1. The one past a frame's last has identity 0.
#[repr(C)]
#[derive(Copy, Clone, Default, bytemuck::Pod, bytemuck::Zeroable)]
pub struct InteriorBox {
    pub to_box: [[f32; 4]; 3],
    pub from_camera: [f32; 3],
    /// Its volume's, counted from 1: the irradiance's alpha, fp16, holds 2,048
    /// exactly.
    pub identity: u32,
}

pub(crate) type InteriorVolumeQuery =
    QueryState<(Entity, &'static WorldTransform, &'static InteriorVolume)>;

/// Fills `boxes` with those of every Interior volume, relative to
/// `camera_position`, leaving out a volume
/// `INTERIOR_BOX_CAPACITY` has no room for whole, then one of identity 0 where
/// there is room. A volume keeps its place in
/// `identities`, its identity less one, until it is gone or refused. Returns how many
/// volumes it holds, and how many it left out.
pub(crate) fn prepare_interior_boxes(
    world: &World,
    query: &mut InteriorVolumeQuery,
    camera_position: glam::DVec3,
    identities: &mut Vec<Option<Entity>>,
    boxes: &mut Vec<InteriorBox>,
) -> (u32, u32) {
    boxes.clear();
    for identity in identities.iter_mut() {
        identity.take_if(|volume| query.get(world, *volume).is_err());
    }
    let (mut held, mut refused) = (0, 0);
    for (entity, transform, volume) in query.iter(world) {
        if volume.boxes.is_empty() {
            continue;
        }
        if boxes.len() + volume.boxes.len() > INTERIOR_BOX_CAPACITY as usize {
            for identity in identities.iter_mut() {
                identity.take_if(|holder| *holder == entity);
            }
            refused += 1;
            continue;
        }
        held += 1;
        let holding = |volume| identities.iter().position(|taken| *taken == volume);
        let index = holding(Some(entity)).or_else(|| holding(None));
        let index = index.unwrap_or(identities.len());
        identities.resize(identities.len().max(index + 1), None);
        identities[index] = Some(entity);
        let identity = index as u32 + 1;
        boxes.extend(volume.boxes.iter().filter_map(|authored| {
            let place = transform.0
                * glam::DAffine3::from_scale_rotation_translation(
                    authored.half_extents.as_dvec3(),
                    authored.rotation.as_dquat(),
                    authored.centre.as_dvec3(),
                );
            // A box of no extent has no inverse and holds no point.
            (place.matrix3.determinant() != 0.0).then(|| InteriorBox {
                to_box: padded_columns(place.matrix3.inverse().as_mat3()),
                from_camera: (place.translation - camera_position).as_vec3().to_array(),
                identity,
            })
        }));
    }
    // The shader's loop ends at a box of identity 0.
    if boxes.len() < INTERIOR_BOX_CAPACITY as usize {
        boxes.push(InteriorBox::default());
    }
    (held, refused)
}

#[cfg(test)]
mod tests {
    use glam::{DVec3, dvec3};

    use super::*;
    use crate::capture::{ProbeCapture, TARGET_FORMAT, read_back};
    use crate::components::InteriorVolume;
    use crate::gpu::GpuContext;
    use crate::render::RenderSwitches;
    use crate::render::shader_function_tests::gpu_context;
    use crate::scenes::ReferenceScene;
    use crate::scenes::house::LAMP_SWITCHES_ON_AT_TICK;
    use crate::state::State;

    /// What the Probes hold in the last frame before room A's lamp comes on,
    /// its door still shut, with or without `house`'s Interior volumes.
    fn probes_before_the_lamp(context: &GpuContext, with_volumes: bool) -> ProbeCapture {
        let house = ReferenceScene::House;
        let switches = RenderSwitches {
            probes: true,
            wait_for_static_tlas: true,
            ..RenderSwitches::default()
        };
        let mut state = State::new(context, TARGET_FORMAT, 64, 36, house, DVec3::ZERO, switches)
            .expect("house spawns");
        let world = &mut state.simulation.world;
        let mut query = world.query_filtered::<Entity, With<InteriorVolume>>();
        let volumes: Vec<Entity> = query.iter(world).collect();
        assert_eq!(volumes.len(), 2);
        for volume in volumes.into_iter().filter(|_| !with_volumes) {
            world.despawn(volume);
        }
        let target = context.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d {
                width: 64,
                height: 36,
                ..wgpu::Extent3d::default()
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: TARGET_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let view = target.create_view(&Default::default());
        for _ in 0..house.frame_running_tick(LAMP_SWITCHES_ON_AT_TICK) {
            (state.update_settled(house.frame_delta())).expect("Chunks load");
            state.render(&view);
            (context.device.poll(wgpu::PollType::wait_indefinitely())).expect("the frame ends");
        }
        let texels = [state.probe_irradiance(), state.probe_depth_moments()].map(|texture| {
            let texture = texture.expect("the Probes are on");
            read_back(context, texture).expect("read back failed")
        });
        ProbeCapture::new(&texels.concat(), house.camera_at(0, DVec3::ZERO))
    }

    /// The mean of what the Probes hold from every direction between `first`
    /// and `last`, two corners of their grid about the house's centre, in lux.
    fn mean_lux(probes: &ProbeCapture, first: DVec3, last: DVec3) -> f64 {
        let spans = (last - first + 1.0).as_uvec3();
        let places = (0..spans.element_product()).map(|index| {
            glam::uvec3(
                index % spans.x,
                index / spans.x % spans.y,
                index / spans.x / spans.y,
            )
        });
        let mut texels = Vec::new();
        for place in places {
            let place = dvec3(32.0, 0.0, 32.0) + first + place.as_dvec3();
            let probe = probes.probe_at(place).expect("a Probe stands there");
            texels.extend(
                probes.irradiance[probe]
                    .iter()
                    .flatten()
                    .map(|&lux| f64::from(lux)),
            );
        }
        texels.iter().sum::<f64>() / texels.len() as f64
    }

    /// With the door shut and the lamp off, the Probes of room A hold at most
    /// 1/1,024 of what those of the yard in the house's shade hold. Without
    /// the Interior volumes they hold more: the volumes stop the leak.
    #[test]
    fn no_light_of_the_yard_reaches_room_a_with_its_door_shut_and_its_lamp_off() {
        let Some(context) = gpu_context() else {
            return;
        };
        for with_volumes in [true, false] {
            let probes = probes_before_the_lamp(&context, with_volumes);
            let room_a = mean_lux(&probes, dvec3(-3.5, 0.5, -1.5), dvec3(-0.5, 2.5, 1.5));
            let shaded_yard = mean_lux(&probes, dvec3(-3.5, 0.5, -3.5), dvec3(3.5, 0.5, -2.5));
            let figures = format!("room A holds {room_a} lx, the shaded yard {shaded_yard}");
            assert!(shaded_yard > 1_000.0, "{figures}");
            assert_eq!(room_a * 1_024.0 <= shaded_yard, with_volumes, "{figures}");
        }
    }
}
