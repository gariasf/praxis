//! S2 of the sky prototype: Bruneton 2017's precomputed atmospheric
//! scattering in its half-precision form, its tables rebuilt time-sliced: a
//! rebuild is a list of slices, each frame recording the next, into work
//! tables, the last making the finished scattering table live. The first
//! rebuild runs once; with `PRAXIS_SKY_REBUILD=1` a new one starts as each
//! ends, so every frame carries a slice. The transmittance goes straight
//! into the sky's shared table, the same every rebuild. Each frame the sky
//! view and the aerial-perspective volume are read from the live tables.
//! Ported from Bruneton's precomputed_atmospheric_scattering at 34f14e7
//! (BSD-3-Clause, Copyright (c) 2017 Eric Bruneton), atmosphere/model.cc's
//! Precompute.

use crate::render::readback::FrameTimestamps;
use crate::render::shaders;
use crate::render::sky_pass::{
    AERIAL_PERSPECTIVE_SIZE, D2, D3, SAMPLER, SKY_REBUILD_PASS, SKY_VIEW_SIZE, SkyRebuild, Stage,
    TRANSMITTANCE_SIZE, UNIFORM, sampled, stage, table, written,
};
use crate::stats::{Counted, GpuMemory, GpuMemoryKind};

/// The combined scattering table's size: nu's 8 slices of mu_s's 32 across,
/// mu's 128 down, r's 32 deep.
const SCATTERING_SIZE: [u32; 3] = [256, 128, 32];
const IRRADIANCE_SIZE: [u32; 3] = [64, 16, 1];
/// The scattering orders summed, Bruneton's default.
const SCATTERING_ORDERS: u32 = 4;
/// The scattering table's layers each slice's kernel fills: single and
/// multiple scattering integrate 51 steps along each texel's ray, the
/// scattering density 512 directions around it, so a density slice holds
/// one layer for about as much work as eight of the others.
const SINGLE_LAYERS_PER_SLICE: u32 = 8;
const DENSITY_LAYERS_PER_SLICE: u32 = 1;
const MULTIPLE_LAYERS_PER_SLICE: u32 = 8;
/// The step parameters' stride, the uniform offset alignment's floor.
const PARAMETER_STRIDE: u64 = 256;

/// A kernel of `sky_bruneton_tables.wgsl`, its layout holding only the
/// bindings it reads and writes.
struct Kernel {
    pipeline: wgpu::ComputePipeline,
    layout: wgpu::BindGroupLayout,
}

impl Kernel {
    fn new(
        device: &wgpu::Device,
        module: &wgpu::ShaderModule,
        entry_point: &str,
        bindings: &[(u32, wgpu::BindingType)],
    ) -> Kernel {
        let entries: Vec<wgpu::BindGroupLayoutEntry> = bindings
            .iter()
            .map(|&(binding, ty)| wgpu::BindGroupLayoutEntry {
                binding,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty,
                count: None,
            })
            .collect();
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some(entry_point),
            entries: &entries,
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some(entry_point),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some(entry_point),
            layout: Some(&pipeline_layout),
            module,
            entry_point: Some(entry_point),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            cache: None,
        });
        Kernel { pipeline, layout }
    }
}

/// One dispatch of a slice: its kernel's pipeline, its bind group and its
/// workgroups.
struct Dispatch {
    pipeline: wgpu::ComputePipeline,
    bind_group: wgpu::BindGroup,
    workgroups: [u32; 3],
}

/// What a dispatch computes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Work {
    Transmittance,
    DirectIrradiance,
    SingleScattering,
    /// The scattering density of an order, from the order before it.
    ScatteringDensity,
    /// The irradiance of an order, which the next order's density reads.
    IndirectIrradiance,
    MultipleScattering,
    /// The finished scattering table copied into the live one.
    Live,
}

/// A dispatch planned: its work, the scattering table's layers it fills and
/// the scattering order it computes.
#[derive(Clone, Copy, Debug)]
struct Planned {
    work: Work,
    first_layer: u32,
    layers: u32,
    order: u32,
}

