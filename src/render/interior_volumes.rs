use bevy_ecs::prelude::*;

use crate::components::{InteriorOpening, InteriorVolume};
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

pub(crate) const INTERIOR_OPENING_CAPACITY: u32 = 64;

const OPENING_SIDE_METRES: f64 = 0.01;

/// `to_opening` takes an offset from its centre, in metres, to its rectangle's
/// axes, in reaches, as `half_extents` is. The one past a frame's last has one
/// belonging on both sides.
#[repr(C)]
#[derive(Copy, Clone, Default, bytemuck::Pod, bytemuck::Zeroable)]
pub struct InteriorOpeningData {
    pub to_opening: [[f32; 4]; 3],
    pub from_camera: [f32; 3],
    pub first_belonging: u32,
    pub half_extents: [f32; 2],
    pub second_belonging: u32,
    pub reached_squared: f32,
}

pub(crate) type InteriorOpeningQuery =
    QueryState<(&'static WorldTransform, &'static InteriorOpening)>;

/// Past every point the blend can reach, whose nearest rectangle point is `reach` off.
fn reached_squared(transform: &WorldTransform, opening: &InteriorOpening) -> f32 {
    let half_extents = opening.half_extents.extend(0.0).as_dvec3();
    let corner = (transform.0.matrix3 * half_extents).length();
    let reach = f64::from(opening.reach_metres) * transform.0.matrix3.col(2).length();
    (corner + reach).powi(2) as f32
}

fn belonging(boxes: &[InteriorBox], from_camera: glam::DVec3) -> u32 {
    let holds = |interior_box: &&InteriorBox| {
        let to_box =
            glam::Mat3::from_cols_array_2d(&interior_box.to_box.map(|[x, y, z, _]| [x, y, z]));
        let offset = from_camera.as_vec3() - glam::Vec3::from(interior_box.from_camera);
        interior_box.identity != 0 && (to_box * offset).abs().max_element() <= 1.0
    };
    let identities = boxes
        .iter()
        .filter(holds)
        .map(|interior_box| interior_box.identity);
    identities.min().unwrap_or(0)
}

