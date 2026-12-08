//! S2 of the sky prototype: Bruneton 2017's precomputed tables, rebuilt
//! time-sliced. A stand-in until its port lands: constructing it panics.

use crate::render::readback::FrameTimestamps;
use crate::render::sky_pass::Stage;
use crate::stats::GpuMemory;

pub struct BrunetonTables {
    scattering_view: wgpu::TextureView,
}

impl BrunetonTables {
    pub fn new(
        _device: &wgpu::Device,
        _memory: &GpuMemory,
        _uniform: &wgpu::Buffer,
        _transmittance: &wgpu::TextureView,
        _sampler: &wgpu::Sampler,
    ) -> BrunetonTables {
        unimplemented!("Bruneton's tables are not ported yet")
    }

    pub fn scattering(&self) -> &wgpu::TextureView {
        &self.scattering_view
    }

    pub fn whole(&self) -> bool {
        false
    }

    pub fn sky_view_stage(&self, _device: &wgpu::Device, _sky_view: &wgpu::TextureView) -> Stage {
        unimplemented!()
    }

    pub fn aerial_perspective_stage(
        &self,
        _device: &wgpu::Device,
        _aerial_perspective: &wgpu::TextureView,
    ) -> Stage {
        unimplemented!()
    }

    pub fn record_rebuild(
        &mut self,
        _encoder: &mut wgpu::CommandEncoder,
        _timestamps: &mut Option<FrameTimestamps<'_>>,
        _again: bool,
    ) {
    }
}