/// One rebuild's slices, in order, each the dispatches one frame records,
/// as Bruneton's Precompute orders them.
fn rebuild_plan() -> Vec<Vec<Planned>> {
    let planned = |work, first_layer, layers, order| Planned {
        work,
        first_layer,
        layers,
        order,
    };
    let depth = SCATTERING_SIZE[2];
    let mut slices = vec![vec![
        planned(Work::Transmittance, 0, 0, 0),
        planned(Work::DirectIrradiance, 0, 0, 0),
    ]];
    for first in (0..depth).step_by(SINGLE_LAYERS_PER_SLICE as usize) {
        slices.push(vec![planned(
            Work::SingleScattering,
            first,
            SINGLE_LAYERS_PER_SLICE,
            1,
        )]);
    }
    for order in 2..=SCATTERING_ORDERS {
        for first in (0..depth).step_by(DENSITY_LAYERS_PER_SLICE as usize) {
            slices.push(vec![planned(
                Work::ScatteringDensity,
                first,
                DENSITY_LAYERS_PER_SLICE,
                order,
            )]);
        }
        for first in (0..depth).step_by(MULTIPLE_LAYERS_PER_SLICE as usize) {
            let multiple = planned(
                Work::MultipleScattering,
                first,
                MULTIPLE_LAYERS_PER_SLICE,
                order,
            );
            // The order before's irradiance, from its radiance, before this
            // order's radiance overwrites it.
            slices.push(if first == 0 {
                vec![planned(Work::IndirectIrradiance, 0, 0, order - 1), multiple]
            } else {
                vec![multiple]
            });
        }
    }
    if let Some(last) = slices.last_mut() {
        last.push(planned(Work::Live, 0, depth, 0));
    }
    slices
}

/// Bruneton's tables, the live scattering table the lit pass reads, and the
/// rebuild's slices.
pub struct BrunetonTables {
    _textures: Vec<Counted<wgpu::Texture>>,
    _parameters: Counted<wgpu::Buffer>,
    scattering_view: wgpu::TextureView,
    module: wgpu::ShaderModule,
    sky_uniform: wgpu::Buffer,
    transmittance: wgpu::TextureView,
    sampler: wgpu::Sampler,
    slices: Vec<Vec<Dispatch>>,
    /// The slice the next frame records, while a rebuild runs.
    next_slice: Option<usize>,
    /// Whether a rebuild has finished, so the live tables hold one.
    whole: bool,
}

