// S2's tables, Bruneton's. A stand-in until its port lands.
@group(0) @binding(0) var<uniform> sky: SkyUniform;

@compute @workgroup_size(1)
fn build_bruneton_stand_in() {
    _ = sky.camera;
}