/// Returns how many Openings whose sides differ in belonging among `boxes` it had
/// no room for.
pub(crate) fn prepare_interior_openings(
    world: &World,
    query: &mut InteriorOpeningQuery,
    camera_position: glam::DVec3,
    boxes: &[InteriorBox],
    openings: &mut Vec<InteriorOpeningData>,
) -> u32 {
    openings.clear();
    let mut refused = 0;
    for (transform, opening) in query.iter(world) {
        let opening_axes = transform.0.matrix3 * f64::from(opening.reach_metres);
        if opening.reach_metres <= 0.0 || opening_axes.determinant() == 0.0 {
            continue;
        }
        let centre = transform.0.translation - camera_position;
        let side = (transform.0.matrix3 * glam::DVec3::Z).normalize() * OPENING_SIDE_METRES;
        let first_belonging = belonging(boxes, centre - side);
        let second_belonging = belonging(boxes, centre + side);
        if first_belonging == second_belonging {
            continue;
        }
        if openings.len() == INTERIOR_OPENING_CAPACITY as usize {
            refused += 1;
            continue;
        }
        openings.push(InteriorOpeningData {
            to_opening: padded_columns(opening_axes.inverse().as_mat3()),
            from_camera: centre.as_vec3().to_array(),
            first_belonging,
            half_extents: (opening.half_extents / opening.reach_metres).to_array(),
            second_belonging,
            reached_squared: reached_squared(transform, opening),
        });
    }
    // The shader's loop ends at an Opening of one belonging.
    if openings.len() < INTERIOR_OPENING_CAPACITY as usize {
        openings.push(InteriorOpeningData::default());
    }
    refused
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
pub(crate) mod tests {
    use glam::{DVec3, dvec3};

    use super::*;
    use crate::camera::Camera;
    use crate::capture::{ProbeCapture, TARGET_FORMAT, read_back};
    use crate::components::{DirectionalLight, InteriorVolume};
    use crate::gpu::GpuContext;
    use crate::render::RenderSwitches;
    use crate::render::shader_function_tests::gpu_context;
    use crate::scenes::ReferenceScene;
    use crate::scenes::house::{DOOR_OPENS_AT_TICK, LAMP_SWITCHES_ON_AT_TICK};
    use crate::state::State;
    use crate::time::FixedTime;

    /// Columns enough to average the target's dither out of a row.
    const VIEW_SIZE: (u32, u32) = (32, 256);

    const FLOOR_Y: f64 = 0.05;
    const SILL_Y: f64 = 0.95;
    const WALL_Z: f64 = 2.1;

    /// `house` with the Probes on, and shadow rays, which the contact term
    /// runs with, as `shadow_rays`.
    pub(crate) fn house_state(
        context: &GpuContext,
        size: (u32, u32),
        shadow_rays: bool,
    ) -> (State, wgpu::Texture) {
        let (width, height) = size;
        let switches = RenderSwitches {
            probes: true,
            wait_for_static_tlas: true,
            shadow_rays,
            ..RenderSwitches::default()
        };
        let house = ReferenceScene::House;
        let state = State::new(
            context,
            TARGET_FORMAT,
            width,
            height,
            house,
            DVec3::ZERO,
            switches,
        )
        .expect("house spawns");
        let target = context.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d {
                width,
                height,
                ..wgpu::Extent3d::default()
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: TARGET_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        (state, target)
    }

    /// Seen from inside room A, the boards before the shut leaf.
    #[test]
    fn no_light_of_the_yard_crosses_the_foot_of_the_shut_door() {
        let Some(context) = gpu_context() else {
            return;
        };
        let view = (dvec3(-2.2, 1.65, 0.6), dvec3(-2.2, FLOOR_Y, 1.85));
        for (door_open, lit) in [(true, true), (false, false)] {
            let [rows] = rows_seen(&context, true, door_open, [view]);
            let boards = rows[112..140].iter().copied().fold(0.0, f64::max);
            assert_eq!(boards > 60.0, lit, "{boards}");
            assert!(lit || boards < 0.5, "{boards}");
        }
    }

    /// The floor behind the closed wall beside the doorway, its open leaf between:
    /// the Openings add no level to it.
    #[test]
    fn an_opening_lights_no_floor_behind_the_closed_wall_beside_it() {
        let Some(context) = gpu_context() else {
            return;
        };
        let view = (dvec3(-1.45, 1.65, 1.0), dvec3(-1.45, FLOOR_Y, 1.85));
        let [with, without] = [true, false]
            .map(|with_openings| rows_seen(&context, with_openings, true, [view])[0].clone());
        let apart = (with[100..156].iter().zip(&without[100..156]))
            .map(|(with, without)| (with - without).abs())
            .fold(0.0, f64::max);
        assert!(apart <= 1.0, "{apart}");
    }

    /// What the Probes hold in the last frame before room A's lamp comes on,
    /// its door still shut, with or without `house`'s Interior volumes.
    fn probes_before_the_lamp(context: &GpuContext, with_volumes: bool) -> ProbeCapture {
        let house = ReferenceScene::House;
        let (mut state, target) = house_state(context, (64, 36), true);
        let world = &mut state.simulation.world;
        let mut query = world.query_filtered::<Entity, With<InteriorVolume>>();
        let volumes: Vec<Entity> = query.iter(world).collect();
        assert_eq!(volumes.len(), 2);
        for volume in volumes.into_iter().filter(|_| !with_volumes) {
            world.despawn(volume);
        }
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

    /// The rows' levels of a frame seen from each view's first point, looking at
    /// its second, both from the house's centre, with no sun and no shadow rays,
    /// so all light is the Probes' and no contact term darkens it.
    fn rows_seen<const VIEWS: usize>(
        context: &GpuContext,
        with_openings: bool,
        door_open: bool,
        views: [(DVec3, DVec3); VIEWS],
    ) -> [Vec<f64>; VIEWS] {
        let house = ReferenceScene::House;
        let (width, height) = VIEW_SIZE;
        let (mut state, target) = house_state(context, VIEW_SIZE, false);
        let world = &mut state.simulation.world;
        let mut suns = world.query_filtered::<Entity, With<DirectionalLight>>();
        let sun = suns.single(world).expect("one sun");
        world.despawn(sun);
        if !with_openings {
            let mut openings = world.query_filtered::<Entity, With<InteriorOpening>>();
            let openings: Vec<Entity> = openings.iter(world).collect();
            assert_eq!(openings.len(), 2);
            for opening in openings {
                world.despawn(opening);
            }
        }
        if door_open {
            world.resource_mut::<FixedTime>().tick = DOOR_OPENS_AT_TICK;
        }
        let target_view = target.create_view(&Default::default());
        let house_centre = dvec3(32.0, 0.0, 32.0);
        views.map(|(eye, seen)| {
            let camera = || Camera {
                ev100: 10.0,
                ..Camera::looking_at(house_centre + eye, house_centre + seen)
            };
            for frame in 0..34 {
                state.simulation.world.insert_resource(camera());
                if frame == 0 {
                    (state.update_settled(house.frame_delta())).expect("Chunks load");
                } else {
                    state.update(house.frame_delta());
                }
                state.render(&target_view);
                (context.device.poll(wgpu::PollType::wait_indefinitely())).expect("the frame ends");
            }
            let image = read_back(context, &target).expect("read back failed");
            (0..height)
                .map(|row| {
                    let levels =
                        (0..width).map(|column| image[((row * width + column) * 4 + 1) as usize]);
                    levels.map(f64::from).sum::<f64>() / f64::from(width)
                })
                .collect()
        })
    }

    /// Over 5 mm pixels on the floor and 2 mm on the sill, at most 2 8-bit levels a
    /// step; without the Openings at least 64 on the grass and the sill.
    #[test]
    fn no_step_crosses_houses_doorway_or_its_windows_sill() {
        let Some(context) = gpu_context() else {
            return;
        };
        for with_openings in [true, false] {
            let views = [
                (
                    dvec3(-2.2, FLOOR_Y + 1.6, WALL_Z + 0.02),
                    dvec3(-2.2, FLOOR_Y, WALL_Z),
                ),
                (
                    dvec3(2.6, SILL_Y + 0.6, WALL_Z + 0.02),
                    dvec3(2.6, SILL_Y, WALL_Z),
                ),
            ];
            let [doorway, sill] = rows_seen(&context, with_openings, true, views);
            // The boards, then the grass past their front; the sill.
            let spans = [&doorway[0..106], &doorway[112..256], &sill[78..177]];
            let largest_step = |span: &&[f64]| {
                let steps = span.windows(2).map(|pair| (pair[0] - pair[1]).abs());
                steps.fold(0.0, f64::max)
            };
            let steps = spans.iter().map(largest_step).collect::<Vec<_>>();
            if with_openings {
                assert!(steps.iter().all(|&step| step <= 2.0), "{steps:?}");
            } else {
                assert!(steps[1] >= 64.0 && steps[2] >= 64.0, "{steps:?}");
            }
        }
    }

    /// The wall room B shares with room A, 6 to 34 cm up beside its crate, in the cage whose
    /// one Probe of room B above the ground stands in the crate, disabled in the frame read:
    /// later updates move it out. The wall reads 30 levels, and 63 by that Probe's own light.
    #[test]
    fn a_point_whose_cage_has_no_usable_probe_takes_the_next_cascades_light() {
        let Some(context) = gpu_context() else {
            return;
        };
        let view = (dvec3(0.6, 1.0, 1.9), dvec3(0.05, 0.3, 1.9));
        let [rows] = rows_seen(&context, true, false, [view]);
        let wall = rows[120..170].iter().copied().fold(f64::MAX, f64::min);
        assert!(wall > 20.0 && wall < 45.0, "{wall}");
    }

    /// The mean of what the Probes hold from every direction between `first`
    /// and `last`, two corners of their grid about the house's centre, in lux.
    pub(crate) fn mean_lux(probes: &ProbeCapture, first: DVec3, last: DVec3) -> f64 {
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