impl BrunetonTables {
    pub fn new(
        device: &wgpu::Device,
        memory: &GpuMemory,
        uniform: &wgpu::Buffer,
        transmittance: &wgpu::TextureView,
        sampler: &wgpu::Sampler,
    ) -> BrunetonTables {
        let mut textures = Vec::new();
        let mut create = |label, size, dimension| {
            let (texture, view) = table(device, memory, label, size, dimension);
            textures.push(texture);
            view
        };
        let live = create("Bruneton Scattering", SCATTERING_SIZE, D3);
        let work = [
            create("Bruneton Scattering Work A", SCATTERING_SIZE, D3),
            create("Bruneton Scattering Work B", SCATTERING_SIZE, D3),
        ];
        // Single Rayleigh scattering for the second order, then each
        // order's radiance for the next, as Bruneton shares one texture.
        let delta_scattering = create("Bruneton Delta Scattering", SCATTERING_SIZE, D3);
        let delta_mie = create("Bruneton Delta Mie Scattering", SCATTERING_SIZE, D3);
        let density = create("Bruneton Scattering Density", SCATTERING_SIZE, D3);
        let delta_irradiance = create("Bruneton Delta Irradiance", IRRADIANCE_SIZE, D2);
        let irradiance = [
            create("Bruneton Irradiance A", IRRADIANCE_SIZE, D2),
            create("Bruneton Irradiance B", IRRADIANCE_SIZE, D2),
        ];
        let module = device.create_shader_module(shaders::SKY_BRUNETON.descriptor());
        let step = UNIFORM;
        let filtered_2d = sampled(D2);
        let filtered_3d = sampled(D3);
        let kernel = |entry_point, bindings: &[(u32, wgpu::BindingType)]| {
            Kernel::new(device, &module, entry_point, bindings)
        };
        let transmittance_kernel = kernel("build_bruneton_transmittance", &[(12, written(D2))]);
        let direct_kernel = kernel(
            "build_bruneton_direct_irradiance",
            &[
                (2, SAMPLER),
                (3, filtered_2d),
                (13, written(D2)),
                (14, written(D2)),
            ],
        );
        let single_kernel = kernel(
            "build_bruneton_single_scattering",
            &[
                (1, step),
                (2, SAMPLER),
                (3, filtered_2d),
                (15, written(D3)),
                (16, written(D3)),
                (17, written(D3)),
            ],
        );
        let density_kernel = kernel(
            "build_bruneton_scattering_density",
            &[
                (1, step),
                (2, SAMPLER),
                (3, filtered_2d),
                (4, filtered_3d),
                (5, filtered_3d),
                (6, filtered_3d),
                (7, filtered_2d),
                (18, written(D3)),
            ],
        );
        let indirect_kernel = kernel(
            "build_bruneton_indirect_irradiance",
            &[
                (1, step),
                (2, SAMPLER),
                (4, filtered_3d),
                (5, filtered_3d),
                (6, filtered_3d),
                (10, filtered_2d),
                (13, written(D2)),
                (14, written(D2)),
            ],
        );
        let multiple_kernel = kernel(
            "build_bruneton_multiple_scattering",
            &[
                (1, step),
                (2, SAMPLER),
                (3, filtered_2d),
                (8, filtered_3d),
                (9, filtered_3d),
                (15, written(D3)),
                (17, written(D3)),
            ],
        );
        let live_kernel = kernel(
            "build_bruneton_live",
            &[(9, filtered_3d), (17, written(D3))],
        );

        let plan = rebuild_plan();
        let planned_count = plan.iter().map(Vec::len).sum::<usize>();
        let parameters = memory.create_buffer(
            device,
            GpuMemoryKind::SceneAndPassBuffers,
            &wgpu::BufferDescriptor {
                label: Some("Bruneton Step Parameters"),
                size: planned_count as u64 * PARAMETER_STRIDE,
                usage: wgpu::BufferUsages::UNIFORM,
                mapped_at_creation: true,
            },
        );
        let stride = PARAMETER_STRIDE as usize / size_of::<u32>();
        let mut values = vec![0u32; planned_count * stride];
        for (index, planned) in plan.iter().flatten().enumerate() {
            values[index * stride] = planned.first_layer;
            values[index * stride + 1] = planned.order;
        }
        parameters
            .slice(..)
            .get_mapped_range_mut()
            .expect("a buffer created mapped is mapped")
            .copy_from_slice(bytemuck::cast_slice(&values));
        parameters.unmap();

        let view = wgpu::BindingResource::TextureView;
        let [scattering_width, scattering_height, _] = SCATTERING_SIZE;
        let layered = |layers| {
            [
                scattering_width.div_ceil(8),
                scattering_height.div_ceil(8),
                layers,
            ]
        };
        let [irradiance_width, irradiance_height, _] = IRRADIANCE_SIZE;
        let irradiance_groups = [
            irradiance_width.div_ceil(8),
            irradiance_height.div_ceil(8),
            1,
        ];
        // Order n reads the scattering and irradiance order n − 1 left in one
        // work table and writes the other; the single scattering starts A.
        let previous = |order: u32| (order % 2) as usize;
        let last_written = 1 - previous(SCATTERING_ORDERS);
        let mut index = 0;
        let slices = plan
            .iter()
            .map(|slice| {
                slice
                    .iter()
                    .map(|planned| {
                        let parameter = wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                            buffer: &parameters,
                            offset: index as u64 * PARAMETER_STRIDE,
                            size: wgpu::BufferSize::new(16),
                        });
                        index += 1;
                        let sampler = wgpu::BindingResource::Sampler(sampler);
                        let (kernel, bindings, workgroups) = match planned.work {
                            Work::Transmittance => (
                                &transmittance_kernel,
                                vec![(12, view(transmittance))],
                                [
                                    TRANSMITTANCE_SIZE[0].div_ceil(8),
                                    TRANSMITTANCE_SIZE[1].div_ceil(8),
                                    1,
                                ],
                            ),
                            Work::DirectIrradiance => (
                                &direct_kernel,
                                vec![
                                    (2, sampler),
                                    (3, view(transmittance)),
                                    (13, view(&delta_irradiance)),
                                    (14, view(&irradiance[0])),
                                ],
                                irradiance_groups,
                            ),
                            Work::SingleScattering => (
                                &single_kernel,
                                vec![
                                    (1, parameter),
                                    (2, sampler),
                                    (3, view(transmittance)),
                                    (15, view(&delta_scattering)),
                                    (16, view(&delta_mie)),
                                    (17, view(&work[0])),
                                ],
                                layered(planned.layers),
                            ),
                            Work::ScatteringDensity => (
                                &density_kernel,
                                vec![
                                    (1, parameter),
                                    (2, sampler),
                                    (3, view(transmittance)),
                                    (4, view(&delta_scattering)),
                                    (5, view(&delta_mie)),
                                    (6, view(&delta_scattering)),
                                    (7, view(&delta_irradiance)),
                                    (18, view(&density)),
                                ],
                                layered(planned.layers),
                            ),
                            Work::IndirectIrradiance => {
                                // Computed in the slices of order + 1.
                                let reads = previous(planned.order + 1);
                                (
                                    &indirect_kernel,
                                    vec![
                                        (1, parameter),
                                        (2, sampler),
                                        (4, view(&delta_scattering)),
                                        (5, view(&delta_mie)),
                                        (6, view(&delta_scattering)),
                                        (10, view(&irradiance[reads])),
                                        (13, view(&delta_irradiance)),
                                        (14, view(&irradiance[1 - reads])),
                                    ],
                                    irradiance_groups,
                                )
                            }
                            Work::MultipleScattering => {
                                let reads = previous(planned.order);
                                (
                                    &multiple_kernel,
                                    vec![
                                        (1, parameter),
                                        (2, sampler),
                                        (3, view(transmittance)),
                                        (8, view(&density)),
                                        (9, view(&work[reads])),
                                        (15, view(&delta_scattering)),
                                        (17, view(&work[1 - reads])),
                                    ],
                                    layered(planned.layers),
                                )
                            }
                            Work::Live => (
                                &live_kernel,
                                vec![(9, view(&work[last_written])), (17, view(&live))],
                                layered(planned.layers),
                            ),
                        };
                        let entries: Vec<wgpu::BindGroupEntry> = bindings
                            .into_iter()
                            .map(|(binding, resource)| wgpu::BindGroupEntry { binding, resource })
                            .collect();
                        Dispatch {
                            pipeline: kernel.pipeline.clone(),
                            bind_group: device.create_bind_group(&wgpu::BindGroupDescriptor {
                                label: Some("Bruneton Rebuild Step"),
                                layout: &kernel.layout,
                                entries: &entries,
                            }),
                            workgroups,
                        }
                    })
                    .collect()
            })
            .collect::<Vec<Vec<Dispatch>>>();
        tracing::info!(
            slices = slices.len(),
            dispatches = planned_count,
            "Bruneton's rebuild planned"
        );
        BrunetonTables {
            _textures: textures,
            _parameters: parameters,
            scattering_view: live,
            module,
            sky_uniform: uniform.clone(),
            transmittance: transmittance.clone(),
            sampler: sampler.clone(),
            slices,
            next_slice: None,
            whole: false,
        }
    }

    /// The live combined scattering table.
    pub fn scattering(&self) -> &wgpu::TextureView {
        &self.scattering_view
    }

    /// Whether a rebuild has finished, so the live tables hold one.
    pub fn whole(&self) -> bool {
        self.whole
    }

    /// The stage that fills `sky_view` from the live tables.
    pub fn sky_view_stage(&self, device: &wgpu::Device, sky_view: &wgpu::TextureView) -> Stage {
        let [width, height] = SKY_VIEW_SIZE;
        stage(
            device,
            &self.module,
            "build_bruneton_sky_view",
            self.reading_bindings(19, written(D2), sky_view),
            [width.div_ceil(8), height.div_ceil(8), 1],
        )
    }

    /// The stage that fills `aerial_perspective` from the live tables.
    pub fn aerial_perspective_stage(
        &self,
        device: &wgpu::Device,
        aerial_perspective: &wgpu::TextureView,
    ) -> Stage {
        let [width, height, depth] = AERIAL_PERSPECTIVE_SIZE;
        stage(
            device,
            &self.module,
            "build_bruneton_aerial_perspective",
            self.reading_bindings(20, written(D3), aerial_perspective),
            [width.div_ceil(8), height.div_ceil(8), depth],
        )
    }

    /// What a stage reading the live tables binds, and its `output`.
    fn reading_bindings<'a>(
        &'a self,
        binding: u32,
        ty: wgpu::BindingType,
        output: &'a wgpu::TextureView,
    ) -> Vec<crate::render::sky_pass::StageBinding<'a>> {
        let view = wgpu::BindingResource::TextureView;
        vec![
            (0, UNIFORM, self.sky_uniform.as_entire_binding()),
            (2, SAMPLER, wgpu::BindingResource::Sampler(&self.sampler)),
            (3, sampled(D2), view(&self.transmittance)),
            (11, sampled(D3), view(&self.scattering_view)),
            (binding, ty, view(output)),
        ]
    }

    /// Records the frame's part of a rebuild, timed into `timestamps`, as
    /// `rebuild` says: a slice of the first rebuild, or of a new one
    /// whenever the last ended, or every slice of one.
    pub fn record_rebuild(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        timestamps: &mut Option<FrameTimestamps<'_>>,
        rebuild: SkyRebuild,
    ) {
        let slices = match (self.next_slice, rebuild) {
            (_, SkyRebuild::Whole) => 0..self.slices.len(),
            (Some(slice), _) => slice..slice + 1,
            (None, SkyRebuild::Sliced) => 0..1,
            (None, SkyRebuild::Once) if !self.whole => 0..1,
            (None, SkyRebuild::Once) => return,
        };
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some(SKY_REBUILD_PASS),
                timestamp_writes: timestamps
                    .as_mut()
                    .map(|timestamps| timestamps.pass(SKY_REBUILD_PASS).compute()),
            });
            for dispatch in self.slices[slices.clone()].iter().flatten() {
                pass.set_pipeline(&dispatch.pipeline);
                pass.set_bind_group(0, &dispatch.bind_group, &[]);
                let [x, y, z] = dispatch.workgroups;
                pass.dispatch_workgroups(x, y, z);
            }
        }
        if slices.end == self.slices.len() {
            self.whole = true;
            self.next_slice = None;
        } else {
            self.next_slice = Some(slices.end);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rebuild_fills_every_layer_of_each_kernel_and_ends_live() {
        let plan = rebuild_plan();
        let layers = |work| {
            let mut covered: Vec<(u32, u32)> = plan
                .iter()
                .flatten()
                .filter(|planned| planned.work == work)
                .map(|planned| (planned.order, planned.first_layer))
                .collect();
            covered.sort_unstable();
            covered
        };
        assert_eq!(layers(Work::SingleScattering).len(), 4);
        assert_eq!(
            layers(Work::ScatteringDensity).len() as u32,
            (SCATTERING_ORDERS - 1) * SCATTERING_SIZE[2]
        );
        assert_eq!(layers(Work::MultipleScattering).len(), 12);
        assert_eq!(
            layers(Work::IndirectIrradiance),
            vec![(1, 0), (2, 0), (3, 0)]
        );
        let last = plan
            .last()
            .map(|slice| slice.last().map(|planned| planned.work));
        assert_eq!(last, Some(Some(Work::Live)));
        assert_eq!(plan.len(), 1 + 4 + 3 * (32 + 4));
    }
}
