//! Fills the precomputed tables in the order of Eric Bruneton's Precomputed
//! Atmospheric Scattering (BSD-3-Clause): transmittance, the ground's direct
//! irradiance, single scattering, then for each further order its scattering
//! density, the ground's irradiance and its multiple scattering, summed into
//! the table a frame reads. A dispatch fills one layer and is submitted on
//! its own, so no submission runs long.

use std::time::Instant;

use super::{Build, Table, table};
use crate::stats::GpuMemory;

const SCATTERING_SIZE: [u32; 3] = [256, 128, 32];
const IRRADIANCE_SIZE: [u32; 3] = [64, 16, 1];
const LAST_ORDER: u32 = 4;

/// The summed scattering table, filled, with `transmittance` filled by
/// `transmittance_build` on the way. Logs how long the GPU took.
pub(super) fn precompute(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    memory: &GpuMemory,
    module: &wgpu::ShaderModule,
    sampler: &wgpu::Sampler,
    transmittance: &Table,
    transmittance_build: &Build,
) -> Table {
    let scattering_table = |label| table(device, memory, label, SCATTERING_SIZE);
    let single_rayleigh = scattering_table("Sky Single Rayleigh");
    let single_mie = scattering_table("Sky Single Mie");
    let multiple = scattering_table("Sky Multiple Scattering Order");
    let density = scattering_table("Sky Scattering Density");
    let mut sums = [
        scattering_table("Sky Scattering"),
        scattering_table("Sky Scattering Scratch"),
    ];
    let irradiance = table(device, memory, "Sky Ground Irradiance", IRRADIANCE_SIZE);
    let step = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("Sky Precompute Step"),
        size: 8,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let filtered = wgpu::BindingResource::Sampler(sampler);
    let [width, height, layers] = SCATTERING_SIZE;
    let layer_workgroups = [width / 8, height / 8, 1];
    let irradiance_workgroups = [IRRADIANCE_SIZE[0] / 8, IRRADIANCE_SIZE[1] / 8, 1];
    let build = |entry_point, workgroups, resources: &[(u32, wgpu::BindingResource<'_>)]| {
        Build::new(device, module, entry_point, &[], workgroups, resources)
    };
    let direct_irradiance = build(
        "direct_irradiance",
        irradiance_workgroups,
        &[
            (1, filtered.clone()),
            (2, view(transmittance)),
            (15, view(&irradiance)),
        ],
    );
    let single_scattering = build(
        "build_single_scattering",
        layer_workgroups,
        &[
            (1, filtered.clone()),
            (2, view(transmittance)),
            (9, step.as_entire_binding()),
            (10, view(&single_rayleigh)),
            (11, view(&single_mie)),
            (12, view(&sums[0])),
        ],
    );
    let scattering_density = build(
        "build_scattering_density",
        layer_workgroups,
        &[
            (1, filtered.clone()),
            (2, view(transmittance)),
            (3, view(&single_rayleigh)),
            (4, view(&single_mie)),
            (5, view(&multiple)),
            (7, view(&irradiance)),
            (9, step.as_entire_binding()),
            (13, view(&density)),
        ],
    );
    let indirect_irradiance = build(
        "indirect_irradiance",
        irradiance_workgroups,
        &[
            (1, filtered.clone()),
            (3, view(&single_rayleigh)),
            (4, view(&single_mie)),
            (5, view(&multiple)),
            (9, step.as_entire_binding()),
            (15, view(&irradiance)),
        ],
    );
    let multiple_scattering = [(0, 1), (1, 0)].map(|(summed, next)| {
        build(
            "build_multiple_scattering",
            layer_workgroups,
            &[
                (1, filtered.clone()),
                (2, view(transmittance)),
                (6, view(&density)),
                (8, view(&sums[summed])),
                (9, step.as_entire_binding()),
                (12, view(&sums[next])),
                (14, view(&multiple)),
            ],
        )
    });
    let run = |build: &Build, layers: u32, order: u32| {
        for layer in 0..layers {
            queue.write_buffer(&step, 0, bytemuck::bytes_of(&[layer, order]));
            let mut encoder =
                device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
            build.record(&mut encoder.begin_compute_pass(&wgpu::ComputePassDescriptor::default()));
            queue.submit([encoder.finish()]);
        }
    };

    let started = Instant::now();
    run(transmittance_build, 1, 0);
    run(&direct_irradiance, 1, 0);
    run(&single_scattering, layers, 0);
    for order in 2..=LAST_ORDER {
        run(&scattering_density, layers, order);
        run(&indirect_irradiance, 1, order);
        run(&multiple_scattering[(order % 2) as usize], layers, order);
    }
    if let Err(error) = device.poll(wgpu::PollType::wait_indefinitely()) {
        tracing::error!(%error, "waiting for the sky's precomputed tables failed");
    }
    tracing::info!(
        precompute_ms = started.elapsed().as_secs_f64() * 1e3,
        "sky tables precomputed"
    );
    // Each order sums into the table the order before did not: orders 2 to
    // 4 leave the sum in the second.
    sums.swap(0, (LAST_ORDER as usize + 1) % 2);
    let [scattering, _] = sums;
    scattering
}

fn view(table: &Table) -> wgpu::BindingResource<'_> {
    super::view(&table.view)
}
