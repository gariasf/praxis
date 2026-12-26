# Performance notes

Profiles of the Reference scenes, one section per milestone exit, and
measurements that name an offender's cause, newest first, after one
standing section: the measurements behind the code's choices. Each exit
names its top three offenders and the tickets that take them.

## Measurements behind the code

The figures behind a choice the code makes, which its comment gives in
words and points here for. A timing or ratio in a shipping comment goes
stale with the next change to its pass, so `cargo test --test conventions`
keeps them out of comments; this table keeps them dated beside how they
were taken. A row whose code changes is re-measured or left as history with
its commit.

| Item | Figure | Hardware | Commit | Method |
|---|---|---|---|---|
| `WARN_RATIO`, `FAIL_RATIO` (`src/bench/mod.rs`) | Counters identical; GPU medians within 3.4%; CPU medians of 31–42 µs within 8.1 µs | M4 Pro, Metal | 880f43f4 (2026-10-13, #83) | 6 `praxis bench` runs of each scene under the owner's usual load |
| `GPU_PASS_NOISE_FLOOR_MICROSECONDS` (`src/bench/mod.rs`) | helmet's culling pass 136, 153 and 144 µs; every other pass within 3% | M4 Pro, Metal | 35e3095b (2026-10-20, #238) | 3 `praxis bench` runs |
| `GPU_FRAME_SMALLEST_SHIFT` (`src/bench/history.rs`) | 0.0125: each benched GPU frame median lies at most 1.13% from the median of its scene's other nights (minification at 69f905bb against 7e424b50, 345b17a2 and 2976d452); one night, 69f905bb, read 0.06–1.13% slow on all ten scenes; a 1.5% step must still be marked | M4 Pro, Metal | c617240b, 7e424b50, 69f905bb, 345b17a2, 2976d452 (2026-11-01 to 2026-11-05) | The 40 Series records of the ten scenes benched on three nights or more, `bench-history` at 345fdb96, Harness version 10, provenance source not a Baseline's; texture-wall's two, 64 commits apart, left out |
| `FrameWait::Spin` (`src/capture/mod.rs`) | A main thread that blocked behind a GPU-bound frame runs about 30% slower through the whole next frame | M4 Pro, Metal | 5ab7a0f3 (2026-10-30, #400) | `town`'s CPU stages with and without a spin-wait; "`town`'s CPU stages slow because the P-core clocks down while the main thread waits" below |
| `DEVICE_MEMORY_BLOCK_BYTES` (`src/gpu/mod.rs`) | pbr-sweep's depth pre-pass 198 µs instead of 52, its lit pass 798 µs instead of 285, when its targets landed in a 128–256 MiB block an earlier State had filled | RTX 2070 SUPER, Vulkan | b1028f92 (2026-10-31, #424) | `pbr-sweep` benched twice in one process before the change |
| `RenderTargets::final_depth_attachment` (`src/render/targets.rs`) | Storing the 4x depth target costs about 50 µs at 1440p (pbr-sweep 730 µs against 679 µs with `Discard`) | M4 Pro, Metal | 3d983586 (2026-10-21, #241) | The lit pass's depth stored against discarded; the PR records no more |
| `DITHER_MASK_SIDE` (`src/render/tonemapping_pass.rs`) | A modulo by the mask texture's size cost about 38 µs more than the bit mask at 1440p | M4 Pro, Metal | dbb8f872 (2026-10-22, #256) | The two forms of the shader's tiling; the PR records no more |
| `compacted_blas_fraction`'s NVIDIA figure (`src/render/acceleration_structures.rs`) | Compaction shrinks a BLAS to 41% of its built size (29.2 against 70.7 bytes per triangle) | RTX 2070 SUPER, Vulkan, NVIDIA 621.01 | 7eb8880f (2026-10-26, #303) | wgpu's allocator report around building and compacting BLASes of 2,048 to 131,072 triangles, at the largest |
| The lit pass's first directional light (`src/render/shaders/main.wgsl`) | An `if` on the light count around its term cost the main pass 10 to 12% | M4 Pro, Metal | b981e8d4 (2026-10-20, #222) | 3 interleaved `praxis bench` rounds of main and the branch, 1,800 frames at 2560×1440 |
| The dielectric and metal mix, gathered by lobe (`src/render/shaders/shading.wgsl`) | Mixed as glTF's Appendix B writes it, the lit pass took up to 25 µs (5%) longer at 1440p | M4 Pro, Metal | 28c0bc31 (2026-10-22, #246) | `praxis bench` sessions, the Appendix B form against the gathered one |
| `BUSY_LOAD_AVERAGE` (`src/preflight/mod.rs`) | At one-minute load averages of 3.7 to 19.3, the light scenes' failing CPU frame lines read 1.10 to 2.25 times their Baselines while their GPU frames held within 2% | M4 Pro, Metal | 69f905bb, the M3.5 audit's frozen commit (2026-11-02) | Lane 3's bench rounds of every Reference scene; `docs/audit/m3.5/performance.md`, L3-L01 |
| `DATA_ANISOTROPY` (`src/assets/material.rs`) | 4x on the data Channels takes 126 µs off minification's lit pass against 16x | M4 Pro, Metal | b2fe7ae2 (2026-10-22, #257) | "Anisotropy candidates" below |
| `INSTANCES_STREAMED_PER_FRAME` (`src/streaming/io.rs`) | Counting the Chunks that start or stop drawing beside those placed, at 32,768 a frame, `world`'s bench run wrote at most 44,684 Static Instances in a frame against `main`'s 91,333, and over 40,000 in 1 frame against 14 (150,994 against 215,515 and 1 against 48 at four times the path's speed); the CPU frame maximum read 6,463.9 to 8,239.0 µs against `main`'s 9,566.1 and 10,038.0, and the Fast travel's hold 10 frames against 4 | M4 Pro, Metal | e5c9c329 with #1243's change (2026-12-04) | `world`'s bench run with a per-frame probe, at the path's speed and at four times it, not quiet; two interleaved quiet rounds of `main` and the branch and the Baseline's run; "`world`'s slowest CPU frames: Chunk streaming piled into one frame" below |
| `grow_frame_staging_to_largest` (`src/render/renderer.rs`, called by `State::new` for `world`) | Growing the frame staging's three mapped slots on a frame cost 3.8 to 4.0 ms at 16 MiB, 6.9 to 7.3 ms at 32 MiB and 13.5 to 14.1 ms at the 66,541,092-byte bound, and set the traversal's CPU maximum; created at the bound with the State, the traversal's maximum read 10.3 to 13.0 ms against `main`'s 24.2 to 48.2 ms, over three interleaved quiet rounds | M4 Pro, Metal | 8f817893 with #755's change (2026-11-11) | "The traversal's CPU maximum: the frame staging grew on the frame" below |
| `LOADS_PER_FRAME` (`src/streaming/io.rs`) | With the Instance cap at 32,768, `world`'s Far field fills in 222 frames at 1 load a frame and 121 at 2, where `main`, at 3, fills in 102; the slowest CPU frame read 6,400.3 µs at 1 and 6,805.4 and 7,069.0 µs at 2, so the count is 2 | M4 Pro, Metal | cf7bf020 with #1243's change (2026-12-04) | `world`'s bench run with #1243's per-frame probe, the count read from the environment, three quiet runs; "`world`'s slowest CPU frames: Chunk streaming piled into one frame" below |
| `SETTLED_UPDATES` (`src/render/probe_update_pass.rs`) | `house` frame 1320 drawn alone, against the same frame held for 512 updates of each Cascade after every frame before it, at a hysteresis of 0.1: after 40 updates 38.0% of the colour channels differ, by up to 2 steps; after 48, 15.0%, after 56, 7.9% and after 64, 2.2%, by one step each; frame 300, lit by the lamp, 31.6%, 13.1%, 6.7% and 1.7%. Alone against after every frame before it: 14,048 pixels of frame 1320 and 24,618 of frame 300 beyond the Golden tolerance at 40, none of them, of frame 750, of `town`'s 59, 300 and 500, of `crowd`'s 59 or of `world`'s 59 and 300 from 48 on; 64 is the first multiple of 8 that leaves them as near as 112 did at 0.5. `world`'s 599 leaves 12 pixels by up to 6 steps at 48 and 64 alike. At a hysteresis of 0.5 (#1123, 2026-11-30) 112 left 6.1% of frame 1320's channels a step off | M4 Pro, Metal | 2d0d79ee with #1125's change (2026-11-30) | `praxis capture <scene> --probes --frame <n>` at 640×360, the hold's updates set in a measuring build that can also draw every frame before the one it reads back |
| `PROBE_HYSTERESIS_PER_UPDATE` and the finest Cascade's share of the frames in `cascade_in_turn` (`src/render/probe_update_pass.rs`) | The least that one of `house`'s three steps makes of its change in 32 Ticks, on the finest Cascade, of the mean of what a room's Probes hold or of its texels: with 2 frames of 3, 0.587 at a hysteresis of 0.5, 0.805 at 0.2, 0.858 at 0.1 and 0.902 at 0; with 3 of 4, 0.678, 0.875, 0.915 and 0.943, 0.896 at 0.15 and 0.930 at 0.05; with 5 of 6, 0.747, 0.920, 0.946 and 0.965. The frames drawn before the step, 120 above, set where in the update's cycle it falls: over each count from 89 to 120, with 3 of 4 and 0.1, the lamp's and the door's make at least 0.914 and the sun's 0.982 of the texels' change and 0.898 of the mean's, which moves by 5%; over 13 counts with 2 of 3 and 0 the lamp's and the door's fall to 0.891. The next Cascade's Probes in the room, updated once in 64 frames at most, first 35 frames after the step, make nine tenths of the lamp's and the door's change in 91 frames, in over 119 and 140 with 2 of 3 and 0.5; the widest two have none there. Of `crowd`'s pixels that hold still without the Probes, 0.0116% of the pairs of successive frames are over one 8-bit step apart with them, against 0.0042% with 2 of 3 and 0.5, by at most 6 steps in both; of `town`'s in two views none, against 16 pairs of 28,954,485 | M4 Pro, Metal | 2d0d79ee with #1125's change (2026-11-30) | The convergence tests of `src/render/probe_update_pass.rs` with the hysteresis, the share and the frames drawn before the step read from the environment; for the pairs, 64 frames of the scene with the camera held at frame 59 (`town`'s at 300 too) at 640×360 |
| `probe_ray_directions` (`src/render/probe_update_pass.rs`) | `house` held still before its first Tick, its Probes held converged and then read over 64 frames at 160×90: the Fibonacci set, fixed, leaves every colour channel of the yard's and room B's views within one 8-bit step of its median, 1,728 of room B's 43,200 a step off as its bounces settle; turned at random each update, it leaves them 2 and 21 steps off, 35,603 channels over one. A stealthy set of 128 points with every spherical harmonic to degree 15 suppressed (S(ℓ) at most 7.5 × 10⁻⁷ on each, against 1 for random points; 1.3 × 10⁻⁶ for a second set from another start) leaves them 1 and 1 step off fixed, and 2 and 22, 33,331 channels over one, turned. Ticks to nine tenths of each step's change on the finest Cascade, the tests' two measures, 120 frames before the step, the sun's, the lamp's and the door's: the Fibonacci set fixed 29, 29 and 29, turned none within 48, 30 and none; the stealthy set fixed 22, 29 and 29, turned none, 29 and none. Over each count of frames before the step from 89 to 120, fixed sets: the least share of the sun's step in room B's mean is 0.899 for the Fibonacci set about Y, 0.901 and −1.82 for it turned two fixed ways, and 0.949 and 0.870 for two stealthy sets of different starts, while the texels' share holds at 0.973 or more in all five; the step moves room B's converged mean from 0.3% up to 5.0% down as each set's fixed error falls, so that share follows the set drawn, not its kind. The door's least share is 0.910 to 0.919 for the three Fibonacci sets and 0.922 and 0.924 for the stealthy ones, the lamp's 0.913 to 0.916 for all | M4 Pro, Metal | 1e2641ae with #1126's change (2026-12-02) | The flicker test and the convergence tests with the ray set, a fixed turn of it, a turn each update and the frames before the step read from the environment; times from every Tick to 48 after the step, each against a hold at its frame |
| `LOD_ERROR_MARGIN` (`src/render/shaders/shadow_mask.wgsl`) | `orrery` frame 59 at 2560×1440: 870 shadow mask pixels differ from LOD 0 forced at a margin of 1.0, 522 at 1.5 and 500 at 2.0 and at 3.0, against 4,100 with a pixel's width along the ray and 16,426 with no rule. With time held at frame 59 and the camera 2.25 m further back along its view, where a sphere has just stepped to LOD 1: 1,759 at 1.0, 714 at 2.0 with two triangles of patch on that sphere, and 623 at 3.0, 4.0, 8.0 and 1,000.0; 6 m back, where the next steps: 2,285, 761 and 711. Over the 33 frames from 0 to 8 m back, 3.0 and 1,000.0 read the same count on every frame. `world`'s frames 59, 300 and 599 change by no pixel from no rule at 3.0, at 2560×1440 and at 640×360, and `pbr-sweep`'s Golden keeps specks on its spheres at 1.5 that 2.0 clears | M4 Pro, Metal | 34cea25e (2026-11-16, #880) | `praxis shadow-mask-difference orrery <png> 2560x1440 --frame <n>`, a build per margin; for the camera further back, a probe that advances no Tick past frame 59 and moves the camera back 0.25 m a frame; `praxis capture world` at each rule and `praxis difference` of the pairs |
| `FAR_GROUND_DEPTH_METRES` (`src/scenes/world.rs`) | `world` frames 59 and 1500 at 2560×1440, with the ground past the View distance, 1,024 km from the world's middle to its edge, given another Material: it shows in 107,414 and 107,233 pixels, one band under the horizon, at 0.5, 0.1 and 0.02 m under the tiles, and on frame 59 as many pixels show the background without it; at 0.005 m it shows in 107,414 and 2,538,251, through the tiles. Reaching 102.4 km, it shows in 104,854 and 104,673 pixels, a row fewer, at 0.05, 0.01 and 0.002 m, and through the tiles at 0.0005 m | M4 Pro, Metal | 796cf3a6 with #815's change (2026-11-18) | A probe that draws the ground past the View distance with `slate` and reads its reach and its depth from the environment; `praxis capture world <png> 2560x1440 --frame 59,1500` at each depth, and `praxis difference` against the capture that draws it with `grass` |
| `WHOLE_VIEW_ARRAY_BYTES` (`src/assets/material.rs`) | wgpu's zero-fill of a new Texture class's array took 6.6 to 7.1 µs of `submit` and 18.0 to 21.5 µs of GPU a MiB (two 2,048² classes of 64 slices, 672 MiB: 4.4 and 12.1 ms; of 128 slices, 1,344 MiB: 9.6 and 28.9 ms); a view of the slices placed on every array instead cost 509 to 510 bind group builds a traversal against 173 to 175, and `world`'s `encode` median 4 to 30 µs | M4 Pro, Metal | 65b9e1a3 with the change (2026-11-22, #988) | "The traversal's fill frame" below |
| `LoadStaging::keep_slots` (`src/render/staging.rs`, called by `State::new` for `world`) | Taking a `StagingBelt` buffer for each Texture write cost 90.6 to 108.9 µs a MiB written, 1.07 to 1.29 ms a frame of the Far field's fill on average and 12.8 ms in one frame, beside a copy of 70.3 to 83.8 µs a MiB; into a kept slot it reads 1.8 to 1.9 µs a frame, and `world`'s CPU p99 3,538.6 to 3,753.0 µs against `main`'s 5,062.5 to 5,524.6 over three interleaved quiet rounds | M4 Pro, Metal | b24abd40 with the change (2026-11-23, #989) | "`world`'s CPU p99: a fill frame's Texture writes created and zeroed their staging" below |
| `StaticTlas`'s `PREFER_FAST_TRACE` (`src/render/acceleration_structures.rs`) | Created with `PREFER_FAST_BUILD` instead, the frame before a build's submit read 1,566 and 1,702 µs over its neighbours at the median against 1,303 to 1,348, the traversal held 53 and 51 frames past 12 ms of GPU against 31 to 34, and its GPU frame median read 6,582.6 and 6,599.2 µs against 6,436.0 to 6,482.9 | M4 Pro, Metal | 0a4e0131 with a probe (2026-12-08, #1059) | "The traversal's GPU frame maximum: a static TLAS build runs beside the frame before it" below |

## M7 exit (2026-12-24, #1324)

**Summary.** The look M7 added costs the M4 Pro 14.5% to 60% of GPU frame time
on every Reference scene, and three scenes are over the 12 ms Budget at the
median: `town` at 24.7 ms, `world` at 12.4 ms and `house` at 12.3 ms. The
owner accepted each (#17, 2026-12-11 to 2026-12-24), and the Budget stays.
The traversal's GPU frame maximum is over its bound again: 21,370.7, 18,899.1
and 21,148.6 µs in three runs, against the 16,667 µs no frame may pass and
15,524.2 to 15,851.5 on 2026-12-13, so #1059 is reopened and waits for
`M7.5`. Against the Baselines of 2026-12-15, no GPU frame or gate median moved
by more than 2.2%. The top three offenders are `town`'s GPU frame and gate
(#602), the traversal's GPU frame maximum (#1059) and `world`'s GPU frame
(#1060).

It affects anyone reading a Budget on the M4 Pro: `praxis compare` fails
`town`, `world` and `house` on the lines below until an offender's ticket
lands.

Apple M4 Pro, macOS 27.2, wgpu 31.0.1 on Metal (wgpu-core vendored), a release
build of `87216211` (source hash `8d5c8220`, not dirty). `praxis bench <dir>
--no-publish` ran at 2560×1440 with 4x MSAA, 248 warm-up and 1,800 measured
frames per scene (`world` 3,352), under `caffeinate`, on AC power. Each run
began once the one-minute load read under 2.0, the GPU 2% or less in four
reads a second apart, Bitdefender and Spotlight under half a core together
and no process at 30% of a core.

**Which run each Baseline is.** The machine was in use, so no one round was
quiet for every scene, and each scene's Baseline is its own run: round 1's
for `helmet`, `normal-tangent` and `shadows`; round 3's for `pbr-sweep`,
`texture-wall` and `town`; later runs of one scene for `crowd`, `house`,
`orrery`, `world`, `minification`, `uv-grid` and `far-coplanar`. All are
stamped quiet but two, whose last sample caught another process. `world`'s
caught Bitdefender at 89% of a core: its CPU median is within 1.0% of the
Baseline before and its GPU frames spread 1.019 about their neighbours, where
the one run of `world` stamped quiet read its CPU median 12.9% high and
spread 1.077. `far-coplanar`'s caught `suggestd` at 99%: its GPU frame maximum
is 6,664.7 µs, where the run stamped quiet held one frame of 22,195.7. Round 2 is left out: `town` read 63 ms in it.

The counters over frames 8 to 72 equal the Baselines before on every scene,
but for two heap allocations fewer on `house`. lavapipe's twelve Baselines
come whole from CI's nightly run on `87216211` (its `bench-publish` artifact,
run 51564962350). The RTX 2070 SUPER's are recorded at the same source hash
by #1460, reported there, not gated. `town`'s Cycles Baseline is recorded
again, 6.102 steps against 6.047: 25d6e890 (2026-12-22, #1437) moved it.
Cycles' sky was corrected on 2026-12-26 (#1484), and against it `town` reads
6.453 steps and `world` 14.358, where it read 13.692. The sky's own march was
corrected the same day (#1494): `town` reads 5.890 steps and `world` 14.136.

### Measurements

Each scene's Baseline run, in µs:

| Scene | CPU median | CPU p99 | GPU frame median | GPU frame p99 | GPU frame maximum | Gate median | Shadow-ray time median | Contact term median | M6 exit: CPU / GPU frame / gate medians |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| crowd | 801.3 | 1,294.7 | 7,825.4 | 8,314.5 | 8,781.6 | 1,710.2 | 2,137.5 | 1,449.3 | 932.7 / 5,282.7 / 1,793.9 |
| far-coplanar | 303.3 | 576.9 | 6,598.6 | 6,648.1 | 6,664.7 | 957.1 | 1,591.2 | 1,638.4 | 300.3 / 4,123.0 / 1,210.0 |
| helmet | 283.9 | 686.3 | 10,753.1 | 11,141.5 | 11,991.0 | 1,994.8 | 5,344.1 | 853.9 | 271.4 / 9,390.2 / 2,103.7 |
| house | 453.4 | 924.8 | 12,270.2 | 13,638.5 | 14,146.0 | 2,240.9 | 4,835.9 | 2,760.7 | 506.8 / 8,299.7 / 2,369.6 |
| minification | 295.8 | 707.5 | 7,902.0 | 8,070.2 | 8,263.9 | 1,648.4 | 1,818.5 | 1,882.9 | 296.2 / 4,940.8 / 1,771.8 |
| normal-tangent | 292.4 | 693.1 | 6,884.9 | 7,298.7 | 7,964.1 | 1,199.6 | 2,618.8 | 828.6 | 263.0 / 5,221.1 / 1,224.6 |
| orrery | 379.2 | 546.8 | 5,400.9 | 5,593.0 | 5,644.3 | 769.9 | 1,993.8 | 401.7 | 489.9 / 4,165.7 / 823.9 |
| pbr-sweep | 275.7 | 717.4 | 7,010.2 | 7,452.1 | 7,883.4 | 1,131.3 | 2,884.1 | 683.0 | 259.0 / 5,432.5 / 1,196.4 |
| shadows | 320.8 | 668.0 | 9,805.2 | 9,985.4 | 10,971.9 | 1,949.0 | 3,033.9 | 2,394.2 | 289.8 / 6,392.8 / 1,901.2 |
| texture-wall | 282.4 | 718.8 | 5,534.7 | 5,636.0 | 6,264.0 | 958.3 | 1,338.4 | 930.5 | 259.7 / 3,694.8 / 1,024.8 |
| town | 1,655.9 | 2,172.6 | 24,651.7 | 25,711.0 | 26,739.2 | 8,945.4 | 9,228.5 | 3,313.0 | 1,747.8 / 19,674.2 / 7,427.3 |
| uv-grid | 283.3 | 668.4 | 6,261.8 | 6,392.9 | 6,422.4 | 1,129.2 | 1,831.9 | 976.6 | 257.0 / 4,437.3 / 1,226.6 |
| world | 1,812.9 | 4,249.0 | 12,394.1 | 14,096.8 | 15,280.8 | 2,909.5 | 3,270.0 | 2,306.5 | 1,889.3 / 8,354.2 / 3,187.4 |

The traversal, three runs on 2026-12-24 (CET), none probed, each refusing
nothing:

| `praxis traverse` | 12:19 | 16:33 | 16:50 |
|---|---:|---:|---:|
| CPU frame p99, µs | 2,679.5 | 2,645.8 | 2,626.9 |
| CPU frame maximum, µs | 7,990.4 | 7,030.9 | 7,658.8 |
| GPU frame p99, µs | 12,704.4 | 12,763.3 | 12,770.7 |
| GPU frame maximum, µs | 21,370.7 | 18,899.1 | 21,148.6 |
| Late Chunks | 0 | 0 | 0 |
| Late Far proxies | 0 | 0 | 0 |
| Late mips | 0 | 0 | 0 |
| Chunks not loaded | 0 | 0 | 0 |
| Peak GPU memory, bytes | 4,674,047,248 | 4,674,047,248 | 4,674,047,248 |
| Fast-travel hold, ms | 19.1 | 19.1 | 19.0 |
| Far-field fill, ms | 508.3 | 520.9 | 505.6 |
| Probes' fill, ms | 498.1 | 510.7 | 495.3 |
| Frames drawn with unfilled Probes | 0 | 0 | 0 |
| Frames until traced, most | 3 | 3 | 3 |

### Against the Budgets

- **`town`**: GPU frame median 24,651.7 µs (205% of 12 ms), p99 25,711.0 µs
  (214%) and maximum 26,739.2 µs (160% of 16,667 µs); gate median 8,945.4 µs
  (149% of 6 ms) and p99 9,189.8 µs (153%). At M6's exit the GPU frame median
  read 19,674.2 µs and the gate 7,427.3. The owner accepted the contact
  term's 2.44 ms (#1371), the Probes' relocation's 0.35 (#1384) and the
  facades' 2.64 of frame and 1.71 of gate (#1416). **#602's gap is 12.65 ms
  of GPU frame and 2.95 ms of gate.**
- **`world`, the bench segment**: GPU frame median 12,394.1 µs (103% of
  12 ms) and p99 14,096.8 µs (117%), maximum 15,280.8 µs (92% of 16,667 µs);
  gate median 2,909.5 µs (48%). It passed 12 ms on 2026-12-13, between
  8a946071 and f7648de4, which no PR put to the owner; they accepted it on
  2026-12-24. The contact term is 2,306.5 µs of it. #1060.
- **`house`**: GPU frame median 12,270.2 µs (102%) and p99 13,638.5 µs
  (114%), accepted with the Probes' relocation (#1384). The contact term is
  2,760.7 µs of it.
- **The traversal**: GPU frame maximum 21,370.7, 18,899.1 and 21,148.6 µs (128%,
  113% and 127% of 16,667 µs) and p99 12,704.4 to 12,770.7 µs; CPU frame p99
  at most 2,679.5 µs and maximum 7,990.4 µs (48%). 0 Late Chunks, 0 Late Far
  proxies, 0 late mips, nothing refused and no Chunk not loaded. No accepted
  cost covers the maximum, so it is a regression since `caab8d7d`
  (2026-12-13). #1059.
- **`world`'s CPU frame on the RTX 2070 SUPER**: #1243's bound, a maximum of
  8,333 µs, is missed. It read 19,144.7 µs on Vulkan and 19,848.6 µs on DX12
  at `50528fcb`; #1460 holds the figures at this source. On the M4 Pro the
  maximum reads 6,728.2 µs.
- **GPU memory, 8 GB**: the traversal peaks at 4,674,047,248 B (58%), each
  kind within its Budget. `probes` reads 197,476,972 of 201,384,552 B (98%)
  and `scene_and_pass_buffers` 231,589,940 of 234,881,024 B (99%).
- **Culling and the dynamic TLAS**: within their Budgets on every scene. The
  per-slot stages read 413.7 µs at the median on `world` and 356.6 on `town`,
  and `world`'s dynamic TLAS takes 680.4 µs of CPU against 1,100.

### Top three offenders

Ranked by their share of the bound each breaches.

1. **`town`'s GPU frame, 24.7 ms, and gate, 8.9 ms** (205% and 149%): shadow
   rays 9.23 ms, the contact term 3.31 ms and the Probe update 2.60 ms of the
   frame. #602; its building Meshes' coarser LODs are #1423. The gate is
   still past 6 ms, so #1308, a forced early depth test on the thin
   fragments, is ready to be charted.
2. **The traversal's GPU frame maximum, 18.9 to 21.4 ms** (113% to 128% of
   16,667 µs), not placed: the traversal records no per-frame data, and the
   runs were not probed. #1059
3. **`world`'s GPU frame on the bench segment, 12.4 ms at the median and
   14.1 ms at p99** (103% and 117% of 12 ms): the Probe update adds 2.80 ms to
   the median, the contact term 2.31 and shadow rays 3.27. #1060

### Also seen

- `tonemapping_pass` and `dynamic_tlas_build` read about 250 and 490 µs more
  than at M6's exit on `town` and `world`. Both came with 4644fc9e
  (2026-12-13, #1384), whose passes overlap differently on this GPU: a pass's
  own timestamps include its wait on the pass before, so neither is a cost
  of that size.
- `town`'s contact term reads 3,313.0 µs against 2,757.7 before (+20.1%), the
  one line `praxis compare` fails against a Baseline there, while its GPU
  frame median moved by 1.7%. The term is the difference of two runs. Not
  placed.
- `world`'s Fast travel holds 99.3 ms over 9 frames and the Far field fills
  in 1,345.0 ms over 106, against 72.1 ms over 10 and 1,101.6 ms over 121 at
  M6's exit.

## The traversal's GPU frame maximum after the static TLAS cull: a 113K-entry build on a 12 ms frame (2026-12-13, #1059)

**Summary.** With small far static Instances left out of the static TLAS
(#1398), the traversal's GPU frame maximum on the M4 Pro reads 15,524.2,
15,767.6 and 15,851.5 µs, 93 to 95% of the 16,667 µs no frame may pass, on
frame 23574 in all three runs. That frame submits a static TLAS build of
112,990 entries and reads 3.3 to 3.6 ms over its neighbours, which read 11.9
to 12.3 ms. A build's addition is down from 7.9 ms at most to 3.7, and every
frame more than 2 ms over its neighbours is still beside a build. What has
grown is the frame a build lands on: the traversal's GPU frame median reads
10.3 to 10.5 ms against 7.5 ms before the contact term. Nothing here shows
the maximum cannot pass the bound: the margin is 0.8 to 1.1 ms. The owner
accepted this record in place of that proof on 2026-12-13; the next exit's
profile reads the traversal again, and a frame past 16,667 µs reopens it.

It affects `world`'s traversal, the one Reference run whose static TLAS is
large and rebuilt in flight.

Apple M4 Pro, macOS 27.2.1, Metal, a release build of `caab8d7d` with a
probe that writes a row per frame with its passes, its CPU stages and the
entries of the build it submits, at 2560×1440, on AC power under
`caffeinate -dims`, from 17:49 to 18:05 CET, after three quiet preflight
reads in a row; no process held more than 6% of a core in the samples taken
before and after each run.

| `praxis traverse` | Run 1 | Run 2 | Run 3 |
|---|---:|---:|---:|
| GPU frame maximum, µs | 15,524.2 | 15,767.6 | 15,851.5 |
| Its frame | 23574 | 23574 | 23574 |
| GPU frame p99, µs | 12,214.2 | 12,448.2 | 12,490.2 |
| GPU frame median, µs | 10,251.8 | 10,308.3 | 10,463.3 |
| Frames past 16,667 µs of GPU | 0 | 0 | 0 |
| Frames past 12 ms of GPU | 2,238 | 3,147 | 4,496 |
| Of them: the frame before a build's submit / the frame that submits it / neither | 164 / 96 / 1,978 | 168 / 109 / 2,870 | 177 / 126 / 4,193 |
| Static TLAS builds submitted | 545 | 545 | 545 |
| Most entries a build holds / median | 119,596 / 22,695 | 119,596 / 22,695 | 119,596 / 22,695 |
| GPU frame before a build's submit, over the median of the 31 frames around it: median / most, µs | 435 / 2,302 | 443 / 2,203 | 473 / 2,313 |
| The same for the frame that submits it | 42 / 3,561 | 39 / 3,572 | 67 / 3,686 |
| Frames more than 2 ms over that median / of them beside a build | 8 / 8 | 11 / 11 | 8 / 8 |

12 ms no longer separates the frames beside a build from the rest: most
frames on the diagonal read about 12 ms. Against one traversal of the same
cull rule on `6c881ce8` (2026-12-12), before the contact term merged, the
GPU frame median reads 10,251.8 to 10,463.3 µs against 7,513, and
`shadow_mask_pass`, which records the contact pass, 4,144 to 4,241 µs at the
median against 2,288. One traversal of a build that has the contact term
but not the Probes' relocation, run after the turn beside a process at a
third of a core, read the same frame as its maximum at 14,811.8 µs and
`shadow_mask_pass` at 4,089 µs, so the contact term carries the rise; the
relocation moved `probe_update` from 4.4 to 2.9 ms at the median and
`lit_pass` from 2.1 to 1.6 ms.

The previous section's first Open item is answered: several static TLASes
were rejected on both adapters (#1341), and fewer entries became the cull
this section measures (#1375, #1398).

### Open

1. What would lower the maximum further: a tighter cull rule, which changes
   the windows' self-shadows the owner judged for #1398, or a cheaper
   contact pass under the frame a build lands on.

## The traversal's GPU frame maximum: a static TLAS build runs beside the frame before it (2026-12-08, #1059)

**Summary.** Every traversal frame past 12 ms of GPU on the M4 Pro is the
frame drawn just before a static TLAS build is submitted, or the frame that
submits it: 31, 31 and 34 frames in three probed traversals, and no other
frame passes 12 ms.
A build is of every entry (ADR 0020), and what it adds to that one frame
follows its size: 0.9 ms at the median for the smaller builds, 3.8 to 4.3 ms
for the larger, 7.9 ms at most. The maximum reads 14,978.2, 15,865.3 and
13,807.4 µs, 90%, 95% and 83% of the 16,667 µs no frame may pass, on a
different frame each run; with the Probes off it reads 10,607.0 µs. Frames of
the same kind set `world`'s bench segment: all 34 frames at or above its GPU
p99, and its maximum, in each of three runs, one of which reads 16,500.2 µs.
Nothing is fixed here, and nothing shows such a frame cannot pass the bound.
Creating the static TLAS to prefer a fast build does not lower it. The Fast
travel's hold and fill, which held the maximum until #988, read 6.9 ms at
most. What would lower it is fewer entries in a build, which is ADR 0020's
to decide (Open, below).

It affects a scene whose static TLAS is large and changes in flight: `world`,
on its traversal and its bench segment (#1060).

Apple M4 Pro, macOS 27.2.1, Metal, release builds at 2560×1440, on AC power
under `caffeinate -dims`, in two quiet turns on 2026-12-08, each after three
quiet preflight reads in a row. Runs 1 and 2 and the run with the Probes off
(`praxis traverse --no-probes`) ran from 11:20 to 11:29 UTC, run 3, the two
fast-build runs and the three bench runs from 14:11 to 14:26, all from one
binary of `0a4e0131` (wgpu 30.0.2) with a probe; the last traversal, at
14:26, from a binary of `52c5e76a` (wgpu 31) with the same probe. A third
traversal of the first turn and its second run without Probes overlapped
three compiler processes and a virtual machine at a core, and are left out.
The probe writes a row per frame with its GPU frame, its passes, its CPU
stages and its counters, and each pass's timestamps for a frame past 10 ms;
an environment switch creates the static TLAS with `PREFER_FAST_BUILD`. The
bench stamps its three runs not quiet, as its GPU load reads 99% straight
after the run before; none lists a busy process.

### Where the frames fall

| `praxis traverse` | Run 1 | Run 2 | Run 3 | Probes off | `52c5e76a` |
|---|---:|---:|---:|---:|---:|
| GPU frame maximum, µs | 14,978.2 | 15,865.3 | 13,807.4 | 10,607.0 | 15,729.2 |
| Its frame | 19315 | 25832 | 21609 | 27969 | 25829 |
| GPU frame p99, µs | 8,348.9 | 8,401.4 | 8,517.4 | 5,521.8 | 8,739.8 |
| CPU frame maximum, µs | 5,733.1 | 8,206.4 | 6,013.8 | 5,649.0 | 5,782.8 |
| Frames past 12 ms of GPU | 31 | 31 | 34 | 0 | 44 |
| Of them: the frame before a build's submit / the frame that submits it / neither | 30 / 1 / 0 | 28 / 3 / 0 | 34 / 0 / 0 | — | 42 / 1 / 1 |
| Of them: on the side / on the diagonal / in the Fast travel's hold or a fill | 0 / 31 / 0 | 1 / 30 / 0 | 1 / 33 / 0 | — | 0 / 44 / 0 |
| Frames past 16,667 µs of GPU | 0 | 0 | 0 | 0 | 0 |
| Static TLAS builds submitted | 383 | 383 | 383 | 382 | 397 |
| GPU frame before a build's submit, over the median of the 31 frames around it: median / p90 / most, µs | 1,348 / 3,997 / 7,075 | 1,303 / 3,790 / 7,870 | 1,345 / 4,007 / 6,022 | 1,360 / 3,696 / 5,906 | 1,500 / 4,180 / 7,710 |
| The same for the frame that submits it | 25 / 227 / 5,030 | 19 / 188 / 5,502 | 21 / 417 / 3,239 | 150 / 650 / 2,486 | 58 / 559 / 7,314 |
| Frames more than 2 ms over that median / of them beside a build | 129 / 129 | 127 / 127 | 135 / 135 | 139 / 139 | 159 / 155 |
| Largest GPU frame of the hold, µs | 4,977.4 | 5,396.7 | 4,966.6 | 4,223.2 | 5,403.6 |
| Of the Far field's fill, µs | 6,881.1 | 6,875.3 | 6,903.0 | 5,617.1 | 6,930.0 |
| Of the Probes' fill, µs | 6,726.2 | 6,591.5 | 6,458.5 | — | 6,871.0 |

A frame past 12 ms is one frame long: at the median, the frame two before a
build's submit and the frame after it read within 0.1 ms of their
neighbours. No Chunk loads in it, the Texture pool does not grow, and its
CPU frame reads 1.9 to 3.5 ms. 20 frames are past 12 ms in all three runs
and 47 in at least one. In runs 1 to 3 and with the Probes off, every frame
that reads more than 2 ms over the median of the 31 around it is beside a
build: the Probes do not cause the step, they raise the frame it lands on
from 4.2 ms at the median to 6.4.

### What the frame waits on

A worker records the build and the main thread submits it at the start of a
frame, ahead of that frame's own commands (`StaticTlas::update`). The GPU
still draws the frame before then, as the traversal's CPU frame takes 1.7 to
1.8 ms at the median and its GPU frame 6.4 to 6.5. In that frame the two
passes that trace rays, and the lit pass, which waits for the shadow mask,
read longer, and no pass is added: in run 2's frame 25832 `probe_update`
reads 9,072.2 µs against 4,025.0 the frame before, `shadow_mask_pass` 5,200.3
against 2,747.1 and `lit_pass` 7,300.8 against 2,549.4. That is what a build
sharing the GPU with them would show; the build itself carries no timestamps.

| Pass, the frame before a build's submit against eight frames before it: median / most, µs | Run 1 | Run 2 | Run 3 |
|---|---:|---:|---:|
| `probe_update` | 3,726 / 11,434 against 3,305 / 6,987 | 3,748 / 9,072 against 3,301 / 5,864 | 3,755 / 7,986 against 3,302 / 6,947 |
| `shadow_mask_pass` | 3,024 / 6,035 against 2,255 / 3,781 | 2,994 / 5,963 against 2,257 / 3,365 | 3,047 / 5,647 against 2,260 / 3,916 |
| `lit_pass` | 2,302 / 6,685 against 1,839 / 3,046 | 2,329 / 7,301 against 1,845 / 3,042 | 2,314 / 6,057 against 1,844 / 3,110 |

What a build adds follows how much it uploads, 72 bytes a filled entry on
Metal beside the 2.1 MiB every frame uploads and what the frame streams:

| Bytes the build's frame uploads, MiB: builds, then the frame before over its neighbours, median / most, µs | Run 1 | Run 2 | Run 3 |
|---|---:|---:|---:|
| 0 to 8 | 236: 912 / 3,440 | 237: 882 / 2,512 | 239: 948 / 2,640 |
| 8 to 12 | 69: 2,330 / 4,192 | 67: 2,377 / 4,206 | 68: 2,337 / 3,943 |
| 12 to 16 | 54: 4,252 / 5,551 | 53: 3,848 / 5,773 | 53: 4,246 / 6,022 |
| 16 and over | 24: 3,212 / 7,075 | 26: 3,029 / 7,870 | 23: 3,411 / 5,799 |

`docs/research/acceleration-structures-for-streamed-worlds.md` measured a
static TLAS build outside the engine at 8.5 to 8.8 ms of GPU for 244,256
Instances when it followed other work. #662 took the build's recording off
the main thread; its GPU time stayed in a frame, and this is the first
measure of which.

When the GPU reaches a build after the frame before's last pass, the frame
that submits it reads it as `dynamic_tlas_build`, which counts from that
pass's end. In runs 1 to 3 every frame whose `dynamic_tlas_build` reads over
2 ms submits a static build: 2, 5 and 1 frames, 5.5 ms at most. The 4.1 ms
the dynamic TLAS's build read in one fill frame of three after #988 ("The
traversal's fill frame", below) is likely the same: the fill submits a static
build in frame 11985, whose `dynamic_tlas_build` reads 0.7 to 0.8 ms in these
runs, which did not repeat the 4.1 ms.

### A fast build does not lower it on the M4 Pro

| `praxis traverse` | `PREFER_FAST_TRACE`, runs 1 / 2 / 3 | `PREFER_FAST_BUILD`, two runs |
|---|---:|---:|
| Frames past 12 ms of GPU | 31 / 31 / 34 | 53 / 51 |
| GPU frame before a build's submit over its neighbours, median, µs | 1,348 / 1,303 / 1,345 | 1,566 / 1,702 |
| GPU frame median, µs | 6,436.0 / 6,449.8 / 6,482.9 | 6,599.2 / 6,582.6 |
| `shadow_mask_pass` median, µs | 2,269.6 / 2,272.7 / 2,279.6 | 2,318.6 / 2,333.2 |
| `probe_update` median, µs | 3,312.3 / 3,315.5 / 3,327.1 | 3,366.7 / 3,378.6 |

The two fast-build runs came after run 3 in the second turn, either side of
the bench runs, not interleaved with it. On the M4 Pro the flag buys nothing
at a build and costs 1.5 to 2.5% of the frame at the median; the RTX 2070
SUPER is not measured.

Six frames past 12 ms in the fast-build runs and one at `52c5e76a` are beside
no build. In each the timed passes read their usual lengths and the frame
holds time no pass accounts for: a wait of 2.7 to 10.8 ms ahead of culling
phase one or of the depth pre-pass, or a `dynamic_tlas_build` of 2.3 to
4.2 ms with no static build submitted. The five of the first fast-build run
have CPU frames of 6.3 to 9.6 ms. One, in the second, reads 19,758.4 µs, the
only frame of the seven traversals past 16,667 µs: 10.8 ms pass between
culling phase one's end and the depth pre-pass's start, with a CPU frame of
3.6 ms. Runs 1 to 3 hold none. Not placed; M6's exit read 21,527.1 µs once,
unprobed, and no frame beside a build here reaches it.

### `world`'s bench segment (#1060)

| `praxis bench --no-publish world` | Run 1 | Run 2 | Run 3 |
|---|---:|---:|---:|
| GPU frame median, µs | 8,357.0 | 8,464.5 | 8,405.8 |
| GPU frame p99, µs | 11,852.0 | 11,702.5 | 11,806.2 |
| GPU frame maximum, µs | 15,623.9 | 16,500.2 | 15,932.6 |
| Its frame, each the frame before a build's submit | 3309 | 1938 | 3437 |
| Static TLAS builds in the measured frames | 69 | 69 | 69 |
| Frames at or above the p99: the frame before a build's submit / the frame that submits it / neither | 33 / 1 / 0 | 33 / 1 / 0 | 33 / 1 / 0 |
| GPU frame p99 without the frames beside a build, µs | 9,561.3 | 9,904.4 | 9,804.0 |
| GPU frame maximum without them, µs | 9,886.0 | 10,385.2 | 10,432.7 |
| GPU frames over neighbours, p95 | 1.040 | 1.091 | 1.074 |
| Frames over 1.06 of their neighbours / of them beside a build | 110 / 71 | 373 / 82 | 229 / 80 |

The cause explains #1060's p99 and its maximum whole: without the frames
beside a build the segment's p99 reads 9.6 to 9.9 ms against a 12 ms bound
and its maximum 9.9 to 10.4 ms. It explains part of its spread: the builds
put 71 to 82 frames over 1.06 of their neighbours in every run, and the
frames that carry the p95 from 1.040 to 1.091 between runs, 39 to 291 of
them, are beside none. Those are not placed.

### Open

1. Which way the static TLAS's builds get smaller: several static TLASes,
   each rebuilt alone, fewer entries, or a Chunk's static Instances merged
   into one BLAS, the options the research note lists for ADR 0020, none
   measured in the engine. The owner's, with a prototype ticket ahead of it.
2. The frames that hold time no pass accounts for, beside no build: seven,
   in three of the seven traversals, one past 16,667 µs.
3. The bench segment's frames over 1.06 of their neighbours that are beside
   no build, 39 to 291 a run.
4. The RTX 2070 SUPER's figure for a build beside a frame, and for the
   fast-build flag.

## M6 exit (2026-12-05, #1231)

**Verdict.** M6's last changes left every Reference scene's frame where the
Baselines before measured it: in the Baseline round, every GPU frame median
reads within 0.4% of its Baseline before and every gate median within 0.6%,
and `praxis compare` fails only `town`'s five lines, the breach the owner
accepted with the Probes on (criterion 13). One bound is newly breached: the
traversal's GPU frame maximum reads 21,527.1 µs, over the 16,667 µs no frame
may pass, against 15,463.5 µs at M5.5's exit. The top three offenders are `town`'s GPU frame and gate
(#602), that traversal maximum (#1059), and `world`'s GPU frame p99 and
maximum on its bench segment, at 97% and 95% of their bounds (#1060).

Apple M4 Pro, macOS 27.2.1, wgpu 30.0.2 on Metal (wgpu-core vendored), a
release build of `bbe1da38` (source hash `25a5ec61`, not dirty), the Probes
on as they ship. `praxis bench <dir> --no-publish` ran at 2560×1440 with 4x
MSAA, 248 warm-up and 1,800 measured frames per scene (`world` 3,352), under
`caffeinate -dims`, on AC power, with no other praxis process. Four rounds of
every scene ran, at 15:01, 15:24, 16:25 and 19:17 UTC, and `praxis traverse`
at 16:36. Each began once a wait read AC power, a one-minute load under 2.0,
the GPU at 2% or less in four reads a second apart, Bitdefender and Spotlight
under half a core together and no process at 30% of a core; round 3's first
wait gave up after 28 minutes, and a fifth round's never ended in 19. Round 3
stamps all thirteen scenes quiet, at a load of 1.32 and the GPU at 0%, its
GPU frames spreading 1.011 to 1.029 about their neighbours. Rounds 1, 2 and 4
stamp 6, 5 and 4 quiet: a virtual machine outside the praxis sessions ran at
1.04 to 2.48 cores through them, beside Chrome and Bitdefender, and their
spreads reach 1.189, 1.271 and 1.144.

The M4 Pro's Baselines are round 3's, all thirteen scenes from one run.
Against the Baselines before, seven recorded at `c326c456` and six at
`f7c43396`, the counters over frames 8 to 72 are equal on every scene. Over
the measured frames, `world`'s `triangles_drawn` moved from 188,366 to
188,344, with the streaming's timing. The Aliasing counters moved on
`helmet`, `normal-tangent` and `pbr-sweep`, every round alike: their
Baselines before were recorded ahead of #1247, which changed what a Probe
ray's hit on a metal bounces. lavapipe's twelve come whole from `main`'s CI
run on `921db671` (its `bench-publish` artifact, run 47502319896), whose
source hash equals `bbe1da38`'s; none of their counters moved. The RTX 2070
SUPER's are re-recorded by #1232, reported there, not gated.

### Measurements

Round 3, the Baseline now, with the range over the four rounds in brackets,
against the Baselines before:

| Scene | CPU median µs | CPU p99 µs | GPU frame median µs | GPU frame p99 µs | Gate median µs | Shadow-ray time median µs | Culling per-slot median µs | Probe update: GPU frame median updating less frozen, µs | CPU / GPU Baseline before, µs |
|---|---|---|---|---|---|---|---|---|---|
| crowd | 932.7 (932.7 to 990.2) | 1,265.4 (1,265.4 to 1,570.1) | 5,282.7 (5,282.7 to 5,318.0) | 5,392.2 (5,392.2 to 6,829.4) | 1,793.9 (1,789.7 to 1,873.6) | 2,115.1 (2,000.0 to 2,140.8) | 78.0 (77.6 to 78.1) | +1,304.0 (+1,108.3 to +1,319.7) | 887.4 / 5,282.9 |
| far-coplanar | 300.3 (300.3 to 462.5) | 671.0 (671.0 to 728.7) | 4,123.0 (4,123.0 to 4,149.8) | 4,198.7 (4,198.7 to 5,858.9) | 1,210.0 (1,210.0 to 1,211.8) | 1,561.0 (1,561.0 to 1,572.0) | 54.5 (53.5 to 54.5) | +1,299.7 (+1,299.7 to +1,322.2) | 286.7 / 4,118.7 |
| helmet | 271.4 (263.9 to 349.5) | 629.4 (629.4 to 719.5) | 9,390.2 (9,338.5 to 9,390.2) | 9,783.2 (9,752.1 to 10,401.1) | 2,103.7 (2,103.6 to 2,109.6) | 5,869.7 (5,812.5 to 5,869.7) | 92.3 (91.5 to 92.6) | +1,931.3 (+1,885.6 to +1,931.3) | 261.2 / 9,357.9 |
| house | 506.8 (506.8 to 959.4) | 785.3 (785.3 to 1,963.4) | 8,299.7 (8,299.7 to 9,309.8) | 9,497.1 (9,497.1 to 11,652.6) | 2,369.6 (2,369.6 to 2,574.2) | 4,777.3 (4,771.5 to 5,118.7) | 53.6 (52.7 to 55.7) | +1,291.0 (+1,266.8 to +1,764.5) | 488.1 / 8,307.4 |
| minification | 296.2 (296.2 to 330.2) | 592.8 (558.1 to 684.4) | 4,940.8 (4,929.7 to 4,960.5) | 5,053.8 (5,046.6 to 6,248.4) | 1,771.8 (1,771.8 to 1,784.9) | 1,782.4 (1,777.3 to 1,787.0) | 52.7 (52.0 to 52.8) | +1,372.9 (+1,368.2 to +1,393.4) | 300.4 / 4,937.7 |
| normal-tangent | 263.0 (263.0 to 454.9) | 470.5 (470.5 to 688.4) | 5,221.1 (5,220.8 to 5,229.1) | 5,441.8 (5,441.8 to 6,136.1) | 1,224.6 (1,224.6 to 1,227.1) | 2,640.0 (2,639.2 to 2,645.0) | 65.2 (64.2 to 65.2) | +1,151.6 (+1,140.4 to +1,167.6) | 254.9 / 5,210.1 |
| orrery | 489.9 (489.9 to 589.3) | 777.7 (777.7 to 927.2) | 4,165.7 (4,162.6 to 4,201.5) | 4,354.4 (4,354.4 to 5,339.8) | 823.9 (823.9 to 835.4) | 1,970.8 (1,964.9 to 1,986.3) | 52.7 (52.7 to 54.0) | +1,119.0 (+1,112.8 to +1,128.6) | 463.7 / 4,160.9 |
| pbr-sweep | 259.0 (259.0 to 472.6) | 468.0 (468.0 to 678.0) | 5,432.5 (5,432.5 to 5,477.7) | 5,767.9 (5,767.9 to 7,156.7) | 1,196.4 (1,196.4 to 1,210.0) | 2,862.3 (2,850.1 to 2,887.6) | 57.1 (56.9 to 57.1) | +1,166.8 (+1,166.8 to +1,207.0) | 251.8 / 5,425.0 |
| shadows | 289.8 (289.8 to 542.4) | 527.6 (527.6 to 1,335.1) | 6,392.8 (6,392.8 to 6,542.0) | 6,578.3 (6,578.3 to 8,618.4) | 1,901.2 (1,901.2 to 1,917.3) | 3,102.4 (3,102.4 to 3,174.8) | 56.9 (55.7 to 56.9) | +1,400.6 (+1,400.6 to +1,551.5) | 292.6 / 6,403.0 |
| texture-wall | 259.7 (259.7 to 333.8) | 493.1 (493.1 to 663.7) | 3,694.8 (3,683.5 to 3,708.7) | 3,759.9 (3,755.9 to 4,936.3) | 1,024.8 (1,023.6 to 1,027.0) | 1,319.1 (1,308.1 to 1,324.7) | 53.3 (52.6 to 53.3) | +1,154.2 (+1,152.4 to +1,170.2) | 269.4 / 3,687.5 |
| town | 1,747.8 (1,747.8 to 2,183.2) | 2,163.2 (2,163.2 to 3,181.5) | 19,674.2 (19,674.2 to 20,624.8) | 19,934.2 (19,934.2 to 24,402.6) | 7,427.3 (7,427.3 to 7,867.0) | 10,682.4 (10,196.4 to 11,421.2) | 396.4 (396.4 to 408.5) | +1,499.5 (+839.5 to +2,124.8) | 1,652.0 / 19,667.0 |
| uv-grid | 257.0 (257.0 to 415.2) | 462.8 (462.8 to 742.2) | 4,437.3 (4,437.3 to 4,459.5) | 4,519.2 (4,519.2 to 5,547.8) | 1,226.6 (1,226.6 to 1,231.8) | 1,815.2 (1,815.1 to 1,824.0) | 53.1 (52.8 to 53.2) | +1,225.4 (+1,225.4 to +1,246.0) | 246.0 / 4,428.3 |
| world | 1,889.3 (1,889.3 to 2,313.5) | 4,444.6 (4,413.8 to 6,730.6) | 8,354.2 (8,354.2 to 8,988.4) | 11,629.8 (11,453.0 to 13,476.8) | 3,187.4 (3,187.4 to 3,362.0) | 3,668.3 (3,520.2 to 3,964.3) | 395.7 (395.7 to 415.0) | +1,733.4 (+1,572.8 to +1,848.1) | 1,895.6 / 8,344.9 |

`world`'s round 3 in full, its Baseline now, against the Baseline before; the rows other than these are in its record:

**world** on Apple M4 Pro, release, 2560x1440, 3352 measured frames; counters of frames 8..72

| Time, µs | Median | p95 | p99 | Maximum | Baseline median | Baseline p95 | Δ median | Ratio | Budget |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| CPU frame | 1,889.3 | 2,828.0 | 4,444.6 | 9,391.2 | 1,895.6 | 2,861.3 | -6.3 | 0.997 | 6,000.0 |
| Dynamic TLAS, CPU | 819.3 | 925.7 | 1,115.5 | 6,807.3 | 825.9 | 933.5 | -6.6 | 0.992 | 1,100.0 |
| GPU frame | 8,354.2 | 9,212.2 | 11,629.8 | 15,791.8 | 8,344.9 | 9,204.0 | +9.4 | 1.001 | 12,000.0 |
| Gate, rays off | 3,187.4 | 3,568.4 | 4,227.5 | 8,539.3 | 3,176.3 | 3,568.0 | +11.1 | 1.003 | 6,000.0 |
| Shadow-ray time | 3,668.3 | 4,290.0 | 6,276.8 | 10,742.9 | 3,632.3 | 4,317.7 | +36.0 | 1.010 | — |
| Culling, per-slot stages | 395.7 | 442.7 | 474.9 | 514.0 | 391.7 | 441.5 | +4.0 | 1.010 | 1,000.0 |
| `dynamic_tlas_build` | 0.0 | 148.9 | 645.6 | 1,413.0 | 0.0 | 145.2 | +0.0 | — | 1,000.0 |
| `lit_pass` | 2,282.8 | 2,524.0 | 2,983.1 | 5,738.5 | 2,281.8 | 2,526.2 | +1.0 | 1.000 | — |
| `probe_update` | 3,728.0 | 3,987.4 | 4,884.3 | 8,257.6 | 3,731.4 | 3,985.1 | -3.4 | 0.999 | — |
| `shadow_mask_pass` | 3,533.3 | 4,081.7 | 4,651.5 | 6,774.6 | 3,535.2 | 4,086.8 | -1.9 | 0.999 | — |

| Probe update, µs | Median | p95 |
|---|---:|---:|
| GPU frame, updating | 8,354.2 | 9,212.2 |
| GPU frame, frozen | 6,620.8 | 7,571.6 |
| Their medians' difference | +1,733.4 | — |

| Streamed, measured frames | Value |
|---|---:|
| Late Chunks | 0 |
| Late Far proxies | 0 |
| Late mips | 12 |
| Chunks loaded | 42 |
| Fast-travel hold, ms | 72.1 |
| Fast-travel hold, frames | 10 |
| Far-field fill, ms | 1,101.6 |
| Far-field fill, frames | 121 |
| Frames until traced, most | 5 |

The traversal, `praxis traverse` at 16:36 UTC:

**world** traversal, 28960 frames: a side, the diagonal and a Fast travel at 50 m/s

| Traversal | Value |
|---|---:|
| CPU frame p99, µs | 2,955.3 |
| CPU frame maximum, µs | 8,898.7 |
| GPU frame p99, µs | 8,208.0 |
| GPU frame maximum, µs | 21,527.1 |
| Late Chunks | 0 |
| Late Far proxies | 0 |
| Late mips | 0 |
| Peak GPU memory, bytes | 4,529,519,812 |
| Meshes refused | 0 |
| Materials refused | 0 |
| Textures refused | 0 |
| Renderables refused, most in a frame | 0 |
| Lights refused, most in a frame | 0 |
| Chunks not loaded | 0 |
| Fast-travel hold, ms | 17.3 |
| Fast-travel hold, frames | 3 |
| Far-field fill, ms | 405.5 |
| Far-field fill, frames | 40 |
| Probes' fill, ms | 371.1 |
| Probes' fill, frames | 35 |
| Frames drawn with unfilled Probes | 0 |
| Frames until traced, most | 6 |

| GPU memory kind | Peak, bytes | Budget, bytes |
|---|---:|---:|
| geometry_arenas | 83,886,072 | 83,886,080 |
| texture_pool | 3,215,458,304 | 4,294,967,296 |
| resident_tails | 164,288,440 | 268,435,456 |
| render_targets | 270,335,860 | 536,870,912 |
| acceleration_structures | 188,666,342 | 268,435,456 |
| staging | 268,435,452 | 268,435,456 |
| scene_and_pass_buffers | 230,891,564 | 234,881,024 |
| probes | 110,095,912 | 134,217,728 |

### Against the Budgets

- **`town`**: GPU frame median 19,674.2 µs (164% of 12 ms), p99 19,934.2 µs
  (166%) and maximum 20,033.8 µs (120% of 16,667 µs); gate median 7,427.3 µs
  (124% of 6 ms) and p99 7,868.8 µs (131%). Each reads at or under its
  figure with the Probes on in criterion 13's table on the milestone, the
  breach the owner accepted with the Probes. Rounds 1, 2 and 4, with the
  virtual machine running, read the GPU frame median up to 20,624.8 µs, its
  p99 up to 24,402.6 µs and its maximum up to 27,204.2 µs. #602.
- **`world`, the bench segment**: CPU p99 4,444.6 µs (74% of 6 ms) and
  maximum 9,391.2 µs (56% of 16,667 µs); GPU p99 11,629.8 µs (97% of 12 ms)
  and maximum 15,791.8 µs (95%); gate p99 4,227.5 µs (70%); dynamic TLAS,
  CPU, median 819.3 µs (74% of 1.1 ms). In rounds 1 and 2 the GPU p99 read
  13,476.8 and 12,050.2 µs and the maximum 18,047.1 and 50,220.0 µs, over
  their bounds, and round 1's CPU p99 6,730.6 µs and maximum 43,315.7 µs.
  Frames until traced read 5 or 6, within N = 10. #1060.
- **The traversal**: CPU frame p99 2,955.3 µs and maximum 8,898.7 µs (53% of
  16,667 µs); GPU frame p99 8,208.0 µs and maximum 21,527.1 µs (129%); 0 Late
  Chunks, 0 Late Far proxies, 0 late mips, nothing refused and no Chunk not
  loaded. It is one run, not probed, begun at a load of 1.12 with the GPU at
  0%. #1059.
- **GPU memory, 8 GB**: the traversal peaks at 4,529,519,812 B (57%), each
  kind within its Budget. `staging` holds 268,435,452 of its 268,435,456 B,
  `geometry_arenas` peaks 8 bytes under its Budget and
  `scene_and_pass_buffers` reads 98% of its own, as at M5.5's exit; `probes`
  reads 110,095,912 of 134,217,728 B (82%).
- **Culling**: both phases' per-slot stages read 395.7 µs at the median on
  `world` and 396.4 µs on `town`, under 1 ms.
- **`crowd`'s dynamic TLAS**, the line criterion 13 names for a cause outside
  the Probes: its CPU median reads 369.5 µs (34% of 1.1 ms) since 6bf4516e (2026-12-05,
  #1261).

### Top three offenders

Ranked by their share of the bound each breaches or nears. The GPU memory
kinds are left out, as at M5.5's exit: `geometry_arenas`, `staging` and
`scene_and_pass_buffers` take their capacities from their Budgets.

1. **`town`'s GPU frame, 19.7 ms, and gate, 7.4 ms** (164% and 124%): shadow
   rays, 10.68 ms of the frame, and the Probe update, 1.50 ms. #602
2. **The traversal's GPU frame maximum, 21.5 ms** (129% of 16,667 µs), not
   placed: the traversal records no per-frame data, and the run was not
   probed. M5.5's exit read 15.5 ms. #1059
3. **`world`'s GPU frame p99, 11.6 ms, and maximum, 15.8 ms, on the bench
   segment** (97% of 12 ms and 95% of 16,667 µs), each over its bound in the
   two rounds the virtual machine ran through first. #1060

### Also seen

- Round 3's CPU frame medians read 3.6% under to 5.8% over their Baselines
  before, while every GPU frame median holds within 0.4%. `praxis compare`
  warns on the CPU frame of `town` (+5.8%), `orrery` (+5.6%) and `crowd`
  (+5.1%), on `crowd`'s `depth_prepass` (+9.4%) and on
  `culling_phase_two_triangles` on five scenes, 3.2 to 3.3 µs against 3.0
  to 3.1 µs. Not placed.
- The Probe update adds 1,119.0 µs (`orrery`) to 1,931.3 µs (`helmet`) to
  the GPU frame median in round 3, `town` 1,499.5 µs.
- `world`'s Fast travel holds 72.1 ms over 10 frames and the Far field fills
  in 1,101.6 ms over 121 frames, the spans the owner accepted with #1255;
  over the four rounds the hold reads 72.1 to 84.4 ms and the fill 1,101.6 to
  1,277.9 ms, the frames alike.
- The traversal's Probes fill in 371.1 ms over 35 frames, and no frame is
  drawn with unfilled Probes.

## `world`'s slowest CPU frames: Chunk streaming piled into one frame (2026-12-04, #1243)

`world`'s slowest CPU frames on the M4 Pro were Chunk streaming frames, each
doing what the streaming caps let into one frame. A Fast travel's arrival made
three loads beside the placement of three Chunks, near 90,000 Instances; in
flight, a row of Chunks crossing the Load radius started and stopped drawing in
one frame, which no cap counted, and more than half of those writes put
Instances with no Mesh into slots that already held one. Each Instance written
costs the main thread in prepare, in the static TLAS's entry changes, in the
upload and in its Bounce colour. With those writes skipped, the Chunks that
start or stop drawing counted towards the cap placements count towards, now
`INSTANCES_STREAMED_PER_FRAME`, 32,768, and `LOADS_PER_FRAME` at 2, the CPU
frame maximum reads 6,463.9 to 8,239.0 µs against `main`'s 9,566.1 and
10,038.0. The Fast travel's hold grows from 4 frames to 10, as its arrival's
Chunks now draw one a frame.

Static Instances written over the bench run, from a per-frame probe that
writes every frame's stages and counters (`x4` flies the bench path at four
times its speed; the 10,000 Moving Instances a frame left out). The counts do
not depend on the machine's load, and these runs were not quiet:

| Run | Written, total | Most in a frame | Frames over 40,000 | Fast travel's hold, frames | Far field fill, frames | Late Chunks |
|---|---:|---:|---:|---:|---:|---:|
| `main`, x1 | 2,267,536 | 91,333 | 14 | 4 | 102 | 0 |
| Branch, x1 | 1,346,637 | 44,684 | 1 | 10 | 121 | 0 |
| `main`, x4 | 7,661,609 | 215,515 | 48 | 3 | 102 | 0 |
| Branch, x4 | 4,083,532 | 150,994 | 1 | 14 | 123 | 0 |

The frame left over 40,000 is the Fast travel's own: the Chunks it unloads
were drawn, so their slots are emptied at once. One load a frame fills the Far
field in 222 frames, two in 121: at 1 the slowest frame read 6,400.3 µs and at
2 6,805.4 and 7,069.0 µs, over three quiet runs of the probe.

Apple M4 Pro, Metal, release builds, 2026-12-04. `praxis bench <dir>
--no-publish --skip-aliasing world` at 2560×1440, 3,352 measured frames, each
run begun behind the quiet gate (one-minute load under 2, GPU load at most 10%,
the indexer and virus scanner under half a core) and stamped quiet, in the
order the table gives, 2 minutes apart:

| `world`, M4 Pro | CPU frame median, µs | p99 | Maximum | Frames over twice the median | `stream_chunks` maximum | `static_tlas_update` maximum | `prepare_frame` maximum | Fast travel's hold | Far field fill, frames | Late Chunks |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| Branch, the Baseline's run | 1,894.8 | 4,635.7 | 7,632.2 | 94 | 4,209.6 | 964.4 | 1,511.2 | 10 frames, 75.5 ms | 121 | 0 |
| `main`, round 1 | 1,863.8 | 4,313.0 | 9,566.1 | 84 | 3,441.7 | 1,718.2 | 2,049.3 | 4 frames, 34.6 ms | 102 | 0 |
| Branch, round 1 | 1,864.5 | 4,128.2 | 8,239.0 | 78 | 3,040.4 | 724.4 | 1,677.7 | 10 frames, 71.2 ms | 121 | 0 |
| Branch, round 2 | 1,869.4 | 4,454.8 | 6,463.9 | 85 | 3,112.0 | 942.7 | 1,233.3 | 10 frames, 74.6 ms | 121 | 0 |
| `main`, round 2 | 1,841.4 | 4,241.4 | 10,038.0 | 88 | 3,714.6 | 1,856.8 | 1,912.5 | 4 frames, 35.5 ms | 102 | 0 |

The caps bound the slowest frames, not the many over twice the median, and
`stream_chunks`' maximum is now a Far field fill's Far proxy loads.

## Cascades past the Load radius on `world` (2026-11-30, #1119)

A fifth Cascade, at 64 or 192 m, or both as a fifth and a sixth, moves
`world`'s Golden frames by an 8-bit RMSE of 0.35 to 0.73, and the eye finds it
only as a faint bounce tint on the far settlements' walls. Each takes
25,231,492 bytes, so a fifth passes the `probes` kind's 134,217,728-byte Budget
by 55,972 bytes, before the Light grid (#1122) takes any. On the M4 Pro a fifth
adds 0.24 to 0.40 ms to `world`'s GPU frame median and, at 64 m, 1.80 ms to
`town`'s, whose orbit, 260 m up, is past the four Cascades' 144 m reach along
Y, so those frames take no Probe lookup today. These GPU figures are the M4 Pro's
alone; none of them rejects a Cascade until the RTX 2070 SUPER's are in (ADR
0013). Ruled 2026-11-30: four Cascades ship and none past them, on the Budget
and the images (ADR 0020).

The Load radius is 256 m and the four Cascades (1, 3, 8, 24 m) reach 336 m
along X and Z. Past them each candidate is 32 × 16 × 32 Probes, 14 spacings of
reach along X and Z and 6 along Y: 64 m (896 m, 384 m), 64 and 192 m (2,688 m,
1,152 m), and 192 m alone. The 262,144 rays a frame do not change: an outer
Cascade takes one of 24 updates from the finest Cascade, or one of 48 each where
there are two, so the 24 m Cascade keeps its rate. Each variant is `ff9144c1`
with the spacings array and that schedule changed.

Apple M4 Pro, macOS 27.2.1, wgpu 30.0.2 on Metal, on AC power with no other
praxis process. `praxis bench <dir> --no-publish --skip-aliasing --probes world
town` at 2560×1440 with 4x MSAA (`world` 3,352 measured frames, a flight over
two settlements at the 2 km View distance; `town` 1,800), under `caffeinate
-dims`, each run begun at a one-minute load of at most 3.0 and a GPU load of at
most 20%. Four rounds ran, in an order that changed each round, across two quiet
turns; `town` ran for the first three ladders. Round 1 is left out by a rule set
before rounds 3 and 4 ran, its fifth Cascade's `town` reading 25,430 µs against
21,932 and 21,978. No run stamped quiet: their loads read 2.2 to 3.0, and of the
21 scene runs the tables read, six name a busy program in their provenance,
three of them a virtual machine at 113 to 941% of a core. Two more read slow on
`town`, round 3's sixth (+2.2 ms over its other rounds) and round 4's fifth
(+1.4), while the four-Cascade runs agree within 0.11 ms; a median of three sets
them aside. Medians of rounds 2 to 4, their ranges in brackets:

| `world`, Probes on, M4 Pro | Four | + 64 m | + 64 and 192 m | + 192 m |
|---|---:|---:|---:|---:|
| GPU frame median, µs | 8,485 [8,433 to 8,591] | 8,886 [8,609 to 8,967] (+402) | 8,806 [8,698 to 9,878] (+321) | 8,726 [8,686 to 9,297] (+242) |
| GPU frame p99, µs | 11,430 [11,120 to 11,594] | 11,553 [10,849 to 12,041] | 11,961 [11,774 to 13,452] | 11,763 [10,869 to 11,803] |
| GPU frame maximum, µs | 16,891 [16,198 to 24,041] | 17,483 [15,993 to 17,692] | 17,210 [16,062 to 20,425] | 16,356 [16,214 to 63,168] |
| Gate, rays off, µs | 3,027 | 3,247 (+220) | 3,364 (+338) | 3,322 (+296) |
| `lit_pass`, µs | 2,174 | 2,425 (+250) | 2,495 (+320) | 2,422 (+247) |
| `probe_update`, µs | 3,639 | 3,913 (+274) | 3,957 (+318) | 3,884 (+245) |
| `probes`, bytes | 109,042,208 | 134,273,700 | 159,505,192 | 134,273,700 |
| 90% of a turned sun, s | 24 m: 4.1 | 24 m: 4.4; 64 m: 7.3 | 24 m: 4.3; 64 m: 15.0; 192 m: 20.2 | 24 m: 4.6; 192 m: 10.9 |

| `town`, Probes on, M4 Pro | Four | + 64 m | + 64 and 192 m |
|---|---:|---:|---:|
| GPU frame median, µs | 20,180 [20,176 to 20,281] | 21,978 [21,932 to 23,394] (+1,799) | 22,191 [22,159 to 24,330] (+2,011) |
| GPU frame p99, µs | 21,597 | 23,344 | 23,259 |
| GPU frame maximum, µs | 23,387 | 24,316 | 25,893 |
| Gate, rays off, µs | 7,336 | 9,012 (+1,676) | 9,200 (+1,863) |
| `lit_pass`, µs | 4,286 | 6,048 (+1,762) | 6,232 (+1,947) |
| `probe_update`, µs | 5,704 | 7,456 (+1,751) | 7,637 (+1,933) |

The rays a frame do not change, yet `probe_update` grows nearly as much as
`lit_pass` on both scenes, which reads as their timestamps overlapping; the
update was not timed alone, so its own growth is not separate here.

Lag is how long a Cascade's irradiance takes to close 90% of its way to its
last reading after `world`'s sun turns from (0.5, −1, −0.3) to (0.2, −0.7,
−1.0) over one frame, with the camera still at frame 599, 60 frames a second,
and the sum of absolute differences over its texels, sampled, read back every 4
frames. The inner three read 0.9 to 1.0, 3.2 to 3.3 and 5.9 s in every variant.
About 7% of the 1 and 3 m Cascades' change is still left at the run's middle,
probably the flocks, which fly, and a floor under the reading.

At 2560×1440, each variant against four Cascades, the RMSE over 8-bit channels
and the pixels with a channel past one step by `praxis difference`:

| Golden frame of `world` | + 64 m: RMSE, pixels past one step | + 64 and 192 m | + 192 m |
|---|---:|---:|---:|
| 59 | 0.46, 183,105 | 0.54, 234,718 | 0.57, 247,743 |
| 300 | 0.35, 108,602 | 0.50, 207,155 | 0.53, 204,046 |
| 599 | 0.36, 112,778 | 0.53, 192,068 | 0.55, 187,635 |
| 1500 | 0.62, 170,806 | 0.62, 234,522 | 0.73, 266,668 |

No pixel's channel moves by more than 14 of 255. The far walls gain a tint from
the green ground and the sunlit walls around them; no ring shows at 288 to
336 m, where the fourth Cascade gives way to the ambient, and no far street
darkens, the spacings being too coarse for a street. A 96 m fifth Cascade reads
0.33 to 0.70 and is not timed.

A flatter outer Cascade is the cheaper form to price if one is wanted: 8 layers
of Probes along Y would halve its bytes and, at 64 m, leave 128 m of reach
along Y, short of `town`'s orbit. It needs Probe counts per Cascade and is not
built.

## M5.5 exit (2026-11-25, #1010)

**Verdict.** M5.5's fixes left the Reference scenes' frames where M5's exit
left them: in the Baseline round, every scene's GPU frame median reads within
0.6% of its Baseline before, every gate median within 1.1% and every CPU
median lower, and no Budget is newly breached. No frame of the traversal
passes 16,667 µs: its GPU frame maximum reads 15.5 ms, against 32.5 ms at M5's
exit. The top three offenders are `town`'s GPU frame and gate, over their
Budgets as at M5's exit (#602), the traversal's GPU frame maximum (#1059), and
`world`'s GPU frame p99 and maximum, whose frames' spread also keeps its runs
from stamping quiet (#1060).

Apple M4 Pro, macOS 27.2.1, wgpu 30.0.2 on Metal (wgpu-core vendored), a
release build of `b99afda5` (source hash `bbc81ee5`, not dirty). `praxis
bench <dir> --no-publish` ran at 2560×1440 with 4x MSAA, 248 warm-up and
1,800 measured frames per scene (`world` 3,352), under `caffeinate -dims`, on
AC power, with no other praxis process. Nine rounds of every scene ran, at
11:47, 16:08, 16:16, 16:58, 17:07, 17:36, 17:59, 18:29 and 18:35 UTC, and
`praxis traverse` at 16:28. Rounds 1 to 6 and the traversal each began once
preflight had read no warning three times in a row, 20 s apart (six times
from round 4); round 7 began at once, with preflight reading the GPU at 13%;
rounds 8 and 9 began once preflight read no warning and a GPU load of at most
1% and 2% twice in a row. The rounds' provenance reads one-minute loads of
0.97 to 1.70 and GPU loads of 0 to 14% at their start. Of the 108 runs, 59
stamp quiet. Of the rest, 7 list a process busy at their start or end, round
7's twelve read a GPU load of 14% at its start, over the 10% bound, and the
other 30 fail only on their GPU frames' spread about their neighbours, up to
1.202.
In rounds 4, 8 and 9, every scene but `world` spreads 1.006 to 1.024, and
`world` 1.027, 1.084 and 1.085.

The M4 Pro's Baselines are round 8's, all twelve scenes from one run. No round
stamps all twelve quiet; round 8 stamps eleven, `world` not quiet on its
spread alone, and of the two rounds that stamp eleven it reads the lower load,
1.12 against 1.46. The owner accepted round 8 as the Baselines on 2026-11-25,
`world` not stamped quiet (#1010). Against the Baselines before, recorded at
`0b651e8e`, the counters over frames 8 to 72 are equal on every scene. Over the
measured frames, `world`'s moved: `instances_drawn` 11,015 to 11,009,
`triangles_drawn`
187,358 to 187,206, `bytes_read` 160,874,780 to 160,939,893, `late_mips` 12 to
8 and `frames_until_traced` 7 to 6. Those follow the streaming's timing
(#989): round 5 read 11,010 and 187,112, and `frames_until_traced` reads 6 or
7 round to round. The Aliasing counters moved on `town`, `aliasing_rmse`
5,258 to 5,260 and `aliasing_p99` 18,006 to 18,068, and on `world`,
`aliasing_rmse` 4,249 to 4,246, every round alike. lavapipe's eleven come
whole from `main`'s CI run on `b99afda5` (its `bench-publish` artifact, run
45586254870); none of their counters moved. The RTX 2070 SUPER's were
re-recorded at `0f14a922` by #1050 and are reported, not gated.

### Measurements

Round 8, the Baseline now, with the range over the nine rounds in brackets,
against the Baselines before:

| Scene | CPU median µs | CPU p99 µs | GPU frame median µs | GPU frame p99 µs | Gate median µs | Shadow-ray time median µs | Culling per-slot median µs | CPU / GPU Baseline before, µs |
|---|---|---|---|---|---|---|---|---|
| crowd | 698.0 (689.0 to 831.0) | 802.5 (802.5 to 1,576.7) | 3,433.3 (3,430.1 to 3,464.4) | 3,755.3 (3,755.3 to 4,261.9) | 830.1 (828.1 to 843.8) | 2,204.6 (2,199.1 to 2,237.0) | 78.6 (77.8 to 79.1) | 725.8 / 3,429.3 |
| far-coplanar | 220.2 (219.5 to 327.2) | 299.0 (293.0 to 835.4) | 2,651.9 (2,651.8 to 2,672.0) | 2,684.5 (2,681.8 to 3,677.9) | 726.7 (720.5 to 740.1) | 1,600.7 (1,600.0 to 1,610.6) | 54.5 (53.6 to 54.8) | 230.9 / 2,650.3 |
| helmet | 200.4 (192.9 to 214.8) | 322.2 (322.2 to 594.7) | 6,911.4 (6,886.9 to 6,926.7) | 7,464.7 (6,959.5 to 8,214.9) | 1,210.4 (1,207.0 to 1,214.0) | 5,373.7 (5,354.0 to 5,388.3) | 91.4 (90.6 to 91.6) | 214.7 / 6,951.7 |
| minification | 211.6 (208.0 to 314.6) | 309.6 (309.6 to 739.2) | 3,036.0 (3,029.6 to 3,047.5) | 3,075.6 (3,061.1 to 3,827.8) | 846.0 (842.3 to 848.4) | 1,865.2 (1,863.0 to 1,877.2) | 52.4 (51.4 to 53.0) | 223.4 / 3,032.5 |
| normal-tangent | 206.3 (198.7 to 326.5) | 275.0 (275.0 to 571.0) | 3,793.6 (3,783.0 to 3,800.8) | 4,243.2 (3,810.7 to 4,376.2) | 825.7 (821.7 to 829.0) | 2,641.2 (2,638.0 to 2,650.1) | 64.3 (63.6 to 64.4) | 218.0 / 3,777.3 |
| orrery | 394.0 (380.5 to 413.9) | 481.8 (475.0 to 848.9) | 3,006.2 (3,003.1 to 3,047.0) | 3,193.0 (3,161.5 to 3,582.8) | 644.8 (644.8 to 659.1) | 2,036.4 (2,024.3 to 2,055.8) | 53.5 (52.7 to 53.5) | 405.2 / 3,000.6 |
| pbr-sweep | 207.0 (198.8 to 233.2) | 277.1 (277.1 to 603.7) | 4,006.0 (4,001.4 to 4,022.1) | 4,152.2 (4,127.9 to 4,894.5) | 785.0 (778.6 to 793.7) | 2,890.5 (2,883.0 to 2,897.6) | 56.8 (55.9 to 57.0) | 216.2 / 4,013.7 |
| shadows | 216.8 (213.7 to 360.9) | 340.4 (340.4 to 661.8) | 4,234.5 (4,228.8 to 4,248.0) | 4,787.5 (4,264.2 to 5,198.6) | 853.8 (853.8 to 859.5) | 3,056.2 (3,052.0 to 3,066.4) | 57.6 (56.1 to 57.6) | 231.3 / 4,214.7 |
| texture-wall | 207.0 (202.1 to 229.2) | 296.7 (254.7 to 535.9) | 2,327.0 (2,320.4 to 2,332.0) | 2,357.3 (2,343.2 to 3,281.4) | 624.4 (619.4 to 627.1) | 1,376.2 (1,369.9 to 1,380.0) | 53.2 (52.6 to 53.3) | 210.0 / 2,320.5 |
| town | 1,427.8 (1,417.8 to 1,663.2) | 1,750.7 (1,750.7 to 3,690.0) | 18,851.4 (18,841.5 to 19,035.4) | 19,552.4 (19,129.2 to 20,129.6) | 6,732.5 (6,732.5 to 6,824.0) | 11,645.2 (11,620.0 to 11,718.9) | 395.8 (393.0 to 400.0) | 1,516.1 / 18,852.0 |
| uv-grid | 204.8 (202.8 to 281.0) | 307.6 (280.6 to 649.8) | 2,969.3 (2,966.0 to 2,987.7) | 3,002.5 (2,995.0 to 3,617.8) | 766.5 (764.8 to 775.1) | 1,881.9 (1,878.3 to 1,884.6) | 53.6 (52.4 to 54.6) | 212.5 / 2,970.0 |
| world | 1,580.3 (1,580.0 to 1,773.3) | 3,446.9 (3,428.8 to 5,446.8) | 6,080.5 (6,054.0 to 6,245.4) | 9,317.9 (9,177.6 to 9,669.9) | 1,571.0 (1,566.1 to 1,591.4) | 3,678.5 (3,664.4 to 3,777.2) | 398.4 (395.6 to 406.6) | 1,623.2 / 6,059.0 |

`world`'s round 8 in full, its Baseline now, against the Baseline before:

**world** on Apple M4 Pro, release, 2560x1440, 3352 measured frames; counters of frames 8..72

| Time, µs | Median | p95 | p99 | Maximum | Baseline median | Baseline p95 | Δ median | Ratio | Budget |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| CPU frame | 1,580.3 | 2,323.9 | 3,446.9 | 8,472.4 | 1,623.2 | 2,717.3 | -42.9 | 0.974 | 6,000.0 |
| Dynamic TLAS, CPU | 672.7 | 802.2 | 898.2 | 1,458.0 | 673.9 | 812.9 | -1.3 | 0.998 | 1,100.0 |
| GPU frame | 6,080.5 | 6,912.0 | 9,317.9 | 13,886.8 | 6,059.0 | 6,896.3 | +21.6 | 1.004 | 12,000.0 |
| Gate, rays off | 1,571.0 | 1,805.0 | 3,146.0 | 7,040.2 | 1,571.0 | 1,794.6 | +0.1 | 1.000 | 6,000.0 |
| Shadow-ray time | 3,678.5 | 4,630.5 | 6,753.7 | 11,207.0 | 3,719.7 | 4,646.7 | -41.2 | 0.989 | — |
| Culling, per-slot stages | 398.4 | 442.7 | 474.5 | 1,015.7 | 396.2 | 443.0 | +2.3 | 1.006 | 1,000.0 |
| `dynamic_tlas_build` | 65.2 | 544.7 | 1,208.6 | 3,413.6 | 75.0 | 543.1 | -9.8 | 0.869 | 1,000.0 |
| `lit_pass` | 661.3 | 754.2 | 1,341.4 | 4,839.4 | 655.5 | 754.9 | +5.9 | 1.009 | — |
| `shadow_mask_pass` | 3,886.6 | 4,500.5 | 5,461.8 | 8,592.3 | 3,881.8 | 4,488.8 | +4.8 | 1.001 | — |

| Streamed, measured frames | Value |
|---|---:|
| Late Chunks | 0 |
| Late Far proxies | 0 |
| Late mips | 8 |
| Chunks loaded | 42 |
| Fast-travel hold, ms | 27.5 |
| Fast-travel hold, frames | 4 |
| Far-field fill, ms | 599.3 |
| Far-field fill, frames | 79 |
| Frames until traced, most | 6 |

The traversal, `praxis traverse` at 16:28:

| Traversal | Value |
|---|---:|
| CPU frame p99, µs | 2,716.6 |
| CPU frame maximum, µs | 10,482.2 |
| GPU frame p99, µs | 5,804.9 |
| GPU frame maximum, µs | 15,463.5 |
| Late Chunks | 0 |
| Late Far proxies | 0 |
| Late mips | 4 |
| Peak GPU memory, bytes | 4,419,161,812 |
| Meshes refused | 0 |
| Materials refused | 0 |
| Textures refused | 0 |
| Renderables refused, most in a frame | 0 |
| Lights refused, most in a frame | 0 |
| Chunks not loaded | 0 |
| Fast-travel hold, ms | 18.0 |
| Fast-travel hold, frames | 4 |
| Far-field fill, ms | 301.5 |
| Far-field fill, frames | 26 |

| GPU memory kind | Peak, bytes | Budget, bytes |
|---|---:|---:|
| geometry_arenas | 83,886,072 | 83,886,080 |
| texture_pool | 3,215,458,304 | 4,294,967,296 |
| resident_tails | 164,288,440 | 268,435,456 |
| render_targets | 270,335,860 | 536,870,912 |
| acceleration_structures | 188,666,342 | 268,435,456 |
| staging | 268,435,452 | 268,435,456 |
| scene_and_pass_buffers | 230,629,476 | 234,881,024 |

### Against the Budgets

- **`town`**: GPU frame median 18,851.4 µs (157% of 12 ms), p99 19,552.4 µs
  (163%) and maximum 19,845.0 µs (119% of 16,667 µs); gate median 6,732.5 µs
  (112% of 6 ms) and p99 7,250.0 µs (121%). Each line was over its Budget at
  M5's exit too, and its median within 0.6 µs of this one. #602.
- **`world`, the bench segment**: CPU p99 3,446.9 µs (57% of 6 ms) and maximum
  8,472.4 µs (51% of 16,667 µs); GPU p99 9,317.9 µs (78% of 12 ms) and maximum
  13,886.8 µs (83%); gate p99 3,146.0 µs (52%). The CPU p99 reads 3.43 to
  3.99 ms in rounds 7 to 9 and 4.55 to 5.45 ms in rounds 1 to 6, against 5.51
  ms in its Baseline before (#989), with `stream_chunks`' p99 at 946 to 1,441
  µs against 1,609 to 2,219 µs; what moved it between the two sets of rounds is
  not placed, and the Baseline takes round 8's 3,446.9 µs, the second lowest of
  the nine. The Fast travel's hold took
  23.7 to 38.6 ms over 3 to 6 frames in the nine rounds, within 50 ms, and its
  fill 599.3 to 609.3 ms over 79 frames, within 80 frames and 650 ms. Frames
  until traced read 6 or 7, within N = 10.
- **The traversal**: CPU frame p99 2,716.6 µs and maximum 10,482.2 µs (63% of
  16,667 µs); GPU frame p99 5,804.9 µs and maximum 15,463.5 µs (93%); 0 Late
  Chunks, 0 Late Far proxies, 4 late mips, nothing refused and no Chunk not
  loaded. M5's exit read a 32,468.7 µs GPU maximum here, not placed either;
  each figure is one unprobed run. #1059.
- **GPU memory, 8 GB**: the traversal peaks at 4,419,161,812 B (55%), each kind
  within its Budget. `staging` holds 268,435,452 of its 268,435,456 B since
  #989's kept slots, `geometry_arenas` peaks 8 bytes under its Budget as at
  M5's exit, and `scene_and_pass_buffers` reads 98% of its own.
- **Culling**: both phases' per-slot stages read 398.4 µs at the median on
  `world`, for 307,263 Instance slots in use, and 395.8 µs on `town`, for
  255,343, under 1 ms.

### Top three offenders

Ranked by their share of the bound each breaches or nears. The GPU memory
kinds are left out: `geometry_arenas`, `staging` and `scene_and_pass_buffers`
take their capacities from their Budgets, so their peaks sit at 98 to 100% of
them by design.

1. **`town`'s GPU frame, 18.9 ms, and gate, 6.7 ms** (157% and 112%): shadow
   rays, 11.65 ms of the frame. #602
2. **The traversal's GPU frame maximum, 15.5 ms** (93% of 16,667 µs), not
   placed: the traversal records no per-frame data, and the run was not
   probed. #1059
3. **`world`'s GPU frame p99, 9.3 ms, and maximum, 13.9 ms, on the bench
   segment** (78% of 12 ms and 83% of 16,667 µs), in frames that spread 1.084
   about their neighbours, so `world`'s runs stamp not quiet in rounds where
   every other scene stamps quiet. #1060

### Also seen

- `culling_phase_two_slots` reads 24.0 to 25.7 µs at the median on the ten
  scenes other than `town` and `world`, against 22.2 to 23.5 µs in their
  Baselines before (+6 to 10%), every round alike, which `praxis compare`
  warns on, as it does on three triangle stages under 1 µs:
  `culling_phase_one_triangles` on `minification` (+9.3%) and
  `culling_phase_two_triangles` on `normal-tangent` and `pbr-sweep` (+5.6% and
  +7.0%). `town`'s and `world`'s `culling_phase_two_slots` read within 0.3 µs
  of theirs. Three changes
  since `0b651e8e` touch culling, #1017, #1045 and #1048, and which one moved
  it is not placed.
- `town`'s round 4 run stamps quiet yet reads a CPU frame maximum of 17,850.8
  µs, over 16,667 µs, with a p99 of 3,690.0 µs; no other round's `town` reads
  more than 12.4 ms or a p99 over 2.0 ms. The quiet stamp looks for a busy
  process at a scene's start and end only.
- `world`'s `dynamic_tlas_build` p99 reads 1,208.6 µs against 1,000; its Budget
  bounds the median alone, 65.2 µs.
- The RTX 2070 SUPER's Baselines, at `0f14a922` (#1050): `world`'s CPU frame
  p99 reads 7,243.9 µs on Vulkan and 9,084.8 µs on DX12, and `town`'s and
  `world`'s dynamic TLAS CPU medians 1,343.2 to 1,696.2 µs, over the 6 ms and
  1.1 ms Budgets, which gate the M4 Pro only. Vulkan `town`'s
  `shadow_mask_pass` reads 3,703.1 µs against 3,341.3 µs in its Baseline before
  (+10.8%) in all three rounds, where DX12's reads 2,783.3 against 2,795.5 µs
  at the same driver; not placed. #1050's `praxis compare` failed on Vulkan
  `town`'s and `orrery`'s CPU medians, +11.3% and +17.6%, which drift between
  rounds on that machine. `scripts/verify.sh` is red on that machine
  on one unit test (#1049). No ratio between the adapters is quoted: their
  Baselines come from different engine sources.

## `world`'s CPU p99: a fill frame's Texture writes created and zeroed their staging (2026-11-23, #989)

**Summary.** After the Fast travel, the Far field's fill loads 222 Far
proxies in 79 frames, three a frame, and writes 933.6 MiB of their Textures
into the load staging, up to 25,729 KiB in one frame. That is where a fill
frame's `stream_chunks` goes: 1.93 to 2.15 ms of its 2.63 to 2.93 ms, on
average over the fill, are those writes, and 1.07 to 1.29 ms of that is not
the copy but taking the staging to copy into. Each write past 1 MiB got a
`StagingBelt` buffer of its own, which wgpu-core creates mapped and
zero-fills on the main thread before the copy
[ref:wgpu-core-30-map-zero-fill]. The load staging now keeps three mapped
slots of a frame's load bytes for `world`, and a frame's writes go into its
slot: taking the staging reads 1.8 to 1.9 µs a fill frame, no write of the
measured frames went through the belt, and `world`'s CPU p99 reads 3,538.6
to 3,753.0 µs over three interleaved quiet rounds against `main`'s 5,062.5
to 5,524.6.
The fill still takes 79 frames and 596.4 to 598.8 ms, within 80 and 650.
The slots are 79,920,528 bytes of staging, which brings `world`'s counted
staging to 268,435,452 of its Budget's 268,435,456 bytes.

Apple M4 Pro, Metal, release builds, 2560×1440, on AC power under
`caffeinate -dims`, in one quiet turn after three quiet preflight reads in a
row: `world`'s bench of `c6a373e3` (`main`; `b24abd40`, the change's base,
differs from it in no file under `src`) and of the change, three rounds
after a warm-up, the order alternating, then three runs of each with the
probe, interleaved. The probe adds a row per bench frame and times the steps
of `stream_chunks` on the main thread. The bench stamps every round after
the warm-up not quiet: the GPU load reads 96 to 98% straight after the run
before, and the one-minute load 2.05 to 2.74 from the runs themselves; no
round lists a busy process.

### What a fill frame's `stream_chunks` spends its time on

| A fill frame's `stream_chunks`, mean over the fill's frames, µs | `main` | The change |
|---|---:|---:|
| `stream_chunks` | 2,633.5 to 2,933.6 | 1,462.2 to 1,605.8 |
| Far proxies' loads into the pools | 2,434.6 to 2,736.7 | 1,284.7 to 1,432.5 |
| – Texture writes into the load staging | 1,928.6 to 2,150.1 | 859.9 to 979.2 |
| – – taking the staging to write into | 1,070.9 to 1,287.0 | 1.8 to 1.9 |
| – – copying the mips into it | 830.2 to 990.5 | 842.9 to 960.2 |
| – – recording the copies | 5.6 to 5.9 | 5.1 to 6.0 |
| – the Material's entry and Texture placement | 309.0 to 387.3 | 339.4 to 355.1 |
| – the Mesh into its Arenas, and its BLAS's build | 180.2 to 196.9 | 85.1 to 107.0 |
| – taking the decoded Mesh | 0.6 to 0.7 | 0.5 to 0.7 |
| Far proxies' sizing, waits and receives | 15.1 to 15.4 | 14.6 to 15.8 |
| Far proxies' streamer, the rest | 28.8 to 30.0 | 28.6 to 29.6 |
| Chunks' streamer | 27.4 to 38.6 | 23.9 to 37.3 |
| Mips applied | 24.0 to 27.4 | 5.4 to 6.5 |
| Mip plan and requests | 86.4 to 89.0 | 87.7 to 89.7 |
| Kept Chunks and Far proxies | 2.0 to 2.4 | 2.2 to 2.3 |

Of the fill's 79 frames, 68 make three loads, 9 make two and 2 none; 26
write more than 20,000 KiB and 17 less than 1 MiB. Over the fill, taking the
staging cost `main` 90.6 to 108.9 µs a MiB written and the copy 70.3 to 83.8
µs a MiB; with the change the copy reads 71.3 to 81.2 µs a MiB. In the 26
frames past 20,000 KiB, `stream_chunks` reads 4.9 to 5.6 ms on `main` and
2.8 to 2.9 ms with the change, on average. The Far proxy's reads and decodes
are the IO pool's, off the main thread; the mip plan reads 86 to 90 µs a
fill frame either way; and Texture class work, the arrays the fill opens
and each Texture's placement, lies in the Material's row.

| Probed runs 1 / 2 / 3 | `main` | The change |
|---|---:|---:|
| Measured frames | 3,356 / 3,356 / 3,356 | 3,355 / 3,357 / 3,356 |
| The fill's frames | 79 / 79 / 79 | 79 / 79 / 79 |
| The hold's frames | 4 / 4 / 4 | 3 / 5 / 4 |
| CPU frame p99, µs | 5,441.0 / 5,363.4 / 6,829.0 | 4,686.5 / 4,445.0 / 4,298.8 |
| Frames at or above the p99 | 34 / 34 / 34 | 34 / 34 / 34 |
| – of them in the hold or the fill | 34 / 34 / 30 | 34 / 30 / 34 |
| `stream_chunks`, median over the segment, µs | 87.9 / 91.8 / 89.6 | 89.2 / 86.9 / 88.0 |
| `stream_chunks`, largest in the fill, µs | 7,198.6 / 17,799.8 / 6,670.0 | 4,129.6 / 4,287.4 / 3,719.9 |
| CPU frame, mean over the fill, µs | 5,135.2 / 5,485.7 / 5,543.4 | 4,227.8 / 4,079.9 / 3,945.0 |
| CPU frame, largest in the fill, µs | 10,133.3 / 22,390.6 / 11,208.0 | 7,243.8 / 8,188.0 / 8,309.1 |
| CPU frame, largest in the hold, µs | 9,074.5 / 9,599.8 / 8,838.1 | 8,295.4 / 9,236.2 / 10,372.0 |
| Bytes a fill frame's Far proxy loads write, mean, KiB | 12,101.8 / 12,101.8 / 12,101.8 | 12,101.8 / 12,101.8 / 12,101.8 |
| – largest, KiB | 25,729 / 25,729 / 25,729 | 25,729 / 25,729 / 25,729 |
| Far proxy loads over the fill | 222 / 222 / 222 | 222 / 222 / 222 |
| Textures written over the fill | 386 / 386 / 386 | 386 / 386 / 386 |
| Mips written over the fill | 4,063 / 4,063 / 4,063 | 4,063 / 4,063 / 4,063 |
| Writes through the belt, measured frames | every write | 0 / 0 / 0 |
| – in the fill | every write | 0 / 0 / 0 |

With the change, the probed runs read a p99 0.5 to 1.1 ms above the rounds
without the probe; that gap is not placed. In one run of each, four of the
34 frames at or above the p99 lie outside the hold and the fill. One fill
frame of `main`'s second probed run, frame 1822, read 22,390.6 µs of CPU:
taking the staging for its 22,629 KiB took 12,795.4 µs of it, where its
copy took 1,648.5 µs. No round without the probe read such a frame.

### Against `main`

| `world`'s bench segment, rounds 1 / 2 / 3 | `main` | The change |
|---|---:|---:|
| CPU frame median, µs | 1,622.8 / 1,625.5 / 1,633.5 | 1,625.0 / 1,648.0 / 1,629.5 |
| CPU frame p95, µs | 2,766.7 / 2,763.7 / 2,759.0 | 2,365.2 / 2,351.2 / 2,328.5 |
| CPU frame p99, µs | 5,524.6 / 5,062.5 / 5,149.0 | 3,538.6 / 3,753.0 / 3,726.0 |
| CPU frame maximum, µs | 8,715.4 / 8,770.8 / 9,175.5 | 8,727.2 / 8,587.1 / 8,825.6 |
| GPU frame median, µs | 6,045.6 / 6,060.9 / 6,067.5 | 6,039.0 / 6,054.8 / 6,060.5 |
| GPU frame p99, µs | 9,344.4 / 9,424.2 / 9,366.1 | 9,279.7 / 9,468.9 / 9,266.3 |
| GPU frame maximum, µs | 13,144.3 / 13,143.7 / 13,299.9 | 13,548.7 / 13,498.2 / 13,334.8 |
| Gate, rays off, p99, µs | 2,990.6 / 4,129.7 / 3,616.0 | 3,695.2 / 3,111.4 / 3,484.5 |
| Far-field fill, ms | 600.9 / 599.8 / 598.4 | 598.6 / 598.8 / 596.4 |
| Far-field fill, frames | 79 | 79 |
| Fast-travel hold, ms | 24.5 / 24.9 / 25.3 | 24.6 / 24.1 / 24.3 |
| Fast-travel hold, frames | 3 | 3 |
| Frames until traced, most | 7 | 6 |
| Late Chunks | 0 | 0 |
| Late Far proxies | 0 | 0 |
| Late mips | 8 | 12 |
| `heap_allocations`, frames 8..72 | 10,670 | 10,670 |
| `gpu_memory_bytes`, frames 8..72 | 2,608,362,647 | 2,688,283,175 |
| `stream_chunks` median, µs | 86.3 / 84.0 / 86.0 | 85.8 / 87.5 / 86.1 |
| `stream_chunks` p95, µs | 737.8 / 749.6 / 723.1 | 297.8 / 305.6 / 292.1 |
| `stream_chunks` p99, µs | 3,145.6 / 2,678.4 / 2,787.0 | 1,022.8 / 1,127.5 / 1,219.3 |
| `stream_chunks` maximum, µs | 5,939.6 / 5,738.3 / 5,189.4 | 3,452.4 / 3,101.5 / 3,305.5 |

Counters over frames 8 to 72 are equal but `gpu_memory_bytes`, the three
slots. Over the segment, the change's three rounds read 12 late mips against
8, 65,113 fewer bytes read and a Chunk traced 6 frames after its load at the
most against 7; each round of a kind reads the same. Those follow the main
thread's timing against the IO pool's and the GPU's rather than what a
frame writes: the change's binary read 8 late mips and `main`'s bytes in two runs
taken afterwards with the machine not quiet, as did a build of the change
that writes a row per frame, with its slots and without, in four runs each.
The frames that hold the 4 are therefore not placed: every run with a row
per frame read 8. Late mips are reported, not judged.

### Why not a cap

The ticket asks whether a fill frame can be capped without the fill passing
its 80 frames and 650 ms. It cannot: the fill is 79 frames because 222 loads
go three a frame (`LOADS_PER_FRAME`), 68 of its frames at that count, so a
lower count, or a lower cap on a frame's bytes, which 39 of the frames pass
half of, moves loads to later frames and the fill past 80. The frames' cost
fell instead, with the same loads in the same frames.

What is left of a fill frame's `stream_chunks` is the copy, 0.84 to 0.96 ms
on average and 1.8 to 1.9 ms in the frames past 20,000 KiB, which the main
thread makes from the IO pool's decoded bytes (ADR 0016).

## The traversal's fill frame: wgpu zero-filled a new Texture class's whole array (2026-11-22, #988)

**Summary.** The traversal's 37 to 39 ms GPU frame, frame 11986 in the Far
field's fill, is the frame that opens two Texture classes of 2,048² Textures
at 128 slices: 1,344 MiB of arrays. Each array was bound through a view of
all its slices, and in the first submit that draws with a view bound
wgpu-core zero-fills every mip and slice the view spans that nothing wrote
[ref:wgpu-core-30-bound-view-needs-initialised]
[ref:wgpu-core-30-submit-initialises-textures]. The main thread spent 9.6 of
that `submit`'s 9.7 ms recording the fills, and the depth pre-pass, the first
pass that samples Materials, waited 28.9 ms for them. An array of more than
32 MiB (`WHOLE_VIEW_ARRAY_BYTES`) is now bound through a view of the slices
placed in it, widened as slices are placed, so nothing unwritten lies under
it. In three probed traversals of the change no frame passes 16,667 µs: the
hold and the fill read at most 8.9 ms of CPU and 8.8 ms of GPU, and the
traversal's maxima are 7.3 to 8.9 ms of CPU and 10.7 to 11.0 ms of GPU.
`world`'s bench segment reads as on `main`; its Baseline's `heap_allocations`
rises from 10,529 to 10,670 over frames 8 to 72, the bind group builds that
follow a widened view.

Apple M4 Pro, Metal, release builds, 2560×1440, on AC power under
`caffeinate -dims`, in two quiet turns, each after three quiet preflight
reads in a row. The first turn ran one probe binary of the change's first
form on `d8e52890`, whose environment switch picks what a view spans: the
array, as on `main`, the control below; the slices placed, on every array;
or the array up to 2^25 texels. The second turn ran release builds of
`65b9e1a3` (`main`) and of the change, and the change with the probe. The
probe adds a row per traversal frame with the texture pool's bytes, a line
per submit whose textures wgpu-core zero-filled with the time
`initialize_texture_memory` took, and each pass's timestamps for a frame
whose GPU time exceeds its passes' sum by 1 ms. The bench stamps every round
after its first not quiet: the GPU load reads 98% straight after the run
before, and the one-minute load 1.9 to 2.4 from the runs themselves; no
round lists a busy process.

### What the frame waited on

In the control, the submit of frame 11986 zero-fills 1,524 mip-slices of
each of the two arrays, 127 slices of 12 mips, in 9,570 µs of its 9,749 µs.
On the GPU, culling phase one ends 5.1 ms after the frame's first timestamp
and the depth pre-pass starts at 34.1 ms. The dynamic TLAS's build, 0.8 and
1.3 ms in the frames either side, reads 4.7 ms there, and the fills do not
explain it: with the change, the build of the frame that opens the two
classes reads 0.8 ms in two runs and 4.1 ms in the third, whose 8.8 ms is the
fill's largest GPU frame. That reading is not placed (2026-12-08: likely a
static TLAS build's time read as the dynamic one's, "The traversal's GPU
frame maximum" above). Every frame that opens a class of 64 MiB or more shows
the fills' two costs, in proportion:

| Texture pool added, MiB | Frame | `submit`, µs | GPU frame, µs | GPU frame less its passes, µs | `submit` with the change | GPU frame with the change | Less its passes, with the change |
|---:|---:|---:|---:|---:|---:|---:|---:|
| 1,344 | 11986 | 9,749.3 | 37,490.5 | 28,939.8 | 55.0 to 61.1 | 4,347.8 to 8,772.6 | 5.3 to 6.7 |
| 672 | 4133 | 4,593.2 | 16,798.0 | 12,079.0 | 74.1 to 96.8 | 4,663.8 to 4,700.6 | 2.3 to 8.9 |
| 336 | 1225 | 2,213.3 | 11,087.9 | 5,673.5 | 56.8 to 61.3 | 5,367.9 to 5,389.3 | 6.2 to 8.3 |
| 160 | 7388 | 1,813.9 | 7,025.9 | 2,076.5 | 70.5 to 73.0 | 4,848.2 to 4,852.0 | 1.6 to 6.5 |
| 80 | 2539 | 947.5 | 4,841.2 | 274.0 | 71.1 to 85.4 | 4,098.8 to 4,316.8 | 0.9 to 2.6 |

Frame 4133, the 672 MiB of two 64-slice classes, is the traversal's other
frame past 16,667 µs, outside the hold and the fill. The bench segment's
fill opens 16 and 160 MiB, which is why it read 7.8 to 8.8 ms there and not
this.

### The traversal and the bench segment

| `praxis traverse` | Views span arrays | The change, runs 1 / 2 / 3 |
|---|---:|---:|
| CPU frame maximum, µs | 15,353.0 | 8,915.8 / 7,478.7 / 7,325.9 |
| CPU frame p99, µs | 3,063.4 | 3,051.4 / 3,076.0 / 3,098.5 |
| GPU frame maximum, µs | 37,490.5 | 10,742.7 / 10,951.1 / 10,715.2 |
| GPU frame p99, µs | 5,804.7 | 5,740.1 / 5,744.4 / 5,743.5 |
| Late Chunks | 0 | 0 |
| Late Far proxies | 0 | 0 |
| Late mips | 4 | 4 |
| Peak GPU memory, bytes | 4,339,241,284 | 4,339,241,284 |
| Frames of the hold | 3 | 3 / 2 / 2 |
| Largest CPU frame of the hold, µs | 4,747.0 | 4,529.3 / 4,551.7 / 4,573.1 |
| Largest GPU frame of the hold, µs | 4,363.2 | 4,355.2 / 4,402.3 / 4,403.2 |
| Frames of the fill | 26 | 26 / 26 / 26 |
| Largest CPU frame of the fill, µs | 15,353.0 | 8,915.8 / 7,478.7 / 6,975.3 |
| Largest GPU frame of the fill, µs | 37,490.5 | 8,772.6 / 6,038.0 / 5,901.4 |
| Frames past 16,667 µs after the warm-up | 2 | 0 / 0 / 0 |

| `world`'s bench segment, rounds 1 / 2 / 3 | `main` | The change |
|---|---:|---:|
| CPU frame median, µs | 1,634.6 / 1,631.6 / 1,654.1 | 1,626.7 / 1,632.0 / 1,629.2 |
| CPU frame p99, µs | 4,944.9 / 4,932.7 / 5,023.5 | 4,945.9 / 4,742.0 / 4,869.0 |
| CPU frame maximum, µs | 8,913.5 / 9,155.5 / 8,740.7 | 9,747.4 / 9,014.6 / 9,260.8 |
| GPU frame median, µs | 6,048.9 / 6,039.9 / 6,046.1 | 6,050.5 / 6,044.9 / 6,045.6 |
| GPU frame p99, µs | 9,318.0 / 9,407.0 / 9,184.8 | 9,263.3 / 9,070.6 / 9,127.8 |
| GPU frame maximum, µs | 13,040.8 / 13,575.5 / 12,768.4 | 13,425.5 / 13,498.3 / 13,346.0 |
| Far-field fill, ms | 600.0 / 598.1 / 601.0 | 597.7 / 601.2 / 602.8 |
| Far-field fill, frames | 79 | 79 |
| Fast-travel hold, ms | 25.0 / 25.6 / 24.6 | 25.8 / 25.0 / 25.2 |
| `heap_allocations`, frames 8..72 | 10,529 | 10,670 |

### Why a view spans a small array whole

A view of the slices placed on every array removes every fill but one block
of a compressed mip smaller than a block, which wgpu-core fills before the
copy that writes it. It costs elsewhere: a widened view is a new bind group,
and wgpu-core tracks an array used through part of its slices by mip and
slice in every pass that binds it. On `world`'s bench that form read 4 to 30
µs more of `encode` at the median than the control in each of three rounds,
where the form that keeps small arrays whole read within 3 µs of it. The
first three rows are the first turn's; the last is the second turn's, whose
`main` read 241.8, 244.8 and 250.2 µs of `encode`.

| A view spans | Bind group builds a traversal | Their median / largest, µs | Submits that zero-fill | Zero-fills recorded, µs a traversal | Largest, µs | `world`'s `encode` median, rounds 1 / 2 / 3, µs | `world`'s CPU frame median, µs |
|---|---:|---:|---:|---:|---:|---:|---:|
| its array (`main`) | 20 | 50 / 86 | 40 | 27,687 | 9,570 | 236.9 / 241.7 / 243.2 | 1,613.4 / 1,619.7 / 1,626.7 |
| the slices placed, every array | 509 to 510 | 44 to 45 / 79 to 115 | 510 to 511 | 7,477 to 7,597 | 409 to 413 | 260.1 / 246.1 / 273.5 | 1,657.8 / 1,615.5 / 1,690.5 |
| its array up to 2^25 texels, else the slices placed | 144 to 145 | 45 to 47 / 81 to 103 | 160 to 161 | 10,977 to 11,183 | 1,524 to 1,558 | 239.9 / 241.8 / 244.6 | 1,611.5 / 1,621.4 / 1,621.8 |
| its array up to 32 MiB, else the slices placed (the change) | 173 to 175 | 46 to 47 / 74 to 86 | 187 to 189 | 9,700 to 9,776 | 1,462 to 1,531 | 247.3 / 246.2 / 246.4 | 1,626.7 / 1,632.0 / 1,629.2 |

What is left: the largest fill the change still records, 1.46 to 1.53 ms of
one submit, is the 256-slice class of 256² Textures, 22 MiB in 2,142
mip-slices, as on `main`. Recording a fill costs by the mip-slice as well as
by the byte, so a bound in bytes leaves that one.

## M5 exit (2026-11-21, #826)

**Verdict.** With the far field drawn, `world` meets M5's frame criterion on
the bench segment. Round 4, the one quiet round, reads a CPU p99 of 5.51 ms
against 6 ms, a GPU p99 of 9.05 ms against 12 ms, a gate p99 of 3.53 ms, and
maxima of 8.7 ms of CPU and 12.6 ms of GPU against 16,667 µs. The three
rounds before it, not quiet, read within 0.5 ms of those. Two criteria do
not hold as written. Criterion 4's clause that no frame of the Fast travel's
hold or fill passes 16,667 µs holds on the bench segment but not on the
traversal, where a fill frame of the probed run reads 38.8 ms of GPU (#988).
Criterion 9's thin-feature bias reads −0.66 and +1.44 of 255 against 0.58
and 0.39. The owner accepted both for M5 (2026-11-22, on the milestone).
`town`'s gate reads 6.80 ms
in the fast state, within its 6.93 ms figure. No Budget is newly breached.
The top three offenders are the traversal's fill frame (#988), `town`'s GPU
frame and gate (#602), and the far-field fill's `stream_chunks`, which sets
`world`'s CPU p99 (#989).

Apple M4 Pro, macOS 27.2.1, wgpu 30.0.2 on Metal (vendored), a release build
of `0b651e8e`. `praxis bench <dir> --no-publish` ran at 2560×1440 with 4x
MSAA, 248 warm-up and 1,800 measured frames per scene (`world` 3,352), under
`caffeinate -dims`, on AC power, with no other praxis process. A first quiet
turn ran `town` alone on a rested machine at 21:52 UTC, then three rounds of
every scene back to back at 21:53, 21:57 and 22:01, `praxis traverse` at
22:05, and three `world` runs with a per-frame probe from 22:08. The
back-to-back rounds stamp no scene quiet: each run starts at a one-minute
load of 2.1 to 2.6, over `BUSY_LOAD_AVERAGE`, with a GPU load of 98 to 99%
from the run before, and most scenes' GPU frames spread 1.09 to 1.14 about
their neighbours. The probed runs stamp not quiet as well. A second turn ran
round 4 at 22:20, once preflight had read quiet four times in a row, and a
probed traversal at 22:23. Round 4's provenance reads a load of 1.28 and a
GPU load of 0%, and it stamps all twelve scenes quiet, `world` at a spread of
1.054 about its neighbours.

The M4 Pro's Baselines are round 4's, all twelve scenes from one run. Against
the Baselines before, the counters that moved are `world`'s
`instances_drawn` (11,010 to 11,009), `triangles_drawn` (187,216 to 187,206),
`frames_until_traced` (6 to 7) and its hold's frames (5 to 4), and the
Aliasing counters: `aliasing_rmse` and `aliasing_p99` rose on `crowd`
(4,985 to 5,276 and 23,619 to 24,768) and `town` (5,254 to 5,258 and 17,913
to 18,006), and fell on `orrery` (4,646 to 4,032 and 10,873 to 7,026),
`pbr-sweep` (12,038 to 11,143 and 27,908 to 17,344), `helmet` (16,101 to
16,096 and 46,549 to 46,516) and `normal-tangent` (19,057 to 19,053 and
36,832 to 36,623). lavapipe's eleven come whole
from `main`'s CI run on `0b651e8e` (its `bench-publish` artifact); none of
their counters moved. The RTX 2070 SUPER's were re-recorded at `a59e08f3` by
#825 and are reported, not gated.

### Measurements

The four rounds, round 4 last, against the Baselines before:

| Scene | CPU median µs | CPU p99 µs | GPU frame median µs | GPU frame p99 µs | Gate median µs | Shadow-ray time median µs | Culling per-slot median µs | CPU / GPU Baseline before, µs |
|---|---|---|---|---|---|---|---|---|
| crowd | 734.3 / 729.1 / 723.7 / 725.8 | 963.3 / 962.8 / 946.4 / 882.5 | 3,437.7 / 3,433.5 / 3,438.8 / 3,429.3 | 4,107.3 / 4,008.0 / 4,029.8 / 3,555.9 | 829.5 / 828.9 / 828.8 / 824.8 | 2,206.1 / 2,206.2 / 2,207.8 / 2,203.9 | 77.0 / 76.7 / 77.0 / 77.1 | 707.2 / 3,380.0 |
| far-coplanar | 241.5 / 255.7 / 237.8 / 230.9 | 429.0 / 555.2 / 396.0 / 327.5 | 2,656.2 / 2,650.5 / 2,656.9 / 2,650.3 | 3,104.3 / 3,213.7 / 3,126.0 / 2,689.5 | 722.0 / 722.0 / 722.1 / 722.5 | 1,606.2 / 1,604.5 / 1,607.7 / 1,605.3 | 52.1 / 51.6 / 51.7 / 51.9 | 232.4 / 2,638.6 |
| helmet | 233.5 / 228.8 / 233.1 / 214.7 | 525.5 / 441.4 / 454.3 / 415.0 | 6,973.8 / 6,977.6 / 6,976.3 / 6,951.7 | 7,641.4 / 7,662.0 / 7,669.7 / 7,257.5 | 1,209.1 / 1,210.3 / 1,208.0 / 1,207.7 | 5,439.0 / 5,441.8 / 5,443.3 / 5,413.9 | 88.5 / 89.0 / 88.7 / 88.7 | 219.8 / 6,733.5 |
| minification | 241.7 / 232.3 / 266.8 / 223.4 | 538.3 / 420.5 / 592.3 / 340.4 | 3,032.9 / 3,040.0 / 3,031.6 / 3,032.5 | 3,610.0 / 3,664.2 / 3,653.2 / 3,179.7 | 842.0 / 842.2 / 842.7 / 842.1 | 1,864.5 / 1,871.0 / 1,865.2 / 1,868.3 | 49.9 / 50.2 / 49.8 / 49.9 | 224.7 / 3,009.4 |
| normal-tangent | 224.5 / 222.7 / 224.9 / 218.0 | 376.2 / 383.8 / 377.0 / 320.9 | 3,789.2 / 3,786.8 / 3,788.8 / 3,777.3 | 4,415.5 / 4,404.1 / 4,408.9 / 4,060.0 | 825.5 / 824.7 / 820.4 / 823.9 | 2,639.0 / 2,637.3 / 2,643.8 / 2,630.4 | 61.9 / 61.8 / 62.4 / 61.8 | 211.2 / 3,723.8 |
| orrery | 417.4 / 410.1 / 407.8 / 405.2 | 671.2 / 577.5 / 614.3 / 505.7 | 3,028.2 / 3,033.2 / 3,032.1 / 3,000.6 | 3,489.8 / 3,544.6 / 3,510.2 / 3,190.3 | 650.4 / 647.2 / 644.3 / 642.5 | 2,042.4 / 2,052.9 / 2,052.1 / 2,036.0 | 50.4 / 50.1 / 50.9 / 50.5 | 400.3 / 2,966.7 |
| pbr-sweep | 220.4 / 221.6 / 221.3 / 216.2 | 349.2 / 419.1 / 346.0 / 310.3 | 4,024.0 / 4,028.6 / 4,028.0 / 4,013.7 | 4,532.9 / 4,640.2 / 4,638.3 / 4,157.4 | 783.9 / 781.4 / 779.5 / 777.0 | 2,910.0 / 2,913.1 / 2,913.5 / 2,905.8 | 54.7 / 54.5 / 55.0 / 54.6 | 214.1 / 3,950.0 |
| shadows | 244.5 / 242.6 / 244.5 / 231.3 | 497.6 / 483.0 / 493.5 / 414.1 | 4,231.2 / 4,234.4 / 4,238.1 / 4,214.7 | 4,956.4 / 4,955.9 / 4,976.0 / 4,556.1 | 852.0 / 852.2 / 850.4 / 849.3 | 3,051.5 / 3,056.8 / 3,063.1 / 3,043.4 | 54.8 / 54.4 / 54.5 / 54.5 | 229.2 / 4,164.4 |
| texture-wall | 216.0 / 221.9 / 215.4 / 210.0 | 358.8 / 403.2 / 340.3 / 267.1 | 2,326.2 / 2,324.9 / 2,326.8 / 2,320.5 | 2,721.2 / 2,731.8 / 2,737.8 / 2,351.5 | 617.8 / 619.0 / 619.1 / 618.6 | 1,382.1 / 1,377.7 / 1,380.0 / 1,377.9 | 50.6 / 50.7 / 50.9 / 50.4 | 211.8 / 2,308.7 |
| town | 1,625.6 / 1,590.9 / 1,601.2 / 1,516.1 | 1,921.7 / 1,907.0 / 1,911.4 / 1,868.2 | 18,909.8 / 18,906.2 / 18,908.4 / 18,852.0 | 20,178.0 / 20,190.2 / 20,239.5 / 19,337.3 | 6,771.8 / 6,785.9 / 6,771.8 / 6,732.1 | 11,699.6 / 11,665.2 / 11,693.6 / 11,650.4 | 396.8 / 396.5 / 396.0 / 395.2 | 1,407.1 / 19,123.8 |
| uv-grid | 221.0 / 216.1 / 215.5 / 212.5 | 463.0 / 380.2 / 368.4 / 285.7 | 2,974.2 / 2,971.5 / 2,974.0 / 2,970.0 | 3,393.1 / 3,544.7 / 3,521.2 / 3,151.1 | 769.5 / 766.1 / 766.2 / 763.2 | 1,883.4 / 1,884.5 / 1,887.5 / 1,886.1 | 50.5 / 50.8 / 50.6 / 50.9 | 211.3 / 2,938.2 |
| world | 1,677.2 / 1,690.1 / 1,680.6 / 1,623.2 | 5,330.8 / 5,515.2 / 5,056.5 / 5,509.4 | 6,118.7 / 6,131.9 / 6,108.8 / 6,059.0 | 9,383.3 / 9,312.0 / 9,495.2 / 9,046.9 | 1,578.5 / 1,579.5 / 1,570.8 / 1,571.0 | 3,714.3 / 3,720.2 / 3,763.1 / 3,719.7 | 399.0 / 397.2 / 398.6 / 396.2 | 1,587.8 / 6,039.1 |

`world`'s round 4 in full, its Baseline now, against the Baseline before:

**world** on Apple M4 Pro, release, 2560x1440, 3352 measured frames; counters of frames 8..72

| Time, µs | Median | p95 | p99 | Maximum | Baseline median | Baseline p95 | Δ median | Ratio | Budget |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| CPU frame | 1,623.2 | 2,717.3 | 5,509.4 | 8,656.8 | 1,587.8 | 2,717.8 | +35.5 | 1.022 | 6,000.0 |
| Dynamic TLAS, CPU | 673.9 | 812.9 | 876.4 | 1,490.7 | 652.8 | 764.5 | +21.2 | 1.032 | 1,100.0 |
| GPU frame | 6,059.0 | 6,896.3 | 9,046.9 | 12,625.5 | 6,039.1 | 6,882.2 | +19.8 | 1.003 | 12,000.0 |
| Gate, rays off | 1,571.0 | 1,794.6 | 3,529.0 | 7,387.3 | 1,569.7 | 1,792.4 | +1.3 | 1.001 | 6,000.0 |
| Shadow-ray time | 3,719.7 | 4,646.7 | 6,718.7 | 10,058.1 | 3,685.2 | 4,630.1 | +34.5 | 1.009 | — |
| Culling, per-slot stages | 396.2 | 443.0 | 479.7 | 880.6 | 393.1 | 439.3 | +3.1 | 1.008 | 1,000.0 |
| `dynamic_tlas_build` | 75.0 | 543.1 | 1,633.0 | 3,560.5 | 68.5 | 541.3 | +6.5 | 1.095 | 1,000.0 |
| `lit_pass` | 655.5 | 754.9 | 1,353.7 | 4,002.5 | 660.9 | 753.4 | -5.5 | 0.992 | — |
| `shadow_mask_pass` | 3,881.8 | 4,488.8 | 5,433.9 | 7,999.2 | 3,860.5 | 4,470.3 | +21.3 | 1.006 | — |

| Streamed, measured frames | Value |
|---|---:|
| Late Chunks | 0 |
| Late Far proxies | 0 |
| Late mips | 8 |
| Chunks loaded | 42 |
| Fast-travel hold, ms | 28.1 |
| Fast-travel hold, frames | 4 |
| Far-field fill, ms | 602.8 |
| Far-field fill, frames | 79 |
| Frames until traced, most | 7 |

The traversal, `praxis traverse` of the first turn:

| Traversal | Value |
|---|---:|
| CPU frame p99, µs | 3,041.7 |
| CPU frame maximum, µs | 14,605.0 |
| GPU frame p99, µs | 5,747.0 |
| GPU frame maximum, µs | 32,468.7 |
| Late Chunks | 0 |
| Late Far proxies | 0 |
| Late mips | 4 |
| Peak GPU memory, bytes | 4,339,241,284 |
| Meshes refused | 0 |
| Materials refused | 0 |
| Renderables refused, most in a frame | 0 |
| Lights refused, most in a frame | 0 |
| Chunks not loaded | 0 |
| Fast-travel hold, ms | 13.8 |
| Fast-travel hold, frames | 3 |
| Far-field fill, ms | 205.3 |
| Far-field fill, frames | 26 |

| GPU memory kind | Peak, bytes | Budget, bytes |
|---|---:|---:|
| geometry_arenas | 83,886,072 | 83,886,080 |
| texture_pool | 3,215,458,304 | 4,294,967,296 |
| resident_tails | 164,288,440 | 268,435,456 |
| render_targets | 270,335,860 | 536,870,912 |
| acceleration_structures | 188,666,342 | 268,435,456 |
| staging | 188,514,924 | 268,435,456 |
| scene_and_pass_buffers | 230,629,476 | 234,881,024 |

### Against the Budgets and M5's criteria

- **Frames at the 2 km view**, `world`'s segment. Round 4, quiet: CPU p99
  5.51 ms (92% of 6 ms), against 2.30 to 2.37 ms at M4's exit; GPU p99 9.05
  ms; gate p99 3.53 ms; maxima 8.7 ms of CPU and 12.6 ms of GPU, the best of
  the four rounds. Rounds 1 to 3, not quiet, read CPU p99 5.06 to 5.52 ms,
  GPU p99 9.31 to 9.50 ms and gate p99 3.15 to 3.71 ms.
- **Where `world`'s CPU p99 goes.** The three probed runs put it in the Fast
  travel's hold and fill: in run 1, all 34 frames at or above the p99 fall in
  them. Its frames at or above the p95 spend 1.47 ms in `stream_chunks` on
  average, against a median of 84 µs over the segment, and its slowest,
  frames 1802 to 1865 of the run (the hold's last two, then the fill), read
  6.0 to 8.4 ms of CPU with 2.5 to 4.2 ms of `stream_chunks`; over the three
  runs, such frames read up to 9.1 ms of CPU and 4.9 ms of `stream_chunks`.
  The fill's 79 frames are 2.4% of the segment, so they set the p99. #989.
- **Fast travel.** The hold took 30.5, 25.0, 25.4 and 28.1 ms over 3 to 4
  frames, within 50 ms. The fill took 79 frames and 602.8 to 610.5 ms,
  within 80 frames and 650 ms. In the probed runs, no frame of the hold
  read more than 9.1 ms of CPU or 5.4 ms of GPU, and no frame of the fill
  more than 7.8 ms of CPU or 13.0 ms of GPU. The traversal's hold took 13.8
  ms over 3 frames and its fill 205.3 ms over 26, but one fill frame,
  11986 of the probed traversal, read 38.8 ms of GPU and 16.3 ms of CPU. It
  spent 9.8 ms in its submit stage, its `dynamic_tlas_build` pass read 6.2 ms,
  about five times its neighbours', and its timed passes sum to 10.0 ms. The
  probed traversal's one other frame past 16,667 µs, frame 4133 at 16.8 ms of
  GPU, lies outside the hold and the fill. The first traversal, without the
  probe, read a 32.5 ms maximum, not placed. #988.
- **Static TLAS off the critical path.** Each probed run's measured frames
  hold 63 static TLAS builds of 5.4 to 18.3 ms each on their worker, apart
  from the frame as Frame stats count it, so no build falls on the critical
  path. The frames that submit them read 46 to 1,574 µs of
  `static_tlas_update`, 125 µs at the median. Frames until traced read 6, 7,
  7 and 7, within N = 10.
- **The full traversal**: CPU frame p99 3,041.7 µs and maximum 14,605.0
  µs, GPU frame p99 5,747.0 µs and maximum 32,468.7 µs, 0 Late Chunks, 0
  Late Far proxies, 4 late mips.
- **GPU memory, 8 GB**: the traversal peaks at 4,339,241,284 B (54%), each
  kind within its Budget, `texture_pool` at 3,215,458,304 B against
  33,292,288 at M4's exit; on the bench segment it already holds
  1,575,485,440 B before the jump. Meshes,
  Materials, Renderables and lights refused: 0, and no Chunk not loaded.
  `geometry_arenas` peaks 8 bytes under its Budget, as at M4's exit.
- **`town`**, the fast state's run: gate 6,796.2 µs at the median, with
  `depth_prepass` at 1,194.9 µs against the Baseline's 1,192.1. Rounds 3 and
  4 also read within 3 µs of that marker, at 6,771.8 and 6,732.1 µs; rounds 1
  and 2, at 3.6 µs from it, read 6,771.8 and 6,785.9 µs. The GPU
  frame reads 18.85 to 18.91 ms (157 to 158%) and the gate p99 7.02 to 7.52
  ms (117 to 125%), both #602.
- **Culling**: both phases' per-slot stages read 396.2 to 399.0 µs at the
  median on `world`, for 307,263 Instance slots in use, and 395.2 to 396.8
  µs on `town`, for 255,343, under 1 ms.
- **Lines already over their Budget**: `world`'s `dynamic_tlas_build` p99,
  1,633.0 µs against 1,000 in round 4 and 1,652.5 in the Baseline before,
  where `praxis compare` gates that line's median alone; and `town`'s GPU
  frame median, p99 and maximum and its gate median and p99. In round 4, the
  Baseline now, each of `town`'s reads lower than in the Baseline before (GPU frame p99 19,337.3 against
  19,701.1 µs, gate p99 7,019.2 against 7,197.5); in rounds 1 to 3, run back
  to back, the two p99s read higher, 20,178.0 to 20,239.5 and 7,511.4 to
  7,521.8 µs.

### Top three offenders

Ranked by their share of the bound each breaches or nears:

1. **The traversal's far-field fill frame, 38.8 ms of GPU** (233% of
   16,667 µs): 9.8 ms in the frame's submit stage, a `dynamic_tlas_build`
   pass five times its neighbours', and about 29 ms of GPU frame no timed
   pass accounts for. #988
2. **`town`'s GPU frame, 18.9 ms, and gate, 6.7 to 6.8 ms** (157 to 158%
   and 112 to 113%): shadow rays, 11.63 to 11.70 ms of the frame. #602
3. **`world`'s CPU p99, 5.51 ms in the quiet round** (92% of 6 ms; 5.06 to
   5.52 ms over the four): the far-field fill's `stream_chunks`, up to 4.9 ms
   in its slowest frames. #989

### Also seen

- The Aliasing counters moved on six scenes since their Baselines'
  `d93462ab`, every round alike, so changes since then moved those images:
  `crowd`'s `aliasing_rmse` rose 5.8% and `aliasing_p99` 4.9%, which
  `praxis compare` warns on; `orrery`'s and `pbr-sweep`'s `aliasing_p99`
  fell 35 and 38%. Verify skips the aliasing run when nothing under
  `src/render`, `src/cook`, `src/scenes` or `assets` changes, so no PR
  between saw them.
- `helmet`'s GPU frame reads 6,951.7 to 6,977.6 µs against 6,733.5 µs in its
  Baseline before, and its shadow-ray time 5,413.9 to 5,443.3 µs against
  5,165.0 (+4.8 to 5.4%).
- The RTX 2070 SUPER's `world` Baselines, at `a59e08f3`, read a CPU frame
  p99 of 12,319.8 µs on Vulkan and 10,126.1 µs on DX12, over criterion 1's
  6 ms, which is gated on the M4 Pro only. No ratio between the adapters is
  quoted: their Baselines come from different engine sources.

## A streamed load is placed once its BLASes are ready: 0.37 ms a loading frame, then 0.11 ms a load (2026-11-15, #851)

**Decision.** A frame that loads a Mesh rays trace no longer waits on the
GPU. The load's writes and its BLAS's build go out in its frame; the Mesh
pool then takes the BLAS through its build and its compacted copy a step a
frame, from the device's polls, and the Chunk's Instances are placed in the
first frame that finds every Mesh they name ready. On the probe below, a
frame that loads and places Chunks of one Placement costs 336.0 to 393.0 µs
of CPU more than a frame that loads none, and 95.4 to 115.1 µs more for each
Chunk, where `main` read 3,728.7 to 3,833.2 µs and 541.8 to 575.8 µs; no
frame has a `blas_compaction` stage. A load is placed 4 frames after the
frame that makes it, by the median and the maximum of each run's 822 loads.
`LOADS_PER_FRAME` stays 3: `world`'s own Chunks, of many Placements each,
now size it.

Apple M4 Pro, Metal, release builds, 2026-11-15, each run behind the quiet
gate (one-minute load under 2, four GPU load reads at 5% or under), which
opened for every one. The probe ran on `b82e9b1e` and on it with the
change, three runs each, interleaved; `world`'s bench on `a4322644` and on
it with the change, three rounds each, the order rotated.

### The probe

The probe of the section below, with one change: a load count's frames are
those that both load and place that many Chunks, since a load made in one
frame is placed in a later one, and the frames between do one or the other.
A load's wait is the frames from the one that makes it to the one that
places it, loads paired with placements in order.

| Loads a frame | Frames | CPU frame over the frames before, µs | `stream_chunks` | `upload` | Slowest frame, µs | Frames to placement, median / maximum |
|---:|---:|---:|---:|---:|---:|---:|
| 1 | 132 | 593.6 | 188.8 | 122.8 | 3,340.9 | 3 / 4 |
| 2 | 48 | 620.4 | 233.0 | 134.8 | 3,610.1 | 4 / 4 |
| 4 | 30 | 653.3 | 346.2 | 220.9 | 3,650.0 | 4 / 4 |
| 8 | 13 | 1,215.5 | 641.4 | 399.9 | 3,915.5 | 4 / 4 |
| 12 | 7 | 1,712.3 | 884.9 | 592.8 | 4,191.7 | 4 / 4 |
| 16 | 4 | 2,132.1 | 1,253.9 | 809.9 | 5,163.8 | 4 / 4 |

The branch's third run; the frames before read 1,259.1 to 1,402.5 µs. The
line through each run's six medians, by least squares:

| Run | A frame that loads, µs | A load, µs | `blas_compaction`, a frame | a load | `stream_chunks`, a load | `upload`, a load |
|---|---:|---:|---:|---:|---:|---:|
| `main` 1 | 3,833.2 | 541.8 | 3,552.5 | 383.6 | 85.8 | 44.0 |
| `main` 2 | 3,813.2 | 546.8 | 3,504.0 | 388.1 | 88.3 | 42.7 |
| `main` 3 | 3,728.7 | 575.8 | 3,514.3 | 408.7 | 92.0 | 43.1 |
| Branch 1 | 336.0 | 115.1 | 0.0 | 0.0 | 75.5 | 44.5 |
| Branch 2 | 393.0 | 95.4 | 0.0 | 0.0 | 64.1 | 40.2 |
| Branch 3 | 376.9 | 108.5 | 0.0 | 0.0 | 70.3 | 46.4 |

What remains of a loading frame's fixed part is spread over its stages:
`stream_chunks` 59.9 to 94.7 µs, `upload` 47.9 to 67.8 µs, which now holds
the pool's step (preparing a BLAS's compaction, the compacted copy and its
submit), the encode 94.6 to 97.8 µs where `main` read 53.6 to 60.3 µs, and
the submit 14.1 to 16.4 µs. The lines are through medians of few frames at
the higher counts, 4 at 16 loads a frame.

The wait is the GPU's, not the code's: with two frames in flight, the
build's submission ends behind them, and the compacted copy's behind the
frames submitted meanwhile. The code allows 2 frames at the least, which
one load met in each of two runs; of a run's 822 loads, 203 to 211 waited 3
frames and 611 to 618 waited 4.

### The count stays 3

By the line, 16,667 µs less `world`'s slowest frame leaves room for more
than 16 one-Placement loads a frame, past what the probe measured. `world`
does not load such Chunks, and its own decide the count:

| `world`, loads a frame | CPU frame p99, µs | Maximum, µs | Fast travel's hold, ms | Late Chunks |
|---|---:|---:|---:|---:|
| `main`, 3 | 2,173.7 to 2,259.7 | 8,213.7 to 8,682.0 | 24.73 to 30.52 | 0 |
| Branch, 3 | 2,227.4 to 2,461.8 | 8,337.9 to 8,379.2 | 24.52 to 28.54 | 0 |
| Branch, 8 | 2,099.4 to 2,225.2 | 12,129.3 to 12,417.2 | 27.04 to 27.31 | 0 |
| Branch, 16 | 2,170.4 to 2,213.8 | 12,368.2 to 13,057.4 | 27.41 to 30.70 | 0 |

Three rounds each; four of the twelve runs stamped not quiet (`main`'s
second and third, the branch's first at 3 and third at 8), the branch's
2,461.8 µs p99 among them. At 3 the branch reads as `main` does, counters
equal, and no run has a `blas_compaction` stage. At 8 or 16 the slowest
frame reads about 4 ms longer, so the count stays 3; a Far proxy's load,
one Placement and a Mesh of its own, costs what the probe's did, which is
the figure a count of its own would be sized from.

## A frame that loads new Meshes: 3.8 ms, then 0.55 ms a load (2026-11-14, #811)

**Decision.** A frame makes at most 3 Chunk loads (`LOADS_PER_FRAME`). A
frame that loads Chunks of one Placement, each bringing a Mesh, a Material
and two Textures no loaded Chunk shares, as a Far proxy's load will, costs
3.77 to 3.82 ms of CPU more than a frame that loads none, and 545 to 555 µs
more for each Chunk. Of the first figure, 3.49 to 3.58 ms is the main
thread in `MeshPool::compact_blases`, which waits for the GPU to finish
what is in flight, the frame's new BLASes among it, and then to compact
them; `world` never pays it on a measured frame, as its Chunks share their
Meshes. `world`'s slowest frame reads 10,959.6 µs in its Baseline, so
16,667 µs leaves 5,707.4 µs, a loading frame's fixed cost takes 3,769.6 to
3,815.5 µs of that as the probe's frames measured it, and the 1,891.9 to
1,937.8 µs left hold 3.5 loads. The fixed cost is ticketed (#851): without
it the same figures give 10 loads a frame.

Apple M4 Pro, Metal, a release build of `6d9521a6` with the cap and a probe,
2026-11-14, before `3ede01fe` put LOD chains in the Mesh Blob; a Mesh's load
writes its LOD 0 alone after it, as before.

### The probe

`world`'s State at 2560×1440, its flocks spawned, with its Chunk streaming
pointed at a Cooked cache of stand-ins: one Chunk at each of the 137
coordinates within 1,536 m of the camera, holding one Placement of a Mesh
of its own, a 54 × 54 grid of 5,832 triangles, the most a Far proxy may
have. Each Mesh names a Material of its own, which samples two Textures of
its own, one BC7 and one BC5, each a 256² chain of 87,408 bytes: what the
Resident tail of a 2,048² Texture is, so no mip streams after the load. A
loading frame uploaded 376,668 to 376,684 bytes a Chunk more than the
frames before it, by each load count's median, the Chunk's Instance among
them.

Every read came back before the first load. Each frame then loaded a set
count of Chunks, 1, 2, 4, 8, 12 or 16, until all 137 had, timed as the
bench times a frame: two frames in flight, the main thread spinning for the
older. A load count's cost is the median CPU frame over the frames that
loaded that count, the first left out, less the median of the 40 frames
before them. Three runs: the third behind the quiet gate (one-minute load
under 2, four GPU load reads at 5% or under); the first two after the gate
had stayed shut, at loads of 2.23 and 1.27 and GPU loads of 15% and 7%.

| Loads a frame | Frames | CPU frame over the frames before, µs | `blas_compaction` | `stream_chunks` | `upload` | Slowest frame, µs |
|---:|---:|---:|---:|---:|---:|---:|
| 1 | 136 | 4,305.2 | 3,838.4 | 193.0 | 77.9 | 9,245.6 |
| 2 | 67 | 4,924.6 | 4,366.2 | 228.0 | 126.9 | 7,887.1 |
| 4 | 33 | 5,991.9 | 5,153.0 | 363.7 | 206.3 | 9,051.2 |
| 8 | 16 | 8,207.1 | 6,711.1 | 674.7 | 360.5 | 11,558.2 |
| 12 | 10 | 10,422.2 | 8,285.2 | 1,056.3 | 535.7 | 13,492.9 |
| 16 | 7 | 12,458.9 | 9,911.9 | 1,375.1 | 730.4 | 15,811.0 |

The third run's medians; a stage's column is its own median over the same
frames, less its median before. The frames before read 1,219.9 to
1,258.6 µs.

The line through each run's six medians, by least squares:

| Run | A frame that loads, µs | A load, µs | `blas_compaction`, a frame | a load | `stream_chunks`, a load | `upload`, a load |
|---|---:|---:|---:|---:|---:|---:|
| 1 | 3,769.6 | 554.6 | 3,493.2 | 413.5 | 82.5 | 44.1 |
| 2 | 3,796.4 | 552.1 | 3,580.2 | 385.7 | 90.4 | 41.1 |
| 3 | 3,815.5 | 544.6 | 3,514.5 | 399.5 | 80.8 | 42.7 |

What a load costs past those three stages, prepare, the static TLAS's entry
changes, the recording and the submit among it, is 14.5 to 34.9 µs. The
lines are through medians: a load count's slowest frame read 1.5 to 3.7 ms
over its median, over the three runs.

### Where the time goes

The probe times `MeshPool::compact_blases` as one stage, `blas_compaction`.
As its code reads, `Renderer::upload` submits the frame's loads and calls
it; when they brought a Mesh whose BLAS it compacts, it blocks twice, each
time until every submission in flight is done: once for the builds, once
for the compacted copies. That fits a cost paid once a frame, 3.49 to
3.58 ms, with 386 to 414 µs more in the stage for each load. Sizing and the
pool writes, `stream_chunks`, are 81 to 90 µs a load, and the `upload`
stage, which submits the load staging, 41 to 44 µs.

The probe's frames draw `world`'s flocks and the stand-ins loaded so far,
not `world`'s Chunks, and it records no GPU time. If the waits end only
once the frames in flight have, they move with what those frames draw;
behind `world`'s own frames, whose GPU median is 4,891.3 µs, they are not
measured here.

### The cap

The count holds the per-load part. No count holds the fixed part, which a
frame pays in full at its first new Mesh, so the cap is what fits beside it:
16,667 µs less `world`'s slowest frame and that fixed part, over a load's
cost, 3.46 to 3.49 loads by the three runs' lines. The Instances' cap
already bounds what the frame's other loads place, and `world`'s slowest
frame is taken as their cost. At 3 loads such a frame reads 16,393.0 to
16,412.3 µs by those lines, and at 10, the count the per-load part alone
would give, 20,221.1 to 20,277.0 µs.

The cap bounds what a frame's loads add, not every frame: the lines are
medians, and the fixed part is the probe's. Until that part goes (#851), no
count keeps a frame that loads a new Mesh beside `world`'s slowest frame
within 16,667 µs in every run.

### `world` at the cap

At 3 loads a frame the Fast travel's arrival loads three Chunks a frame
where it loaded four, and `world`'s slowest frame reads 7,828.2 to
8,179.8 µs against its Baseline's 10,959.6 µs, with no Late Chunk and the
hold as short. Three runs of `praxis bench <dir> world --no-publish`, a
release build of `3ede01fe` with this change: the first at a one-minute
load of 12.13 after the gate had stayed shut four minutes, the second and
third behind the quiet gate; the third's record alone stamps quiet.

| `praxis report`, `world` | Median | p95 | p99 | Maximum | Baseline median | Baseline p95 | Δ median | Ratio | Budget |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| CPU frame, run 1 | 1,426.4 | 1,759.9 | 2,233.6 | 7,828.2 | 1,482.2 | 1,900.3 | -55.8 | 0.962 | 6,000.0 |
| CPU frame, run 2 | 1,372.6 | 1,734.1 | 2,203.1 | 8,031.1 | 1,482.2 | 1,900.3 | -109.6 | 0.926 | 6,000.0 |
| CPU frame, run 3 | 1,381.4 | 1,750.0 | 2,224.8 | 8,179.8 | 1,482.2 | 1,900.3 | -100.8 | 0.932 | 6,000.0 |

| `praxis report`, `world` | Late Chunks | Chunks loaded | Fast-travel hold, ms | Fast-travel hold, frames |
|---|---:|---:|---:|---:|
| Run 1 | 0 | 42 | 26.9 | 5 |
| Run 2 | 0 | 42 | 28.1 | 5 |
| Run 3 | 0 | 42 | 25.2 | 4 |

The Baseline's hold is 31.2 ms over 5 frames and its CPU frame p99
2,316.8 µs. Each run's counters equal the Baseline's: 42 Chunks loaded, 41
unloaded, 27,994,879 bytes read, no Late Chunk, and on the counter frames
2,000,224 bytes uploaded and 10,473 heap allocations. No measured frame
waited on a BLAS. One `praxis traverse` followed while another session's
file copies had the antivirus scanning, so its times are not quoted: no
Late Chunk and no Chunk not loaded over the traversal.

## The Fast travel's arrival frame: Assets read on the main thread while their reads were in flight (2026-11-12, #773)

**Decision.** The arrival's work is not spread further: the Instances cap
stays at 131,072. Most of the arrival frame's `stream_chunks`, and all its
spread from run to run, was the first Chunk to load reading 16 to 42 Assets
on the main thread whose decoded copies were still on the IO pool. A Chunk
that needs an Asset claimed by a Chunk read still in flight now waits for
it, set aside while other ready Chunks load. On three quiet runs, the
`world` bench's CPU maximum reads 8.5 to 8.9 ms against `main`'s 12.6 to
16.8 ms, every frame of the hold under 16,667 µs, and the hold 23.9 to
26.4 ms against 25.9 to 30.2 ms.

Apple M4 Pro, Metal, release builds of `main` at `fa61f749` and of the
branch, `praxis bench <dir> world --no-publish`, each run behind the quiet
gate (charger, 1-min load under 1.5, four reads of GPU load at 5% or under).

### The arrival frame by step

A probe timed each step of `stream_chunks` and each Chunk load, with the
Assets each load read on the main thread. Six runs of `main` (three before
the A/B, three in it) and three of the branch's first form, which stopped
the frame's loads at a waiting Chunk rather than set it aside; on the
arrival no other Chunk was ready, so its steps stand. Every run loads four
Chunks on the arrival frame, which first varying run to run, for 116,272
Placements, 4,872,958 bytes read and 2,170,752 bytes written, all by the
first.

| Step | `main`, ms | Branch, ms |
|---|---:|---:|
| `stream_chunks` | 6.69–11.93 | 3.88–4.29 |
| Sizing, `most_written_bytes` of the three later Chunks | 0.78–0.97 | 0.86–0.94 |
| The first Chunk's load | 3.71–8.68 | 0.76–1.05 |
| of which main-thread reads | 2.84–7.87 (16 to 42 Assets) | 0 |
| Each later Chunk's load | 0.28–0.50 | 0.29–0.46 |
| Mip planning, `texture_uses` per new Chunk | 1.17–1.30 | 1.27–1.28 |

The frame after loads four more Chunks, 112,072 Placements and 119,498
bytes read, in 2.86 to 3.52 ms of `stream_chunks`, and the next the last,
23,868 Placements, in 0.5 to 0.7 ms. On `main`, which Assets the first load
found undecoded depended on which of the six reads in flight had finished:
one run on battery, not quiet, arrived a frame later and read none, at
4.2 ms. On the branch the arrival waits a frame or two for those reads, so
without the probe the hold takes 4 or 5 frames against 3, and is shorter:
a frame it waits costs about 2 ms, the reads it saves 3 to 8.

### Without the probe

`main` and the branch's first form ran interleaved, `main` first in each
round; the branch as merged ran three rounds after them, under the same
gate.

| Round | `main` CPU max, µs | Branch CPU max, µs | `main` hold, ms (frames) | Branch hold, ms (frames) |
|---|---:|---:|---:|---:|
| 1 | 16,650.2 | 8,520.9 | 29.9 (3) | 26.4 (5) |
| 2 | 16,767.3 | 8,869.4 | 30.2 (3) | 23.9 (4) |
| 3 | 12,623.0 | 8,608.3 | 25.9 (3) | 24.1 (4) |

Each maximum is the arrival frame's, or on the branch the first frame that
loads after it. The branch's first form read 8,605.4, 8,748.4 and 8,961.2 µs
with holds of 23.6 to 24.2 ms. Counters match in every run: 42 Chunks
loaded, 41 unloaded, 27,994,879 bytes read, 2,000,224 bytes uploaded,
10,473 heap allocations, no Late Chunk. The drawn medians read the
Baseline's 10,961 Instances on the branch, and 10,961 or 10,975 on `main`
from run to run. `frames_until_traced` reads 7 to 9 on the branch and 8 to 9
on `main`.

### Why not spread the rest

What remains on the arrival frame is 0.9 ms of sizing, about 0.3 ms a
Chunk of loading and 1.3 ms of mip planning, and with prepare and the
static TLAS's entry changes it reads 8.5 to 9.0 ms of CPU. #743 measured a
cap of 65,536 Instances at most 0.7 ms under 131,072 on the hold's slowest
frame, the hold 5 frames either way. Prepare on a load frame read 1.2 to
1.4 ms in one build and 2.3 ms in another of the same source, on either
variant, so its share moves with code layout and a single build's A/B can
read it as the change's.

## The traversal's slowest frames, after a pool's free writes only what can name the freed entry (2026-11-12, #776)

**Summary.** The traversal's CPU frame maximum falls from 11.3 to 14.4 ms
on `main` to 6.5 to 8.0 ms, in three interleaved quiet rounds. After a Mesh
or Material pool frees an entry, prepare now writes again every Renderable
and only the drawn Chunks one of whose Placements names an entry no longer
in its pool, instead of every Instance. Frees made to fit a load take only
entries no loaded Chunk uses, so on the traversal those frames write no
loaded Chunk's range again. The Fast travel's hold stays within its 50 ms.

Apple M4 Pro, Metal, release builds of `main` at `889f9050` and of the
branch, `praxis traverse`, each run behind the quiet gate (charger, 1-min
load under 1.5, four reads of GPU load at 5% or under), the order of the two
alternating by round.

| Round | `main` CPU max, µs | Branch CPU max, µs | `main` hold, ms | Branch hold, ms |
|---|---:|---:|---:|---:|
| 1 | 14,371.7 | 6,519.9 | 13.4 | 13.3 |
| 2 | 12,393.7 | 7,533.3 | 17.1 | 16.3 |
| 3 | 11,320.3 | 7,992.1 | 16.0 | 17.5 |

CPU p99 reads 2,073 to 2,219 µs on `main` and 2,041 to 2,160 µs on the
branch. Every run reports no Late Chunk. A free frame now checks the
Handles of every drawn Chunk's Placements, a lookup or two each, in place of
writing them.

## M4 exit, the bench rerun (2026-11-11, #672)

**Verdict.** With #743, #744 and #755 fixed, `world`'s frames meet M4's
frame criterion on the bench segment. CPU p99 reads 2.30 to 2.37 ms
against 6 ms. The CPU maximum reads 11.2 ms in the best round, against
16,667 µs. GPU p99 reads 7.43 to 7.71 ms, the GPU maximum 11.8 ms in the
best round, and ADR 0019's gate p99 2.80 to 3.05 ms. Two criteria moved
by the owner's
[decision](https://github.com/gariasf/praxis/issues/672#issuecomment-6798647738).
Criterion 7's N moves from 8 to 10: every ordinary load is traced within 7
frames, but the changes of the first frame after the hold wait 9 to 10,
queued behind the arrival's own static TLAS build. Criterion 5's clause, that every frame of
the hold meets criterion 1, is accepted as failing in some runs: the
arrival frame reads 10.0 to 18.0 ms in three probe runs, most of it in
`stream_chunks` (#773).
The hold itself, 26.1 to 33.6 ms, stays within its 50 ms. No Budget is
newly breached. Of `town`'s lines already over theirs, the GPU frame and
gate p99 fell, and the GPU frame maximum and gate median rose by under
1.1%.
The top three offenders are `town`'s GPU frame and gate (#602), the Fast
travel's arrival frame (#773) and the traversal's slowest frames, which
write every loaded Chunk's Instances again after a pool frees (#776).

Apple M4 Pro, macOS 27.2.1, wgpu 30.0.1 on Metal, a release build of
`926ba9a2`. The engine is identical at `efa518bc`, as the commits between
change only tests, docs and the sweep script. `praxis bench <dir>
--no-publish` ran at 2560×1440 with 4x MSAA, 248 warm-up and 1,800
measured frames per scene (`world` 3,352), rays on then off, under
`caffeinate -dims`, on AC power, with no other praxis process. Three
rounds of every scene started at 13:46, 13:50 and 13:56 UTC. Each started
once preflight had read quiet four times in a row: one-minute loads of
1.31, 1.41 and 1.45, and a GPU load of 1%. Rounds 1 and 3 stamp every
scene quiet but `world`, whose GPU frame p95 reads 1.135 to 1.138 times
its median. That is the path's nature, #729. Round 2 also stamps
normal-tangent and uv-grid not quiet, at 1.15 and 1.18.

The Baselines are round 1's, all twelve scenes from one run. It is one
of the two rounds where every scene but `world` stamps quiet, and the
middle round on `world`'s CPU p99 and maximum. Against the Baselines
before, the only counter-frame counters that moved are `heap_allocations`
and `tlas_build_allocations`, each lower (`town` and `world` 10,510 to
10,473 and 10,082 to 10,071). `world`'s measured frames moved more:
- `frames_until_traced` from 6 to 9 and `late_mips` from 50 to 65;
- `gpu_memory_bytes` from 1,322,637,104 to 970,313,888, as `texture_pool`
  fell from 363,331,584 to 16,515,072 since #743;
- `resident_tails` from 22,114,248 to 16,607,544 and `bytes_read` from
  25,073,563 to 27,994,879;
- `instances_drawn` from 10,957 to 10,961 and `triangles_drawn` from
  135,064 to 135,198.

### Measurements

The three rounds, against the Baselines recorded at the exit's first pass:

| Scene | CPU median µs | CPU p99 µs | GPU frame median µs | GPU frame p99 µs | Gate median µs | Shadow-ray time median µs | Dynamic TLAS CPU median µs | CPU / GPU Baseline before, µs |
|---|---|---|---|---|---|---|---|---|
| crowd | 682.2 / 723.6 / 686.2 | 895.0 / 860.7 / 868.3 | 3,765.9 / 3,769.5 / 3,767.2 | 4,003.3 / 4,039.1 / 3,934.3 | 1,287.8 / 1,294.4 / 1,290.3 | 2,152.0 / 2,148.2 / 2,150.3 | 239.9 / 259.0 / 237.8 | 785.5 / 3,765.0 |
| far-coplanar | 209.0 / 208.2 / 208.9 | 301.6 / 290.0 / 317.2 | 2,612.3 / 2,617.0 / 2,616.1 | 2,638.3 / 2,677.3 / 2,640.7 | 726.9 / 728.3 / 725.8 | 1,561.4 / 1,565.0 / 1,566.7 | 0.1 / 0.1 / 0.1 | 237.3 / 2,612.1 |
| helmet | 183.7 / 190.8 / 188.7 | 375.5 / 386.0 / 380.5 | 6,611.0 / 6,682.0 / 6,612.2 | 6,917.3 / 6,977.8 / 6,915.2 | 1,224.9 / 1,224.5 / 1,226.8 | 5,061.7 / 5,133.0 / 5,060.6 | 0.1 / 0.1 / 0.1 | 189.2 / 6,687.3 |
| minification | 194.8 / 196.0 / 198.4 | 314.7 / 355.6 / 297.8 | 3,013.4 / 3,003.4 / 2,996.8 | 3,035.0 / 3,252.4 / 3,082.7 | 845.5 / 847.8 / 845.3 | 1,843.9 / 1,832.5 / 1,827.6 | 0.1 / 0.1 / 0.1 | 201.1 / 2,992.8 |
| normal-tangent | 183.8 / 182.4 / 186.1 | 281.8 / 288.5 / 294.5 | 3,691.8 / 3,712.6 / 3,694.4 | 3,963.5 / 4,301.0 / 3,976.1 | 824.8 / 828.2 / 823.5 | 2,542.9 / 2,555.9 / 2,546.7 | 0.1 / 0.1 / 0.1 | 188.3 / 3,675.5 |
| orrery | 380.9 / 365.3 / 368.2 | 482.1 / 471.5 / 472.6 | 2,922.2 / 2,918.0 / 2,924.7 | 3,089.6 / 3,086.3 / 3,093.1 | 639.7 / 640.3 / 643.4 | 1,958.7 / 1,951.5 / 1,957.1 | 199.1 / 185.7 / 187.0 | 371.3 / 2,920.5 |
| pbr-sweep | 182.5 / 188.2 / 185.0 | 299.9 / 359.2 / 303.8 | 3,887.6 / 3,893.8 / 3,886.7 | 4,029.0 / 4,023.9 / 4,021.0 | 778.7 / 782.3 / 782.0 | 2,782.2 / 2,780.7 / 2,778.1 | 0.1 / 0.1 / 0.1 | 187.8 / 3,864.1 |
| shadows | 195.5 / 199.5 / 200.0 | 371.5 / 370.3 / 361.7 | 4,112.7 / 4,141.0 / 4,139.4 | 4,405.8 / 4,422.8 / 4,417.2 | 867.9 / 867.8 / 867.7 | 2,920.8 / 2,948.8 / 2,947.7 | 0.1 / 0.1 / 0.1 | 199.9 / 4,139.2 |
| texture-wall | 186.2 / 191.8 / 181.9 | 248.8 / 267.4 / 233.5 | 2,286.1 / 2,287.0 / 2,285.3 | 2,343.9 / 2,306.6 / 2,304.0 | 613.5 / 611.8 / 611.0 | 1,348.5 / 1,351.0 / 1,350.2 | 0.1 / 0.1 / 0.1 | 195.8 / 2,284.5 |
| town | 1,437.9 / 1,502.7 / 1,466.4 | 1,870.2 / 1,885.8 / 1,884.8 | 19,990.3 / 20,007.2 / 19,992.4 | 20,871.9 / 20,465.6 / 20,434.0 | 8,579.6 / 8,574.2 / 8,580.1 | 10,909.8 / 10,924.4 / 10,909.3 | 672.5 / 700.3 / 681.8 | 5,310.4 / 20,000.0 |
| uv-grid | 193.6 / 188.2 / 184.7 | 346.5 / 261.2 / 277.2 | 2,936.5 / 2,940.3 / 2,920.5 | 3,018.6 / 3,495.7 / 3,088.2 | 768.5 / 767.6 / 771.1 | 1,844.1 / 1,847.5 / 1,824.8 | 0.1 / 0.1 / 0.1 | 196.8 / 2,920.1 |
| world | 1,492.4 / 1,476.1 / 1,487.5 | 2,310.8 / 2,368.9 / 2,302.9 | 4,863.7 / 4,847.4 / 4,857.6 | 7,475.7 / 7,430.5 / 7,708.3 | 1,294.5 / 1,293.3 / 1,293.4 | 2,669.7 / 2,678.5 / 2,691.5 | 680.0 / 662.1 / 673.1 | 4,112.3 / 4,857.5 |

`world`'s first round in full, its Baseline now, against the Baseline
before:

**world** on Apple M4 Pro, release, 2560x1440, 3352 measured frames; counters of frames 8..72

| Time, µs | Median | p95 | p99 | Maximum | Baseline median | Baseline p95 | Δ median | Ratio | Budget |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| CPU frame | 1,492.4 | 1,915.2 | 2,310.8 | 16,391.8 | 4,112.3 | 5,647.5 | -2,619.9 | 0.363 | 6,000.0 |
| Dynamic TLAS, CPU | 680.0 | 848.2 | 875.0 | 2,084.4 | 1,187.5 | 1,377.2 | -507.5 | 0.573 | 1,100.0 |
| GPU frame | 4,863.7 | 5,520.5 | 7,475.7 | 11,841.5 | 4,857.5 | 5,591.9 | +6.2 | 1.001 | 12,000.0 |
| Gate, rays off | 1,294.5 | 1,537.0 | 2,797.1 | 7,459.2 | 1,278.7 | 1,499.7 | +15.8 | 1.012 | 6,000.0 |
| Shadow-ray time | 2,669.7 | 3,526.4 | 5,268.8 | 9,526.1 | 2,596.5 | 3,286.7 | +73.1 | 1.028 | — |
| `bend_pass` | 0.0 | 0.0 | 0.0 | 0.0 | 0.0 | 0.0 | +0.0 | — | — |
| `blas_refit` | 0.0 | 0.0 | 0.0 | 0.0 | 0.0 | 0.0 | +0.0 | — | — |
| `culling_phase_one` | 192.8 | 240.2 | 257.2 | 2,689.1 | 194.0 | 243.2 | -1.2 | 0.994 | — |
| `culling_phase_two` | 150.9 | 174.8 | 187.1 | 456.5 | 150.4 | 174.9 | +0.5 | 1.003 | — |
| `depth_prepass` | 241.9 | 300.9 | 311.2 | 559.6 | 241.1 | 299.3 | +0.8 | 1.003 | — |
| `depth_pyramid_pass` | 210.1 | 216.1 | 221.2 | 515.2 | 210.1 | 215.8 | +0.0 | 1.000 | — |
| `dynamic_tlas_build` | 114.2 | 183.0 | 471.8 | 1,106.1 | 90.2 | 170.0 | +24.0 | 1.266 | 1,000.0 |
| `froxel_pass` | 9.6 | 10.1 | 10.4 | 74.8 | 10.0 | 62.2 | -0.5 | 0.954 | — |
| `lit_pass` | 560.5 | 652.5 | 1,066.9 | 4,473.6 | 576.3 | 807.9 | -15.8 | 0.973 | — |
| `phase_two_depth_pass` | 74.8 | 107.5 | 130.1 | 445.8 | 70.2 | 103.4 | +4.5 | 1.065 | — |
| `shadow_mask_pass` | 2,918.0 | 3,363.2 | 3,700.5 | 6,045.2 | 2,920.8 | 3,359.0 | -2.8 | 0.999 | — |
| `tonemapping_pass` | 367.0 | 377.3 | 434.2 | 2,665.7 | 368.2 | 377.0 | -1.2 | 0.997 | — |

The Budget column bounds the median and p99; the CPU and GPU frames' maximum answers to 16,667.0 µs.

Over its 3,352 measured frames, each round loaded 42 Chunks, none late,
with 65 late mips. The Fast travel's hold took 33.1 ms over 4 frames,
28.4 ms over 4 and 33.6 ms over 3.

### Against the Budgets and M4's criteria

- **Frames under streaming**, `world`'s segment. CPU p99 reads 2.30 to
  2.37 ms (38 to 39% of 6 ms). The CPU maximum reads 16.4, 11.2 and 19.2
  ms; the best round's, 11.2 ms, is 67% of 16,667 µs. GPU p99 reads 7.43
  to 7.71 ms, and the GPU maximum 11.8 to 12.0 ms. Gate p99 reads 2.80 to
  3.05 ms.
- **Where `world`'s slowest frames go.** Three more runs of the segment
  with a per-frame probe locate them. The arrival frame of the Fast travel
  reads 16.3, 10.0 and 18.0 ms of CPU, of which `stream_chunks` is 10.2,
  4.3 and 12.1 ms, `prepare_frame` 2.4 ms and `static_tlas_update` 1.5 to
  1.7 ms. Outside the hold, the slowest frames are Chunk loads at 7.9 to
  10.3 ms. The probe did not cover bench round 3, so its 19.2 ms maximum
  is not placed. `texture_pool` holds at 16,515,072 B through the hold, so no Texture
  class is created there. #773 takes the arrival frame.
- **Fast travel**: 33.1, 28.4 and 33.6 ms over 3 to 4 frames, within the
  50 ms recorded. In the probe, the arrival frame passes 16,667 µs in one
  run of three and comes within 0.4 ms of it in another. The owner
  accepted that clause as failing (#773).
- **Frames until traced**: 9, 9 and 8 in the rounds, and 9, 10 and 9 in
  the probe runs. In each probe run, 57 of 58 builds bring their changes
  in 2 to 7 frames, 4 at the median. The one over 7 is the third bound
  after the jump:
  - a build of 5.9 to 6.0 ms brings the hold's first changes in 2 to 3
    frames;
  - the arrival frame's own build, 18.7 to 19.6 ms on its worker, brings
    them in 7;
  - the changes of the first frame after the hold wait for that build,
    then for their own, 17.3 to 19.3 ms. They are traced in 9 to 10
    frames, at frames 1812 to 1814.

  N moves to 10.
- **The full traversal**: CPU frame p99 2,035.6 µs and maximum 11,386.9
  µs, GPU frame p99 4,853.7 µs and maximum 12,230.7 µs, 0 Late Chunks,
  230 late mips, the Fast travel's hold 11.9 ms over 3 frames.
- **GPU memory, 8 GB**: the full traversal peaks at 1,003,873,440 B
  (12.5%), each kind within its Budget. Meshes, Materials, Renderables
  and lights refused: 0, and no Chunk not loaded.
- **`town`**: GPU frame 19.99 to 20.01 ms (167%) and gate 8.57 to 8.58
  ms (143%), both #602. Its CPU frame reads 1.44 to 1.50 ms at the median
  against 5.31 ms before, and its dynamic TLAS line 0.67 to 0.70 ms
  against 1.19 ms, under its 1.1 ms ceiling since #744.
- **`world`'s dynamic TLAS** reads 0.66 to 0.68 ms on the CPU, under the
  same ceiling. Its GPU build pass reads 114.2 µs at the median against
  90.2 µs before, which `praxis compare` fails against that Baseline
  (+26.6%), within its 1,000 µs Budget. #744 measured 106 µs after its
  change and did not find why it grew.
- **Lines already over their Budget**: `town`'s GPU frame p99, 20,980.4 to
  20,871.9 µs, and its gate p99, 9,346.3 to 9,043.0 µs. Both fell.

| Traversal | Value |
|---|---:|
| CPU frame p99, µs | 2,035.6 |
| CPU frame maximum, µs | 11,386.9 |
| GPU frame p99, µs | 4,853.7 |
| GPU frame maximum, µs | 12,230.7 |
| Late Chunks | 0 |
| Late mips | 230 |
| Peak GPU memory, bytes | 1,003,873,440 |
| Fast-travel hold, ms | 11.9 |
| Fast-travel hold, frames | 3 |

| GPU memory kind | Peak, bytes | Budget, bytes |
|---|---:|---:|
| geometry_arenas | 83,886,072 | 83,886,080 |
| texture_pool | 33,292,288 | 4,294,967,296 |
| resident_tails | 33,389,880 | 268,435,456 |
| render_targets | 270,335,860 | 536,870,912 |
| acceleration_structures | 155,577,592 | 268,435,456 |
| staging | 199,623,276 | 268,435,456 |
| scene_and_pass_buffers | 227,768,472 | 234,881,024 |

### Top three offenders

Ranked by their share of the bound each breaches:

1. **`town`'s GPU frame, 20.0 ms, and gate, 8.6 ms** (167% and 143%):
   shadow rays and the triangles drawn, placed at M5's LOD. #602
2. **The Fast travel's arrival frame, 10.0 to 18.0 ms** in the probe (up
   to 108% of 16,667 µs), 4.3 to 12.1 ms of it in `stream_chunks`. Its
   long static TLAS build also holds the next loads to 9 to 10 frames.
   #773
3. **The traversal's slowest frames**, 11.4 ms at most, within 16,667 µs.
   #761 found that after a Mesh or Material pool frees an entry, prepare
   writes every loaded Chunk's Instances again: 252,490 of frame 15664's
   291,025, against 28,535 from its loads. #776

### Also seen

- `world`'s GPU p99 reads 7.43 to 7.71 ms against 6.46 ms in its
  Baseline before, and its gate p99 2.80 to 3.05 ms against 2.10. #744
  measured a smaller rise, to 6.40 to 6.95 ms, once the main thread
  outpaced the GPU, so that every frame queues behind the one before. It
  did not verify that cause on `world`, and neither does this run.
- minification's and uv-grid's culling phase one read 28.2 to 28.3 µs
  against their Baselines' 24.0 in round 1. `praxis compare` warns on it,
  and their GPU frames hold within 0.7%.
- The light scenes' CPU medians read 182 to 209 µs against 188 to 237 µs
  before.

## The traversal's slowest frames write every Chunk's Instances again after a pool frees (2026-11-11, #761)

**Summary.** The traversal's slowest CPU frame writes 291,025 Instances, of
which its four Chunk loads place 28,535. Another 252,490 are every loaded
Chunk's Placements and every free range's slots written again, because the
frame's loads freed 96 pool entries to make room and prepare answers any
free by writing every Instance again. `INSTANCES_PLACED_PER_FRAME` keeps
counting Placements: a frame's loads never wrote more than 100,036
Instances, under its 131,072, and what the rewrite writes grows with what
is loaded, not with what the frame loads. The rewrite's cost is #776's.

Apple M4 Pro, Metal, a release build of `39796ebb` with #753's per-frame
probe and a count of prepare's Chunk writes by source, one `praxis
traverse` run. The counts do not depend on load: frame for frame, the
Instances written match #755's three quiet runs on 28,866 to 28,911 of
their 28,925 frames. The others are the same loads landing a frame or two
apart, and loads whose frees fall on two adjacent frames in one run and on
one frame in another.

### Frame 15664, by source

| Source | Instances written |
|---|---:|
| Moving Instances, the flocks, which every frame writes | 10,000 |
| Placements of the four Chunks the frame loads, each loaded held, so with no Mesh | 28,535 |
| Placements of the eight drawn Chunks loaded before it, written again | 145,874 |
| Placements of the three held Chunks loaded before it, written again with no Mesh | 56,365 |
| Slots of the free ranges, written again with no Mesh | 50,251 |
| **The frame** | **291,025** |

The last three rows are the rewrite. `FramePreparer::prepare` sets
`rewrite_every_instance` whenever the Mesh and Material pools' frees have
moved since the last frame, since an Instance may then name an index whose
Mesh is gone. A free made to fit a load takes only an entry no loaded Chunk
uses, as each Chunk counts as a user of the Meshes and Materials its
Placements name, so none of the 252,490 Instances changed.

### Over the run

| Chunk writes of the 28,677 timed frames | Frames | Instances | Most in a frame |
|---|---:|---:|---:|
| Loads, as Chunks held ahead of the camera | 169 | 2,670,289 | 100,036 |
| Loads, drawn at once | 2 | 21,177 | 20,965 |
| Held Chunks crossing into the Load radius, written with their Meshes | 150 | 2,670,289 | 114,670 |
| Drawn Chunks crossing out of it, written with no Mesh | 152 | 2,652,058 | 111,607 |
| Ranges of unloaded Chunks, written with no Mesh | 187 | 2,677,988 | 103,140 |
| The rewrite after a pool's frees | 33 | 8,579,585 | 301,146 |

The 33 frames whose loads freed pool entries, 2 to 128 of them, are the 33
that wrote 200,000 Instances or more. In each of #755's quiet runs the two
sets are again one, of 35 to 37 frames: frees that fall on two adjacent
frames rewrite twice. Each of the 33 rewrites 204,839 to 301,146 Instances
beside at most 33,227 of its own. A frame without frees wrote at most
140,756 from Chunks.

### Without the rewrite

Three more runs of the probe, each interleaved with a run of a prototype in
it that leaves the Chunks' ranges and the free ranges unwritten after a
free. None of the six was quiet: the owner was at the machine, the gate of
four quiet preflight reads in a row stayed shut through the five minutes
given it before each run, and the one-minute load read 1.45 to 2.80 before
the runs and 2.48 to 4.15 after them. So no run's maximum is quoted (in the
prototype's third, a frame with no load read 111.7 ms, 105.6 of them in
`encode`), only the frames whose loads freed pool entries, whose medians one
disturbed frame does not move. Frame 15664 read 11.5 to 12.3 ms in #755's
quiet runs, against 12.10 and 12.93 ms in rounds 2 and 3 here.

| Rounds 1 / 2 / 3 | Every Instance written again, as `main` does | Chunks' ranges and free ranges left |
|---|---|---|
| Frames whose loads freed pool entries | 36 / 34 / 33 | 36 / 38 / 38 |
| Their CPU frame, median, ms | 6.01 / 5.91 / 6.00 | 2.10 / 2.14 / 2.30 |
| Their CPU frame, slowest, ms | 16.13 / 12.10 / 12.93 | 4.59 / 4.07 / 4.87 |
| Their `prepare_frame`, median, ms | 1.55 / 1.56 / 1.59 | 0.35 in each |
| Their `static_tlas_update`, median, ms | 1.56 / 1.50 / 1.64 | 0.01 in each |
| Their `upload`, median, ms | 0.78 / 0.74 / 0.81 | 0.15 / 0.15 / 0.16 |
| The frame of four loads and 96 frees, Instances written | 291,025 in each | 38,535 in each |
| Its CPU frame, ms | 16.13 / 12.10 / 12.93 | 3.94 / 4.07 / 4.10 |
| Instances written over the run | 306,738,966 / 306,314,665 / 306,031,386 | 297,461,801 / 297,461,801 / 297,471,801 |

Where no outside disturbance set it, the prototype's slowest frame read
7.11 and 8.16 ms and wrote no Chunk's Instances: a `dynamic_tlas` of 6.0 to
7.3 ms on a frame with no load, and frame 11984, whose two loads spend 4.4
to 4.7 ms in `stream_chunks`. Both are among the slowest frames of #755's
quiet runs, at 7.1 to 8.4 ms. The 56 frames that write 60,000 Instances or
more with no free, held Chunks crossing into the Load radius among them,
read 3.87 to 4.16 ms at the median.

### The cap stays on Placements

- A frame's loads write one Instance per Placement, so the cap already
  counts what they write, and it held: 100,036 at most.
- The rewrite is not the loads' work. It follows what is loaded and what
  was unloaded (up to 230,774 Placements and 269,155 free slots here), so
  a load held back for it would meet the same rewrite a frame later.
- The largest writes left are held Chunks crossing into the Load radius,
  up to 114,670 Instances in a frame with no load in it, which a cap on
  loads cannot reach either. Those frames stay within the Budgets. (Since
  2026-12-04, #1243, the cap also counts Chunks that start or stop
  drawing.)

## The traversal's CPU maximum: the frame staging grew on the frame (2026-11-11, #755)

**Summary.** The traversal's three slowest CPU frames grew the frame staging
mid-run, creating three mapped slots at 16 MiB, 32 MiB and the
66,541,092-byte bound on the frame (#753). The world's State now creates
them at the bound before its first frame, so no frame of `praxis traverse`
or of `world`'s bench creates staging: each run logs one resize, in
`state_init`. The traversal's CPU maximum fell from 24.2 to 48.2 ms to
10.3 to 13.0 ms. The slowest frame is the one that grew the slots to the
bound on `main`, now a Chunk-load frame whose `upload` is 1.1 to 1.2 ms.

Apple M4 Pro, Metal, release builds of `8f817893` (`main`) and of the
change, interleaved, each run after four quiet preflight reads in a row
(one-minute load 1.02 to 1.48, GPU load 0 to 2%, no busy process).

| `praxis traverse`, rounds 1 / 2 / 3 | `main` | This change |
|---|---|---|
| CPU frame maximum, µs | 29,855.5 / 24,163.3 / 48,234.0 | 12,960.9 / 12,717.8 / 10,327.2 |
| CPU frame p99, µs | 2,129.9 / 2,041.7 / 2,192.6 | 2,107.9 / 2,065.0 / 2,063.8 |
| GPU frame maximum, µs | 9,406.5 / 9,503.5 / 10,972.7 | 10,939.6 / 9,596.0 / 9,302.6 |
| Peak GPU memory, bytes | 1,003,873,440 in each | 1,003,873,440 in each |
| Late Chunks | 0 | 0 |
| Frame staging resizes logged | 5 in each | 1 in each, in `state_init` |

The peak is unchanged because every traversal reached the bound before.
`world`'s bench created four States and logged four resizes, each in `state_init`.

Three more runs of the change with #753's per-frame probe name the slowest
frames:

| Frame | CPU, ms | `prepare_frame` | `static_tlas_update` | `stream_chunks` | `upload` | Chunks loaded | Instances written | On `main` |
|---:|---:|---:|---:|---:|---:|---:|---:|---|
| 15664 to 15665 | 11.48 to 12.27 | 3.87 to 4.63 | 2.64 to 3.83 | 1.85 to 1.94 | 1.14 to 1.18 | 4 | 291,025 | the resize to the bound |
| 13492 to 13493 | 8.47 to 8.86 | 2.75 to 2.83 | 1.96 to 2.22 | 1.39 to 1.44 | 0.96 to 1.17 | 2 | 246,705 | the resize to 32 MiB |
| The third slowest | 7.69 to 8.39 | | | | | 0 to 3 | 10,000 to 316,506 | Chunk loads, or no load |

The two frames that grew the staging on `main` carried more Chunk-load work
than the 7.3 to 8.0 ms frames #753 listed after them: frame 15664 writes
291,025 Instances from four Chunks. Its four loads place 28,535 of them;
the section above accounts for the rest.

## `world`'s slowest frames: whole Textures read on the main thread, and an arrival placed at once (2026-11-09, #743)

**Summary.** A Texture class's creation costs under 0.1 ms; it only
coincided with `world`'s two slowest frames. The frame read as a class
opening loaded one Chunk whose 17 facade Textures had been claimed by a
load still in flight, so the main thread read each whole, mips and all,
and wrote 95 MB. The Fast travel's arrival loaded nine Chunks in one frame,
262,212 Instances, and grew the frame staging's slots. A Texture read on
the main thread for a Chunk is now its Resident tail, and a frame's Chunk
loads place at most 131,072 Instances.

Apple M4 Pro, Metal, a release build of `d635a561` with a probe (`tracing`
lines around each step and the per-frame Frame stats of `bench::run`),
`praxis bench <dir> --no-publish world`, while Bitdefender held 55 to 88%
of a core and the one-minute load sat at 3.8 to 7.7: the steps' sizes are
measured, their exact times indicative.

### A class creation, by step

| Step | CPU | Where |
|---|---:|---|
| `create_material_texture`, the whole array, 2,048² BC7 of 12 mips, 1 to 32 slices (5.6 to 179 MB) | 7 to 96 µs | `stream_chunks` |
| Its `D2Array` view | 0.4 to 10 µs | `stream_chunks` |
| The material bind group rebuilt at 14 to 24 classes | 29 to 93 µs | `render` |
| The Texture's push, its staging writes included, into a class it opens | 0.49 to 1.65 ms | `stream_chunks` |
| The frame's submit, first use of the new arrays | 1.33 to 1.37 ms, against 0.54 to 0.60 ms in the five frames before | `submit` |

The rest of the frame's 24 to 30 ms of `stream_chunks` was one Chunk's
load, 23.5 to 31.6 ms: 17 Textures that a Chunk still on the IO pool had claimed, each read
and decoded whole on the main thread in 0.73 to 1.19 ms, then written with
every mip, 95,394,368 bytes, into the classes of their whole chains, which
those writes opened. Read as the IO pool reads them, their Resident tails
take 0.19 to 0.29 ms each and the frame 10.7 ms, and `texture_pool` stays
far under `main`'s peak on the segment (the rounds below), as mip
streaming brings in only the mips Placements need.

### The arrival frame, by stage

| Stage | CPU, ms | What |
|---|---:|---|
| `upload` | 21.7 | The frame staging's three slots replaced at 66,541,092 bytes for a 33,563,360-byte upload: 12.3 to 21.1 ms, wgpu-core zero-filling each new mapped buffer; the copy 0.5 to 4.2 ms |
| `static_tlas_update` | 7.0 | The entry changes of 262,212 Instance writes |
| `prepare_frame` | 6.0 | Those writes |
| `stream_chunks` | 8.8 | Nine Chunk loads, 3.7 ms, and mips, 2.8 ms |

The nine Chunks' reads came back in one frame and wrote 2.2 MB between
them, so the load bytes held none back. Capped at 131,072 Instances, they
load over the hold's frames: the upload stays within the slots' 32 MiB,
and no frame of the segment passed 12.6 ms in the probe's run; over the
quiet rounds below, the hold's slowest frame read 15.7 to 17.2 ms.

### Three interleaved quiet rounds against `main`

Release builds of `main` at `02a57662` and of this change on it, each
with the per-frame probe, `praxis bench <dir> --no-publish world` then
`praxis traverse`, interleaved over three rounds under `caffeinate -dims`
on AC power, 2026-11-10. Each run started after four quiet preflight reads
in a row, at a one-minute load of 1.14 to 1.40 and a GPU load of 0 to 2%,
with no busy process at either end. Their records stamp
`quiet: false`: `world`'s GPU frame p95, 1.13 to 1.18 times its median, was
over `QUIET_P95_OVER_MEDIAN` however quiet the machine, as the stamp judged
it until 2026-11-11 (#729). The bench rows are
`praxis report`'s, the traversal's its own table's, and the probe's from
its per-frame CSV.

| `praxis report`, `world` | Median | p95 | p99 | Maximum | Baseline median | Baseline p95 | Δ median | Ratio | Budget |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| CPU frame, `main`, round 1 | 1,460.6 | 1,808.5 | 2,271.7 | 34,246.9 | 4,112.3 | 5,647.5 | -2,651.8 | 0.355 | 6,000.0 |
| CPU frame, This change, round 1 | 1,477.7 | 1,827.0 | 2,330.9 | 17,238.3 | 4,112.3 | 5,647.5 | -2,634.7 | 0.359 | 6,000.0 |
| CPU frame, `main`, round 2 | 1,452.4 | 1,824.9 | 2,357.5 | 40,291.8 | 4,112.3 | 5,647.5 | -2,659.9 | 0.353 | 6,000.0 |
| CPU frame, This change, round 2 | 1,480.2 | 1,837.7 | 2,230.1 | 16,282.8 | 4,112.3 | 5,647.5 | -2,632.1 | 0.360 | 6,000.0 |
| CPU frame, `main`, round 3 | 1,450.9 | 1,835.6 | 2,334.1 | 37,857.7 | 4,112.3 | 5,647.5 | -2,661.4 | 0.353 | 6,000.0 |
| CPU frame, This change, round 3 | 1,463.3 | 1,857.0 | 2,216.7 | 15,667.0 | 4,112.3 | 5,647.5 | -2,649.0 | 0.356 | 6,000.0 |

| `praxis report`, `world` | Late Chunks | Fast-travel hold, ms | Fast-travel hold, frames |
|---|---:|---:|---:|
| `main`, round 1 | 0 | 46.4 | 3 |
| This change, round 1 | 0 | 30.8 | 3 |
| `main`, round 2 | 0 | 50.9 | 2 |
| This change, round 2 | 0 | 29.7 | 3 |
| `main`, round 3 | 0 | 15.8 | 2 |
| This change, round 3 | 0 | 29.5 | 3 |

| Per-frame probe, `world` | Hold frames | Slowest hold frame, µs | `texture_pool` peak, bytes |
|---|---:|---:|---:|
| `main`, round 1 | 3 | 34,246.9 | 363,331,584 |
| This change, round 1 | 3 | 17,238.3 | 33,292,288 |
| `main`, round 2 | 2 | 40,291.8 | 363,331,584 |
| This change, round 2 | 3 | 16,282.8 | 33,292,288 |
| `main`, round 3 | 2 | 3,384.7 | 203,948,032 |
| This change, round 3 | 3 | 15,667.0 | 33,292,288 |

| `praxis traverse` | CPU frame maximum, µs | Peak GPU memory, bytes | Late Chunks | Fast-travel hold, ms | Fast-travel hold, frames |
|---|---:|---:|---:|---:|---:|
| `main`, round 1 | 42,505.7 | 1,177,238,832 | 0 | 11.4 | 1 |
| This change, round 1 | 24,826.7 | 1,003,873,440 | 0 | 9.2 | 1 |
| `main`, round 2 | 37,753.0 | 1,177,238,832 | 0 | 12.1 | 1 |
| This change, round 2 | 27,258.0 | 1,003,873,440 | 0 | 17.3 | 2 |
| `main`, round 3 | 31,035.0 | 1,020,650,736 | 0 | 12.2 | 1 |
| This change, round 3 | 29,030.3 | 1,003,873,440 | 0 | 10.6 | 1 |

Rounds 2 and 3 hold every frame within 16,667 µs; round 1's slowest,
17,238.3 µs, is over it by 3%. In every round the slowest frame is the
hold's first loading frame, 9.8 to 11.5 ms of it `stream_chunks` and
2.4 ms `prepare_frame`. The frame after the hold read 3.5 to 4.7 ms,
against `main`'s 15.8 to 37.9 ms. `main`'s slowest frames read 30.3 to
36.7 ms of `stream_chunks` (rounds 1 and 2) and 17.8 ms of `upload`
(round 3). The
traversal's maximum is not split by frame here, as the probe covers the
bench alone.

## `world`'s CPU p99: each submit walked one dependency per static Instance (2026-11-09, #744)

**Verdict.** On wgpu-core 30.0.1, every submit that builds or binds a
static TLAS walked one dependency per static Instance, about 139,000 to
149,000 on `world`'s bench segment, and wgpu-hal added each to a new
Metal residency set. A static build's submit took 2,481 µs at the
median and the frame's own submit 1,949 µs, and a frame that submitted
a build read 6.58 ms of CPU against 3.93 ms for the others. The builds
were only the sharpest part of the p99: without their cost it still
read 5.88 ms, led by the frame's own submit. `vendor/wgpu-core` now
carries upstream's dedup [ref:wgpu-pr-9835], so each walk covers the 18
or 19 distinct BLASes: both submits read under 50 µs, and over three
interleaved quiet rounds `world`'s CPU p99 reads 2,345 to 2,574 µs
against 6,444 to 6,660 µs on `main`. `town`'s CPU frame falls from
5.39–5.80 to 1.55–1.56 ms at the median, and both scenes' dynamic TLAS
CPU lines fall under their 1.1 ms ceiling. When builds happen is
unchanged; the most frames a Chunk waited to be traced read 7 in every
round against 6, within N = 8 (Also seen). `world`'s GPU frame and gate
medians hold, but their p99s rise and its GPU maximum reaches 12.0 ms,
within criterion 1's bounds. Criterion 1 as a whole still fails on
`world`'s CPU maximum, 24.4 to 39.4 ms, which is #743's.

Apple M4 Pro, macOS 27.0.1, Metal, release builds of `main` at
`d635a561` and of this change on it. `praxis bench <dir> --no-publish
world town` at 2560×1440 with 4x MSAA, the builds interleaved over three
rounds, each run, the probes' included, started once preflight read
quiet four times in a row (one-minute loads 1.17 to 1.49, GPU load 1%),
under `caffeinate -dims`,
AC power, no other praxis process. The steps come from a measurement
patch, not committed, on each build: #672's per-frame dump of Frame
stats in `bench::run`, and timers in a copy of wgpu-core 30.0.1's
`Queue::submit`, with and without the dedup, around
`validate_command_buffer`, `set_acceleration_structure_dependencies` and
wgpu-hal's residency call inside it, `into_baked_commands`, which drops
the command buffer's dependency list, and the hal submit. Each probe ran
the segment once, quiet, and its frames' stages were read from a run
without the per-submit print. Medians over each probe run's frames past
the 248 warm-up frames, 3,354 or 3,355, 52 of which submit a build; the
reports' 3,352 measured frames end two frames sooner.

### A build frame, step by step

The main thread's stages, µs:

| Stage | Build frames, 30.0.1 | Other frames, 30.0.1 | Build frames, dedup | Other frames, dedup |
|---|---:|---:|---:|---:|
| `static_tlas_update` | 2,587.8 | 8.6 | 93.8 | 8.5 |
| `submit` | 1,951.0 | 1,978.0 | 47.2 | 43.9 |
| `dynamic_tlas` | 632.4 | 642.5 | 653.8 | 613.0 |
| `dynamic_tlas_submit` | 485.3 | 481.3 | 23.9 | 18.8 |
| `prepare_frame` | 343.5 | 328.5 | 331.1 | 326.4 |
| `encode` | 263.4 | 206.8 | 270.3 | 190.2 |
| `propagate_world_transforms` | 119.8 | 112.8 | 117.0 | 114.5 |
| `record_previous_world_transforms` | 42.0 | 41.0 | 38.4 | 38.3 |
| `upload` | 37.5 | 31.9 | 47.4 | 30.4 |
| `stream_chunks` | 23.0 | 19.6 | 20.9 | 16.1 |
| CPU frame | 6,580.9 | 3,929.9 | 1,697.2 | 1,423.5 |

Inside wgpu-core's `Queue::submit`, µs; each row is the median over the
submits of its own step, so the rows do not sum to the total:

| Step | Build's submit, 30.0.1 | Build's submit, dedup | Frame's submit, 30.0.1 | Frame's submit, dedup |
|---|---:|---:|---:|---:|
| Dependencies walked | 138,822 | 18 | 149,073 | 19 |
| Validation: each dependency's build checked, and for a build the TLAS's list replaced | 635.8 | 1.4 | 243.7 | 0.7 |
| `set_acceleration_structure_dependencies`, wgpu-core's walk: the call less its residency set | 244.1 | 1.9 | 260.6 | 0.3 |
| Its Metal residency set, one `addAllocation` per dependency [ref:wgpu-hal-30-metal-residency-per-submit] | 1,271.1 | 22.2 | 1,390.0 | 11.1 |
| Dropping the command buffer's list | 222.6 | 0.5 | 0.2 | 0.0 |
| The hal submit | 10.8 | 14.2 | 28.4 | 23.3 |
| Total | 2,481.1 | 49.5 | 1,949.4 | 45.8 |

The build's own submit is the whole difference between a build frame
and another: 2,481 of `static_tlas_update`'s 2,588 µs. The worker's time
on a build is the same on both, 9.6 and 9.5 ms at the median (4.9 to
16.8 ms), and the frame's `submit` stage now matches wgpu-core's
`Queue::submit`.

### Against `main`

From `praxis report` of each round, µs:

| Line | `main`, three rounds | Dedup, three rounds |
|---|---|---|
| `world` CPU frame median | 4,062.9 / 4,120.1 / 4,137.3 | 1,550.3 / 1,625.8 / 1,545.1 |
| `world` CPU frame p99 | 6,659.5 / 6,443.6 / 6,539.6 | 2,344.9 / 2,574.0 / 2,431.2 |
| `world` CPU frame maximum | 42,534.5 / 34,116.8 / 34,012.2 | 24,383.4 / 39,378.4 / 35,571.0 |
| `world` dynamic TLAS, CPU median | 1,267.8 / 1,296.7 / 1,319.0 | 764.8 / 809.0 / 763.2 |
| `world` GPU frame median | 4,845.2 / 4,851.7 / 4,851.6 | 4,838.8 / 4,838.3 / 4,846.7 |
| `world` GPU frame p99 | 6,175.9 / 6,200.6 / 6,200.7 | 6,954.8 / 6,403.7 / 6,892.0 |
| `world` GPU frame maximum | 9,715.0 / 10,695.4 / 10,827.7 | 11,954.8 / 11,927.3 / 12,008.5 |
| `world` gate p99 | 2,001.5 / 1,857.1 / 1,797.0 | 3,161.9 / 2,799.0 / 2,813.7 |
| `world` frames until traced, most | 6 / 6 / 6 | 7 / 7 / 7 |
| `town` CPU frame median | 5,796.8 / 5,393.8 / 5,431.1 | 1,561.8 / 1,549.2 / 1,549.8 |
| `town` CPU frame p99 | 9,596.5 / 5,888.0 / 6,083.3 | 1,968.5 / 2,000.6 / 1,957.8 |
| `town` dynamic TLAS, CPU median | 1,468.8 / 1,323.3 / 1,338.2 | 811.5 / 799.6 / 802.7 |
| `town` GPU frame median | 20,063.8 / 20,009.3 / 20,014.0 | 20,001.2 / 19,988.1 / 19,972.0 |

`world`'s middle round in full, the dedup's:

| Time, µs | Median | p95 | p99 | Maximum | Baseline median | Baseline p95 | Δ median | Ratio | Budget |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| CPU frame | 1,625.8 | 2,003.1 | 2,574.0 | 39,378.4 | 4,112.3 | 5,647.5 | -2,486.5 | 0.395 | 6,000.0 |
| Dynamic TLAS, CPU | 809.0 | 931.3 | 998.0 | 2,327.5 | 1,187.5 | 1,377.2 | -378.5 | 0.681 | 1,100.0 |
| GPU frame | 4,838.3 | 5,498.5 | 6,403.7 | 11,927.3 | 4,857.5 | 5,591.9 | -19.1 | 0.996 | 12,000.0 |
| Gate, rays off | 1,288.3 | 1,528.0 | 2,799.0 | 7,409.1 | 1,278.7 | 1,499.7 | +9.6 | 1.008 | 6,000.0 |
| Shadow-ray time | 2,607.8 | 3,487.5 | 4,520.8 | 9,580.9 | 2,596.5 | 3,286.7 | +11.3 | 1.004 | — |

`praxis compare` adds two warnings beside the Budget failures `main` has
too (`town`'s GPU frame and gate, #602; `world`'s CPU maximum, #743):
`world`'s `dynamic_tlas_build` pass at 106.4 to 106.9 µs against its
Baseline's 90.2 (`main` 88.5 to 89.3) and `phase_two_depth_pass` 6 to 8%
over its Baseline. No counter rises; two fall, in the counter frames:
`heap_allocations` from 10,510 to 10,473 a frame and
`tlas_build_allocations` from 10,082 to 10,071. Every Reference scene's
gallery image is identical to `main`'s, no channel of any pixel
differing.

### Why the submit, not fewer builds

Published practice rebuilds the whole TLAS every frame, on an async
queue where there is one (Epic, Frostbite, Ubisoft), and spreads BLAS
work over frames (Battlefield V); a rebuild every frame takes each
change as it comes, so none of it batches builds, and the spare TLAS
rebuilt off the frame that Praxis swaps in is Ize, Wald and Parker's
(`docs/research/acceleration-structures-for-streamed-worlds.md`,
techniques 1 to 6 and its published costs). The cost here was not the
builds' count: in #672's
three probe runs and this one, with every build's own cost taken out of
its frame, the p99 still reads 5.88 to 6.09 ms, led by the frame's own
submit, which no build schedule touches. Merging each of the six pairs
of builds three to five frames apart, the cheapest change to the
schedule, modelled by taking the second build's `static_tlas_update` out
of its frame, leaves 6.17 to 6.38 ms. With the dedup a build frame costs about 270 µs more than
another, so the schedule stays as it is.

### Also seen

- `world`'s GPU frame p99 rises to 6.40–6.95 ms from 6.18–6.20, its
  maximum to 11.9–12.0 ms from 9.7–10.8, and its gate p99 to 2.80–3.16
  ms from 1.80–2.00, with every median unchanged; all within M4's
  criterion 1. The slow GPU frames no longer follow builds: in the
  probe runs, 19 of `main`'s 25 GPU frames over 6.5 ms fell within
  three frames after a build's submit, and 5 of the dedup's 33. The main
  thread now finishes a frame in about 1.4 ms against the GPU's 4.85, so
  every frame queues behind the one before, which #378 found grows
  `town`'s GPU frame by 1.1 ms once its CPU frame outpaced its GPU. This
  note does not verify that cause on `world`, nor why the dynamic TLAS's
  build pass reads 17 µs more.
- The most frames a Chunk waited to be traced read 7 against 6 in each
  round, with the worker's time per build unchanged. It is the tail: in
  the probe runs, `main`'s builds brought changes traced in 2 to 6
  frames, the dedup's in 2 to 7, 4 at the median on both, and 1 to 2 of
  the dedup's 52 at 7; #672's exit read 7 on `main` in one round of
  three. This note does not find why the tail grows a frame.
- The Fast travel's hold read 36.9, 16.2 and 45.2 ms over 2 to 3 frames
  against `main`'s 21.6, 13.6 and 28.6 ms in the same rounds, within
  criterion 5's 50 ms; `main` read 13.7 to 46.0 ms over the runs that set
  that figure.

## M4 exit (2026-11-09, #672)

**Verdict.** `world`'s CPU frame fails M4's frame criterion on its bench
segment in every round: its p99 reads 6.55 to 6.81 ms against 6 ms, and
its maximum 26.3 to 35.8 ms against 16,667 µs. The maximum is the frame
that opens Texture classes and the Fast travel's arrival (#743); the p99
is the frames that submit a static TLAS build (#744). The arrival frame
also fails the Fast travel criterion's clause that every frame of the
hold meets the frame criterion, though the hold itself, 29.0 to 45.1 ms,
stays within its 50 ms. A newly loaded Chunk was traced within N = 6
frames in two rounds and within 7 in the third. Its GPU frame, p99 6.31
to 6.60 ms and maximum 10.7 to 11.5 ms, and ADR 0019's gate, p99 2.10 to
2.16 ms, hold. No Budget is newly breached: every line over its Budget
was over it in the Baselines before, though four of them moved further
over (below). The top three offenders are `world`'s CPU maximum (#743),
`town`'s GPU frame and gate (#602) and `world`'s CPU p99 (#744).

Apple M4 Pro, macOS 27.0.1, wgpu 30.0.1 on Metal, a release build of
`99409bc8`: `main` at `ebf2bd3e` plus the traversal's table of each kind
of GPU memory and ADR text, the engine unchanged. `praxis bench <dir>
--no-publish` at 2560×1440 with 4x MSAA, 248 warm-up and 1,800 measured
frames per scene (`world` 3,352), rays on then off, under `caffeinate
-dims`, AC power, battery charged, no other praxis process. Three rounds
of every scene, started at 17:02, 17:17 and 17:36 UTC, each once
preflight read quiet four times in a row: one-minute loads of 1.24, 1.26
and 1.30 and GPU loads of 2, 3 and 1% in the Provenance. A round at
17:07 is left out: a virtual machine held 74 to 270% of a core
and Spotlight's import 65% during it, and three light scenes' CPU
frames read 11 to 38% over their Baselines. Every scene of the kept
rounds is stamped quiet but `world`, whose GPU frame p95 over median,
1.15 to 1.18, passes the rule's 1.06 because its path flies from a
settlement out over sparse land; its Baseline before read 1.14. The
Baselines are the second kept round's, all twelve scenes from one run,
the middle round on `world`'s and `town`'s CPU p99 and `world`'s
maximum. The llvmpipe Baselines are CI's `bench-publish` artifact from
[run 42671609580](https://github.com/gariasf/praxis/actions/runs/42671609580)
(PR #745), every counter they held before identical.

### Measurements

The three kept rounds, against the Baselines recorded before this exit:

| Scene | CPU median µs | CPU p99 µs | GPU frame median µs | GPU frame p99 µs | Gate median µs | Shadow-ray time median µs | Dynamic TLAS CPU median µs | CPU / GPU Baseline before, µs |
|---|---|---|---|---|---|---|---|---|
| crowd | 779.4 / 785.5 / 789.8 | 986.5 / 1,005.0 / 982.8 | 3,763.6 / 3,765.0 / 3,762.8 | 4,133.4 / 4,133.4 / 4,055.7 | 1,303.5 / 1,292.2 / 1,291.1 | 2,139.3 / 2,143.5 / 2,143.2 | 323.4 / 325.8 / 327.0 | 821.4 / 3,768.1 |
| far-coplanar | 241.7 / 237.3 / 244.8 | 333.8 / 305.1 / 373.8 | 2,636.5 / 2,612.1 / 2,619.9 | 2,716.2 / 2,648.8 / 2,678.3 | 728.2 / 727.9 / 728.3 | 1,584.2 / 1,560.4 / 1,568.1 | 0.1 / 0.1 / 0.1 | 243.5 / 2,614.0 |
| helmet | 192.0 / 189.2 / 198.1 | 416.8 / 372.1 / 485.3 | 6,608.2 / 6,687.3 / 6,687.8 | 7,358.0 / 7,515.5 / 7,499.1 | 1,224.5 / 1,224.9 / 1,222.5 | 5,059.4 / 5,138.2 / 5,141.0 | 0.1 / 0.1 / 0.1 | 198.5 / 6,619.2 |
| minification | 207.6 / 201.1 / 206.7 | 313.3 / 299.2 / 316.6 | 2,992.8 / 2,992.8 / 2,994.3 | 3,105.2 / 3,025.2 / 3,025.5 | 846.6 / 845.8 / 847.8 | 1,822.4 / 1,823.4 / 1,822.8 | 0.1 / 0.1 / 0.1 | 207.7 / 2,995.0 |
| normal-tangent | 194.5 / 188.3 / 195.2 | 255.6 / 262.5 / 290.5 | 3,676.1 / 3,675.5 / 3,700.1 | 4,085.8 / 4,124.2 / 4,155.2 | 825.9 / 825.2 / 823.3 | 2,525.9 / 2,526.2 / 2,553.6 | 0.1 / 0.1 / 0.1 | 192.2 / 3,689.7 |
| orrery | 379.3 / 371.3 / 385.8 | 488.9 / 453.8 / 583.4 | 2,918.5 / 2,920.5 / 2,920.5 | 3,092.7 / 3,109.5 / 3,081.9 | 641.5 / 640.2 / 639.4 | 1,952.5 / 1,955.9 / 1,957.1 | 187.2 / 187.5 / 193.6 | 379.8 / 2,918.3 |
| pbr-sweep | 193.8 / 187.8 / 193.6 | 318.5 / 281.8 / 312.8 | 3,860.1 / 3,864.1 / 3,887.4 | 3,979.3 / 4,063.6 / 4,011.0 | 781.8 / 781.7 / 782.2 | 2,750.0 / 2,758.9 / 2,778.8 | 0.1 / 0.1 / 0.1 | 197.5 / 3,900.4 |
| shadows | 211.0 / 199.9 / 210.1 | 330.8 / 301.2 / 388.8 | 4,116.9 / 4,139.2 / 4,138.7 | 4,625.1 / 4,662.1 / 4,615.7 | 869.2 / 866.1 / 868.9 | 2,924.2 / 2,948.8 / 2,945.6 | 0.1 / 0.1 / 0.1 | 210.9 / 4,139.7 |
| texture-wall | 199.4 / 195.8 / 199.2 | 317.0 / 249.0 / 309.6 | 2,304.4 / 2,284.5 / 2,302.3 | 2,323.5 / 2,302.2 / 2,323.8 | 609.4 / 610.2 / 609.0 | 1,371.0 / 1,350.2 / 1,368.5 | 0.1 / 0.1 / 0.1 | 202.3 / 2,285.9 |
| town | 5,324.7 / 5,310.4 / 5,359.9 | 5,957.5 / 6,194.4 / 6,209.8 | 20,002.3 / 20,000.0 / 19,989.3 | 20,906.6 / 20,980.4 / 20,964.9 | 8,627.0 / 8,573.1 / 8,583.4 | 10,822.2 / 10,916.5 / 10,892.8 | 1,180.9 / 1,186.2 / 1,196.1 | 5,541.0 / 20,008.0 |
| uv-grid | 201.0 / 196.8 / 197.1 | 360.3 / 245.5 / 285.4 | 2,927.0 / 2,920.1 / 2,938.2 | 3,012.4 / 2,941.8 / 2,956.1 | 765.7 / 773.8 / 770.3 | 1,839.8 / 1,821.1 / 1,842.7 | 0.1 / 0.1 / 0.1 | 198.9 / 2,929.0 |
| world | 4,114.5 / 4,112.3 / 4,132.3 | 6,548.7 / 6,704.6 / 6,810.4 | 4,894.0 / 4,857.5 / 4,874.0 | 6,603.6 / 6,456.0 / 6,306.5 | 1,277.7 / 1,278.7 / 1,282.5 | 2,598.8 / 2,596.5 / 2,579.5 | 1,192.3 / 1,187.5 / 1,205.8 | 3,914.3 / 4,849.5 |

`world`'s second kept round in full, its Baseline now, against the
Baseline before:

**world** on Apple M4 Pro, release, 2560x1440, 3352 measured frames; counters of frames 8..72

| Time, µs | Median | p95 | p99 | Maximum | Baseline median | Baseline p95 | Δ median | Ratio | Budget |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| CPU frame | 4,112.3 | 5,647.5 | 6,704.6 | 34,113.5 | 3,914.3 | 5,189.9 | +198.0 | 1.051 | 6,000.0 |
| Dynamic TLAS, CPU | 1,187.5 | 1,377.2 | 1,427.0 | 2,016.8 | 1,124.1 | 1,263.0 | +63.4 | 1.056 | 1,100.0 |
| GPU frame | 4,857.5 | 5,591.9 | 6,456.0 | 11,458.3 | 4,849.5 | 5,546.5 | +7.9 | 1.002 | 12,000.0 |
| Gate, rays off | 1,278.7 | 1,499.7 | 2,102.5 | 7,775.5 | 1,290.7 | 1,627.2 | -12.0 | 0.991 | 6,000.0 |
| Shadow-ray time | 2,596.5 | 3,286.7 | 4,063.4 | 8,968.8 | 2,435.1 | 3,211.4 | +161.5 | 1.066 | — |
| `bend_pass` | 0.0 | 0.0 | 0.0 | 0.0 | 0.0 | 0.0 | +0.0 | — | — |
| `blas_refit` | 0.0 | 0.0 | 0.0 | 0.0 | 0.0 | 0.0 | +0.0 | — | — |
| `culling_phase_one` | 194.0 | 243.2 | 255.3 | 2,729.5 | 194.1 | 242.9 | -0.1 | 1.000 | — |
| `culling_phase_two` | 150.4 | 174.9 | 184.5 | 911.1 | 148.3 | 174.8 | +2.1 | 1.014 | — |
| `depth_prepass` | 241.1 | 299.3 | 310.9 | 509.9 | 241.3 | 299.8 | -0.2 | 0.999 | — |
| `depth_pyramid_pass` | 210.1 | 215.8 | 222.1 | 361.7 | 208.5 | 214.7 | +1.5 | 1.007 | — |
| `dynamic_tlas_build` | 90.2 | 170.0 | 904.9 | 5,789.2 | 90.1 | 181.0 | +0.1 | 1.001 | 1,000.0 |
| `froxel_pass` | 10.0 | 62.2 | 76.9 | 135.2 | 10.0 | 60.6 | +0.0 | 1.004 | — |
| `lit_pass` | 576.3 | 807.9 | 882.3 | 1,883.6 | 579.8 | 795.5 | -3.5 | 0.994 | — |
| `phase_two_depth_pass` | 70.2 | 103.4 | 115.0 | 592.4 | 70.0 | 104.0 | +0.3 | 1.004 | — |
| `shadow_mask_pass` | 2,920.8 | 3,359.0 | 3,406.2 | 4,354.1 | 2,916.5 | 3,349.9 | +4.2 | 1.001 | — |
| `tonemapping_pass` | 368.2 | 377.0 | 411.4 | 1,237.8 | 368.2 | 377.5 | -0.1 | 1.000 | — |

Over its 3,352 measured frames it loaded 42 Chunks, none late, with 50 late mips;
the Fast travel's hold took 43.5 ms over 2 frames, and the most frames a
loaded Chunk waited to be traced was 6.

### Against the Budgets and M4's criteria

- **Frames under streaming**, `world`'s segment: CPU p99 6.55 to 6.81
  ms (109 to 114% of 6 ms) and maximum 26.3 to 35.8 ms (158 to 215% of
  16,667 µs) in every round; GPU frame p99 6.31 to 6.60 ms, maximum 10.7
  ms in the best round; gate p99 2.10 to 2.16 ms.
- **Where `world`'s CPU frame goes**, from a per-frame probe of three
  more runs of the segment: frame 1713 opens two Texture classes, 170.7
  MB of `texture_pool` in one frame, inside 29.4 to 30.1 ms of
  `stream_chunks`; the Fast travel's arrival frame reads 17.2 to 35.3
  ms, from another class or from its upload and prepare. The 52 static
  TLAS builds in each run's measured frames take 5.2 to 18.6 ms each on
  their worker, apart from the frame as Frame stats count it, so no build
  falls on the critical path; but the frames that submit them read 0.3
  to 4.5 ms of `static_tlas_update` and up to 3.6 ms of `submit`; 32 of
  them pass 6 ms, and without them the p99 reads 5.9 to 6.1 ms.
- **Fast travel**: 29.0, 43.5 and 45.1 ms over 2 to 3 frames, within
  the 50 ms recorded; but the frames of a 43.5 ms hold over 2 frames
  cannot all meet 16,667 µs, and the probe's held arrival frame read
  17.2 and 27.6 ms of CPU: #743.
- **Frames until traced**: 6, 6 and 7 against N = 6; the third round's
  7 is the first over it in seven runs of the segment.
- **The full traversal**: CPU frame p99 5,892.0 µs and maximum 44,024.5
  µs, GPU frame p99 4,937.7 µs and maximum 10,510.5 µs, 0 Late Chunks,
  the Fast travel's hold 11.2 ms over 1 frame.
- **`town`**: GPU frame 19.99 to 20.00 ms (167%) with a maximum of 21.4
  to 21.6 ms, gate 8.57 to 8.63 ms (143 to 144%), both #602; CPU frame 5.31 to
  5.36 ms at the median, under 6 ms again, and 5.96 to 6.21 ms at p99,
  over in two rounds; its dynamic TLAS line 1.18 to 1.20 ms, over 1.1
  ms, #603.
- **`world`'s dynamic TLAS**, 1.19 to 1.21 ms, over the same 1.1 ms
  ceiling, from #603's wgpu-core bookkeeping.
- **GPU memory, 8 GB**: the full traversal peaks at 1,087,759,920 B
  (13.6%), each kind within its Budget, `geometry_arenas` filling its
  fixed Arenas to 8 bytes of it and `scene_and_pass_buffers` at 97%.
- **Lines already over their Budget that moved further over**, against
  the Baselines before: `world`'s CPU p99, 6,244.0 to 6,704.6 µs, and
  its dynamic TLAS line, 1,124.1 to 1,187.5 µs at the median; `town`'s
  GPU frame p99, 20,718.1 to 20,980.4 µs, and its gate p99, 9,055.8 to
  9,346.3 µs. Each is one of the tickets above.

### Top three offenders

Ranked by their share of the Budget each breaches:

1. **`world`'s CPU frame maximum, 26.3 to 35.8 ms** (158 to 215% of
   16,667 µs): Texture classes created whole inside one frame's
   `stream_chunks`, and the Fast travel's arrival frame. #743
2. **`town`'s GPU frame, 20.0 ms, and gate, 8.6 ms** (167% and 143 to 144%):
   shadow rays and the triangles drawn, placed at M5's LOD. #602
3. **`world`'s CPU frame p99, 6.55 to 6.81 ms** (109 to 114%): each
   static TLAS build's submit, on the main thread, 52 in the segment.
   #744

### Also seen

- texture-wall, M3.5's first offender (#183), now reads a GPU frame of
  2.28 to 2.30 ms, a gate of 0.61 ms and a CPU frame of 0.20 ms, since
  its Textures sit in texture arrays per Texture class.
- The crowd's bend pass reads 32.6 to 33.8 µs against its Baseline's
  29.7, and the helmet's lit pass 816 µs in two rounds against 744 to
  747; `world`'s Froxel pass read 28.3 µs in one round against 10.0 in
  the other two.
- The Chunk streamer's lead has not ratcheted: over a traversal with a
  probe on each load, 274 loads took 1 to 6 frames, so the lead stayed at
  its floor of 16 frames, and the traversal's peak GPU memory, 1,087,759,920
  B, sits inside the 1,020,650,736 to 1,177,238,832 B `main` read before
  the lead's change.

## M3.5 exit (2026-11-05, #528)

**Verdict.** Every scene's GPU frame and gate hold within 3.5% of the
Baselines M3.5 inherited, and no timed pass moved more than 5% since the
audit's frozen commit. The CPU lines rose instead: `town`'s CPU frame
now exceeds its 6 ms Budget at the median, 6.39 to 6.60 ms, and its
dynamic TLAS line its 1.1 ms ceiling, 1.17 to 1.23 ms, on a quiet
machine (#603). The top three offenders are texture-wall's gate and GPU
frame (#183), `town`'s GPU frame and gate (#602), and `town`'s CPU frame
(#603). Every timed pass is within 2x of its hardware floor or named
below.

Apple M4 Pro, macOS 27.0.1, wgpu 30.0.1 on Metal, release builds of
`39993033` for the first round and of `8a1bfc2c` for the others, whose
source differs only in comments and tests; the tree held further test,
comment and doc edits, so every Provenance reads `dirty`. `praxis bench
<dir> --no-publish` at 2560×1440 with 4x MSAA, 248 warm-up and 1,800
measured frames per scene, rays on then off, under `caffeinate -dims`,
AC power, battery charged, no other praxis process. Three rounds of
every scene, each started once preflight read quiet: 15:31, 16:24 and
16:46 UTC, at one-minute load averages of 1.35, 1.47 and 1.82 by
preflight (1.56, 1.47 and 1.82 in the Provenance, read as each bench
began) and GPU loads of 1, 2 and 0%. The load rose to about 3 during
each round from the bench's own threads, and Bitdefender's daemon read
20 to 150% of a core when sampled. Three earlier rounds started under
load (2.06 to 2.88, two of them with the GPU 86 to 92% busy from the
round before) and are left out; their CPU lines read up to 1.7 times the
first round's and their GPU frames up to 7% higher. Of the 33 runs kept,
24 are stamped quiet; the other nine fail only the p95 over median rule:
`town` and crowd in the first and last rounds, texture-wall in the
second and last, and shadows, minification and the orrery in the last.
The Baselines are the second round's, all eleven scenes from one run, so
they share a pass level (L3-L02), texture-wall's is its slow one
(L3-D08), and every scene but texture-wall is stamped quiet. No round
stamped all eleven quiet; this one has `town` and crowd quiet, which the
first round lacks, at the cost of texture-wall's p95 over median, 1.133.
The llvmpipe Baselines are CI's `bench-publish` artifact from [run
42058149199](https://github.com/gariasf/praxis/actions/runs/42058149199)
(PR #600), every counter identical to the ones before.

### Measurements

The three rounds' medians and p95s, against the Baselines recorded
before this exit:

| Scene | CPU median µs | CPU p95 µs | GPU frame median µs | Gate median µs | Shadow-ray time median µs | Dynamic TLAS CPU median µs | CPU / GPU Baseline before, µs |
|---|---|---|---|---|---|---|---|
| crowd | 935.2 / 922.9 / 959.3 | 1,167.5 / 1,032.6 / 1,188.6 | 3,758.1 / 3,754.9 / 3,758.9 | 1,253.3 / 1,252.2 / 1,252.5 | 2,171.6 / 2,170.0 / 2,174.5 | 378.3 / 369.4 / 389.0 | 744.5 / 3,747.5 |
| far-coplanar | 201.9 / 204.7 / 208.4 | 246.3 / 300.6 / 388.0 | 2,599.2 / 2,598.3 / 2,624.8 | 680.2 / 678.0 / 681.3 | 1,595.6 / 1,597.5 / 1,617.8 | 0.1 / 0.1 / 0.1 | 185.8 / 2,598.5 |
| helmet | 201.0 / 207.2 / 190.8 | 394.2 / 448.5 / 275.5 | 6,684.8 / 6,687.7 / 6,618.8 | 1,213.9 / 1,215.0 / 1,212.5 | 5,147.3 / 5,147.9 / 5,083.1 | 0.1 / 0.1 / 0.1 | 186.1 / 6,689.1 |
| minification | 211.8 / 213.2 / 222.6 | 342.7 / 460.8 / 505.7 | 3,002.3 / 3,006.1 / 3,008.5 | 840.9 / 847.0 / 838.0 | 1,838.2 / 1,834.0 / 1,846.8 | 0.1 / 0.1 / 0.1 | 192.7 / 3,003.5 |
| normal-tangent | 186.9 / 197.1 / 213.0 | 218.0 / 416.9 / 423.8 | 3,662.6 / 3,683.6 / 3,704.3 | 820.2 / 820.8 / 819.7 | 2,518.3 / 2,539.1 / 2,559.2 | 0.1 / 0.1 / 0.1 | 208.6 / 3,664.5 |
| orrery | 377.0 / 384.3 / 379.7 | 487.2 / 602.2 / 697.6 | 2,921.3 / 2,928.0 / 2,945.7 | 641.8 / 647.5 / 644.2 | 1,955.6 / 1,954.5 / 1,976.3 | 185.0 / 186.0 / 185.2 | 358.8 / 2,917.3 |
| pbr-sweep | 189.4 / 197.5 / 190.8 | 249.0 / 305.0 / 268.1 | 3,863.8 / 3,871.0 / 3,876.1 | 775.8 / 776.9 / 779.2 | 2,761.5 / 2,767.0 / 2,770.0 | 0.1 / 0.1 / 0.1 | 181.6 / 3,851.5 |
| shadows | 279.2 / 278.1 / 290.9 | 370.3 / 338.8 / 449.5 | 4,119.0 / 4,120.1 / 4,122.2 | 846.9 / 849.5 / 848.0 | 2,948.3 / 2,946.8 / 2,950.2 | 0.1 / 0.1 / 0.1 | 265.9 / 4,094.7 |
| texture-wall | 2,080.3 / 2,265.0 / 2,186.4 | 2,292.0 / 2,968.1 / 3,117.5 | 15,748.7 / 15,460.0 / 15,546.0 | 13,697.8 / 13,630.1 / 13,859.2 | 451.7 / 369.7 / 180.5 | 0.1 / 0.3 / 0.3 | 2,138.5 / 15,975.0 |
| town | 6,498.0 / 6,386.8 / 6,595.2 | 7,037.3 / 6,833.5 / 7,224.7 | 19,945.0 / 19,981.5 / 20,077.3 | 8,663.6 / 8,650.8 / 8,667.1 | 10,788.3 / 10,779.2 / 11,000.2 | 1,204.5 / 1,173.1 / 1,229.3 | 4,734.8 / 19,935.0 |
| uv-grid | 196.0 / 193.2 / 202.0 | 221.2 / 298.5 / 389.7 | 2,921.6 / 2,933.0 / 2,929.9 | 766.1 / 764.9 / 766.2 | 1,834.1 / 1,843.1 / 1,839.5 | 0.1 / 0.1 / 0.1 | 184.0 / 2,917.0 |

`town`'s second round in full, its Baseline now, against the Baseline
before:

**town** on Apple M4 Pro, release, 2560x1440, 1800 measured frames

| Time, µs | Median | p95 | Baseline median | Baseline p95 | Δ median | Ratio | Budget |
|---|---:|---:|---:|---:|---:|---:|---:|
| CPU frame | 6,386.8 | 6,833.5 | 4,734.8 | 5,088.3 | +1,652.0 | 1.349 | 6,000.0 |
| Dynamic TLAS, CPU | 1,173.1 | 1,325.5 | 1,097.4 | 1,181.7 | +75.7 | 1.069 | 1,100.0 |
| GPU frame | 19,981.5 | 20,558.4 | 19,935.0 | 20,132.9 | +46.5 | 1.002 | 12,000.0 |
| Gate, rays off | 8,650.8 | 9,048.2 | 8,612.1 | 8,878.4 | +38.7 | 1.004 | 6,000.0 |
| Shadow-ray time | 10,779.2 | 11,695.8 | 10,792.9 | 11,345.0 | -13.7 | 0.999 | — |
| `bend_pass` | 0.0 | 0.0 | 0.0 | 0.0 | +0.0 | — | — |
| `blas_refit` | 0.0 | 0.0 | 0.0 | 0.0 | +0.0 | — | — |
| `culling_phase_one` | 1,163.7 | 1,211.0 | 1,145.2 | 1,181.2 | +18.5 | 1.016 | — |
| `culling_phase_two` | 174.5 | 186.2 | 169.2 | 187.4 | +5.2 | 1.031 | — |
| `depth_prepass` | 2,144.8 | 2,241.5 | 2,156.0 | 2,246.0 | -11.2 | 0.995 | — |
| `depth_pyramid_pass` | 214.2 | 219.9 | 219.7 | 226.0 | -5.5 | 0.975 | — |
| `dynamic_tlas_build` | 0.0 | 68.8 | 0.0 | 89.8 | +0.0 | — | 1,000.0 |
| `froxel_pass` | 602.8 | 627.6 | 579.5 | 597.7 | +23.2 | 1.040 | — |
| `lit_pass` | 3,779.5 | 3,935.1 | 3,762.6 | 3,890.5 | +16.9 | 1.004 | — |
| `phase_two_depth_pass` | 56.8 | 109.5 | 56.3 | 109.7 | +0.5 | 1.009 | — |
| `shadow_mask_pass` | 11,971.8 | 12,578.3 | 11,924.1 | 12,359.3 | +47.8 | 1.004 | — |
| `tonemapping_pass` | 324.5 | 370.8 | 324.7 | 372.5 | -0.2 | 0.999 | — |

Against ADR 0013's Budgets:

- **GPU frame, 12 ms**: `town` 19.9 to 20.1 ms (166 to 167%), 10.8 to
  11.0 ms of it shadow rays; texture-wall 15.5 to 15.7 ms (129 to
  131%); the helmet's 6.6 to 6.7 ms is the next, every other scene at
  most 4.2 ms.
- **ADR 0019's gate, 6 ms**: texture-wall 13.6 to 13.9 ms, about 11 ms
  of it the lit pass's wait; `town` 8.65 to 8.67 ms, accepted until LOD;
  every other scene at most 1.3 ms.
- **CPU frame, 6 ms**: `town` 6.39 to 6.60 ms at the median and 6.83 to
  7.22 ms at p95, over at both in every round; texture-wall 2.1 to 2.3
  ms; every other scene at most 0.96 ms.
- **Dynamic TLAS, 1.1 ms CPU and 1.0 ms GPU**: `town`'s CPU reads 1.17
  to 1.23 ms, over in every round, which answers triage 2's question on
  L3-D03: it breaches quiet as well as loaded. Its build reads 0 at the
  median.
- **GPU memory, 8 GB**: `town` 764,009,624 B (9.6%), unchanged.

### Passes against their floors

Each timed pass on each scene against the hardware floor lane 3 computed
(`docs/audit/m3.5/performance.md`), at the median of the three rounds:
77 of 100 scene and pass rows are within 2x, 11 are phase two's depth
pass, which lane 3 floors nowhere and which reads under 0.1 ms, and 12
are not plainly within:

- **`town`'s culling phase one**, 2.28 times its 510 µs bandwidth floor.
  Its line also counts the time it runs beside the Froxel pass, which
  starts with it; its stages measured apart sum to 1.74 times the floor.
  Placed at M4's charting with LOD, which cuts the packed-index writes
  that dominate it (L3-D09).
- **`town`'s Froxel pass**, 4.37 times only its bandwidth floor. Its
  bound is 18.9 million light-against-Froxel tests, for which Apple
  publishes no rate, so no floor can be computed; timing the pass apart
  from culling phase one is what would settle it.
- **`town`'s depth pre-pass and lit pass**, 2.47 and 2.52 times the
  floor that pulls every vertex once, and within the one that pulls each
  index's vertex anew. Which bound the M4 Pro meets stays open until a
  vertex stage that pulls a constant is timed, with the gate's fix.
- **The helmet's shadow mask pass**, 3.29 times a floor built on a ray
  rate measured on two triangles; no rate on a BLAS of its 257,000
  triangles exists apart from the scene, so its floor cannot be computed.
- **texture-wall's depth pre-pass, depth pyramid, tonemapping and shadow
  mask passes**, 3.05 to 13.44 times their floors, and its culling
  phases and Froxel pass, 3.1 to 3.7 times the dispatch cost the light
  scenes read. All sit on the scene's slow pass level, which comes with
  the kernel scheduling its lit pass's command buffer for 10,005 bound
  Textures (#183; the note of 2026-11-04 below). `town` does the
  pyramid's and tonemapping's identical work in a quarter of the time.

Over twice a source's scaled cost but within 2x of its floor, an
architectural note and not a failure: the depth pyramid on the ten
scenes but texture-wall, 0.87 to 0.92 of its floor and 1.90 to 2.02 and
2.78 to 2.96 times its two sources, which reduce tile metadata or a
16-bit single-sample buffer, not four 32-bit samples a pixel.

### Top three offenders

Ranked by their share of the Budget each breaches:

1. **texture-wall's gate, 13.6 to 13.9 ms, and GPU frame, 15.5 to 15.7
   ms** (227 to 231% and 129 to 131%): the kernel's scheduling of its
   10,005 bound Textures, CPU work that grows with load. #183
2. **`town`'s GPU frame, 19.9 to 20.1 ms, and gate, 8.65 to 8.67 ms**
   (166 to 167% and 144%): shadow rays and the triangles drawn, placed
   at M4's charting with LOD. #602
3. **`town`'s CPU frame, 6.39 to 6.60 ms at the median** (106 to 110%),
   with the dynamic TLAS's CPU over its ceiling in every round:
   wgpu-core's TLAS bookkeeping and the Tick blend's slerp of 10,000
   Moving Instances on the main thread. The Budget regresses here, so
   the ticket carries the owner's decision. #603

### Also seen

- At the median of the three rounds, the CPU frame reads over its
  Baseline before this exit on ten of the eleven scenes, from 2% on
  texture-wall to 26% on the crowd and 37% on `town`, while the GPU
  frames hold; normal-tangent's reads 5% under. The Bench history's
  quiet `town` records read 5,442.5 µs before the Tick blend's slerp and
  6,274.8 µs after it, against a Baseline of 4,734.8.
- No timed pass moved more than 5% against lane 3's figures at the
  frozen commit; the largest is `town`'s depth pyramid, 3.2% faster.

## texture-wall's untimed stretch is the kernel scheduling the lit pass's command buffer (2026-11-04, #565)

**Verdict.** The roughly 11 ms of texture-wall's gate that no pass timed is
the time the kernel's GPU driver, on the CPU, spends scheduling the Metal
command buffer that holds the lit pass
[ref:apple-metal-command-buffer-kernel-time]: 15.3 ms a frame at the
median (p5 14.5, p95 16.6 ms), from 2.5 ms before culling phase one
starts, against 2 to 27 µs for each of the frame's other command buffers.
The lit pass starts as that scheduling ends: 195 µs after it at the
median, from 461 µs before to 240 µs after (p5 to p95), over 1,800
rays-off frames. The
cost grows with the distinct Textures in the lit pass's material bind
group, each of which wgpu-hal passes to `useResource`
[ref:wgpu-hal-30-metal-use-resource], and grows faster than their count.
It does not depend on which Textures the quads sample, and the depth
passes, which bind the same group, add nothing. Bind the lit pass's group
with one distinct Texture and the gate reads 620 to 629 µs, against
13.8 to 14.3 ms with all 10,005. The RTX 2070 SUPER's Baselines read 502
to 514 µs.
The work is CPU work in the kernel, so it grows when the machine is
loaded: one run at a load average of 151 read a 41.5 ms gate. The bench
now reports the stretch as the lit pass's wait. The shadow mask pass's
dynamic-query code is not the offender: the shadow mask pass does not run
in the gate's frames. The cause is #183's, unfixed here.

Apple M4 Pro, macOS 27.0.1, wgpu 30.0.1 on Metal, AC power, release
builds of `c1f69488` with measurement patches, not committed. One patch
wrote each frame's raw timestamps. One set environment switches that
made the views past a count in each Channel's binding array repeat its
Layer 0, for the lit pass's bind group and the depth passes' apart,
optionally keeping the 100 Layers the quads sample. Each Layer has one
view, and wgpu-hal keys `useResource` by view object, so repeating Layer
0's view removes a distinct Texture
[ref:wgpu-hal-30-metal-resources-to-use-by-view].
A patched wgpu-hal 30.0.1 wrote each Metal command buffer's commit time,
`kernelStartTime`, `kernelEndTime`, `GPUStartTime` and `GPUEndTime` from
a completed handler. Those host times are in mach time
[ref:apple-metal-command-buffer-gpu-time], and so are the GPU timestamps
here: culling phase one's start timestamp falls on its command buffer's
`GPUStartTime`, within 0.04 µs, in all 1,800 rays-off frames. Each run was `praxis bench <dir> --skip-aliasing
--no-publish texture-wall` at 2560×1440 with 4x MSAA, 248 warm-up and
1,800 measured frames, rays on then off. Variants were interleaved over
two to four rounds, at one-minute load averages of 4 to 66 from
Spotlight indexing and peer builds, with no other praxis process. Each
figure below is a run's median, taken from its results by the probes'
scripts. The gate is rays off. The first round's
all-Textures run, at a five-minute load average of 74, read a 14,914 µs
gate and a 26,099 µs GPU frame, and is left out of the table.

### The lit pass's command buffer waits in the kernel

wgpu submits a texture-wall frame as 20 Metal command buffers with rays
off and 25 with rays on. The CPU commits them all 12.8 ms before the
frame's first pass starts on the GPU, because the frames ahead are still
being scheduled. The kernel then schedules each buffer in order. Each
row below is the median over 1,800 rays-off frames, in µs from culling
phase one's start:

| Command buffer | Kernel start | Kernel end | Kernel span | GPU start | GPU end |
|---|---:|---:|---:|---:|---:|
| 10, the depth pre-pass | −2,522 | −2,504 | 16 | 106 | 516 |
| 15, ending with culling phase two | −2,481 | −2,469 | 12 | 105 | 1,479 |
| 16, the lit pass | −2,467 | 12,922 | 15,282 | 12,933 | 13,960 |
| 18, the tonemapping pass | 12,930 | 12,955 | 24 | 13,103 | 15,453 |
| 16, with one distinct Texture in its group | 58 | 71 | 13 | 391 | 661 |

With rays on, the lit pass's buffer (21) takes 15,116 µs, the phase two
depth pass's 13 µs and the shadow mask pass's 9 µs. The shadow mask
pass runs inside the wait, which leaves 6.1 ms of it. The kernel
schedules one frame's buffers in about 15.3 ms, and frames start
15.6 ms apart, so it paces the frame, not the GPU's passes. `time -l`
agrees. A full run used 68.5 s of system time in 72.9 s of wall time.
The run binding one distinct Texture used 4.2 s in 12.4 s. The extra
64 s over about 4,100 frames comes to 15.7 ms of kernel time a frame.
Of the 660 samples `sample` took over 5 s, 339 find Metal's
`com.Metal.CommandQueueDispatch` thread in
`IOGPUCommandQueueSubmitCommandBuffers`, in a call into the kernel.

### Which Textures cost it

| Variant: distinct Textures bound | Rounds | Gate, µs | GPU frame, µs | CPU frame, µs |
|---|---:|---|---|---|
| All 10,005, every pass | 3 | 13,793.0–14,267.6 | 15,396.2–15,654.3 | 2,266.7–2,428.5 |
| The lit pass's group 1, the depth passes' all | 4 | 619.6–629.4 | 2,303.5–2,308.4 | 390.8–470.2 |
| The depth passes' group 1, the lit pass's all | 2 | 13,431.7–13,774.0 | 15,358.7–15,784.8 | 2,379.1–2,436.1 |
| Both 1 | 2 | 631.6–775.5 | 2,308.0–2,310.8 | 391.4–486.9 |
| Both 1, the 100 sampled Layers kept | 2 | 626.2–629.5 | 2,306.8–2,315.7 | 467.0–536.5 |
| Both 2,500, sampled kept | 2 | 1,030.8–1,098.6 | 2,306.8–2,308.0 | 747.5–779.8 |
| Both 5,000, sampled kept | 2 | 3,660.8–3,728.7 | 4,632.5–4,689.9 | 1,296.5–1,299.9 |
| Both 7,500, sampled kept | 2 | 7,622.2–7,626.3 | 9,345.1–9,377.5 | 1,833.2–1,849.4 |
| Both 2,500, sampled not kept | 2 | 894.0–960.3 | 2,302.3–2,304.3 | 541.4–567.5 |
| Both 5,000, sampled not kept | 2 | 2,683.1–3,662.1 | 4,277.0–4,599.8 | 966.6–1,278.8 |
| Both 7,500, sampled not kept | 2 | 7,590.4–7,658.7 | 9,069.2–10,088.1 | 1,652.9–2,262.3 |

- **Bound, not sampled.** Keeping all 100 sampled Layers distinct changes
  nothing: the cost belongs to the Textures the group binds and the
  fragment shader never reads. The runs that did not keep them, which
  bind fewer distinct Textures at each count, read 0.1 ms lower at 2,500
  and within 0.04 ms of the kept runs at 7,500, while the 5,000 run moved
  by 1 ms between its rounds.
- **Not linear.** Past one distinct Texture, the gate adds about 0.4 ms
  for the first 2,500, 2.6 more for the next 2,500, 3.9 more for the
  next, and 6.2 to 6.6 more for the last 2,505. Why is the driver's, and
  nothing here reads inside it.
- **Only the lit pass's encoder.** The depth pre-pass and phase two's
  depth pass bind the same group, and wgpu-hal calls `useResource` for
  the same 10,005 Textures on their encoders. Their buffers schedule in
  13 to 16 µs. What sets the lit pass's encoder apart for the driver is
  not visible from here.
- **The passes' two levels.** With the wait gone, every pass reads
  below `town`'s line for the same work: the depth pyramid 204 µs
  against 885 µs, culling phase one 26 against 85. So the slow level of
  L3-D08 comes with the wait. That fits a GPU that idles for 11 ms of
  every 15.6 and clocks down, but no clock was read: Metal exposes none.
- **The CPU frame.** wgpu-hal's per-Texture `useResource` on the main
  thread also falls, from 2.3 to 2.4 ms to 0.4 to 0.5 ms, as #153
  measured.

### The lit pass's wait

Frame stats now hold the lit pass's wait: the lit pass's start less the
latest end of the passes from culling phase one up to it, zero when it
starts beside them. `praxis bench` measures it in the rays-off frames, as
it does the gate. It also measures each pass the gate spans in those
frames, because the pass rows come from the rays-on frames, and the two
halves of a run can sit on different levels of L3-D08. Its line carries
`lit_pass_wait_us`, its results carry both, and `praxis report` prints
them as a table under the times, with their medians' sum beside the gate.
Baselines recorded before them lack both, so `compare` judges neither
yet. The Froxel pass runs beside culling phase one, so the sum counts its
11 to 26 µs twice.

Three runs of `praxis bench <dir> --skip-aliasing --no-publish
texture-wall` on this branch, back to back from 12:37 to 12:42 UTC. None
was stamped quiet. Preflight read a GPU load of 16, 47 and 88% at the
rounds' starts and the bench's Provenance 24, 12 and 37%, from
WindowServer, with load averages of 5 to 17 and no other praxis process.
Each round's gate table as `praxis report` prints it, its medians in µs
set side by side by script:

| Line | Round 1 | Round 2 | Round 3 |
|---|---:|---:|---:|
| `culling_phase_one` | 84.9 | 44.8 | 85.0 |
| `culling_phase_two` | 66.5 | 31.8 | 66.4 |
| `depth_prepass` | 410.0 | 185.9 | 410.0 |
| `depth_pyramid_pass` | 884.4 | 437.4 | 884.4 |
| `froxel_pass` | 19.2 | 11.0 | 19.1 |
| `lit_pass` | 993.2 | 586.7 | 992.5 |
| Lit pass's wait | 11,599.6 | 14,055.3 | 11,667.7 |
| Their medians' sum | 14,057.9 | 15,353.0 | 14,125.0 |
| Gate | 14,089.5 | 15,379.0 | 14,241.2 |

In each round the lines' medians sum to within 0.2, 0.2 and 0.8% of the
gate. Round 2's passes landed on their fast level, 1.1 ms less in all,
while its wait grew by 2.4 ms, so its gate read 1.3 ms more: the wait
moves the gate, not the passes. The wait is 82 to 91% of the gate in
every round.

### What it means for the offender

texture-wall's breaches of its 12 ms GPU frame (L3-D05) and 6 ms gate
(L3-D06) are this scheduling. Every timed pass fits in 0.63 ms of gate
once it is gone. The fix is #183's, with M4's residency charting. The
probes and the scripts that read them are on
`prototype/565-kernel-scheduling-probes`. Nothing here changes the
Channels, the bind group or the Budgets.

## The turned point lights' search out of `build_shadow_mask`: no faster (2026-10-31, #440)

**Verdict.** Moving #425's facing-sample search out of the kernel that
runs at every pixel wins nothing back. The form tried hides a turned
point light in `build_shadow_mask` as before #425. `list_shadow_edges`,
which holds no ray query, then lists the pixels where another sample
faces that light, and `trace_second_surfaces` traces their nearest
surface again. It lists exactly #425's pixels, but `town`'s
`shadow_mask_pass` reads 12,186–12,231 µs against main's 11,945–12,046.
The re-trace is the cost. It moves about 36,000 pixels' rays out of a
dispatch of 3.7 million pixels, where their latency hides behind other
pixels' work, into a dispatch of a few thousand workgroups, where it does
not. That costs about as much as the occupancy it saves. Two smaller
findings: on main, #425's search costs `town` about 0.7 ms, not 0.87,
and main without it still reads 0.15 to 0.26 ms over 5595772c. No Metal tool here
reports a kernel's register count. The code and its probes stay on
`prototype/440-retrace-in-second-dispatch`; nothing merged changes.

Apple M4 Pro, macOS 27.0.1, wgpu 30.0.1 on Metal, on AC power with no
other praxis process, load average 1.6 to 4.9 except one run at 7.5.
`praxis bench <dir> --skip-aliasing town` at 2560×1440 with 4x MSAA,
1,800 measured frames, release builds interleaved two rounds at a time.
The builds are 5595772c (#425's parent), main at 12ee4522, main with
`build_shadow_mask` passing no other samples to `surface_word` (pre-#425
behaviour on main), and the prototype. The prototype carries a pipeline
override, `PROBE`, read from an environment variable; each bit compiles
one part out or turns one off at run time, as #404's ablation did. Each
cell gives the rounds' medians, lowest to highest, from the bench JSON;
µs.

| Build | `shadow_mask_pass` | GPU frame |
|---|---:|---:|
| 5595772c, before #425 | 11,067–11,117 | 19,067–19,120 |
| main | 11,945–12,046 | 19,941–19,977 |
| main, no other samples searched | 11,264–11,327 | 19,256–19,287 |
| Prototype | 12,186–12,231 | 20,165–20,225 |

Where the prototype's cost goes, each variant beside the one it differs
from:

| Variant | `shadow_mask_pass` | Against |
|---|---:|---|
| Everything new compiled out but the 2x list and the dispatch order | 11,258–11,259 | main with no search: the same |
| The facing code held in `trace_second_surfaces` | 11,361–11,386 | +105 |
| The flag that a point light turned, a `bool` live across the light loop | 11,416–11,463 | +50 to +80 |
| The same flag as bit 31 of the traced lights' word | 11,383–11,390 | +20 to +30 |
| The flag from the word's hidden bits after the loop | 11,383–11,385 | 0 to +20 |
| Listing on, the re-trace compiled out | 11,569–11,632 | +180 to +270: the search and the list |
| Everything on (the prototype) | 12,186–12,231 | +550 to +660: the re-trace |
| The re-trace tracing only the turned lights (wrong bits, cost only) | 12,069–12,195 | −95 to −155 |
| The list walked from its end, so the re-traced pixels start first | 12,148–12,153 | −40 to −80 |

A re-traced pixel costs about five times what a pixel costs in
`build_shadow_mask`. The re-traced pixels number about 36,000 a frame
(below) and cost about 0.55 ms, about 15 ns each. The whole pass takes
about 11 ms over `town`'s 3.7 million pixels, about 3 ns each.
Tracing only the turned lights saves a fifth of it, and starting the
re-traced pixels first saves less. So the cost is not the number of
rays or the dispatch's tail but the latency a dispatch of few
workgroups cannot hide. wgpu-hal 30's Metal backend records the pass's
dispatches into one compute encoder in the default serial order, so a
small dispatch cannot overlap a large one. Within `build_shadow_mask`
the same rays cost little work but hold registers. Out of it they cost
latency.

- **Listed pixels.** `PRAXIS_COUNT_440` logs the overflow counter each
  frame, and the probe's bit 16 adds one for each pixel listed. `praxis
  capture` renders three frames, and the third frame's counts at each
  `town` Golden frame are these. The listed counts equal #425's hit
  pixels exactly, so the search lists the same set. The flagged pixels
  are those whose nearest sample turns from a point light it has a bit
  for, with or without another sample facing it.

  | Frame | 59 | 300 | 500 | 700 | 900 | 1200 | 1500 | 1800 |
  |---|---:|---:|---:|---:|---:|---:|---:|---:|
  | Listed | 3,418 | 5,595 | 6,642 | 35,408 | 40,265 | 38,722 | 36,699 | 35,642 |
  | Flagged | 213,836 | 579,373 | 122,009 | 351,068 | 376,868 | 364,033 | 363,460 | 355,729 |

- **Registers.** naga's MSL, compiled by the Metal framework without
  its `max_total_threads_per_threadgroup` attribute, gives every
  shadow-mask kernel a `maxTotalThreadsPerThreadgroup` of 1,024, so on
  the M4 Pro that limit says nothing of registers. Instruments' Metal
  System Trace records `graphics-compiler-spill-events`: the shadow mask
  pass spills 16 bytes per event, the same on 5595772c and on main, so
  #425 adds no spills. `xctrace` from the command line records only the
  "RT Unit Active" GPU counter, with no occupancy. The register count is
  therefore unknown, and the ablation above stands in for it.
- **Images.** Against main, the prototype changes 10 pixels of `town` at
  frame 900 (the three frames `praxis capture` renders there), by up to
  56, some lighter and some darker. They are lone pixels, as a ray's
  verdict flipped by rounding leaves. They were not traced further, as
  the form does not ship.
- **Main against 5595772c.** With the search off, main reads 0.2 ms over
  5595772c on `town`. The only other shader change between them is
  #441's per-light range subtraction. This was not measured apart.

What would win it back is a way to trace those rays where their latency
hides without holding their code in `build_shadow_mask`. Each one is a
decision for the owner: a dispatch that may overlap the others (wgpu's
Metal backend, upstream), or reading the first layer's word back so a
re-trace traces only the turned lights (a read-write storage format, a
capability question under ADR 0021, worth at most the fifth measured
above).

## The depth pre-pass read 0 ns where it ended beside the Froxel pass (2026-10-31, #414)

**Verdict.** `capture_reports_the_pbr_sweep_frame_stats` failed now and
then because a render pass counted from the end of every pass before it,
the Froxel pass included, and the depth pre-pass, which reads none of
the Froxel pass's lists, can run beside it on the M4 Pro and end first.
Its line then read 0 ns. A render pass now counts from the passes it
waits on: the two depth passes skip the Froxel pass, and the lit pass,
the first render pass to read its lists, still counts from its end. No
Baseline moves.

Apple M4 Pro, macOS 27.0.1, wgpu 30.0.1 on Metal, the test's release
binary in a loop with a patch, not committed, that printed a frame's
raw timestamps when a render pass read 0 ns. On `main` at `3f5325dd`,
2 of 460 runs read a pass at 0 ns, both the pre-pass; a third failed on
its CPU times, a separate flake (#420). One failing frame, in ns
from culling phase one's start:

| Pass | Start | End |
|---|---:|---:|
| `culling_phase_one` | 0 | 22,083 |
| `depth_prepass` | 152,042 | 175,875 |
| `froxel_pass` | 162,750 | 176,500 |
| `depth_pyramid_pass` | 176,292 | 194,958 |

The pre-pass ends 625 ns before the Froxel pass, so its counted start
fell after its end. The other failure's frame has the same shape, the
pre-pass ending 625 ns before the Froxel pass too. After the change, 200
consecutive runs of the dev build and 400 of the release build passed.

- **Baselines.** `praxis bench <dir> --skip-aliasing <scene>` of every
  Reference scene with the branch and the same patch writing every
  frame's raw timestamps, both rules then applied to the same 1,800
  measured frames, so the GPU's other load moves neither. Only `town`'s
  pre-pass moves, in 229 of its frames, by 69 µs at the median of those
  and 86 µs at most. Each of those frames reads at most 369 µs after the
  change, far below the 2,154 µs median, so its median and p95 (2,244 µs)
  stay the same. Phase two's depth pass moves in no frame of any scene.
  The rule reproduces the bench's own lines: pbr-sweep's pre-pass reads
  163.5 µs from both. So no Baseline was re-recorded.
- **Why not let 0 ns pass in the test.** The test would then also miss
  a pre-pass that never ran, and the line would still under-read the
  frames it overlaps.

## Shadow rays skip the dynamic TLAS outside its Instances' box (2026-10-30, #412)

**Verdict.** Each frame now carries one box, in the TLAS's frame, that
holds every triangle of the dynamic TLAS, and a shadow ray whose segment
misses it skips the dynamic TLAS's query. `town`'s shadow-ray time falls
from 9,748–9,787 to 9,482–9,487 µs (−0.27 ms) and its GPU frame by the
same; crowd's falls 41 to 45 µs in both shadow forms, the helmet's 47 µs.
The orrery pays 9 to 18 µs (+0.6%), well inside `compare`'s tolerance. Every image of
the gallery is identical to `main`'s, to the bit. The dynamic TLAS's CPU
line, which now counts filling its entries and growing the box, reads
1,065–1,083 µs on `town` against 1,043–1,061 (+2%), inside `compare`'s
5% warning.

The saving is a third of the 0.86 ms that the section below measured for
the lamps' dynamic-TLAS queries, though the box leaves out every lamp ray:
the lamps' lights stand 4.7 m up and the flocks fly from about 26 m to
59 m over the whole town. That figure was measured before each surface's
rays went through one ray-query call, which cut `town`'s shadow-ray time
by 0.79 to 0.97 ms; what the lamps' dynamic queries cost after it was not
measured apart. The sun's rays gain nothing on `town`: the one box spans
the town at the flocks' height, so every ray towards the sun from below
crosses it.

Apple M4 Pro, macOS 27.0.1, wgpu 30.0.1 on Metal, release builds of
`main` at 070b459c and of this change on it. `praxis bench <dir>
--skip-aliasing` at 2560×1440 with 4x MSAA, 1,800 measured frames, the
builds interleaved over three rounds, crowd's refit form in three rounds
of its own, no other praxis process, load average 1.9 to 6.4. The table
gives each line's medians over the three rounds, lowest to highest, read
from the bench JSON by a script, as `praxis report` reads one run against
the Baselines; µs.

| Scene | Build | GPU frame | Gate | Shadow rays | CPU frame | Dynamic TLAS, CPU |
|---|---|---:|---:|---:|---:|---:|
| `town` | `main` | 18,821.5–18,840.2 | 8,631.4–8,656.6 | 9,747.9–9,786.5 | 4,621.7–4,733.3 | 1,042.9–1,060.9 |
| `town` | Change | 18,552.2–18,564.0 | 8,636.5–8,656.0 | 9,481.6–9,487.0 | 4,731.1–4,831.5 | 1,065.4–1,082.5 |
| crowd | `main` | 3,745.3–3,751.2 | 1,307.1–1,308.2 | 2,115.6–2,121.3 | 744.8–749.9 | 336.2–338.5 |
| crowd | Change | 3,704.4–3,709.0 | 1,310.5–1,312.6 | 2,066.3–2,075.2 | 770.9–782.4 | 341.8–351.6 |
| crowd, refit | `main` | 5,131.6–5,138.0 | 1,258.7–1,261.9 | 2,168.7–2,173.7 | 563.8–569.7 | 387.0–391.2 |
| crowd, refit | Change | 5,086.8–5,089.9 | 1,259.2–1,261.5 | 2,126.1–2,129.5 | 563.9–569.1 | 385.9–387.8 |
| orrery | `main` | 2,737.5–2,740.8 | 625.2–627.9 | 1,789.8–1,790.8 | 358.8–369.8 | 180.5–193.1 |
| orrery | Change | 2,755.1–2,756.5 | 625.7–631.3 | 1,799.0–1,808.5 | 355.0–375.0 | 179.3–193.9 |
| helmet | `main` | 6,096.9–6,098.5 | 1,231.5–1,232.5 | 4,541.4–4,543.2 | 197.6–200.6 | 0.0 |
| helmet | Change | 6,049.3–6,049.9 | 1,229.6–1,232.6 | 4,494.1–4,498.0 | 197.1–201.0 | 0.1 |

The other six scenes, which hold no Moving Instance, move within their
rounds' spread. crowd's CPU frame reads 26 to 33 µs more, inside the 5%
warning; its refit form's does not move.

**How it stays exact.** The box grows from each Moving Instance's Mesh
bounds, which hold every shape the bend pass gives a bent Mesh, placed
by the entry's transform, inside the loop that fills the TLAS's entries.
Each Mesh's box grows first by 2^-8 of its largest coordinate, for the
bend pass's fast-math sine, which errs by up to 2^-13 within ±π
[ref:msl-4.1-sin-fast-accuracy], and its cosine, which no specification
bounds, by estimate; the shader grows the whole box by 2^-16
of the largest coordinate of its corners and the ray's origin, the share
a shadow ray's origin leaves its surface by, for rounding in placing and
intersecting. The test is a separating-axis test with no division, cut
to the box's reach first, so a ray parallel to a face and a directional
light's unbounded ray need no case of their own; an oracle covers both.

## The depth pyramid and culling against their sources (2026-10-30, #406)

**Verdict.** Neither source figure measures the same work, so the
"over twice" ratios from the M3 exit do not hold as stated. On `town`,
culling's Instance work (the scans and the Meshlet records) takes
372 µs over both phases, 0.56 times Haar and Aaltonen's object and
cluster culling.
The rest of phase one is writing about 16.4 million packed indices,
685 µs, and their benchmark writes no index buffer at all. The depth
pyramid spends 225 µs of its 262 µs on level 0, which reads all four
32-bit samples of every pixel, 59 MB. Both sources start from data a
fraction of that size: Haar and Aaltonen from HTILE, and Wihlidal from
a decompressed 16-bit depth buffer. A prototype that loads each pixel's samples
in an invocation of its own brings the pyramid to 224 µs, still 2.1
times the scaled source; fusing the next levels into its dispatch made
it slower. The options at the end are the owner's.
The recommendation is to accept the comparison as not applying, and to
ticket the per-pixel level 0 as a small exact saving of about 40 µs.

Apple M4 Pro, macOS 27.0.1, wgpu 30.0.1 on Metal, release builds of
`a2b84095`. `praxis bench <dir> --skip-aliasing <scene>` at 2560×1440
with 4x MSAA, 248 warm-up and 1,800 measured frames, rays on and then
off. A probe patch, not committed, recorded each culling stage and the
pyramid's level 0 in compute passes of their own, each with its own
timestamps and line. Its variants also repeated a stage N times, read
level 0 from one sample a pixel, or replaced level 0 with the
prototypes below. Variants ran interleaved with `main`'s binary. The
tables give the median of the rounds, from the bench JSON by a script
kept with the probe outside the repo, in the owner's checkout under
`pending-artifacts/406/`, as `praxis report` reads one run, not a variant's
rounds. Three batches ran. Batch 1 and batch 3 (three rounds each) had
load averages of 3.5 to 6.3 and 2.3 to 6.0, with no other session
benching. Batch 2 (two rounds) peaked at 27.8 while peer sessions
built, so only its pass lines are used, never its gate. Records and
indices a frame come from the probe's read-back of the frame's draw at
frames 600, 1,200 and 1,800.

### Each stage on its own

Pass lines in µs, the median of batch 3's three rounds. The "one pass"
rows are `main`'s binary, which records each phase, and the pyramid, as
a single pass.

| Stage | `town` | helmet | uv-grid |
|---|---:|---:|---:|
| Phase one, one pass | 1,146.8 | 75.3 | 28.8 |
| `offset_slots` (scan, frustum test) | 145.2 | 9.5 | 9.5 |
| `offset_blocks` | 7.5 | 9.6 | 7.6 |
| `append_records` | 47.9 | 41.3 | 7.9 |
| `append_triangles` | 685.1 | 20.2 | 7.8 |
| Phase two, one pass | 172.7 | 21.3 | 20.1 |
| `offset_slots` (scan, frustum and Hi-Z test) | 151.6 | 11.0 | 10.8 |
| `offset_blocks` | 7.7 | 7.0 | 6.8 |
| `append_records` | 12.4 | 3.0 | 3.0 |
| `append_triangles` | 10.0 | 3.3 | 3.2 |
| Depth pyramid, one pass | 261.5 | 236.8 | 222.1 |
| Level 0 | 225.3 | 200.0 | 186.0 |
| Levels 1 to 10, one dispatch each | 40.0 | 39.2 | 38.8 |

- **Phase one's line counts more than its stages.** As one pass it
  reads 1,147 µs; its stages sum to 886 µs. Phase two's stages sum to
  its line within 9 µs. The Froxel pass runs beside phase one
  (#399), so phase one's single line likely includes the time the two
  share; the split did not measure that directly. The split's frame
  with rays on read 132 to 245 µs shorter on `town` in all six rounds
  of batches 1 and 3, while its gate with rays off moved −122 to −4 µs.
  On the light scenes, the four extra passes add 15 to 26 µs to the
  gate in batch 3.
- **Repeats agree with the lines.** In batch 2, each extra
  `append_triangles` dispatch added 682 µs to its line, each extra
  level 0 added 190 µs to its line, and each extra run of levels 1 to
  10 added 37 µs.

### Against a bandwidth floor

At the M4 Pro's 273 GB/s [ref:apple-m4-pro-bandwidth], uncompressed:

| Stage | Bytes a frame on `town` | Floor | Measured | Ratio |
|---|---:|---:|---:|---:|
| Pyramid level 0 | 59.0 MB of samples read, 3.7 MB written | 230 µs | 225 µs | 0.98 |
| Phase one `offset_slots` | 254,256 Instances × 128 B = 32.5 MB | 119 µs | 145 µs | 1.2 |
| Phase one `append_triangles` | 65.6 MB of indices written; 21.9 MB of Meshlet triangles, 17.6 MB of Instances, about 6 MB of records and Meshlets read | 407 µs | 685 µs | 1.7 |

- **Level 0** reads at the floor on `town` and under it on uv-grid
  (186 µs), whose single plane may compress well. On Apple5 GPUs and later,
  Metal attempts lossless compression of a texture that is not
  block-compressed, not backed by a buffer, and whose usage includes
  none of unknown, shader write or pixel format view
  [ref:apple-metal-lossless-compression], which wgpu's Depth32Float
  target meets [ref:wgpu-hal-30-metal-texture-usage],
  but no Apple source says whether multisampled depth in memory is
  compressed. Reading one sample a pixel instead of four (batch 2, not
  conservative) cut level 0 from 231 to 150 µs on `town` and from 187
  to 93 µs on uv-grid:
  the loads cost time as well as the bytes.
- **`append_triangles`** writes one u32 per corner, as `pack_index`
  holds a record and a Meshlet vertex in 32 bits, so 16-bit indices, as
  Wihlidal writes [ref:wihlidal-2016-ordered-compaction], are not open
  to it. Each workgroup also reads its record's Instance, Mesh and slot
  offsets before writing, a chain of dependent loads for about 210,000
  workgroups of 79 indices each.

### Against the sources

- **Culling.** Haar and Aaltonen's 0.28 and 0.26 ms of object culling
  and LOD, and 0.09 and 0.04 ms of cluster culling, cover 250,000
  objects [ref:haar-aaltonen-benchmark]
  [ref:haar-aaltonen-benchmark-path]. Their benchmark draws "64 vertex
  clusters (strips)" with DrawInstancedIndirect and no
  multi-draw-indirect, whose path is the one that "requires appending
  index buffer on the fly" [ref:haar-aaltonen-benchmark-path]: it
  appends no indices. `town`'s comparable stages, the scans,
  `offset_blocks` and `append_records`, take 201 µs in phase one and
  172 µs in phase two, 372 µs against their 670. The index writes compare instead with
  Wihlidal's per-triangle culling and compaction, 0.24 ms for 443,429
  triangles on Xbox One, 0.54 ns a triangle
  [ref:wihlidal-2016-triangle-cull-cost]. `town`'s
  `append_triangles` writes 5.5 million triangles in 685 µs, 0.12 ns
  a triangle, though it tests none of them.
- **Depth pyramid.** Haar and Aaltonen generate theirs "from HTILE
  min/max buffer", tile metadata [ref:haar-aaltonen-benchmark].
  Wihlidal reduces a 16-bit depth buffer "already decompressed"
  [ref:wihlidal-2016-depth-tile-reduction]; if it holds one sample a
  pixel, Praxis's level 0 reads eight times its bytes a pixel. Bevy's MSAA path
  takes the minimum of every sample of each pixel in its first
  reduction [ref:bevy-0.20-downsample-depth-msaa], the same work as
  Praxis's level 0.

### Prototypes of level 0

Pyramid lines, level 0 then the levels after it, in µs: batch 3's
medians.

| Variant | `town` | helmet | uv-grid |
|---|---:|---:|---:|
| Split, level 0 an invocation per texel (as shipped) | 225.3 + 40.0 | 200.0 + 39.2 | 186.0 + 38.8 |
| Level 0 an invocation per pixel, 16×16 pixels a workgroup, the texels' minima taken from workgroup memory | 184.7 + 39.6 | 180.1 + 39.2 | 178.0 + 38.8 |
| As above, then levels 1 to 3 in the same dispatch from workgroup memory | 248.7 + 19.4 | 246.8 + 19.8 | 244.2 + 19.8 |

Both match a CPU reduction of every sample, texel for texel, at 64×48;
the per-pixel variant also does at 37×23, where every texel spans three
pixels along the odd side. The fused variant needs each of levels 0 to 2
to halve exactly. The per-pixel level 0 issues four sample loads per
invocation instead of sixteen. Fusing levels 1 to 3 saves 20 µs of
dispatches but costs 64 µs more in level 0's dispatch: its later steps
run on 16, 4 and 1 of the 256 invocations, behind barriers. AMD's
single-pass downsampler avoids the separate tail with one global
atomic and a last workgroup that builds the final levels
[ref:amd-fidelityfx-spd-2.2-single-dispatch]. On WebGPU, a port warns
that more than six levels a pass "might not be supported on each
platform due to buffers being not coherent"
[ref:webgpu-spd-coherence-limit].

### Options for the owner

| Option | Saving on `town` | Correctness | Cost and fit |
|---|---:|---|---|
| P1. Level 0 an invocation per pixel | 41 µs measured (helmet 20, uv-grid 8); pyramid 224 µs, 2.1 times the scaled source | exact: matches the CPU reduction | a small change to one entry point |
| P2. Fuse levels 1 to 3 into level 0's dispatch | none: 2.8 µs slower than the split form, measured | exact where levels halve | rejected |
| P3. One dispatch for the levels after level 3 or 4, a single workgroup through workgroup memory, or SPD's last workgroup | at most 40 µs, the dispatches' whole line; unmeasured | exact | SPD's last-workgroup step needs storage writes visible across workgroups, which a WebGPU port of it warns not every platform has [ref:webgpu-spd-coherence-limit] |
| P4. Build level 0 from a minimum depth resolve in the depth pre-pass | level 0 reading one sample a pixel took 150 µs on `town` against 231 in the same batch, before the resolve's own cost; unmeasured | exact: a minimum of the samples | Metal resolves depth to the minimum [ref:apple-metal-depth-resolve-min] from Apple3 [ref:metal-feature-set-tables-depth-resolve], but wgpu 30 has no depth resolve target [ref:wgpu-30-no-depth-resolve-or-reduction]: a wgpu feature, then a version bump |
| C1. `append_records` writes each record's first packed index, so `append_triangles` reads no Instance, Mesh or slot offsets | unmeasured; the Instances alone are 17.6 MB of its 111 MB | slot order kept | one buffer of a u32 per record, 4 MiB at the draw's capacity |
| C2. Record each culling stage as its own compute pass | the frame with rays on 132 to 245 µs shorter in six rounds; the gate 4 to 122 µs shorter on `town`, 15 to 26 µs longer on the light scenes | unchanged | cause not measured |

Recommendation: accept that neither source figure compares with these
passes. The stages the sources also run are within them, every stage
is within twice its bandwidth floor, and what remains is work the sources do not do (index
writes) or input they do not read (every MSAA sample). Ticket P1 as a
small exact saving. Keep P4 for when wgpu exposes a depth resolve, and
leave P3, C1 and C2 until `town`'s gate work (LOD, #360) needs the
time.

### Shipped: P1 (2026-10-31, #419)

Level 0 runs an invocation per pixel of a 16×16 tile, as the prototype
did: each shares its four samples' minimum in workgroup memory, and the
tile's first 8×8 invocations take each texel's minimum from there. Along
an odd side every texel spans its two pixels and the next texel's first,
so where a side is odd the workgroup also loads the column or row past
its tile; the prototype loaded those pixels' samples again from the
depth target instead. Level 0 matches the CPU reduction at 37×23 and
64×48, and every image of the gallery is identical to the bit.

Release builds of `6c6c129a` (`main`) and the branch, `praxis bench
<dir> --skip-aliasing <scenes>` in three interleaved rounds on the M4
Pro, `town`, helmet and uv-grid in one batch and the other scenes in a
second, with load averages of 2.1 to 3.6 and no other session benching.
Medians of the rounds' medians in µs, from the bench JSON by the same
script as above:

| Scene | Pyramid, `main` | Per pixel | Change | Gate, `main` | Per pixel | Change | GPU frame change |
|---|---:|---:|---:|---:|---:|---:|---:|
| `town` | 263.5 | 215.4 | −48.1 | 8,656.1 | 8,597.7 | −58.5 | −62.8 |
| helmet | 237.3 | 206.5 | −30.7 | 1,232.5 | 1,213.9 | −18.6 | −32.6 |
| uv-grid | 222.2 | 205.5 | −16.8 | 771.4 | 765.8 | −5.6 | −16.7 |
| orrery | 193.6 | 202.3 | +8.7 | 626.7 | 637.0 | +10.3 | +5.8 |
| pbr-sweep | 211.0 | 204.1 | −6.8 | 768.4 | 774.0 | +5.6 | −28.5 |
| normal-tangent | 204.8 | 205.1 | +0.3 | 808.8 | 819.0 | +10.2 | −17.8 |
| texture-wall | 440.1 | 490.0 | +49.9 | 14,063.2 | 14,038.8 | −24.5 | +105.9 |

- **The per-pixel pass has a floor.** It reads 202 to 215 µs in every
  scene at 2560×1440 but texture-wall, while `main`'s ranges from 194
  to 264 µs with what the depth target holds. It issues four times the
  invocations, 3.7 million, so it saves time only where `main` reads
  above that floor: on `town`, helmet and uv-grid, not on orrery,
  whose depth target is mostly cleared.
- **texture-wall's pass lines run long in both forms**, its pyramid at
  twice the other scenes' and its tonemapping pass at 2.5 times, as its
  texture reads share the GPU with them; there the per-pixel pass reads
  50 µs longer and the GPU frame 106 µs, while its gate is 24 µs
  shorter.

No round's pyramid line strayed more than 2.7 µs from its variant's
median. The prototype's 41 µs on `town` timed level 0 in a pass of its
own on `a2b84095`; these lines are the whole pass. Every scene
makes one more heap allocation a frame: setting a compute pipeline in
wgpu-hal 30.0.1's Metal backend takes its workgroup memory sizes out of
the encoder's state and copies the new pipeline's into the emptied
vector [ref:wgpu-hal-30-metal-compute-pipeline-workgroup-memory], which
allocates for a pipeline with workgroup memory, as level 0's now has,
so each scene's `heap_allocations` Baseline rises by one.

## `town`'s CPU frame: prepare walked every Renderable, and wgpu-core's TLAS bookkeeping is the rest (2026-10-30, #405)

**Verdict.** Quiet, `town`'s CPU frame read 5.0 to 5.8 ms at the median
and 5.4 to 6.3 ms at p95 on `main`, past the 6 ms ceiling at p95 in one
of four runs, and prepare was 1.3 ms of it: it
visited all 254,256 Renderables every frame, a pool lookup and a hash
lookup each, to find the 10,000 birds that move. Prepare now visits
only the Renderables whose World transform, Mesh or Material changed,
the blended ones, those that lost their Material Handle or previous
World transform, and those it skipped or refused the frame before; it
reads 340 µs, and the CPU frame 4.0 to 4.5 ms at the median and 4.3 to
4.8 ms at p95. The dynamic TLAS's CPU read 934 to 987 µs over the same
four runs, under its 1.1 ms ceiling on both builds: the M3 exit read
1.10 to 1.26 ms at load 2.7 to 4.2. Of what is left, 2.1 to 2.6 ms
is `submit` and most of the dynamic TLAS's line is its build inside
wgpu-core, both work per TLAS Instance that wgpu-core 30.0.1 does
[ref:wgpu-30-tlas-dependency-per-instance]
[ref:wgpu-30-submit-tlas-dependencies]
[ref:wgpu-30-tlas-instance-staging]. Patched with upstream's dedup
[ref:wgpu-pr-9835], the CPU frame reads 1.8 to 1.9 ms and the dynamic
TLAS 619 to 665 µs, with the GPU lines unchanged. That patch is an
option for the owner, on the issue.

Apple M4 Pro, macOS 27.0.1, wgpu 30.0.1 on Metal, release builds of
`main` at 977eb744 and of this change on it, each with a measurement patch,
not committed, that logged each CPU stage's median and p95 over the
measured frames (`FrameStats::cpu_times`, the systems summed per frame).
`praxis bench <dir> --skip-aliasing town` at 2560×1440 with 4x MSAA,
1,800 measured frames, the builds interleaved, no other praxis process,
load average 1.8 to 2.7. CPU frame and dynamic TLAS from the bench's
JSON, stages from the patch's log; µs. Systems is the sum of the
systems' medians, the Ticks' propagation most of it.

| Build | Run | CPU frame | CPU frame p95 | Dynamic TLAS, CPU | Its p95 | `prepare_frame` | Systems | `dynamic_tlas` | `dynamic_tlas_submit` | `encode` | `submit` |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| Main | 1 | 5,554.5 | 5,970.8 | 1,003.8 | 1,139.4 | 1,315.2 | 389.8 | 594.8 | 409.9 | 205.9 | 2,576.4 |
| Main | 2 | 5,816.3 | 6,345.3 | 1,049.9 | 1,278.3 | 1,393.9 | 402.3 | 625.5 | 419.3 | 206.0 | 2,635.3 |
| Main | 3 | 5,002.5 | 5,372.6 | 933.7 | 1,030.7 | 1,317.9 | 390.3 | 580.5 | 355.5 | 197.3 | 2,103.5 |
| Main | 4 | 5,060.6 | 5,396.5 | 944.7 | 1,012.6 | 1,314.3 | 389.4 | 580.9 | 364.0 | 196.2 | 2,162.0 |
| Change | 1 | 4,001.4 | 4,315.4 | 934.1 | 1,009.9 | 340.8 | 388.9 | 584.5 | 353.3 | 188.1 | 2,094.2 |
| Change | 2 | 4,081.2 | 4,428.0 | 961.4 | 1,045.4 | 343.1 | 395.7 | 607.1 | 356.8 | 190.6 | 2,136.4 |
| Change | 3 | 4,451.3 | 4,837.5 | 979.9 | 1,088.6 | 339.6 | 388.8 | 584.0 | 393.2 | 186.7 | 2,506.9 |
| Change | 4 | 4,476.8 | 4,803.6 | 986.5 | 1,073.1 | 340.0 | 389.3 | 587.3 | 401.5 | 186.6 | 2,517.2 |

`upload` read 30 to 38 µs throughout. `submit` takes one of two levels
for a whole run, about 2.1 or 2.5 ms, on either build; the CPU frame
follows it. Counters were identical between the builds: 2,049,344
uploaded bytes and 10,501 heap allocations a frame.

**Where the rest goes.** `sample` at 1 ms over 20 s of one run of the
change:

- **`submit`**: 978 of its 1,291 samples are wgpu-core's
  `set_acceleration_structure_dependencies`, which walks the static
  TLAS's dependencies, one BLAS per Instance, and wgpu-hal then adds
  each to a new Metal residency set, 508 samples
  [ref:wgpu-hal-30-metal-residency-per-submit].
- **`dynamic_tlas`**: 511 samples are `CommandEncoder::finish` on its
  encoder, where wgpu-core records the build: per Instance it allocates
  the backend's record and frees it once staged, 161 samples of
  allocation and release [ref:wgpu-hal-30-metal-tlas-instance-bytes].
  Filling the 10,000 entries in `DynamicTlas::record` is about 110.
- **`dynamic_tlas_submit`**: its own walk of the 10,000 dependencies,
  for the build and, when the build is timed, for each of the two
  markers that bind it [ref:wgpu-30-use-tlas-per-flush].

None of these is ours to cut short of the TLAS holding fewer Instances.

**Upstream's dedup.** wgpu-core 30.0.1 with gfx-rs/wgpu#9835's change
(+12/−3) applied by a `[patch.crates-io]` entry, so each build records one
dependency per distinct BLAS. Runs interleaved with the change alone,
load average 2.7 to 4.5:

| Build | Run | CPU frame | CPU frame p95 | Dynamic TLAS, CPU | Its p95 | `prepare_frame` | Systems | `dynamic_tlas` | `dynamic_tlas_submit` | `encode` | `submit` |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| Change | 1 | 4,650.3 | 5,067.7 | 1,045.8 | 1,186.6 | 342.0 | 394.2 | 631.3 | 418.3 | 230.6 | 2,576.7 |
| Change | 2 | 4,610.6 | 4,966.5 | 1,030.7 | 1,147.2 | 341.1 | 390.7 | 620.6 | 413.9 | 218.0 | 2,571.6 |
| Change | 3 | 4,570.7 | 4,950.1 | 1,023.5 | 1,136.2 | 341.3 | 391.2 | 614.2 | 411.4 | 215.2 | 2,542.6 |
| Change + wgpu#9835 | 1 | 1,858.5 | 2,206.0 | 664.9 | 803.4 | 455.8 | 394.5 | 630.9 | 33.8 | 234.6 | 43.1 |
| Change + wgpu#9835 | 2 | 1,767.2 | 2,092.2 | 625.8 | 715.7 | 457.4 | 388.2 | 598.0 | 28.2 | 207.7 | 40.0 |
| Change + wgpu#9835 | 3 | 1,757.9 | 2,094.2 | 618.8 | 708.2 | 455.3 | 388.5 | 591.5 | 27.8 | 205.1 | 40.2 |

The GPU frame read 20,169.7 to 20,193.0 µs patched against 20,178.4 to
20,247.8, the gate 8,676.6 to 8,681.6 against 8,673.0 to 8,684.8, and the
patched build allocates 37 fewer times a frame. The build's per-Instance
records stay, so `dynamic_tlas` does not move. `prepare_frame` rises
115 µs in the patched build, though its code is the same; this note does
not find why. Upstream's `v30` branch does not carry the change, and no
wgpu 31 is released.

## Where the shadow mask pass's time goes (2026-10-30, #404)

**Verdict.** On `town`, shadow rays cost 11.0 ms: about 9.3 ms is rays
and 1.7 ms is fixed. The sun's rays take about 5.7 ms of the rays,
2.2 ms of them its edge rays. The lamps' rays take 4.1 ms, 0.86 ms of
that the dynamic TLAS's queries. The second surfaces take 1.7 ms.
These overlap (the second surfaces trace both kinds of ray), so they do
not sum. A ray costs what its traversal costs: about 0.96 ns on the
helmet's 257,000 triangles against 0.08 ns on uv-grid's two. On the
light scenes, the pass also reads about 0.45 ms longer because the
shader holds ray-query code at all, even where no ray is traced. Tracing every ray of a surface through a
single call, from a single light loop, cuts `town`'s shadow-ray time
by 0.79 to 0.97 ms and the helmet's by 0.83 to 0.95 ms, tracing the
same rays; 18 single pixels of the gallery's 19 images change, within
the Goldens' tolerance. It costs uv-grid 0.09 to 0.12 ms. `town`'s GPU frame
stays about 7 ms over its 12 ms Budget; the options at the end are
the owner's.

Apple M4 Pro, macOS 27.0.1, wgpu 30.0.1 on Metal, release builds of
`9af79722`. `praxis bench <dir> --skip-aliasing` at 2560×1440 with 4x
MSAA, 248 warm-up and 1,800 measured frames, rays on then off, read as
shadow-ray time (GPU frame with rays minus without) and the shadow mask
pass's line. A probe patch, not committed, added pipeline overrides
that turn off one stage or one kind of ray at a time. Its variants ran
interleaved, two rounds of each, and the tables give the median of the
rounds, from the bench JSON by a script kept with the probe:
`praxis report` reads one run against the Baselines, not a variant's
rounds. Load average was 29 at the first run, just after a peer
session's bench, 18 and 7.5 at the next two, then 2.4 to 5.5, and 1.8
to 5.0 over the second batch; no other session benched.
Rays a pixel come from `praxis capture <scene> <png> 2560x1440`: the
lit pixels and the point lights reaching each one, in the last frame.

### Each stage and each kind of ray, off in turn

Shadow-ray time, then the shadow mask pass's line, µs.

| Variant | `town` | helmet | uv-grid |
|---|---:|---:|---:|
| As shipped | 11,007 / 12,239 | 5,636 / 5,450 | 1,712 / 1,570 |
| Second surfaces off | 9,317 / 10,145 | 5,352 / 5,119 | 1,712 / 1,567 |
| Edge rays off (listing and tracing) | 8,779 / 9,748 | 5,126 / 4,957 | 1,533 / 1,383 |
| Directional rays off (edges too) | 5,266 / 6,290 | 4,138 / 3,962 | 1,604 / 1,473 |
| Point-light rays off | 6,860 / 7,809 | 2,654 / 2,474 | 1,352 / 1,268 |
| Dynamic TLAS queries off | 9,281 / 10,369 | 5,340 / 5,182 | 1,704 / 1,563 |
| No rays, code compiled out | 1,738 / 1,420 | 873 / 730 | 811 / 672 |
| No rays, nearest surfaces only | 1,961 / 813 | 758 / 514 | 654 / 489 |
| Bare dispatches: load depth, store words | 1,565 / 256 | 698 / 241 | 527 / 241 |

A second probe batch, interleaved the same way, gave these; the
helmet's and uv-grid's caps ran in a third, at load 2.5 to 7.8:

| Variant | `town` | helmet | uv-grid |
|---|---:|---:|---:|
| As shipped | 11,223 / 12,400 | 5,580 / 5,471 | 1,704 / 1,570 |
| Ray code kept, every ray skipped at run time | 1,493 / 1,907 | 1,280 / 1,150 | 1,281 / 1,141 |
| No point-light ray, code kept | | 2,562 / 2,406 | 1,405 / 1,257 |
| At most 1 point-light ray a surface | 10,011 / 11,372 | 3,444 / 3,306 | 1,497 / 1,349 |
| At most 2 | | 4,245 / 4,058 | 1,562 / 1,420 |
| At most 4 | 11,257 / 12,394 | 5,633 / 5,442 | 1,707 / 1,564 |
| At most 16 | 11,265 / 12,388 | | |
| No dynamic TLAS query for point-light rays | 10,359 / 11,553 | | |

- **Fixed cost.** The bare dispatches take about 0.25 ms on every
  scene. Rebuilding the surface and walking its lights with no ray
  adds 0.25 to 0.56 ms. Holding ray-query code that never runs adds
  0.42 to 0.49 ms to the pass's line (uv-grid 1,141 against 672 µs, the
  helmet 1,150 against 730, `town` 1,907 against 1,420, from the two
  batches), consistent with the occupancy that a live query's state
  costs [ref:nvidia-2022-rtx-best-practices-shadow-rays]
  [ref:dxr-spec-inline-shadow-fast-path]; occupancy itself was not
  measured. Shadow-ray time shows it on uv-grid (1,281 against 811 µs)
  and the helmet (1,280 against 873), but not on `town` (1,493 against
  1,738), whose two figures come from different batches.
  Outside the pass, the frame with rays on spends 0.29 ms (uv-grid) to
  1.3 ms (`town`) more than the frame without, with the pass reduced to
  its bare dispatches.
- **Per ray.** uv-grid traces at most five rays at each of 1.07
  million lit pixels, and its pass reads 0.43 ms more with them than
  with every ray skipped at run time (1,570 against 1,141 µs): at least
  0.08 ns a ray. The helmet traces at most five at each of 0.90 million
  for 4.3 ms (5,471 against 1,150), at least 0.96 ns a ray. Both scenes
  light every lit pixel with the sun and four point lights, so the
  difference is traversal: 257,000 triangles against two.
- **Per light.** On the helmet and uv-grid, where every lit pixel
  reaches four point lights, each light costs about the same: 0.69 to
  0.88 ms on the helmet and 0.07 to 0.09 ms on uv-grid, with the ray
  code held throughout. `town`'s surfaces reach 0.64 point lights each on
  average, and capping them at 4 a surface changes nothing. Capping
  them at 1 saves 1.2 ms: most surfaces reach one lamp or none, so the
  rays past a surface's first cost 1.2 ms in all. The sun costs 5.7 ms
  on `town`, with its edge rays, against 4.1 ms for all 1,024 lamps.
- **The dynamic TLAS.** Its queries cost 1.7 ms on `town`, 0.86 ms of
  that for the lamps' rays, which run below 20 m while the flocks fly
  from 26 m to 59 m. Each ray that misses the static TLAS starts a
  second traversal from the dynamic TLAS's root. Apple keeps the split
  under one root through instancing levels, at "minor" trace cost
  [ref:apple-wwdc23-10128-static-dynamic-split], which wgpu does not
  offer.
- **Edge rays and MSAA samples.** The edge rays retrace the sun from a
  pixel's other samples only where its verdict differs from a
  neighbour's, listed for a dispatch of their own as per-sample
  shading is [ref:lauritzen-2010-per-sample-scheduling]; Crassin et
  al. warn that shadowing per sample scales with the samples and the
  lights [ref:crassin-2015-agaa-shadowing]. They cost 2.2 ms on `town`
  within the sun's 5.7 ms, the price of the edges that the owner chose
  with a 4 ms ceiling (#358).
- **Against the source.** Boksansky, Wimmer and Bittner measure 1.3 to
  1.6 ms for one light and 3.4 to 4.8 ms for four at 1920×1080 on a
  GeForce RTX 2080 Ti [ref:boksansky-2019-rt-hard-shadows], a different
  GPU. `town`'s sun alone, 5.7 ms at
  2560×1440 with its edge rays, is 2 to 2.5 times their one light
  scaled (2.3 to 2.8 ms).

### One ray-query call a surface

`build_shadow_mask` and `trace_second_surfaces` traced each surface's
directional and point lights in two loops. Each loop inlined
`shadowed`, and `shadowed` held six ray-query initialisations: an
any-hit query, a nearest-hit query and a second any-hit query, each
against both TLAS. Now one function, `first_intersection`, holds the
static and the dynamic query, with its flags passed in, as AMD advises
one live ray query a shader [ref:amd-rdna-guide-ray-tracing]. `shadowed` calls it once, or
twice in a loop for a ray that starts inside a smooth mesh's
terminator. One loop walks the directional lights and then the point
lights. The rays, their flags and their order are as before. Metal's
compiler rounds the reshaped code differently, though: `scripts/gallery.sh`
against `main` finds 18 single pixels that differ by more than 1, at
most 8 in an image, in `town`'s frames 900, 1,200 and 1,800 and in
pbr-sweep, the same in a second run, and no other scene changes. Each
is a lone pixel, as a grazing ray's flipped verdict would leave, and the
two looked at in 8x crops sit on a shading edge; the Goldens pass.

Three interleaved A/B runs of three rounds each, against `main`'s
binary, shadow-ray time in µs (medians of the rounds). Load average was
1.9 to 2.8 over the first run; the second started at 9.9, then read 2.2
to 4.9; the third read 2.5 to 5.1 but for one run at 11.5.

| Scene | A/B 1 | A/B 2 | A/B 3 |
|---|---:|---:|---:|
| `town` | 11,273 → 10,301 | 11,358 → 10,568 | 11,325 → 10,395 |
| helmet | 5,543 → 4,710 | 5,721 → 4,776 | 5,700 → 4,828 |
| uv-grid | 1,688 → 1,807 | 1,702 → 1,815 | 1,721 → 1,813 |
| shadows | | 3,075 → 3,045 | |
| far-coplanar | | 1,582 → 1,597 | |

uv-grid's rays are the cheapest of any scene, and they pay for the
flags arriving as a value rather than a constant: a variant that kept
the merged light loop but called `first_intersection` with constant
flags from three places matched `main` on uv-grid (1,723 against
1,721), but `town` got slower (11,523) and the helmet kept less than
half the gain (5,348). uv-grid's shadow-ray time grows 5 to 7% and its
shadow mask pass line 6%, past `praxis compare`'s 5% warning against
the Baselines before this change, which are re-recorded with it. ADR
0019's gate runs with rays off, so it does not move: 774 against 777 µs
on uv-grid, 1,236 against 1,235 on the helmet, 8,946 against 8,844 on
`town`, the medians of all nine rounds.

A last interleaved round on the committed shader, two rounds against
`main` at `977eb744`, read 4,720 against 5,798 µs on the helmet, 1,807
against 1,674 on uv-grid and 10,271 against 12,683 on `town`, whose
`main` rounds (14,133 and 11,233) ran at load 8 to 21. The M4 Pro
Baselines' shadow-ray, GPU frame and shadow mask pass lines are taken
from one `praxis bench` run of this change, 21:04 to 21:08 at load 8.0
falling to 5.3. Their other lines keep their values: `praxis compare`
read that run's within 5% of them, but the helmet's lit pass (+6.3%)
and the shadows' first culling phase (+6.6%), which this change does
not run. texture-wall's shadow-ray time moves from 42.5 to 279.5 µs:
three interleaved rounds read 200 to 261 µs on `main` and 184 to 333 on
this change, the difference of two GPU frames of 15.2 ms.

### Options for the owner

Each traces the same rays for the same pixels unless it says so.

| Option | `town` saving | Image | Cost and fit |
|---|---:|---|---|
| A. Skip the dynamic TLAS query for a ray that misses the Moving Instances' world bounds | up to 0.86 ms (the lamps' rays) | none | Moving Instances' bounds each frame: on the CPU, in the dynamic TLAS's stage that #405 already finds over its ceiling, or in a GPU reduction; the bent Meshes need bounds that hold every bend |
| B. Fewer, non-overlapping static Instances: merge each cell's static Instances into one BLAS | unmeasured; all three vendors name overlapping Instances as a per-ray cost [ref:apple-wwdc22-10105-instance-overhead] [ref:nvidia-2022-rtx-best-practices-shadow-rays] [ref:amd-rra-instance-overlap] | none | BLAS memory (instancing lost per cell) and builds; streaming's cells are M4's, and AMD warns a merge can also slow traversal, so it needs a prototype |
| C. Trace a surface's lamps in order of their contribution and stop where the rest falls below a display step [ref:ward-1991-adaptive-shadow-testing] [ref:walter-2005-lightcuts-error-bound]; tighten each lamp's range to where it stops contributing [ref:boksansky-2019-distance-light-culling] | at most 1.2 ms (the cap at 1 lamp) | the untested lamps' shadows, within a set bound | a per-surface selection, changes ADR 0020's one ray per light |
| D. Skip tiles a cheap conservative test decides, tracing only listed tiles [ref:amd-fidelityfx-shadow-classifier] | unmeasured | none | needs a conservative occluder bound for the sun, such as a shadow map, which Praxis does not have |
| E. Upstream: naga lowers a single opaque, first-hit query to Metal's intersector rather than an intersection query, which Apple says costs scratch memory traffic [ref:apple-techtalk-111375-intersection-query-cost] | unmeasured | none | a naga change, then a wgpu bump |

Recommendation: ticket A now, as it is exact and small. Take B into
M4's charting with the streaming cells, as the one option sized for
`town`'s gap. Leave C, D and E unless B falls short.

## A render pass's line counted the passes it started beside (2026-10-30, #399)

**Verdict.** The light scenes' lit and tonemapping lines switched
between two modes because a render pass's start timestamp is written
when its vertex stage starts, and on the M4 Pro that stage runs beside
the passes recorded before it while the fragment stage waits for them
[ref:apple-metal-fence-per-stage]. In some frames the lit pass starts
beside the shadow mask pass, and its line then reads the rest of the
mask's time as its own: 2.6–2.8 ms against 480 µs. The tonemapping pass
starts about 12 µs after the lit pass in every frame, so its line always
read most of the lit pass. The share of frames whose lit pass starts
early changes from run to run, 0 to 34% here, so the median falls on
either mode once it nears half. Frame stats now count a render pass from
the latest end of the passes before it that it waits on, when that is
later than its start. Every pass before it counts but the Froxel pass
for the two depth passes: the lit pass is the first render pass to read
its lists, and a depth pass that ended beside it read 0 ns (#414,
above). Compute passes keep their own begin-to-end times, as the Froxel
pass runs beside culling phase one and reads none of its output. Five
runs then give the light scenes' pass lines within 2.8% of each other,
inside `compare`'s 5% warning, and the GPU frame and gate do not move,
because both are spans of the raw timestamps. texture-wall's pass lines
still move between two levels for another reason, below, and its
options are #409.

Apple M4 Pro, macOS 27.0.1, wgpu 30.0.1 on Metal, release build of
`9af79722` with a measurement patch, not committed, that wrote each
frame's raw timestamps to a CSV file. `praxis bench <dir> --skip-aliasing
<scene>` at 2560×1440 with 4x MSAA, 248 warm-up and 1,800 measured
frames, rays on, with Chrome and WindowServer loading the GPU 12–27%.
The pass times below come from those timestamps: each line's median and
p95 in µs, first as Frame stats read them on `main` (end less start),
then counted from the latest end of the passes before the pass.

| Run | Scene | Lit pass starts inside the shadow mask pass | Lit, own | Lit, counted | Tonemapping, own | Tonemapping, counted |
|---|---|---:|---:|---:|---:|---:|
| 1 | pbr-sweep | 0 of 1,800 | 479 / 498 | 479 / 498 | 785 / 810 | 319 / 322 |
| 2 | pbr-sweep | 212 (11.8%) | 481 / 2,663 | 477 / 497 | 788 / 2,973 | 319 / 322 |
| 1 | normal-tangent | 453 (25.2%) | 490 / 2,735 | 485 / 499 | 796 / 3,041 | 319 / 322 |
| 2 | normal-tangent | 606 (33.7%) | 491 / 2,839 | 486 / 498 | 797 / 3,205 | 319 / 323 |

- **One timestamp names the mode.** In each run, the frames whose lit
  pass starts before the shadow mask pass ends are exactly the frames
  whose lit pass reads over 1.5 ms. The Froxel pass starts after culling
  phase one ends in those frames and beside it in the others, in 1,790
  to 1,800 of each run's 1,800: Metal schedules the whole frame
  differently, and why is the driver's.
- **The shadow mask pass and the GPU frame** stay within 16 µs of their
  Baselines in every run.
- **`town`**, from #382's timestamps of `main` with two frames in
  flight, counted the same way: the lit pass reads 3,753 / 4,095 µs
  against 16,032 / 16,529, and tonemapping 324 / 370 against
  6,512 / 6,923. Every other pass is unchanged. So the lit and
  tonemapping figures of earlier sections, #211's comparison with their
  sources among them, are pre-#399 figures that include time beside
  the shadow mask pass.
- **Why not every pass.** A rule that also counted a compute pass from
  the end of the passes before it whenever it outlasts them would cut
  `town`'s Froxel line from about 590 to about 70 µs in the 13–15% of
  frames whose Froxel pass ends after culling phase one, the same flip
  in another pass.

Five runs of `praxis bench <dir> --skip-aliasing pbr-sweep
normal-tangent texture-wall` after the change, same machine and load.
Run 3 as `praxis report` prints it, against the re-recorded Baselines:

| Time, µs | Median | p95 | Baseline median | Baseline p95 | Δ median | Ratio | Budget |
|---|---:|---:|---:|---:|---:|---:|---:|
| pbr-sweep GPU frame | 3,863.5 | 4,282.7 | 3,840.4 | 4,035.7 | +23.0 | 1.006 | 12,000.0 |
| pbr-sweep `lit_pass` | 480.2 | 523.8 | 473.8 | 493.0 | +6.4 | 1.013 | — |
| pbr-sweep `tonemapping_pass` | 318.8 | 325.0 | 321.2 | 322.1 | -2.4 | 0.993 | — |
| normal-tangent GPU frame | 3,520.0 | 3,761.2 | 3,518.3 | 3,747.0 | +1.7 | 1.000 | 12,000.0 |
| normal-tangent `lit_pass` | 488.2 | 509.5 | 489.0 | 504.9 | -0.8 | 0.998 | — |
| normal-tangent `tonemapping_pass` | 318.8 | 321.7 | 319.0 | 323.2 | -0.2 | 0.999 | — |

Across the five runs, each pass line of pbr-sweep and normal-tangent
stays within 1.028 times its lowest median (the depth pyramid on
normal-tangent is the widest); `lit_pass` within 1.004 and 1.013,
`tonemapping_pass` within 1.001. `praxis compare` fails no pass row in
any run. It fails texture-wall's shadow-ray time in every run, as it did
before the change (159 and 177 µs against 42.5), and CPU lines under
the machine's load; neither depends on pass attribution.

### texture-wall: two levels of every pass

texture-wall's passes read one of two levels, about 1.8 times apart,
while its GPU frame reads 15.0–15.6 ms in both. Five runs on `main`,
then five after the change, `depth_prepass` medians in µs:

| Build | Runs |
|---|---|
| `main` | 725.8, 726.0, 398.6, 725.6, 398.7 |
| #399 | 725.8, 398.8, 725.5, 725.5, 725.6 |

- **Every pass scales together**: culling 1.66–1.68 times, the depth
  pre-pass, depth pyramid, shadow mask and tonemapping 1.79–1.83, the lit
  pass 1.69, compute and render alike, as a lower GPU clock would make them. Metal exposes
  no GPU clock and `powermetrics` needs root, so the clock was not read.
- **The level also changes within a run.** In a fast run, the 82 frames
  whose lit pass reads over 1.5 ms read the slow level for every pass. With rays
  off, the depth pyramid reads the slow level while the depth pre-pass
  reads the fast one.
- **An untimed stretch paces the frame.** In every frame, rays on or
  off, the lit pass starts 12.2–13.5 ms after culling phase one. With
  rays off, nothing timed runs between culling phase two's end (1.4 ms)
  and the lit pass's start. That stretch belongs to its 10,000 Textures
  (#183), and the passes' level barely moves the frame.
- **The Baseline holds the slow level**, so a run on either level passes
  `compare`, and a regression of up to 1.8 times in one of its passes
  goes unflagged. How to judge its pass rows is #409.

### Baselines

The M4 Pro Baselines' four render-pass lines (`depth_prepass`,
`phase_two_depth_pass`, `lit_pass`, `tonemapping_pass`) are re-recorded
from one `praxis bench` run of every scene on this branch. Every other
line stays as #211 recorded it on a quiet machine: the change moves no
other line, and this machine's load moved CPU lines by up to 22% run to
run. `tonemapping_pass` now reads 319–321 µs on every scene but
texture-wall (1,478), and `lit_pass` 3,769 µs on `town` against 15,997,
343 on the orrery against 2,110 and 735 on the helmet against 808.

## M3 exit (2026-10-30, #211)

**Verdict.** `town` breaches three Budgets: its GPU frame is 20.1 ms
against 12, 11.0 ms of it shadow rays; its CPU frame is over 6 ms at
p95; and ADR 0019's gate is 8.6 ms against 6, as accepted on #297.
texture-wall's gate, 13.6 ms, is the largest breach of any scene. The
owner kept every Budget, so the top three offenders are ticketed: #183,
#404 and #405. The depth pyramid and culling cost over twice their
sources' published times (#406).

Apple M4 Pro, macOS 27.0.1, wgpu 30.0.1 on Metal, release build of
`05b19d51`. `praxis bench <dir>` at 2560×1440 with 4x MSAA, 248 warm-up
and 1,800 measured frames per scene, each scene with shadow rays on and
then off. Four runs back to back, 16:48 to 17:03. Load average fell
from 23.8 at the first run's start (a verify had just finished) to 2.7
to 4.2 over runs 2 to 4, and 3.2 to 4.2 over run 4, from the browser and
the window server. No other session benched; a peer session ran a
two-second CPU test at 16:52:21, during run 2. GPU
medians agree within 1.2% across runs 1, 3 and 4 for every scene but
texture-wall (4.1%); run 2 reads 11.6% higher on `shadows`, 5.2% on
`town` and 4.5% on the crowd. The Baselines are run 4, the quietest;
the llvmpipe Baselines are CI's
`bench-results` artifact from [run
41084281627](https://github.com/gariasf/praxis/actions/runs/41084281627)
(throwaway PR #402), every counter identical to the ones before.

### Measurements

Four runs of `praxis report <dir>` (medians and p95s; counters identical
on every run), against the Baselines recorded before this exit:

| Scene | CPU median µs | CPU p95 µs | GPU frame median µs | Gate median µs | Shadow-ray time median µs | CPU / GPU Baseline before, µs |
|---|---|---|---|---|---|---|
| crowd | 870.9 / 945.3 / 846.5 / 835.6 | 1,240.7 / 1,321.5 / 1,186.9 / 1,228.5 | 3,796.2 / 3,962.3 / 3,795.1 / 3,793.1 | 1,311.8 / 1,320.6 / 1,307.5 / 1,316.0 | 2,156.9 / 2,293.9 / 2,162.7 / 2,155.1 | 758.0 / 3,784.1 |
| far-coplanar | 247.4 / 245.9 / 227.2 / 226.0 | 490.8 / 495.9 / 480.1 / 484.9 | 2,618.1 / 2,617.8 / 2,606.8 / 2,608.1 | 722.8 / 719.5 / 719.7 / 716.2 | 1,568.3 / 1,574.5 / 1,564.4 / 1,568.8 | 197.2 / 2,634.0 |
| helmet | 284.0 / 360.6 / 267.9 / 250.3 | 516.3 / 568.5 / 537.4 / 537.8 | 7,181.0 / 7,164.8 / 7,156.1 / 7,149.2 | 1,235.0 / 1,238.2 / 1,233.7 / 1,232.2 | 5,619.6 / 5,603.5 / 5,600.3 / 5,595.1 | 188.1 / 7,092.6 |
| minification | 316.4 / 251.3 / 234.4 / 206.5 | 586.5 / 501.7 / 488.0 / 429.9 | 2,979.1 / 2,969.2 / 2,966.0 / 2,961.9 | 887.0 / 886.1 / 884.7 / 882.5 | 1,768.0 / 1,759.3 / 1,758.0 / 1,755.8 | 202.0 / 4,976.1 |
| normal-tangent | 259.9 / 234.2 / 222.6 / 216.7 | 484.1 / 477.7 / 451.0 / 455.2 | 3,528.5 / 3,522.7 / 3,517.8 / 3,518.3 | 811.7 / 814.4 / 812.1 / 810.8 | 2,393.8 / 2,384.8 / 2,382.3 / 2,384.1 | 221.5 / 3,505.3 |
| orrery | 491.1 / 402.2 / 392.4 / 363.7 | 747.0 / 731.7 / 680.7 / 590.1 | 2,896.1 / 2,880.8 / 2,872.7 / 2,861.5 | 647.2 / 640.6 / 637.6 / 634.4 | 1,910.0 / 1,911.5 / 1,905.5 / 1,901.8 | 367.1 / 2,900.9 |
| pbr-sweep | 233.6 / 246.1 / 225.2 / 214.4 | 500.4 / 496.0 / 459.1 / 445.0 | 3,861.4 / 3,849.3 / 3,831.8 / 3,840.4 | 796.0 / 784.9 / 778.5 / 776.9 | 2,721.2 / 2,722.8 / 2,715.9 / 2,723.5 | 184.1 / 3,817.0 |
| shadows | 352.0 / 365.9 / 338.0 / 322.6 | 624.9 / 626.2 / 594.8 / 652.4 | 4,064.5 / 4,532.0 / 4,060.9 / 4,063.4 | 902.7 / 943.5 / 901.3 / 901.8 | 2,839.5 / 3,260.1 / 2,837.3 / 2,838.4 | 264.8 / 4,009.5 |
| texture-wall | 2,389.3 / 2,360.0 / 2,293.1 / 2,097.3 | 3,074.5 / 3,031.9 / 2,836.1 / 2,363.5 | 15,689.5 / 15,581.8 / 15,449.9 / 15,078.0 | 13,843.3 / 13,887.9 / 13,698.2 / 13,551.7 | 349.4 / 223.7 / 289.3 / 42.5 | 2,201.2 / 15,471.6 |
| town | 6,215.1 / 6,392.0 / 6,016.1 / 5,796.1 | 6,919.5 / 6,878.8 / 6,508.5 / 6,209.5 | 20,351.8 / 21,172.9 / 20,197.4 / 20,123.3 | 8,731.5 / 8,840.4 / 8,656.8 / 8,606.2 | 11,122.3 / 11,845.2 / 11,087.5 / 10,973.5 | 5,597.8 / 20,153.0 |
| uv-grid | 241.7 / 238.2 / 212.8 / 209.6 | 433.6 / 496.3 / 446.0 / 427.4 | 2,806.8 / 2,803.8 / 2,797.6 / 2,797.0 | 780.5 / 779.6 / 775.1 / 775.3 | 1,702.7 / 1,701.7 / 1,698.8 / 1,698.9 | 187.4 / 2,789.7 |

Every Baseline before but `town`'s was recorded at #394, before #397
sized the shadow rays' offset and #381 made the bench spin-wait. Against
them, run 4's CPU frames read −5 to +33%, and its GPU frames within 2.5%
but minification's: 2.96 ms against 4.98, its shadow mask pass 1.6 ms
against 3.6, a change from #397 or later whose cause is not measured
here. `town`'s run 4 in full:

**town** on Apple M4 Pro, release, 2560x1440, 1800 measured frames

| Time, µs | Median | p95 | Baseline median | Baseline p95 | Δ median | Ratio | Budget |
|---|---:|---:|---:|---:|---:|---:|---:|
| CPU frame | 5,796.1 | 6,209.5 | 5,597.8 | 6,149.2 | +198.4 | 1.035 | 6,000.0 |
| Dynamic TLAS, CPU | 1,096.5 | 1,244.9 | 1,018.9 | 1,210.1 | +77.6 | 1.076 | 1,100.0 |
| GPU frame | 20,123.3 | 20,372.5 | 20,153.0 | 20,775.0 | -29.7 | 0.999 | 12,000.0 |
| Gate, rays off | 8,606.2 | 8,909.7 | 8,689.8 | 9,006.1 | -83.5 | 0.990 | 6,000.0 |
| Shadow-ray time | 10,973.5 | 11,587.8 | 10,988.5 | 11,643.7 | -15.0 | 0.999 | — |
| `bend_pass` | 0.0 | 0.0 | 0.0 | 0.0 | +0.0 | — | — |
| `blas_refit` | 0.0 | 0.0 | 0.0 | 0.0 | +0.0 | — | — |
| `culling_phase_one` | 1,152.6 | 1,206.1 | 1,152.5 | 1,196.5 | +0.2 | 1.000 | — |
| `culling_phase_two` | 175.5 | 190.9 | 171.8 | 185.1 | +3.8 | 1.022 | — |
| `depth_prepass` | 2,124.4 | 2,215.3 | 2,134.6 | 2,225.6 | -10.2 | 0.995 | — |
| `depth_pyramid_pass` | 260.5 | 268.7 | 260.0 | 270.4 | +0.5 | 1.002 | — |
| `dynamic_tlas_build` | 0.0 | 82.1 | 0.0 | 99.1 | +0.0 | — | 1,000.0 |
| `froxel_pass` | 586.7 | 627.7 | 589.2 | 617.7 | -2.5 | 0.996 | — |
| `lit_pass` | 15,997.0 | 16,318.5 | 16,024.0 | 16,388.9 | -27.0 | 0.998 | — |
| `phase_two_depth_pass` | 55.4 | 106.1 | 56.0 | 107.7 | -0.6 | 0.990 | — |
| `shadow_mask_pass` | 12,114.1 | 12,604.1 | 12,161.0 | 12,627.1 | -46.9 | 0.996 | — |
| `tonemapping_pass` | 6,498.2 | 6,741.5 | 6,517.2 | 6,783.2 | -19.0 | 0.997 | — |

| Counter | Value | Baseline | Δ | Ratio | Budget |
|---|---:|---:|---:|---:|---:|
| `draw_calls` | 4 | 4 | +0 | 1.000 | — |
| `instances_drawn` | 137,730 | 137,730 | +0 | 1.000 | — |
| `triangles_drawn` | 5,552,214 | 5,552,214 | +0 | 1.000 | — |
| `instances_overflowed` | 0 | 0 | +0 | — | — |
| `uploaded_bytes` | 2,049,344 | 2,049,344 | +0 | 1.000 | — |
| `gpu_memory_bytes` | 764,009,588 | 764,009,588 | +0 | 1.000 | 8,000,000,000 |
| `arena_bytes_in_use` | 85,280 | 85,280 | +0 | 1.000 | — |
| `heap_allocations` | 10,501 | 10,501 | +0 | 1.000 | — |
| `aliasing_rmse` | 5,142 | 5,142 | +0 | 1.000 | — |
| `aliasing_p99` | 15,988 | 15,988 | +0 | 1.000 | — |

Against ADR 0013's Budgets, which the owner kept at this exit
([decision](https://github.com/gariasf/praxis/issues/211#issuecomment-6528039522)):

- **GPU frame, 12 ms**: `town` 20.1 to 21.2 ms (168 to 176%) and
  texture-wall 15.1 to 15.7 ms (126 to 131%) are over; the helmet's
  7.2 ms is the next, every other scene at most 4.5 ms.
- **ADR 0019's gate, 6 ms**: `town` 8.6 to 8.8 ms, over as accepted
  until LOD ([#297](https://github.com/gariasf/praxis/issues/297));
  texture-wall 13.6 to 13.9 ms, over; every other scene at most 1.3 ms.
- **CPU frame, 6 ms**: `town` 5.80 to 6.39 ms at the median and 6.21 to
  6.92 ms at p95, over at p95 in every run; texture-wall 2.1 to 2.4 ms;
  every other scene at most 0.95 ms.
- **Dynamic TLAS, 1.1 ms CPU and 1.0 ms GPU**: `town`'s CPU reads 1.10
  to 1.26 ms, over in three of the four runs; its build reads 0 at the
  median (hidden behind the previous frame, #207).
- **GPU memory, 8 GB**: `town` 764,009,588 B (9.6%), every other scene
  663 to 684 MB.

### The crowd's two forms

`praxis bench <dir> --crowd-form <form> crowd`, three rounds alternating
the forms, update CPU and GPU as #209 defined them:

| Form, round | Update CPU µs, median (p95) | Refit GPU µs, median (p95) | Build GPU µs, median (p95) | Update GPU µs, medians |
|---|---|---|---|---|
| Proxies 1 | 308.1 (457.1) | — | 0.0 (0.0) | 0.0 |
| Proxies 2 | 297.9 (342.8) | — | 0.0 (0.0) | 0.0 |
| Proxies 3 | 300.0 (328.0) | — | 0.0 (0.0) | 0.0 |
| Refit 1 | 407.9 (574.0) | 1,099.2 (1,142.0) | 255.2 (292.3) | 1,354.5 |
| Refit 2 | 404.3 (568.5) | 1,101.7 (1,153.3) | 254.9 (296.0) | 1,356.5 |
| Refit 3 | 383.4 (440.3) | 1,102.0 (1,153.0) | 259.4 (302.5) | 1,361.5 |

The proxies, the form the owner picked for M7, stay within 0.5 ms of CPU
and 1.0 ms of GPU: their build now runs beside the previous frame and
reads 0 at the median. The refit stays over the GPU Budget, as at #209.

### Passes against their sources

Each timed pass on `town` (run 4) beside its source's published cost,
from the `cost` quotes in `docs/references.toml`. Costs that scale with
pixels are scaled from 1920×1080 to 2560×1440 (×1.78). Culling scales
with Instances, 250,000 objects in the source against `town`'s 254,256,
and the Froxel lists with Froxels times lights, 19.7 million against
18.9 million, so those two are compared unscaled. No source measured on
an Apple GPU was found.

| Pass | `town` µs | Source, hardware | Source µs, scaled | Ratio |
|---|---:|---|---:|---:|
| Depth pyramid | 260.5 | Haar and Aaltonen 2015, Xbox One, from the HTILE min/max buffer [ref:haar-aaltonen-benchmark] | 107 | 2.4 |
| Depth pyramid | 260.5 | Wihlidal 2016, Xbox One, 16×16 depth tiles from 16-bit depth [ref:wihlidal-2016-depth-tile-reduction] | 73 | 3.6 |
| Culling, both phases | 1,328.1 | Haar and Aaltonen 2015, Xbox One, 250,000 objects, with cluster culling [ref:haar-aaltonen-benchmark] | 670 | 2.0 |
| Culling, both phases | 1,328.1 | the same, object culling and LOD alone | 540 | 2.5 |
| Froxel lists | 586.7 | Drobot 2017, PS4, 256 lights in 76,800 clusters [ref:drobot-2017-cluster-rasterizer] | 320 to 900 | 0.7 to 1.8 |
| Shadow mask | 12,114.1 | Boksansky et al. 2019, RTX 2080 Ti, four lights [ref:boksansky-2019-rt-hard-shadows] | 6,040 to 8,530 | 1.4 to 2.004 |
| Lit pass | 15,997.0 | Drobot 2017, PS4, forward+ opaque, 256 lights [ref:drobot-2017-forward-plus-opaque] | 8,180 to 10,130 | 1.6 to 2.0 |
| Tonemapping | 6,498.2 | none found with a stated resolution | — | — |
| Depth pre-pass | 2,124.4 | none cited | — | — |
| Phase two's depth pass | 55.4 | none cited | — | — |
| Dynamic TLAS build | 0.0 | none cited; its ceiling is 1.0 ms | — | — |
| Bend pass, BLAS refit | 0.0 | do not run on `town`; the crowd's are under Crowd | — | — |

- **The depth pyramid is over twice its source** by either figure, so
  it is an offender whatever its Budget (#406). Wihlidal's figure is one
  reduction to 16×16 tiles, not a whole pyramid, so 3.6 overstates the
  gap. It reads 195 to 264 µs on every scene but texture-wall (791 µs,
  #399): the cost is the pass's, not `town`'s.
- **Culling is at or over twice its source**: 1.98 times the figure with
  Haar's cluster culling, 2.46 times their object culling alone. `town`'s
  phases write each drawn Meshlet's records and indices but cull no
  cluster (#347), so it lies between the two; it is counted as an
  offender with the depth pyramid (#406).
- **The shadow mask is over twice its source by one figure**: 2.004
  times the Resort scene's four lights. `town` traces a ray for each
  light whose range reaches the pixel, up to the mask's 59 (#260),
  against the source's four, so the ratio is an upper bound; it is an
  offender by its Budget share either way (#404). On
  the helmet, the sun and four lights, it reads 5,408 µs (0.6 to 0.9
  times); on the crowd, the sun alone, 1,961 µs against 2,310 to 2,840
  (0.7 to 0.85 times).
- **The lit and tonemapping passes' timestamps** include time beside the
  shadow mask pass: tonemapping's own cost is about 0.3 ms (#352), and
  the lit pass read 5.15 ms with rays off at #207.

### Where the cost goes

- **GPU.** Shadow rays: on `town` the frame with rays on takes 11.0 ms
  more than with them off, 91% of the 12 ms Budget; the shadow mask pass
  reads 12.1 ms. It also has a fixed cost: 1.56 ms on uv-grid, two
  triangles. On the helmet it read 2.5 ms when the mask landed (#260)
  and 5.4 ms now, after the two-surface mask (#357) and the sun's
  per-sample edge rays (#358). With rays off, `town`'s gate is the depth
  pre-pass (2.1 ms), the culling phases (1.3 ms), the Froxel lists
  (0.6 ms), the depth pyramid (0.26 ms) and the lit pass. texture-wall's
  gate spans 13.6 ms while its passes from culling to the lit pass time
  2.8 ms between them (#183, #399).
- **CPU, `town`.** `sample` at 1 ms over one `praxis bench town` run
  (rays on, then off), 12,734 main-thread samples: 5,808 (46%) wait in
  `Device::poll`. Of the 6,926 others, `FramePreparer::prepare`, the walk
  of `town`'s 254,256 Instances, is 2,086; `Queue::submit` 1,535, of which
  wgpu-core's `set_acceleration_structure_dependencies` is 1,044 (#352);
  `CommandEncoder::finish` 1,070, 451 of them the dynamic TLAS's encoder;
  the fixed schedule's Ticks 608.
- **CPU, the small scenes.** `sample` over helmet and pbr-sweep, 9,425
  main-thread samples: 7,388 in `Device::poll`. Of the 2,037 others,
  `Renderer::render` is 531, `CommandEncoder::finish` 407 of them. The
  frame's upload copies are 62 samples here and 70 on `town` (#140,
  closed).
- **GPU memory.** `town`'s 764 MB is 9.6% of 8 GB; every other scene
  holds 663 to 684 MB at 2560×1440.

### Top three offenders

Ranked by their share of the Budget each breaches:

1. **texture-wall's gate, 13.6 ms, and GPU frame, 15.1 ms** (226% and
   126% of their Budgets), its 10,005 bound Textures. #183
2. **`town`'s GPU frame, 20.1 ms** (168% of the 12 ms Budget), 11.0 ms
   of it shadow rays, with a fixed cost of 1.4 to 1.6 ms on the simplest
   scenes. #404
3. **`town`'s CPU frame, 6.21 to 6.92 ms at p95** (103 to 115% of 6 ms
   in every run), with the dynamic TLAS's CPU over its 1.1 ms ceiling in
   three of four runs: the Instance walk in prepare and wgpu-core's TLAS
   bookkeeping. #405

Also offenders, by their sources: the depth pyramid, 2.4 to 3.6 times
its source's scaled cost, and culling, 1.98 to 2.46 times (#406). #140,
M1's upload copies, misses the top three and is closed. `town`'s gate,
143% of 6 ms, stays over by the owner's decision on #297.

### Also seen

- Run to run, the light scenes' pass lines switch between two modes
  while the GPU frame holds: texture-wall's passes read 70 to 138% over
  their Baseline in all four runs, minification's shadow mask pass 55%
  under it (#399).
- The visual audit's gallery found one new defect: dark specks at the
  crowd's sunlit silhouettes, eleven pixels in both forms (#407).

## Queued `town` frames keep their pass overlap since the shadow mask pass dispatched indirectly (2026-10-30, #382)

**Verdict.** The overlap #378 saw queued frames lose is back on `main`,
so the engine needs no fix. Since #387 (`2550e643`), with two frames in
flight, `town`'s lit pass starts beside the shadow mask pass again, the
Froxel pass starts beside culling phase one, and the passes span what
they span with one frame in flight. The lever is the shadow mask pass's
indirect dispatches. Bisected, #385 loses the overlap and #387, which
gave the pass its first indirect dispatch, keeps it (#394 added the
second). On `main`, leaving both out brings the loss back. One indirect dispatch of
zero workgroups at the pass's start, ahead of its direct dispatches,
removes it again. The mechanism is the driver's, and Apple does not
document it. Tracking promises that commands after a write wait for it
[ref:apple-metal-hazard-tracking-tracked], and Apple GPUs can make a
pass's fragment stage wait while its vertex stage runs
[ref:apple-metal-fence-per-stage]. Neither says when Metal runs a
command buffer's passes one after another. That happens here when the
shadow mask pass traces rays from direct dispatches only and its command
buffer is committed behind one still running. An empty shadow mask pass
keeps the overlap and a doubled one loses it, so the cause is not the
pass's length. The per-submission residency set is not the cause either
[ref:wgpu-hal-30-metal-residency-per-submit]: with one set held by the
queue for its lifetime, the loss stays. Submitting the dynamic TLAS's
build together with the frame's commands changes nothing. A shadow mask
pass with only direct dispatches would cost `town`'s queued frames 0.4
to 1.2 ms of GPU frame again, and a bench against the Baseline shows it.

Apple M4 Pro, macOS 27.0.1, wgpu 30.0.1 on Metal, release builds of
`c3f0ca47` (#383), `3a3822ff` (#385), `2550e643` (#387) and `3ad76fed`
(`main`), each with a measurement patch, not committed. The patch logged
each pass's median start and end over all but the first 100 frames,
counted from culling phase one's start, plus each frame's raw
timestamps. Environment variables set the frames in flight and switched
the shadow mask pass's variants. One variant also patched wgpu-hal
30.0.1 to keep one residency set on the queue for its lifetime instead
of a new one per submission. `praxis bench <dir> town` at 2560×1440 with
4x MSAA and shadow rays on, 1,800 measured frames, no other GPU work.
The machine ran slower over the afternoon, so compare rows only within
one table. CPU frame, GPU frame and `dynamic_tlas_build` are medians as
`praxis report` prints them, in µs. Each pass column gives the median
start and end, in µs, from culling phase one's start.

| Build | In flight | CPU frame | GPU frame | `dynamic_tlas_build` | Froxel | Shadow mask | Lit | Tonemapping |
|---|---:|---:|---:|---:|---|---|---|---|
| #383 | 2 | 7,009.0 | 16,512.2 | 0.0 | 886–1,271 | 3,896–10,496 | 10,509–16,163 | 12,503–16,488 |
| #383 | 1 | 4,922.2 | 16,019.6 | 668.0 | 3–589 | 3,783–10,814 | 3,752–15,007 | 11,344–15,328 |
| #385 | 2 | 7,378.8 | 16,506.0 | 0.0 | 886–1,272 | 3,900–10,508 | 10,521–16,164 | 12,504–16,487 |
| #387 | 2 | 7,615.8 | 17,615.1 | 0.0 | −3–569 | 3,772–13,407 | 3,757–17,252 | 13,514–17,580 |
| `main` | 2 | 8,063.7 | 20,192.5 | 0.0 | −3–581 | 3,782–15,981 | 3,755–19,836 | 13,605–20,161 |
| `main` | 1 | 4,903.4 | 20,702.8 | 670.6 | 56–601 | 3,784–15,984 | 3,752–19,678 | 13,596–20,002 |

#383 reproduces #378's figures: 16.5 ms queued against 15.3 ms of passes
with one frame in flight. On `main`, the queued GPU frame, 20,192.5, is
the one-in-flight frame less its exposed build (20,032), within noise.

The variants of `main`'s shadow mask pass, two interleaved rounds. *Direct
only* leaves out the two indirect dispatches and the work they launch.
*Zero indirect* is *direct only* with an indirect dispatch of zero
workgroups added at the pass's start. Its arguments come from the buffer
the pass clears before it, and it launches nothing.

| Variant | Round | In flight | CPU frame | GPU frame | `dynamic_tlas_build` | Froxel | Shadow mask | Lit | Tonemapping |
|---|---:|---:|---:|---:|---:|---|---|---|---|
| Direct only | 1 | 2 | 7,365.2 | 17,491.7 | 0.0 | 892–1,277 | 3,913–11,155 | 11,167–17,123 | 13,157–17,456 |
| Zero indirect | 1 | 2 | 7,207.1 | 17,114.6 | 0.0 | −3–583 | 3,848–11,853 | 3,879–16,625 | 11,928–17,011 |
| Direct only | 1 | 1 | 5,061.3 | 17,305.2 | 674.0 | 55–590 | 3,792–11,562 | 3,758–16,073 | 11,836–16,474 |
| Direct only | 2 | 2 | 7,136.3 | 17,563.5 | 0.0 | 893–1,278 | 3,915–11,218 | 11,232–17,192 | 13,239–17,525 |
| Zero indirect | 2 | 2 | 6,940.3 | 16,431.6 | 0.0 | −3–598 | 3,801–11,536 | 3,784–16,059 | 11,958–16,397 |
| Direct only | 2 | 1 | 5,035.9 | 16,958.4 | 670.9 | 55–582 | 3,765–11,508 | 3,734–15,914 | 11,849–16,253 |

Single runs, two frames in flight, all losing the overlap: `main` with
only the pass's first dispatch (GPU frame 17,212.2), *direct only* with
the queue's residency set (17,433.4) and with the build submitted with
the frame (17,408.0), and #385 with its one dispatch issued twice
(23,127.8). #385 with no workgroups dispatched keeps it: Froxel −3–581,
lit 3,749–9,798.

The raw timestamps show the whole queued frame running one pass after
another, and not only the lit pass waiting. In *direct only*, the lit
pass starts 11 µs after the shadow mask pass ends. The next frame's
build, which waits for this frame's shadow mask pass, runs beside the
lit pass's start. That next frame's culling then waits for this frame's
tonemapping, and its Froxel pass waits for culling. With the overlap
kept, the lit pass's vertex work runs beside the shadow mask pass, and
the build ends near the lit pass's end. With rays off there is no shadow
mask pass, and #378 measured queued frames keeping the overlap.

## `town`'s CPU stages slow because the P-core clocks down while the main thread waits (2026-10-30, #381)

**Verdict.** When `town` is GPU-bound, the main thread blocks for the
oldest frame in flight in every frame, and in most runs its P-core then
runs about 30% slower for the whole frame. The clock is read through
work, not a counter (`powermetrics` needs root): a fixed chain of 2,000
dependent multiply-adds, timed on the main thread at three points of
each frame, takes 2.58–3.04 µs in those runs against 1.92–2.04 µs
spin-waiting, and `prepare_frame` slows by the same ratio, 1,812 against
1,307 µs. The thread never runs on an efficiency core and stays on one
P-core cluster across the wait, so neither migration nor a cold L2
explains it; its priority does not move it either. Spin-waiting for the
frame instead of blocking keeps the clock up: the CPU frame reads
4,977 µs against 6,877–7,279, the dynamic TLAS's CPU line 931–937 µs
against 1,302–1,326, under its 1.1 ms ceiling, and the GPU frame moves
by at most 1.4%. Apple asks games not to busy-wait [ref:apple-tech-talk-110147-busy-waits],
so the engine's runtime keeps blocking, and the owner chose option 1
below: `praxis bench` alone spin-waits.

Apple M4 Pro (8 performance and 4 efficiency cores), macOS 27.0.1, wgpu
30.0.1 on Metal, release build of `19df94fa` with a measurement patch,
not committed. The patch timed the multiply-add chain at each frame's
start (after the wait), after `update` and after `render`, read the core
number from `TPIDR_EL0`'s low bits (cores 0–3 are the efficiency
cluster, 4–7 and 8–11 the two performance clusters, mapped by timing the
same chain on each), logged each CPU stage's median, and switched by
environment variable the frames in flight, a spin-wait (`device.poll`
with a zero timeout, in a loop) and a priority of 45 set with
`pthread_setschedparam` under the default time-sharing policy. `praxis bench <dir> --skip-aliasing town` at
2560×1440 with 4x MSAA, 1,800 measured frames, no other GPU work; the
patch's core counts span every frame after the first 100, 1,948 a run.

Medians in µs, from the patch's log rather than `praxis report`, whose
tables hold neither stages nor the chain; the chain's medians with rays
on, at the frame's start, after `update` and after `render`. Runs in the
order they ran; the default's first run was the only one with a fast
clock.

| Run | CPU frame | Dynamic TLAS, CPU | GPU frame | `prepare_frame` | `propagate_world_transforms` | `encode` | `submit` | Chain: start, update, render |
|---|---:|---:|---:|---:|---:|---:|---:|---|
| Default (2 in flight) | 5,985.8 | 1,136.2 | 20,155.0 | 1,324.5 | 362.2 | 283.2 | 2,710.1 | 2.04, 1.96, 2.04 |
| 1 in flight | 4,913.6 | 911.5 | 20,630.5 | 1,285.7 | 344.4 | 166.7 | 2,129.0 | 2.46, 1.92, 2.00 |
| Default | 7,278.5 | 1,325.5 | 20,150.9 | 1,804.0 | 481.7 | 242.1 | 3,311.2 | 2.67, 2.58, 2.92 |
| Spin-wait | 4,977.5 | 937.2 | 20,119.1 | 1,307.2 | 351.5 | 201.2 | 2,072.5 | 2.00, 1.92, 2.00 |
| Priority 45 | 6,904.2 | 1,301.9 | 20,135.0 | 1,811.1 | 488.2 | 244.7 | 2,935.3 | 2.75, 2.75, 3.17 |
| Default | 6,877.1 | 1,301.7 | 20,136.3 | 1,812.3 | 483.4 | 244.9 | 2,918.0 | 2.75, 2.75, 3.04 |
| 1 in flight | 5,347.5 | 963.3 | 20,638.9 | 1,259.7 | 310.1 | 165.2 | 2,568.9 | 2.25, 1.96, 2.04 |
| Spin-wait | 4,976.1 | 931.0 | 20,140.8 | 1,306.5 | 353.2 | 204.7 | 2,066.9 | 2.00, 1.96, 2.04 |
| Default | 6,907.4 | 1,307.8 | 20,140.1 | 1,812.4 | 482.7 | 245.2 | 2,928.0 | 2.75, 2.75, 3.00 |

In every run, at most 1 of 1,948 frames started on an efficiency core,
and at most 14 changed performance cluster between one frame's `render`
and the next frame's start; with one exception, a few hundred changed
core within a cluster, which shares its L2. With rays off, the GPU frame
is shorter but still longer than the CPU frame, and the default runs'
chain reads 2.54 µs at the start, the fast first run's included.

What the measurements say about the cause:

- **The clock, not the work.** The chain does the same work in every
  frame, so its time is the core's speed. Where it reads 2.75 µs, 1.4
  times 1.96, `prepare_frame` and `propagate_world_transforms` read 1.39
  and 1.37 times their spin-wait medians.
- **Blocking, not the GPU's load.** Spin-waiting leaves the GPU exactly
  as busy, two frames in flight and the GPU frame within 40 µs, yet the
  clock stays fast. Apple names the kernel's scheduler as what sets a
  cluster's frequency from its workload
  [ref:apple-tech-talk-110147-cluster-frequency]; how it weighs a thread
  that blocks for most of each frame is not published.
- **The wait's length and timing.** With one frame in flight the thread
  blocks for longer, about 15 ms a frame, and the chain is slow at the
  frame's start, 2.25–2.46 µs, but fast again by the end of `update`.
  The frame then runs while the GPU is idle. With two in flight it runs
  beside the GPU and stays slow throughout.
- **Not priority or QoS.** The main thread of a process started from a
  shell reports `QOS_CLASS_USER_INTERACTIVE` (`0x21`), but the kernel
  holds it at priority 31, the default class's, whichever class a QoS
  call asks for. The kernel lowers the interactive and initiated classes
  to the legacy one for an app-type task without an application role
  [ref:xnu-task-policy-role-qos-ceiling], which fits what was measured;
  the patch did not read the process's app type or role. Priority 45,
  what Apple recommends for a game's render thread
  [ref:apple-wwdc18-612-render-thread-priority], took effect under the
  default time-sharing policy and left the stages as slow as the
  default; the round-robin policy, whose priority does not decay, was
  not tried.
- **Not migration.** No frame ran on an efficiency core and the
  performance cluster held across the wait, so the L2 stays warm.
- **Not all of it.** The first default run kept a fast clock, yet its
  `encode` and `submit` read 283 and 2,710 µs against spin-waiting's
  201–205 and 2,067–2,073, and its CPU frame 5,986. Blocking costs
  about 1 ms there that the clock does not explain; this note does not
  find what.

The ticket's stages from #378 do not all reproduce: `prepare_frame` now
reads 1,812 µs blocked and 1,307 spin-waiting. #358's sun shadow edge
rays have since made the GPU frame 20.1 ms, so the thread waits longer
in each frame.

**The options the owner chose from.** M3's CPU ceilings, the CPU frame's 6 ms and
the dynamic TLAS's 1.1 ms, measure the main thread's cost when it is on
the critical path. Blocked behind a GPU-bound frame it is not, and its
clock falls because it has the time.

1. **The bench spin-waits; the window keeps blocking** (recommended).
   `praxis bench` waits for the oldest frame by polling with a zero
   timeout, so the CPU lines read the work at full clock, and the GPU
   lines are unchanged. No extra run; the busy-wait burns a P-core for
   the bench's few minutes only. The bench then differs from the window
   in how it waits, which the window's own CPU times would show.
2. **The bench reads the CPU lines from a run with one frame in flight.**
   The thread blocks, as Apple asks, and the lines read 4,914–5,348 µs
   and 912–963 µs; the clock's ramp after each wait stays in them. The
   GPU lines keep today's run, so each scene runs a third time.
3. **The engine spin-waits everywhere.** The window's CPU frame would
   read the same as the bench's, but Apple asks games not to: a
   busy-wait holds a P-core and spends the thermal headroom a GPU-bound
   frame needs [ref:apple-tech-talk-110147-busy-waits].
4. **No change.** The CPU lines keep reading the slowed clock whenever
   `town` is GPU-bound, over both ceilings, for a cost the frame does
   not pay.

**After the change.** `town`'s Baseline is re-recorded from the build
that spin-waits, the only Baseline whose CPU lines moved: every other
scene's compare passes on its CPU lines. By the time it was recorded the
machine read slower than an hour before, the blocking build's CPU frame
8,180 µs where it had read 6,877–7,279. The re-recorded run against the
previous Baseline:

| Time, µs | Median | p95 | Baseline median | Baseline p95 | Δ median | Ratio | Budget |
|---|---:|---:|---:|---:|---:|---:|---:|
| CPU frame | 5,597.8 | 6,149.2 | 8,223.8 | 9,431.9 | -2,626.1 | 0.681 | 6,000.0 |
| Dynamic TLAS, CPU | 1,018.9 | 1,210.1 | 1,566.1 | 1,792.4 | -547.2 | 0.651 | 1,100.0 |
| GPU frame | 20,153.0 | 20,775.0 | 20,489.1 | 21,334.4 | -336.1 | 0.984 | 12,000.0 |
| Gate, rays off | 8,689.8 | 9,006.1 | 8,686.5 | 8,968.4 | +3.2 | 1.000 | 6,000.0 |
| Shadow-ray time | 10,988.5 | 11,643.7 | 11,271.8 | 12,273.6 | -283.2 | 0.975 | — |

The dynamic TLAS's CPU line is under its 1.1 ms ceiling at the median,
not at the p95; the CPU frame is under 6 ms at the median but not at the
p95. Two full runs read 5,529–5,598 µs for the CPU frame, against
4,977–5,127 in the `--skip-aliasing` pair below, so the Baseline is the
looser of the two forms.

Against the runs with one frame in flight, the GPU idle at each frame's
start, spin-waiting's stages read `prepare_frame` 1,307 against
1,260–1,286 µs, within 4%, but `propagate_world_transforms` up to 14%
over and `encode` 21–24% over; `submit`, 2,067–2,073 against
2,129–2,569, is under. The ticket's 5% holds for `prepare_frame` and
`submit`, not for `propagate_world_transforms` or `encode`. CI's lavapipe keeps the blocking wait: its rasterizer runs
on the CPU, where a spinning main thread would take a core from it. The
RTX 2070 SUPER's Baselines were recorded blocking. An
interleaved pair from one build, switched between the two waits by a
patch, `--skip-aliasing`, each against the previous Baseline; blocking:

| Time, µs | Median | p95 | Baseline median | Baseline p95 | Δ median | Ratio | Budget |
|---|---:|---:|---:|---:|---:|---:|---:|
| CPU frame | 8,180.0 | 9,032.9 | 8,223.8 | 9,431.9 | -43.8 | 0.995 | 6,000.0 |
| Dynamic TLAS, CPU | 1,567.8 | 1,752.5 | 1,566.1 | 1,792.4 | +1.7 | 1.001 | 1,100.0 |
| GPU frame | 20,473.1 | 21,132.3 | 20,489.1 | 21,334.4 | -16.0 | 0.999 | 12,000.0 |
| Gate, rays off | 8,798.4 | 9,263.1 | 8,686.5 | 8,968.4 | +111.9 | 1.013 | 6,000.0 |
| Shadow-ray time | 11,167.7 | 12,096.2 | 11,271.8 | 12,273.6 | -104.1 | 0.991 | — |

Spin-waiting:

| Time, µs | Median | p95 | Baseline median | Baseline p95 | Δ median | Ratio | Budget |
|---|---:|---:|---:|---:|---:|---:|---:|
| CPU frame | 4,977.2 | 5,392.8 | 8,223.8 | 9,431.9 | -3,246.6 | 0.605 | 6,000.0 |
| Dynamic TLAS, CPU | 943.5 | 1,057.5 | 1,566.1 | 1,792.4 | -622.6 | 0.602 | 1,100.0 |
| GPU frame | 20,759.1 | 21,608.2 | 20,489.1 | 21,334.4 | +270.0 | 1.013 | 12,000.0 |
| Gate, rays off | 8,911.1 | 9,474.8 | 8,686.5 | 8,968.4 | +224.6 | 1.026 | 6,000.0 |
| Shadow-ray time | 11,287.0 | 12,390.2 | 11,271.8 | 12,273.6 | +15.2 | 1.001 | — |

That pair's GPU frame is 1.4% longer spin-waiting, where the earlier
runs' were within 40 µs; a busy P-core may take power the GPU would
otherwise have, and judging GPU lines needs that in mind.

On the light scenes, `pbr-sweep` and `normal-tangent`, `lit_pass` and
`tonemapping_pass` read about 490 and 795 µs in some runs and 3,000 and
3,300 in others, with either wait and the GPU frame unchanged, and
`texture-wall`'s passes read 70–80% over their Baseline while its GPU
frame matches it. Pass lines on those scenes are not yet a reliable
measure; #399 takes them.

## minification's far moiré is in the box-filtered reference (2026-10-30, #359)

**Verdict.** The arcs and diagonal stripes in `minification`'s far
checker band at 2560×1440 are in the supersampled reference too, so no
step of the texture path aliases them: they are what a box over each
pixel lets through. A reference that integrates the checker exactly over
each of 3×3 subpixels, box-filtered in linear light, shows the same arcs
at the same places and strength, and the capture lies 1.68 8-bit steps
RMSE from it in the band's sides. The Apple sampler, the cooker's box
mips and their BC encoding each move the band by less than a step, the
16x clamp by 1.3 steps, about as much as the 1x and 3x references
differ, and none of them makes or removes the arcs. A Gaussian
reconstruction of the same exact subpixels instead of a box removes most
of the arcs, at the cost of blurring the resolved checks; that is a
choice of filter, a technique decision, not a defect to fix here.

Apple M4 Pro, macOS 27.0.1, wgpu 30.0.1 on Metal, release build of
`2550e643`, and of `2550e643` with a measurement patch, not committed,
that replaces the lit pass's albedo sample with a variant chosen by an
environment variable and reads the colour sampler's anisotropy from
another. Its control, today's sample at 16x, matches `2550e643`'s
capture pixel for pixel. Every image is `praxis capture minification` at
the Golden's frame, 59, at 2560×1440 or at 7680×4320 reduced to
2560×1440 with a box in linear light (`magick -colorspace RGB -filter box
-resize`). The far band is rows 495 to 599, the floor from about 60 m to
15 m out along the centre, where a pixel's footprint along the floor is
14 to 0.9 periods of the checker's 1/8 m; it is scored on its outer 800
pixels each side, where the moiré is strongest and the light's
reflection, which specular antialiasing widens more at 1x than at 3x,
does not reach. The checker's period across the view stays about 4 to
14 pixels there, so the checks stay resolved across and unresolved along.

The variants, each an albedo for the same lighting:

- **Exact.** The checker's mean over the pixel's footprint, the
  parallelogram `uv ± dpdx(uv)/2 ± dpdy(uv)/2`: exact along its longer
  side, stepping cell to cell, at 32 lines across the shorter. A 16×16
  grid of point samples of the checker agrees with it within 1.32 steps
  at 3x, so the reference has converged.
- **Software filter, Vulkan rule.** N bilinear taps of the cooked mips,
  spaced evenly over the pixel along its longer screen derivative, at the
  level and count the Vulkan specification gives, `log2(major / N)` with
  N = `ceil(major / minor)`, clamped at 16 or not
  [ref:vulkan-anisotropy-lod].
- **Mip 0.** A 16×16 grid of bilinear samples of the cooked mip 0, BC
  included, at 3x.
- **Anisotropy 8x and 1x.** Today's sample with the sampler's anisotropy
  clamped lower.

Far band, in 8-bit steps: the moiré's strength as the standard deviation
of the band's grey minus its Gaussian blur of σ 6 px, and RMSE against the
two exact references:

| Image | Moiré | RMSE against exact, 3x box | RMSE against exact, 1x |
|---|---:|---:|---:|
| Capture, `2550e643` | 6.21 | 1.68 | 1.44 |
| Exact, 3x box (the reference) | 6.01 | 0 | 1.17 |
| Exact, 1x | 6.35 | 1.17 | 0 |
| Hardware sample, 3x box (the ticket's reference) | 6.00 | 0.48 | 1.24 |
| Software filter, 16 taps at most | 6.20 | 1.67 | 1.43 |
| Software filter, unclamped | 6.27 | 1.13 | 0.49 |
| Mip 0, 3x box | 5.99 | 0.91 | 1.45 |
| Anisotropy 8x | 5.63 | 2.99 | 3.14 |
| Anisotropy 1x | 0.38 | 10.52 | 11.02 |
| Exact, 3x, Gaussian of σ 0.75 px (`magick -filter gaussian`) | 1.48 | 9.05 | 9.59 |

- **The reference has it.** Both 3x references, exact and hardware,
  carry the moiré at the capture's strength, and their crops show the
  same arcs in the same places. A box's mean of detail finer than itself
  never settles to zero: it leaves a residue that shrinks only slowly as
  the footprint grows and changes sign as the footprint gains or loses
  part of a period, and one sample per pixel of that residue beats into
  the arcs.
- **The adapter's anisotropic approximation.** The capture lies 0.23
  steps from the software filter at 16 taps, so on this floor the M4
  Pro's sampler filters as one built from the Vulkan rule does; the
  specification leaves the scheme to the implementation.
- **The LOD the clamp picks.** Past 16 the clamp reads a coarser mip and
  blurs across the view, as the ticket expected, but along the view its
  16 taps still cover the footprint, which is where the moiré lives:
  unclamped, the software filter comes within 0.49 steps of the exact 1x
  mean, and keeps the moiré. Clamped and unclamped differ by 1.30
  steps.
- **The cooker's mips and BC.** The unclamped software filter reads the
  cooked mips and comes within 0.49 steps of the exact mean; mip 0, BC encoded,
  within 0.91 of the exact reference.
- **What would remove it.** A filter wider than the pixel, here a
  Gaussian over the 3x subpixels, takes the moiré from 6.0 to 1.5 and
  blurs the checks that the box resolves, 9 steps from the box reference.
  Choosing a pixel filter, or a texture filter wider than the pixel, is a
  technique decision (`docs/agents/workflow.md`, Tickets), proposed as
  #388; ADR 0008 rules out the temporal kind.

Images, on the `pr-images` branch at `47f4fe3`: the
[capture](https://raw.githubusercontent.com/gariasf/praxis/47f4fe3ee0354fc0c574c3f81ea81cd680be9704/359/capture.png),
the [exact reference](https://raw.githubusercontent.com/gariasf/praxis/47f4fe3ee0354fc0c574c3f81ea81cd680be9704/359/reference-exact.png),
the [hardware reference](https://raw.githubusercontent.com/gariasf/praxis/47f4fe3ee0354fc0c574c3f81ea81cd680be9704/359/reference-hardware.png),
the capture's [difference](https://raw.githubusercontent.com/gariasf/praxis/47f4fe3ee0354fc0c574c3f81ea81cd680be9704/359/difference-capture-vs-reference-exact.png)
from the exact reference, mostly the light's reflection, and the far
band's sides doubled, the capture above the references and the Gaussian
([left](https://raw.githubusercontent.com/gariasf/praxis/47f4fe3ee0354fc0c574c3f81ea81cd680be9704/359/far-band-left-2x.png),
[right](https://raw.githubusercontent.com/gariasf/praxis/47f4fe3ee0354fc0c574c3f81ea81cd680be9704/359/far-band-right-2x.png))
and the software filters beside the exact 1x mean
([left](https://raw.githubusercontent.com/gariasf/praxis/47f4fe3ee0354fc0c574c3f81ea81cd680be9704/359/far-band-left-2x-filters.png)).

## Option D, a visibility buffer, prototyped on `town`: the gate stays past 6 ms (2026-10-28, #297)

**Verdict.** Option D does not reach ADR 0019's gate on `town` and does
not beat A there: in the median rounds the gate reads 8.77 ms against
A's 8.67 and the 6 ms limit, 1.2% slower (D 8.77 to 8.81 ms over three
rounds, A 8.63 to 8.69), and 8.43 ms, 2.3% faster than A's 8.63 in its
round, with each pixel's own derivatives in place of A's per-quad ones. Shading
from IDs in compute costs on the M4 Pro about what the forward lit pass
costs: the IDs themselves are cheap, about 0.22 ms in the depth pre-pass,
but nothing D removes from the gate (quad overdraw, the lit pass's vertex
work at depth equal) outweighs the per-pixel triangle rebuild. With shadow
rays on, D's GPU frame reads 1.5 ms longer than A's (16.9 against 15.4 ms),
and it takes 58,982,432 bytes more GPU memory, the 4x IDs and a 32-byte
uniform. Its CPU frame reads 2.1 ms shorter. The image matches A's at
`town`'s eight frames within the Goldens' tolerance but at 5 to 617 of
230,400 pixels at 640×360, and at 23 to 8,947 of 3,686,400 at 2560×1440:
isolated pixels on the silhouettes of sub-pixel geometry. The prototype
stays on its branch, `prototype/visibility-d` at b846161. Both options
ADR 0019 named are now measured on `town`, and neither moves the gate:
what breaches it is the triangles every option draws.

**Shape as built.** With the `visibility_buffer` Render switch on
(`--visibility-buffer` on `bench` and `capture`), both depth passes write
each sample's triangle, its primitive index in its phase's draw with a bit
marking phase two's, into a 4x Rg16Uint target beside depth, and with
shadow rays on the surface normals beside it; phase two's depth is a pass
of its own either way. The IDs are written in the depth passes, not in a
pass at depth equal as option B's prototype wrote them, so they cost 0.22
ms in the pre-pass rather than B's 2.08 ms pass; D draws nothing again, so
the IDs need only agree with themselves. Each ID entry point reads a flat
input, the Material ID, so the M4 Pro merges no fragments (#348). A compute
material pass replaces the lit pass: per pixel it reads the four samples'
IDs, and for each distinct triangle among them, rebuilds its corners from
the frame's draw as the vertex shader does, takes perspective-correct
weights from the corners' clip x, y and w (2D homogeneous coordinates, no
divide by w, so corners behind the camera need no clipping), samples every
Material with `textureSampleGrad` in one shader, lights the surface with
the lit pass's own code, moved into a part both share, and averages the
triangles' colours weighted by the samples each covers, uncovered samples
taking the clear colour, into the HDR target. That is the lit pass's
shading rate under 4x MSAA, once per triangle per pixel at the pixel's
centre, resolved as its hardware resolve averages: neither every sample
shaded at edges nor sample 0 alone. The pass reads 9 storage buffers in
its compute stage, the Capability floor's limit, so it declares the frame
and geometry buffers it reads in groups of its own and has the GPU copy
phase two's first index into its uniform rather than bind the frame's
draw. The device requests `PRIMITIVE_INDEX` beside the floor where the
adapter has it, as B's prototype did.

**Derivatives.** Gradients come from evaluating the triangle on its plane
at neighbouring pixel centres, as helper lanes would. Taken from each
pixel's own right and lower neighbours, `town` differed from A past the
tolerance at 132 to 2,054 pixels per frame at 640×360; taken across the
pixel's 2×2 quad, from its top left pixel, at 5 to 617, so the lit
pass's `dpdx` and `dpdy` on the M4 Pro behave as one difference per quad.
The prototype measures the quad form, which matches A's image; it costs
the material pass one more normal-Texture sample and weight evaluation per
triangle, and the gate 365 µs (round 4 below).
The per-pixel form is the one option D's research note credits with right
filtering, and neither is wrong; it is what a D adopted for its own sake
would ship.

Apple M4 Pro, macOS 27.0.1, wgpu 30.0.1 on Metal, release builds of the
prototype branch. `praxis bench <dir> town` at 2560×1440 with 4x MSAA,
1,800 measured frames, three rounds, each A (the switch off) then D
(`--visibility-buffer`), no other GPU work, load average 4.2 at the start; round
4 adds D after the review's fix (b846161) and F, D with per-pixel
derivatives, a local variant. Medians per round, in µs:

| Round | Build | Gate, rays off | GPU frame | CPU frame | `depth_prepass` | `material_pass` |
|---|---|---:|---:|---:|---:|---:|
| 1 | A | 8,667.3 | 15,378.7 | 16,439.0 | 2,139.1 | — |
| 1 | D | 8,806.8 | 16,941.5 | 14,583.0 | 2,355.4 | 5,390.5 |
| 2 | A | 8,691.3 | 15,404.7 | 16,850.0 | 2,138.1 | — |
| 2 | D | 8,770.2 | 16,961.7 | 14,372.5 | 2,355.8 | 5,412.8 |
| 3 | A | 8,631.6 | 15,328.0 | 16,350.5 | 2,140.0 | — |
| 3 | D | 8,767.2 | 16,883.3 | 14,197.6 | 2,357.0 | 5,375.0 |
| 4 | A | 8,631.7 | 15,329.5 | 16,528.8 | 2,141.0 | — |
| 4 | D | 8,795.0 | 16,945.0 | 14,360.0 | 2,357.4 | 5,419.5 |
| 4 | F | 8,430.5 | 16,634.8 | 14,470.6 | 2,337.4 | 5,064.0 |

Pass times are taken in frames with shadow rays on and overlap on Metal:
A's `lit_pass` reads 11,256 µs and D's `tonemapping_pass` 12,424 µs
against A's 4,029, each spanning time it spends waiting on the pass
before. They do not add up to either frame, and the A/B compares spans,
the gate and the GPU frame. D's GPU frame grows by more than its gate,
with shadow-ray time 7,154 µs against A's 6,265, by the mechanism #378
found (the section below): D's CPU frame, 14.4 ms, is shorter than its
GPU frame, so frames queue and Metal stops overlapping the passes it
overlaps when the GPU is idle at a frame's start, as it is under A's
16.4 ms CPU frame. That CPU frame is 2.1 ms shorter because the material
pass binds no TLAS, each use of which cost wgpu-core 30.0.1 a walk over
every Instance's BLAS (#352). Since #378 only the shadow mask pass binds
them, so on `main` A loses this CPU gap and the overlap alike, and the
GPU-frame comparison above holds for the code it measured, not for
today's.

A's median round, 1, against `town`'s Baseline:

| Time, µs | Median | p95 | Baseline median | Baseline p95 | Δ median | Ratio | Budget |
|---|---:|---:|---:|---:|---:|---:|---:|
| CPU frame | 16,439.0 | 17,179.0 | 16,901.6 | 18,152.2 | -462.6 | 0.973 | 6,000.0 |
| Dynamic TLAS, CPU | 974.1 | 1,100.1 | 1,014.2 | 1,155.1 | -40.1 | 0.960 | 1,100.0 |
| GPU frame | 15,378.7 | 16,476.0 | 15,399.8 | 16,383.5 | -21.1 | 0.999 | 12,000.0 |
| Gate, rays off | 8,667.3 | 9,381.3 | 8,654.9 | 9,256.8 | +12.4 | 1.001 | 6,000.0 |
| Shadow-ray time | 6,265.3 | 7,488.9 | 6,338.3 | 7,388.1 | -73.0 | 0.988 | — |
| `bend_pass` | 0.0 | 0.0 | 0.0 | 0.0 | +0.0 | — | — |
| `blas_refit` | 0.0 | 0.0 | 0.0 | 0.0 | +0.0 | — | — |
| `culling_phase_one` | 1,107.9 | 1,154.2 | 1,113.1 | 1,154.9 | -5.2 | 0.995 | — |
| `culling_phase_two` | 169.4 | 193.2 | 169.4 | 192.6 | +0.0 | 1.000 | — |
| `depth_prepass` | 2,139.1 | 2,235.1 | 2,117.8 | 2,213.8 | +21.3 | 1.010 | — |
| `depth_pyramid_pass` | 260.4 | 322.7 | 260.3 | 305.2 | +0.1 | 1.000 | — |
| `dynamic_tlas_build` | 49.7 | 544.7 | 100.5 | 573.2 | -50.8 | 0.494 | 1,000.0 |
| `froxel_pass` | 528.2 | 680.1 | 536.5 | 684.5 | -8.2 | 0.985 | — |
| `lit_pass` | 11,256.4 | 11,999.5 | 11,269.8 | 12,014.8 | -13.4 | 0.999 | — |
| `material_pass` | 0.0 | 0.0 | — | — | — | — | — |
| `phase_two_depth_pass` | 58.3 | 112.8 | 59.0 | 113.6 | -0.7 | 0.988 | — |
| `shadow_mask_pass` | 6,983.8 | 7,758.0 | 7,041.0 | 7,802.9 | -57.2 | 0.992 | — |
| `tonemapping_pass` | 4,028.5 | 7,053.5 | 4,010.0 | 6,448.4 | +18.5 | 1.005 | — |

| Counter | Value | Baseline | Δ | Ratio | Budget |
|---|---:|---:|---:|---:|---:|
| `draw_calls` | 4 | 4 | +0 | 1.000 | — |
| `instances_drawn` | 137,730 | 137,730 | +0 | 1.000 | — |
| `triangles_drawn` | 5,552,214 | 5,552,214 | +0 | 1.000 | — |
| `instances_overflowed` | 0 | 0 | +0 | — | — |
| `uploaded_bytes` | 2,049,344 | 2,049,344 | +0 | 1.000 | — |
| `gpu_memory_bytes` | 675,535,944 | 675,537,864 | -1,920 | 1.000 | 8,000,000,000 |
| `arena_bytes_in_use` | 85,280 | 85,280 | +0 | 1.000 | — |
| `heap_allocations` | 10,489 | 10,489 | +0 | 1.000 | — |

D's median round, 2, against the same Baseline:

| Time, µs | Median | p95 | Baseline median | Baseline p95 | Δ median | Ratio | Budget |
|---|---:|---:|---:|---:|---:|---:|---:|
| CPU frame | 14,372.5 | 14,907.5 | 16,901.6 | 18,152.2 | -2,529.1 | 0.850 | 6,000.0 |
| Dynamic TLAS, CPU | 1,001.5 | 1,096.8 | 1,014.2 | 1,155.1 | -12.6 | 0.988 | 1,100.0 |
| GPU frame | 16,961.7 | 18,031.7 | 15,399.8 | 16,383.5 | +1,561.9 | 1.101 | 12,000.0 |
| Gate, rays off | 8,770.2 | 9,133.8 | 8,654.9 | 9,256.8 | +115.3 | 1.013 | 6,000.0 |
| Shadow-ray time | 7,154.0 | 8,255.9 | 6,338.3 | 7,388.1 | +815.7 | 1.129 | — |
| `bend_pass` | 0.0 | 0.0 | 0.0 | 0.0 | +0.0 | — | — |
| `blas_refit` | 0.0 | 0.0 | 0.0 | 0.0 | +0.0 | — | — |
| `culling_phase_one` | 1,131.8 | 1,170.8 | 1,113.1 | 1,154.9 | +18.8 | 1.017 | — |
| `culling_phase_two` | 168.2 | 184.4 | 169.4 | 192.6 | -1.2 | 0.993 | — |
| `depth_prepass` | 2,355.8 | 2,619.8 | 2,117.8 | 2,213.8 | +238.0 | 1.112 | — |
| `depth_pyramid_pass` | 258.7 | 269.0 | 260.3 | 305.2 | -1.6 | 0.994 | — |
| `dynamic_tlas_build` | 511.0 | 663.5 | 100.5 | 573.2 | +410.5 | 5.085 | 1,000.0 |
| `froxel_pass` | 560.2 | 582.8 | 536.5 | 684.5 | +23.8 | 1.044 | — |
| `lit_pass` | 0.0 | 0.0 | 11,269.8 | 12,014.8 | -11,269.8 | 0.000 | — |
| `material_pass` | 5,412.8 | 5,920.3 | — | — | — | — | — |
| `phase_two_depth_pass` | 60.9 | 115.8 | 59.0 | 113.6 | +1.9 | 1.032 | — |
| `shadow_mask_pass` | 6,569.5 | 7,272.7 | 7,041.0 | 7,802.9 | -471.5 | 0.933 | — |
| `tonemapping_pass` | 12,423.6 | 13,334.3 | 4,010.0 | 6,448.4 | +8,413.5 | 3.098 | — |

| Counter | Value | Baseline | Δ | Ratio | Budget |
|---|---:|---:|---:|---:|---:|
| `draw_calls` | 3 | 4 | -1 | 0.750 | — |
| `instances_drawn` | 137,730 | 137,730 | +0 | 1.000 | — |
| `triangles_drawn` | 5,552,214 | 5,552,214 | +0 | 1.000 | — |
| `instances_overflowed` | 0 | 0 | +0 | — | — |
| `uploaded_bytes` | 2,049,360 | 2,049,344 | +16 | 1.000 | — |
| `gpu_memory_bytes` | 734,518,376 | 675,537,864 | +58,980,512 | 1.087 | 8,000,000,000 |
| `arena_bytes_in_use` | 85,280 | 85,280 | +0 | 1.000 | — |
| `heap_allocations` | 10,484 | 10,489 | -5 | 1.000 | — |

`gpu_memory_bytes` reads 1,920 bytes under the Baseline on both sides: the
GPU stats readback left the count after the Baseline was recorded (#349).
D adds the 4x visibility IDs, 58,982,400 bytes, and its uniform; its 4x
colour target stays allocated unused, memoryless on the M4 Pro. `uploaded_bytes`
grows by the clear colour's 16 bytes a frame.

**Images.** `cargo test --release --test visibility_buffer` captures
`town` at the Goldens test's eight frames with the switch off and on, and
with `PRAXIS_VISIBILITY_IMAGES=<directory>` writes both and their
difference; it allows 700 pixels past the tolerance per frame. Pixels past
one 8-bit step, per frame, at 640×360: 5, 10, 107, 561, 604, 657, 590 and
617; at 2560×1440 (`praxis capture town <png> 2560x1440 --frame <n>` with
and without `--visibility-buffer`, then `praxis difference`): 23, 29, 735,
8,060, 8,802, 8,947, 8,693 and 8,719, the largest channel difference 132.
The differing pixels sit alone on the edges of rooftop objects and other
geometry under a pixel wide.

**What it leaves.** The owner kept A and the 6 ms, and ADR 0019 now
records the reopen clause as spent on `town` until LOD
([decision](https://github.com/gariasf/praxis/issues/297#issuecomment-6491023439)): B and D
are prototyped, and no form of either takes more than 2.3% off A's gate
(B added 1.9 to 3.5 ms). The gate's 8.6 ms is the frame's triangles: culling 1.3 ms, the depth
pre-pass 2.1 and shading, in the lit pass or the material pass, roughly 5,
the pass times overlapping as above. Fewer triangles is the lever every
option shares, which on `town` means LOD (#360, M4's charting). A D for its
own sake would need `PRIMITIVE_INDEX` in the floor, 59 MB at 1440p, a
storage-buffer limit above the floor's 9 for any more inputs, and the
transparent pass forward beside it.

## The TLAS bound in the shadow mask pass alone: queued frames, not the split, cost the GPU 1.1 ms (2026-10-28, #378)

**Verdict.** Binding both TLAS only in the shadow mask pass adds no GPU
work. `town`'s `submit` falls from 13.3 to 2.8 ms with rays on, and from
11.3 ms to 26 µs with rays off; the CPU frame falls from 16.9 to 7.0 ms
in the re-recorded Baseline. The GPU frame grows 1.1 ms, as #352's probe
saw, but the cause is the GPU becoming the bottleneck, which any faster
CPU frame brings, not the split. Once the CPU outpaces the GPU, each
frame is queued behind the one running. With rays on, Metal then stops
overlapping passes it overlapped when the GPU was idle at each frame's
start. The lit pass no longer starts beside the shadow mask pass, nor
the Froxel pass beside culling phase one, and the frame's passes span
16.5 ms instead of 15.3. Base's binding layout with upstream's TLAS
dependency dedup patched in, whose CPU also outpaces the GPU, loses the
same overlap; one frame in flight keeps it. #382 takes the lost
overlap. The dynamic TLAS's build, about 0.67 ms of GPU, runs beside the
previous frame when frames queue (it reads 0), and is exposed when the
GPU is idle at the frame's start.

Apple M4 Pro, macOS 27.0.1, wgpu 30.0.1 on Metal, release builds of
`main` at 36d905b6 (base) and of this change (split), with measurement
patches, not committed. The patches logged the median interval between
frames over all but the first 100 frames, each CPU stage's median and
each frame's raw pass timestamps. Switches, by environment variable,
made each frame sleep out the rest of 17 ms after it was submitted
(paced; the frames then took about 20 ms) and set the frames in
flight. One variant patched wgpu-core 30.0.1 with gfx-rs/wgpu#9835's
dedup [ref:wgpu-pr-9835], so each frame's TLAS uses walk their distinct
BLASes only. Another had the dynamic TLAS's first marker read the HDR
target, so the next frame's build waited for this frame's lit pass.
`praxis bench <dir> town` at 2560×1440 with 4x MSAA, 1,800 measured
frames, no other GPU work.

Medians in µs, as `praxis report` prints them; base, split and paced
interleaved over two rounds. The interval is the patch's, with rays on.

| Run | Round | Interval | CPU frame | GPU frame | `dynamic_tlas_build` | Gate, rays off | Shadow-ray time | Dynamic TLAS, CPU |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| Base | 1 | 16,731 | 16,727.3 | 15,392.4 | 104.5 | 8,606.1 | 6,357.9 | 963.0 |
| Split | 1 | 16,427 | 7,229.3 | 16,482.3 | 0.0 | 8,687.4 | 7,367.5 | 1,282.5 |
| Split, paced | 1 | 20,017 | 4,984.2 | 15,972.5 | 670.4 | 8,730.3 | 6,103.2 | 918.0 |
| Base | 2 | 16,471 | 16,480.6 | 15,384.3 | 95.2 | 8,614.2 | 6,323.4 | 967.7 |
| Split | 2 | 16,438 | 6,846.2 | 16,483.9 | 0.0 | 8,700.6 | 6,617.5 | 1,240.5 |
| Split, paced | 2 | 19,889 | 5,490.8 | 16,006.5 | 671.4 | 8,618.9 | 6,298.5 | 969.8 |

Paced, the GPU frame less the build reads 15,302.1 and 15,335.1, against
base's 15,287.9 and 15,289.1. Round 1's passes, base against paced:
`culling_phase_one` 1,113.2 and 1,109.7, `depth_prepass` 2,138.7 and
2,156.8, `shadow_mask_pass` 7,009.1 and 6,972.8, `lit_pass` 11,244.3 and
11,224.6, and the gate within 1.5%. The variants, one run each:

| Run | Frames in flight | CPU frame | GPU frame | `dynamic_tlas_build` | `froxel_pass` | `lit_pass` | Dynamic TLAS, CPU |
|---|---:|---:|---:|---:|---:|---:|---:|
| Split | 1 | 4,870.9 | 15,988.1 | 667.9 | 534.9 | 11,222.9 | 909.1 |
| Split, build after the lit pass | 2 | 7,021.4 | 16,988.3 | 511.7 | 385.6 | 5,545.5 | 1,261.9 |
| Split with the dedup | 2 | 2,548.2 | 16,494.4 | 0.0 | 385.8 | 5,594.2 | 586.5 |
| Base with the dedup | 2 | 2,575.3 | 16,578.2 | 0.0 | 385.7 | 5,623.2 | 583.9 |

Where each pass runs, from the raw timestamps: medians of each pass's
start and end, from culling phase one's start, rays on.

| Run | Froxel | Shadow mask | Lit | Tonemapping |
|---|---|---|---|---|
| Base, 2 in flight, the CPU slower | 51–577 | 3,761–10,805 | 3,725–14,983 | 11,333–15,305 |
| Split, 2 in flight | 888–1,273 | 3,915–10,514 | 10,526–16,166 | 12,521–16,488 |
| Split, 1 in flight | 60–593 | 3,797–10,831 | 3,767–15,004 | 11,354–15,326 |
| Split, build after the lit pass | 897–1,283 | 3,929–10,526 | 10,540–16,127 | 12,486–16,478 |

When the GPU is idle at the frame's start, the lit pass's vertex work
runs beside the shadow mask pass and only its fragment work waits for
the mask; queued, it waits for the whole pass. With rays off, the split's
queued frames keep the overlap: Froxel −3–552, lit 3,333–8,664,
tonemapping 5,312–8,988, as base's. Unpaced, `lit_pass` and
`froxel_pass` change with the overlap, so the GPU frame is the figure
to judge.

In the split, each frame's build waits for the previous frame's shadow
mask pass and runs beside its lit pass. In base it waited for the
previous lit pass, which held the TLAS too, and ran beside the
tonemapping pass. Made to wait for the lit pass again, the build ran
exposed at the frame boundary and the passes still spanned 16.5 ms,
so the build's placement is not the cause. Nor is the size of each
frame's residency set, which the dedup shrinks to the distinct BLASes:
the GPU frame stays 16.5 ms. The dedup arrives with wgpu 31; it takes
the CPU frame to 2.5 ms but leaves the GPU frame as is.

**Every CPU stage runs slower when frames queue.** Stage medians from a
third round, rays on, base, split and paced: `prepare_frame` 1,284,
1,671 and 1,288; `propagate_world_transforms` 366, 453 and 346; the
dynamic TLAS's recording 596, 721 and 552, and its submit 331, 474 and
415; `submit` 13,310, 2,783 and 2,566. With rays off, `submit` reads
11,268, 26 and 35. Queued, the main thread waits for the GPU in each
frame, and stages that touch no TLAS slow by the same 20–45% as the
dynamic TLAS's. Paced with rays off, where the thread sleeps most of
each frame, they slow too (`prepare_frame` 2,445). So the dynamic TLAS's
CPU line's 1.24–1.31 ms, over the 1.1 ms ceiling, is not the split's
cost; with one frame in flight it reads 909 µs. #381 measures the cause.

## `town`'s submit is wgpu's TLAS bookkeeping, not a GPU wait (2026-10-28, #352)

**Verdict.** `town`'s 13 ms `submit` stage is CPU work inside
`queue.submit`, not the main thread waiting on the GPU. wgpu-core 30.0.1
records a TLAS's dependencies as one BLAS per Instance it holds, not one
per distinct BLAS [ref:wgpu-30-tlas-dependency-per-instance]: about
244,000 in the static TLAS. Each flush of a bind group holding a TLAS
adds a use [ref:wgpu-30-use-tlas-per-flush], and at submit every use
walks that whole list twice. Validation reads each BLAS's build index
[ref:wgpu-30-validate-tlas-dependencies], and every dependency joins a residency set made fresh for the submission
[ref:wgpu-30-submit-tlas-dependencies], one `addAllocation` each on Metal
[ref:wgpu-hal-30-metal-residency-per-submit]. The scene-geometry group
holds both TLAS, and the culling phases, the depth passes, the shadow
mask pass and the lit pass all bind it. #204's hand-off to #207 named
this mechanism; these runs measure it. The CPU frame already excludes
GPU waits: capture waits on the oldest frame in flight before `update`,
and a window waits in `get_current_texture`. So the CPU frame is the
main thread's critical path, and the owner kept criterion 1 and ADR
0013's CPU Budget on it, with no new line
([decision](https://github.com/gariasf/praxis/issues/352#issuecomment-6479018726)). Upstream
fixed the duplication on trunk after 30.0.0, in
gfx-rs/wgpu#9835 [ref:wgpu-pr-9835], which is not in 30.0.1.

**Tonemapping's 4 ms is overlap.** In every measured frame the tonemapping
pass's start timestamp lands about 3.7 ms before the lit pass's end, and
its end lands 0.32 ms after it. With its draw removed, the pass reads 32
µs and the GPU frame drops 0.24 to 0.28 ms. Its own cost is about 0.3 ms, and the
rest of its 4 ms is the lit pass's tail. Per-pass times on Metal overlap,
so they do not sum to the GPU frame. The GPU frame and the gate are the
figures to judge.

Apple M4 Pro, macOS 27.0.1, wgpu 30.0.1 on Metal, release builds of `main`
at e3706b6 with a measurement patch, not committed. The patch logged each
CPU stage's median and each frame's lit and tonemapping timestamps. It
took frames in flight from an environment variable, with the readback
ring and staging sized for three, which adds 33,552,512 bytes to
`gpu_memory_bytes`. Switches turned off the tonemapping pass's draw, and
bound a twin scene-geometry group whose TLAS bindings held an empty TLAS
in every pass but the shadow mask pass. `praxis bench <dir> town` at
2560×1440 with 4x MSAA, 1,800 measured frames, no other GPU work. A
5-second `sample` of the main thread during the 2-in-flight run found
2,695 of its 3,288 samples (82%) in these two wgpu-core functions, and
the rest of `submit` at 36.

Medians in µs. The rays-off figures come from the same run's second pass
with shadow rays off.

| Run | Frames in flight | `submit` | CPU frame | `submit`, rays off | CPU frame, rays off |
|---|---:|---:|---:|---:|---:|
| Base | 1 | 13,434 | 16,349 | 11,570 | 14,590 |
| Base | 2 | 13,358 | 16,363 | 11,404 | 14,361 |
| Base | 2 | 13,687 | 16,749 | 11,334 | 14,285 |
| Base | 3 | 14,100 | 17,388 | 11,471 | 14,578 |
| TLAS in the shadow mask pass only | 2 | 2,799 | 6,280 | 32 | 3,559 |
| TLAS in the shadow mask pass only | 2 | 2,850 | 6,355 | 31 | 3,781 |

With one frame in flight, the GPU is idle when `submit` starts, and
`submit` reads the same: nothing in it waits on the GPU. With rays off,
the split run's frame binds no TLAS, and its `submit` falls to 31 µs. The
split run against `town`'s Baseline, as `praxis report` prints it:

| Time, µs | Median | p95 | Baseline median | Baseline p95 | Δ median | Ratio | Budget |
|---|---:|---:|---:|---:|---:|---:|---:|
| CPU frame | 6,280.1 | 12,374.8 | 16,901.6 | 18,152.2 | -10,621.5 | 0.372 | 6,000.0 |
| Dynamic TLAS, CPU | 1,208.8 | 2,430.7 | 1,014.2 | 1,155.1 | +194.6 | 1.192 | 1,100.0 |
| GPU frame | 16,505.6 | 17,392.0 | 15,399.8 | 16,383.5 | +1,105.9 | 1.072 | 12,000.0 |
| Gate, rays off | 8,736.2 | 9,433.3 | 8,654.9 | 9,256.8 | +81.2 | 1.009 | 6,000.0 |
| Shadow-ray time | 7,273.2 | 8,279.4 | 6,338.3 | 7,388.1 | +934.9 | 1.147 | — |
| `dynamic_tlas_build` | 0.0 | 0.0 | 100.5 | 573.2 | -100.5 | 0.000 | 1,000.0 |
| `lit_pass` | 5,605.7 | 6,122.8 | 11,269.8 | 12,014.8 | -5,664.0 | 0.497 | — |
| `shadow_mask_pass` | 6,579.5 | 7,206.2 | 7,041.0 | 7,802.9 | -461.6 | 0.934 | — |
| `tonemapping_pass` | 3,960.0 | 4,356.8 | 4,010.0 | 6,448.4 | -50.1 | 0.988 | — |

The split takes 10.6 ms off the CPU frame, but the GPU frame grows 1.1
ms, 0.9 ms of it in shadow-ray time. The cause is not yet measured: #378
finds it before the split lands. Upstream's fix comes
with wgpu 31, a dependency bump that is the owner's call.

The tonemapping runs, both with two frames in flight. Timestamps are
medians over the measured frames, relative to the lit pass's start:

| Run | GPU frame | `tonemapping_pass` | Lit pass end | Tonemapping start | Tonemapping end |
|---|---:|---:|---:|---:|---:|
| Base | 15,374.6 | 4,029.4 | 11,271.9 | 7,564.8 | 11,594.6 |
| Base | 15,417.4 | 4,035.3 | 11,255.6 | 7,568.4 | 11,583.5 |
| Tonemapping draw removed | 15,134.2 | 32.4 | 11,265.1 | — | — |

The tonemapping start came before the lit pass's end in every frame of
both base runs, and in the one-in-flight run, whose end-to-end gap read
320.3 µs.

## Meshlet culling prototyped on `town`: the gate stays past 6 ms (2026-10-28, #347)

**Verdict.** Testing each Meshlet of a drawn Instance does not pay on
`town`: it drops 4.9% of the triangles drawn, the lit pass and depth
pre-pass give back about 90 µs, the culling phases spend about 130 µs
more (rounds 2 and 3 below, each against its A), and the gate is
unchanged at 8.6 ms against 6. The culling
phases read 1,451 µs, 60% of #347's 2.4 ms, not under half. Fewer
triangles is the only lever on phase one, whose cost is its packed-index
writes (#363), and 4.9% fewer could not bring the phases under 1.2 ms even
if the tests cost nothing. The prototype stays on its branch,
`prototype/347-meshlet-culling` at d242a68; culling still tests
Instances, as ADR 0019 records. With the gate breached under option A
after #363 and this, #297 (option D) is the next prototype on `town`.

**Why so few.** Of the 244,256 Instances `town` places besides its
10,000 pigeons, 171,649 draw a Mesh of one Meshlet, among them 109,760
railing posts and 56,932 boxes, and each pigeon does too. A box's one
Meshlet faces every way, so its normal cone culls nothing; only the
rasterizer drops its six back-facing triangles, after their vertex work.
The other Meshes hold 2 to 5 Meshlets, cut in index order, and 33 of
their 37 Meshlets have a normal cone too wide to cull by, at its Snorm8
cutoff of 127, so only 4 can be dropped for facing away.
Instances already pass the frustum test and, in phase two, the depth
pyramid; the Meshlet test adds only what a Meshlet's own box and cone
rule out.

**What the prototype did.** Per phase, `append_records` tests each
Meshlet of a drawn Instance once against the frustum, in phase two the
depth pyramid, and its normal cone with meshoptimizer's apex-free test on
the sphere around its box [ref:meshoptimizer-0.25-cluster-bounds]. It
writes every record with its index offset within the Instance, or none,
and scans the kept indices per block; a one-workgroup pass scans the
blocks and a pass per slot counts the Instances drawn. Testing once
matters: Metal compiles with fast math by default [ref:msl-4.1-fast-math],
so two entry points testing the same Meshlet could disagree and corrupt
the offsets. The Mesh pool computes each Meshlet's box and cone at load,
since SciFiHelmet's Mesh Blob reads 13.822 bytes per triangle against its
13.83 ceiling, with no room for them. Culling on and off drew the same
image at `town`'s eight frames. On `helmet`, 23 pixels differed with
shadow rays on, the bug #369 names: the normals pass reads no flat input,
so which fragments merge (#348) depends on the triangles the draw holds.

Apple M4 Pro, macOS 27.0.1, wgpu 30.0.1 on Metal, release builds of the
prototype (M) and of `main` at b88d835 (A). `praxis bench <dir> town` at
2560×1440 with 4x MSAA, 1,800 measured frames, three rounds, each M then
A, no other GPU work. Medians per round, in µs:

| Round | Build | Gate, rays off | `culling_phase_one` | `culling_phase_two` | `depth_prepass` | `lit_pass` | Triangles drawn |
|---|---|---:|---:|---:|---:|---:|---:|
| 1 | A (main) | 8,621 | 1,110 | 168 | 2,119 | 11,283 | 5,552,214 |
| 1 | M (Meshlet test) | 8,620 | 1,197 | 211 | 2,081 | 9,656 | 5,280,720 |
| 2 | A (main) | 8,728 | 1,129 | 180 | 2,089 | 11,288 | 5,552,214 |
| 2 | M (Meshlet test) | 8,735 | 1,219 | 211 | 2,081 | 11,220 | 5,280,720 |
| 3 | A (main) | 8,625 | 1,128 | 178 | 2,094 | 11,267 | 5,552,214 |
| 3 | M (Meshlet test) | 8,631 | 1,234 | 217 | 2,062 | 11,201 | 5,280,720 |

Round 1's M `lit_pass` median stands apart from the other five, while its
gate does not. M's median round, 3, against `town`'s Baseline, which is A
as `main` runs it:

| Time, µs | Median | p95 | Baseline median | Baseline p95 | Δ median | Ratio | Budget |
|---|---:|---:|---:|---:|---:|---:|---:|
| GPU frame | 15,441.8 | 16,476.7 | 15,399.8 | 16,383.5 | +42.1 | 1.003 | 12,000.0 |
| Gate, rays off | 8,630.9 | 8,997.9 | 8,654.9 | 9,256.8 | -24.0 | 0.997 | 6,000.0 |
| `culling_phase_one` | 1,233.6 | 1,290.7 | 1,113.1 | 1,154.9 | +120.5 | 1.108 | — |
| `culling_phase_two` | 217.3 | 247.6 | 169.4 | 192.6 | +47.9 | 1.283 | — |
| `depth_prepass` | 2,061.5 | 2,122.3 | 2,117.8 | 2,213.8 | -56.2 | 0.973 | — |
| `lit_pass` | 11,200.8 | 11,912.8 | 11,269.8 | 12,014.8 | -68.9 | 0.994 | — |

| Counter | Value | Baseline | Δ | Ratio | Budget |
|---|---:|---:|---:|---:|---:|
| `instances_drawn` | 137,697 | 137,730 | -33 | 1.000 | — |
| `triangles_drawn` | 5,280,720 | 5,552,214 | -271,494 | 0.951 | — |
| `gpu_memory_bytes` | 679,732,168 | 675,537,864 | +4,194,304 | 1.006 | 8,000,000,000 |

`instances_drawn` counts, with the test, only Instances that keep a
Meshlet; `gpu_memory_bytes` grows by the fourth field of each of the 2^20
Meshlet records.

**What would make it pay.** A cut that gives Meshlets narrow cones, such
as a box as its faces, at the cost of more records per Instance; or
denser Meshes than `town`'s, where a Meshlet is a small part of an
Instance. Neither is ticketed: option D is the next step on the gate.

## Index-sharing fragments merge on the M4 Pro unless a flat input is read (2026-10-28, #348)

**Verdict.** Under 2x or 4x MSAA, when the fragment stage reads no
flat-interpolated input, the M4 Pro can merge the fragments of nearby
triangles of one draw that share vertex indices: in a pixel both cover,
one fragment, with one triangle's interpolated inputs and
`primitive_index`, writes the samples of both. The samples they cover
together are exact; which triangle each shows depends on the triangles
near them in the draw. Reading any flat input stops it, and a triangle
drawn alone covers exactly its own samples. #296's ID pass read no flat
input, so it credited samples to a triangle's neighbour, dropped the
neighbour, and the draw of the named triangles lost those samples; whole
Meshlets keep both and lose none. It resembles quad-fragment merging,
which Fatahalian et al. proposed as a way "to gather and merge rasterized
fragments from adjacent triangles in a mesh"
[ref:fatahalian-2010-quad-fragment-merging]. No Apple documentation of
it was found, and only the M4 Pro was measured. The rule is in ADR 0019's
Consequences.

Apple M4 Pro, macOS 27.0.1, wgpu 30.0.1 on Metal, release build at
`1a8fba1`. The experiments are `src/render/coverage_tests.rs`: a raster
of quads with sides of 0.3 to 1.5 px at 256×256 whose fragment stage
writes each sample's triangle ID into a multisampled ID target, read back
per sample; the ID is `primitive_index` unless a row says otherwise. The
flat scene's 4,096 quads do not overlap, so an analytic oracle gives each
sample's owner, leaving out samples within 0.01 px of an edge: 9,001 at
4x. Every count below is identical over three runs; `cargo test
--release --lib coverage_experiments -- --ignored --nocapture` prints the
table.

Samples whose ID departs from the oracle, as the partner's (the other
triangle of the same quad) and as any other; a quad is drawn `0 1 2`, `0 2
3`, as the cooker draws one. Each quad's `q1` carries a weight only the
first triangle interpolates and `q3` one only the partner does, and every
vertex the quad's index as a smooth input, so a fragment's smooth inputs
alone say which triangle they were interpolated over:

| Draw | 4x: partner's, other | 2x | 1x |
|---|---:|---:|---:|
| Partner with its own indices (another Meshlet or Instance) | 0, 0 | 0, 0 | 0, 0 |
| Partner sharing two indices, as within a Meshlet | 1421, 0 | 268, 0 | 0, 0 |
| The same, sample-rate shading | 1421, 0 | 268, 0 | 0, 0 |
| The same, IDs from the weights each interpolates | 0, 0 | 0, 0 | 0, 0 |
| The same, IDs from smooth inputs alone | 1421, 0 | 268, 0 | 0, 0 |
| The same, primitive_index beside a smooth input | 1421, 0 | 268, 0 | 0, 0 |
| The same, primitive_index beside a flat input | 0, 0 | 0, 0 | 0, 0 |
| The same, both IDs from one fragment: primitive_index's | 0, 0 | 0, 0 | 0, 0 |
| The same, both IDs from one fragment: the weights' | 0, 0 | 0, 0 | 0, 0 |
| Partner sharing them, led by another vertex | 1421, 0 | 268, 0 | 0, 0 |
| The same, IDs from each first vertex's flat output | 0, 0 | 0, 0 | 0, 0 |
| Partner removed | 0, 0 | 0, 0 | 0, 0 |
| Every other quad removed | 760, 0 | 145, 0 | 0, 0 |
| Triangle 1 removed, so later pairs shift by one | 1413, 0 | 267, 0 | 0, 0 |
| One triangle between partners | 1286, 0 | 257, 0 | 0, 0 |
| Every partner after every first triangle | 0, 0 | 0, 0 | 0, 0 |
| Partners in a later draw call | 0, 0 | 0, 0 | 0, 0 |
| Partners in an earlier draw call | 0, 0 | 0, 0 | 0, 0 |

- **Fragments, not just the index.** IDs built from smooth inputs alone,
  with no flat input and no `primitive_index`, depart exactly where
  `primitive_index` does, so a merged fragment carries one triangle's
  interpolated inputs onto the other's samples. Every row that reads a
  flat input (the weights' IDs, which take the quad from one, the flat
  IDs, and `primitive_index` beside a flat input) departs nowhere, even
  where the flat value is the same for both triangles. Every departure
  goes to the partner, never to another quad or to an empty sample.
- **What triggers it.** No flat input, shared vertex indices, nearness in
  the draw (one triangle between still merges most; a partner thousands
  of triangles later, or in another draw call, never) and more than one
  sample per pixel. Sample-rate shading does not stop it.
- **Another Meshlet or Instance.** The renderer's packed indices carry
  the Meshlet record in their high bits, so triangles of different
  Meshlets or Instances never share an index, whatever their positions:
  the first row stands for both.
- **The prototype's loss, reproduced.** On #296's tilted scene (7,871
  quads 0.3 m wide at 40 m), `primitive_index` IDs at depth equal after a
  pre-pass, then a draw of the triangles they name: 697 samples lost and
  554 credited to the partner. The same with whole quads kept: none lost,
  368 credited to the partner. With own indices per triangle: none of
  either. On the prototype branch itself (`5bb7abd`), an ID pass over its
  compacted draw showed the same 697 and 554.
- **Ruled out**, on earlier revisions of the harness and the prototype
  branch rather than by anything on `main`: the prototype's IDs still
  changed at 1,259 samples at depth compare Always, and the clip position
  interpolated at every sample one triangle covers in both draws was
  bit-identical; the vertex entry point its ID pass used; direct against
  indirect draws; back faces culled; triangles crossing the viewport's
  edge; clip positions computed on the GPU.
- **What it means.** Meshlet culling (#347) decides from geometry, which
  this does not touch. An ID pass or a visibility buffer (#297) reads a
  flat input, which costs nothing, or keeps whole Meshlets. #369 is this:
  the depth passes' `fs_surface_normals` reads no flat input and the lit
  pass's `fs_main` reads `material_id`, so at shared-edge samples the
  normals can come from a merged fragment the lit pass never sees.

## Option B, a visibility pre-pass, prototyped on `town` (2026-10-27, #296)

Apple M4 Pro, macOS 27.0.1, wgpu 30.0.1 on Metal, release builds of the
prototype branch `prototype/visibility-b` at 5bb7abd, which stays on its
branch. `praxis bench <dir> town` at 2560×1440 with 4x MSAA, 248 warm-up
and 1,800 measured frames, three rounds, each round A (the switch off),
then B (`--visibility-prepass`, Meshlet granularity), then T
(`--visibility-prepass-triangles`, triangle granularity), interleaved so
load falls on each alike. Load average 3.9 to 5.3, no other GPU work.
The gate's medians across rounds spread under 0.3% (A 9,652 to 9,672 µs,
B 13,157 to 13,194, T 11,512 to 11,533); the tables are the median
round's, each against `town`'s Baseline of 2026-10-26, which is A as
`main` runs it.

**Verdict.** Option B does not reach ADR 0019's gate on `town`, and
cannot on this GPU: the gate reads 13.2 ms at Meshlet granularity and
11.5 ms at triangle granularity against A's 9.7 and the 6 ms limit. The
lit pass gives back 2.9 ms, but the visibility ID pass costs 2.1 ms and
the visibility pass 2.4 to 3.4 ms. Even with both free, the gate would
read about 7.0 to 7.7 ms; and the one way to make the IDs free, writing
them in the depth pre-pass, loses samples on the M4 Pro (below).
Triangle granularity, the ticket's shape, is a lower bound, not a
candidate: it draws a different image.

**Shape as built.** With the switch on, phase two's depth goes in its own
pass, as with shadow rays; a visibility ID pass then draws both phases'
draw again at depth equal, the lit pass's own depth state, and writes
each sample's triangle, the draw's primitive index, into a 4x Rg16Uint
target (58,982,400 bytes; R32Uint has no MSAA among WebGPU's guaranteed
format features, so the two halves of the ID fill Rg16Uint instead and
no adapter-specific feature is requested). A visibility pass marks those
triangles, or with Meshlet granularity every triangle of their Meshlets,
sums the marks with the culling pass's scan, and copies the marked
triangles' packed indices in draw order into a compacted draw, which the
lit pass draws. The device requests `PRIMITIVE_INDEX` beside the
Capability floor where the adapter has it; it is Tier 1 in ADR 0021, so
raising the floor is an owner decision.

**B, Meshlet granularity**, median round, against the Baseline:

| Time, µs | Median | p95 | Baseline median | Baseline p95 | Δ median | Ratio | Budget |
|---|---:|---:|---:|---:|---:|---:|---:|
| CPU frame | 19,084.2 | 19,844.2 | 17,652.7 | 18,184.2 | +1,431.5 | 1.081 | 6,000.0 |
| Dynamic TLAS, CPU | 975.9 | 1,071.0 | 1,039.2 | 1,109.5 | -63.3 | 0.939 | 1,100.0 |
| GPU frame | 17,031.6 | 18,415.2 | 13,568.3 | 14,188.4 | +3,463.3 | 1.255 | 12,000.0 |
| Gate, rays off | 13,173.9 | 13,641.2 | 9,820.7 | 10,483.3 | +3,353.2 | 1.341 | 6,000.0 |
| Shadow-ray time | 3,454.0 | 4,764.3 | 3,228.0 | 3,984.7 | +226.1 | 1.070 | — |
| `bend_pass` | 0.0 | 0.0 | 0.0 | 0.0 | +0.0 | — | — |
| `blas_refit` | 0.0 | 0.0 | 0.0 | 0.0 | +0.0 | — | — |
| `culling_phase_one` | 1,525.3 | 1,669.3 | 1,513.0 | 1,585.4 | +12.3 | 1.008 | — |
| `culling_phase_two` | 901.0 | 1,034.8 | 897.8 | 936.2 | +3.2 | 1.004 | — |
| `depth_prepass` | 1,753.8 | 1,880.4 | 1,756.3 | 1,814.6 | -2.6 | 0.999 | — |
| `depth_pyramid_pass` | 249.0 | 270.7 | 250.4 | 266.8 | -1.4 | 0.994 | — |
| `dynamic_tlas_build` | 0.0 | 596.0 | 48.6 | 462.8 | -48.6 | 0.000 | 1,000.0 |
| `froxel_pass` | 509.0 | 550.3 | 517.2 | 556.3 | -8.3 | 0.984 | — |
| `lit_pass` | 5,916.0 | 8,348.5 | 8,714.4 | 9,186.1 | -2,798.5 | 0.679 | — |
| `phase_two_depth_pass` | 46.3 | 96.0 | 48.9 | 98.6 | -2.6 | 0.946 | — |
| `shadow_mask_pass` | 5,426.6 | 6,155.9 | 4,648.3 | 4,940.3 | +778.3 | 1.167 | — |
| `tonemapping_pass` | 3,825.2 | 4,096.2 | 3,825.2 | 4,499.8 | +0.0 | 1.000 | — |
| `visibility_id_pass` | 2,079.5 | 2,213.8 | — | — | — | — | — |
| `visibility_pass` | 3,436.4 | 5,981.8 | — | — | — | — | — |

| Counter | Value | Baseline | Δ | Ratio | Budget |
|---|---:|---:|---:|---:|---:|
| `draw_calls` | 5 | 4 | +1 | 1.250 | — |
| `instances_drawn` | 137,730 | 137,730 | +0 | 1.000 | — |
| `triangles_drawn` | 5,552,214 | 5,552,214 | +0 | 1.000 | — |
| `instances_overflowed` | 0 | 0 | +0 | — | — |
| `uploaded_bytes` | 2,049,344 | 2,049,344 | +0 | 1.000 | — |
| `gpu_memory_bytes` | 812,688,388 | 616,555,272 | +196,133,116 | 1.318 | 8,000,000,000 |
| `arena_bytes_in_use` | 85,280 | 85,280 | +0 | 1.000 | — |
| `heap_allocations` | 10,535 | 10,478 | +57 | 1.005 | — |

**T, triangle granularity**, median round, against the Baseline:

| Time, µs | Median | p95 | Baseline median | Baseline p95 | Δ median | Ratio | Budget |
|---|---:|---:|---:|---:|---:|---:|---:|
| CPU frame | 19,096.5 | 19,743.0 | 17,652.7 | 18,184.2 | +1,443.8 | 1.082 | 6,000.0 |
| Dynamic TLAS, CPU | 969.3 | 1,046.3 | 1,039.2 | 1,109.5 | -69.9 | 0.933 | 1,100.0 |
| GPU frame | 15,361.4 | 16,107.2 | 13,568.3 | 14,188.4 | +1,793.1 | 1.132 | 12,000.0 |
| Gate, rays off | 11,527.7 | 11,970.1 | 9,820.7 | 10,483.3 | +1,707.0 | 1.174 | 6,000.0 |
| Shadow-ray time | 3,417.6 | 4,175.2 | 3,228.0 | 3,984.7 | +189.7 | 1.059 | — |
| `bend_pass` | 0.0 | 0.0 | 0.0 | 0.0 | +0.0 | — | — |
| `blas_refit` | 0.0 | 0.0 | 0.0 | 0.0 | +0.0 | — | — |
| `culling_phase_one` | 1,517.2 | 1,673.5 | 1,513.0 | 1,585.4 | +4.2 | 1.003 | — |
| `culling_phase_two` | 899.3 | 1,033.6 | 897.8 | 936.2 | +1.5 | 1.002 | — |
| `depth_prepass` | 1,753.0 | 1,879.4 | 1,756.3 | 1,814.6 | -3.3 | 0.998 | — |
| `depth_pyramid_pass` | 248.8 | 282.0 | 250.4 | 266.8 | -1.6 | 0.994 | — |
| `dynamic_tlas_build` | 0.0 | 229.8 | 48.6 | 462.8 | -48.6 | 0.000 | 1,000.0 |
| `froxel_pass` | 514.0 | 551.9 | 517.2 | 556.3 | -3.2 | 0.994 | — |
| `lit_pass` | 5,767.4 | 7,854.3 | 8,714.4 | 9,186.1 | -2,947.0 | 0.662 | — |
| `phase_two_depth_pass` | 46.4 | 95.1 | 48.9 | 98.6 | -2.5 | 0.948 | — |
| `shadow_mask_pass` | 4,817.8 | 5,137.0 | 4,648.3 | 4,940.3 | +169.5 | 1.036 | — |
| `tonemapping_pass` | 4,739.9 | 6,890.5 | 3,825.2 | 4,499.8 | +914.7 | 1.239 | — |
| `visibility_id_pass` | 2,083.2 | 2,225.6 | — | — | — | — | — |
| `visibility_pass` | 2,434.0 | 3,281.9 | — | — | — | — | — |

| Counter | Value | Baseline | Δ | Ratio | Budget |
|---|---:|---:|---:|---:|---:|
| `draw_calls` | 5 | 4 | +1 | 1.250 | — |
| `instances_drawn` | 137,730 | 137,730 | +0 | 1.000 | — |
| `triangles_drawn` | 5,552,214 | 5,552,214 | +0 | 1.000 | — |
| `instances_overflowed` | 0 | 0 | +0 | — | — |
| `uploaded_bytes` | 2,049,344 | 2,049,344 | +0 | 1.000 | — |
| `gpu_memory_bytes` | 812,688,388 | 616,555,272 | +196,133,116 | 1.318 | 8,000,000,000 |
| `arena_bytes_in_use` | 85,280 | 85,280 | +0 | 1.000 | — |
| `heap_allocations` | 10,535 | 10,478 | +57 | 1.005 | — |

The memory the switch adds, 196,132,892 bytes, is the visibility IDs
(58,982,400), the compacted indices at the draw's capacity of 2^25
(134,217,728), the triangle bits (1,398,104), their offsets (1,403,568),
the record bits (131,072) and the compacted draw's arguments. The
`shadow_mask_pass` and `tonemapping_pass` readings move because Metal
runs them beside the new passes, not because they do more work; the
gate, a span with rays off, is the figure to judge. The two new timed
passes grow every Baseline's `gpu_memory_bytes` by 224 bytes of
readback, so `compare` refuses the Baselines on the branch.

- **Coverage depends on the draw's neighbours** (superseded 2026-10-28:
  fragments merge, section above). With the IDs written in
  the depth pre-pass, as option B is described, `town` differed from A at
  176 to 4,335 pixels per frame over the eight frames the Goldens test
  checks, scattered over distant geometry: wires, far cubes. Writing the
  IDs at depth equal in a pass of their own, with the lit pass's depth
  state and draw order, still left 180 to 4,276. Forcing every triangle
  marked left 0, so the compaction is right and the marks are short.
  Marking each ID's previous triangle too removed most of the difference,
  and its two neighbours either side nearly all: the lost triangles are
  the other triangle of the same quad face. Encoding each fragment's
  sample mask into its ID showed why: the same triangle covers samples
  0 and 1 of a pixel when its quad partner is in the draw, and sample 0
  alone when drawn without it (7,871 tilted quads 0.3 m wide at 40 m;
  527 pixels differ at 256×256, with depth equal, greater-equal and
  less-equal alike, so the fragments are not generated). On the M4 Pro,
  which samples a triangle under a pixel covers depends on the triangles
  drawn beside it. Drawing whole Meshlets instead reproduces A: 0 pixels
  differ on all eight frames
  ([frame 1800, A | B | difference](https://raw.githubusercontent.com/gariasf/praxis/2ab7f5a7e141446b715dff42e465db69c3144a8d/296/town-1800-a-b-difference.png);
  [every frame](https://github.com/gariasf/praxis/tree/2ab7f5a7e141446b715dff42e465db69c3144a8d/296)), while triangle
  granularity loses 180, 168, 1,216, 3,811, 4,256, 4,265, 4,250 and
  4,276 pixels at frames 59, 300, 500, 700, 900, 1,200, 1,500 and 1,800
  ([where, frame 1800](https://raw.githubusercontent.com/gariasf/praxis/2ab7f5a7e141446b715dff42e465db69c3144a8d/296/town-1800-triangles-lost.png);
  [an 8x crop, A | T | difference](https://raw.githubusercontent.com/gariasf/praxis/2ab7f5a7e141446b715dff42e465db69c3144a8d/296/town-1800-crop-a-triangles-difference.png)).
- **Where B's time goes.** The ID pass, 2.08 ms, is a second raster of
  every drawn triangle: a depth-only raster of them costs 1.75 ms (the
  pre-pass), and the IDs add about 19%, as the research note's probe found for
  `primitive_index`. The visibility pass, 3.44 ms at Meshlet granularity
  and 2.43 at triangle granularity, is the mark over 3.7 million pixels
  and the compaction's writes: bounding its scan to the words the draw
  reaches moved the gate by about 40 µs.
- **What the lit pass gives back.** 2.9 ms with rays on (8.80 to 5.92
  ms), the vertex work and quad overdraw of the triangles that own no
  sample. A's lit pass with rays off reads 5.15 ms, so B's saving there
  is at most that; with both new passes free the gate would read about
  7.0 to 7.7 ms.
- **What the gate is made of.** A's 9.66 ms is both culling phases, 2.4
  ms before any triangle draws; the depth pre-pass, 1.76; the lit pass,
  5.15, of which about 2.9 is vertex work on triangles no sample shows,
  by B's own split, and about 2.3 is shading; and the Froxel pass and
  the depth pyramid, 0.8. About 7 ms of the 9.66 is transforming 5.5
  million triangles twice and culling 524,288 slots, which B and D pay
  alike: D measured today would start from culling plus an ID raster,
  4.5 ms, before a pixel shades. The owner's decision (PR #346): keep A
  and keep the 6 ms, and earn it where the time is, Meshlet culling and
  the culling pass's dispatch, both owed under any option, then
  re-measure; #297 is prototyped after them if the gate still breaches,
  so its reading isolates the architecture.
- **For option D (#297).** D shades from the IDs in compute and draws
  nothing again, so the coverage finding does not bite it the same way,
  but its ID pass is this one: at depth equal after a depth pre-pass,
  2.08 ms on `town`, or the pre-pass's samples with IDs the lit pass
  would not reproduce.

## The RTX 2070 SUPER beside the M4 Pro (2026-10-27, #284)

NVIDIA GeForce RTX 2070 SUPER (Turing, 8 GB), driver 621.01, AMD Ryzen 5
5600X, Windows 11 Pro build 28120, wgpu 30.0.1, release builds of
`faf130b`. This is the comparison adapter, the floor of the hardware
benched; its figures are not Budgets ([decision](https://github.com/gariasf/praxis/issues/17#issuecomment-6389150836)).
`praxis bench <dir>` at 2560×1440 with 4x MSAA, 248 warm-up and 1,800
measured frames, each run twice: with shadow rays on, then off. Three
runs on Vulkan, GPU load 1% before the first and no other GPU process
rendering; each scene's Baseline is its run with the lowest GPU median.
GPU medians agree within 1.1% across the three runs, and CPU medians
within 2.2% but the orrery's, which read 748 to 872 µs. One run on DX12
(`WGPU_BACKEND=dx12 WGPU_DX12_COMPILER=dxc`), whose Baselines sit in
`nvidia-geforce-rtx-2070-super-dx12`. `praxis compare` of each Vulkan run
against the Baselines passes every metric against its Baseline; it fails
`town` on three Budgets alone, as it does on the M4 Pro.

Medians in µs, each as `praxis report bench/baselines/<adapter>` prints
it for the M4 Pro's Baselines and this adapter's two sets, gathered into
one table per figure.

| Scene | GPU frame, M4 Pro | GPU frame, RTX Vulkan | GPU frame, RTX DX12 | Gate, M4 Pro | Gate, RTX Vulkan | Gate, RTX DX12 | CPU frame, M4 Pro | CPU frame, RTX Vulkan | CPU frame, RTX DX12 |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| crowd | 2,679.3 | 1,988.5 | 1,550.1 | 1,277.9 | 815.2 | 850.7 | 950.5 | 1,549.7 | 1,875.9 |
| far-coplanar | 2,073.3 | 1,461.8 | 1,353.7 | 703.8 | 728.6 | 819.5 | 229.9 | 303.1 | 446.4 |
| helmet | 4,212.0 | 2,406.9 | 2,261.0 | 1,292.8 | 915.1 | 918.8 | 256.8 | 308.2 | 453.1 |
| minification | 2,296.5 | 1,693.0 | 1,589.2 | 859.0 | 632.1 | 670.0 | 241.5 | 292.2 | 454.1 |
| normal-tangent | 2,537.2 | 1,493.3 | 1,257.5 | 823.0 | 574.2 | 565.2 | 205.6 | 315.3 | 446.2 |
| orrery | 2,140.0 | 1,237.6 | 804.4 | 631.8 | 433.1 | 409.9 | 403.6 | 871.6 | 961.6 |
| pbr-sweep | 2,530.4 | 1,436.2 | 1,173.5 | 766.0 | 540.8 | 524.3 | 213.0 | 304.4 | 448.7 |
| shadows | 3,119.3 | 2,097.6 | 1,985.3 | 872.2 | 664.3 | 688.7 | 317.8 | 438.6 | 698.2 |
| texture-wall | 15,940.8 | 1,092.6 | 816.3 | 14,327.8 | 501.6 | 501.9 | 2,380.3 | 1,127.2 | 1,292.0 |
| town | 13,568.3 | 9,303.4 | 9,449.4 | 9,820.7 | 6,123.2 | 7,492.0 | 17,652.7 | 26,191.1 | 24,815.8 |
| uv-grid | 2,308.1 | 1,626.4 | 1,462.3 | 749.8 | 530.0 | 506.9 | 199.8 | 301.2 | 452.8 |

Every scene's passes, from the same reports:

M4 Pro, pass medians in µs:

| Pass | crowd | far-coplanar | helmet | minification | normal-tangent | orrery | pbr-sweep | shadows | texture-wall | town | uv-grid |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `culling_phase_one` | 86.2 | 22.8 | 165.5 | 22.6 | 65.4 | 31.5 | 35.7 | 37.7 | 41.2 | 1,513.0 | 22.3 |
| `culling_phase_two` | 22.8 | 17.8 | 18.1 | 16.8 | 17.3 | 17.5 | 17.6 | 16.9 | 35.2 | 897.8 | 17.7 |
| `depth_prepass` | 251.8 | 104.8 | 154.2 | 106.5 | 94.8 | 93.9 | 95.5 | 110.9 | 226.0 | 1,756.3 | 89.5 |
| `depth_pyramid_pass` | 254.1 | 251.4 | 229.1 | 257.2 | 199.2 | 192.3 | 204.0 | 270.0 | 438.2 | 250.4 | 216.0 |
| `dynamic_tlas_build` | 0.0 | 0.0 | 0.0 | 0.0 | 0.0 | 0.0 | 0.0 | 0.0 | 0.0 | 48.6 | 0.0 |
| `froxel_pass` | 11.2 | 6.6 | 6.7 | 5.7 | 6.7 | 6.7 | 6.8 | 5.8 | 11.2 | 517.2 | 6.8 |
| `lit_pass` | 1,708.2 | 329.9 | 758.9 | 488.7 | 461.2 | 324.5 | 447.8 | 461.7 | 585.2 | 8,714.4 | 430.7 |
| `phase_two_depth_pass` | 11.8 | 12.1 | 12.2 | 12.1 | 12.2 | 12.1 | 12.1 | 12.1 | 16.5 | 48.9 | 12.1 |
| `shadow_mask_pass` | 1,154.7 | 989.5 | 2,522.6 | 1,047.9 | 1,340.3 | 1,116.1 | 1,368.5 | 1,862.8 | 2,196.1 | 4,648.3 | 1,174.8 |
| `tonemapping_pass` | 1,794.5 | 636.4 | 1,002.6 | 797.8 | 767.9 | 626.8 | 752.8 | 763.2 | 1,370.9 | 3,825.2 | 741.1 |
| `bend_pass` | 27.6 | 0.0 | 0.0 | 0.0 | 0.0 | 0.0 | 0.0 | 0.0 | 0.0 | 0.0 | 0.0 |

RTX Vulkan, pass medians in µs:

| Pass | crowd | far-coplanar | helmet | minification | normal-tangent | orrery | pbr-sweep | shadows | texture-wall | town | uv-grid |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `culling_phase_one` | 61.8 | 13.2 | 126.8 | 13.2 | 47.2 | 23.3 | 23.6 | 24.5 | 13.1 | 990.4 | 13.2 |
| `culling_phase_two` | 15.9 | 14.1 | 13.8 | 12.4 | 13.9 | 13.9 | 13.9 | 12.5 | 14.1 | 482.5 | 13.9 |
| `depth_prepass` | 128.6 | 184.3 | 127.1 | 39.9 | 30.2 | 17.8 | 33.4 | 55.9 | 24.7 | 1,135.6 | 23.2 |
| `depth_pyramid_pass` | 149.7 | 147.9 | 146.8 | 149.1 | 143.8 | 139.3 | 142.4 | 152.4 | 144.6 | 183.4 | 143.9 |
| `dynamic_tlas_build` | 160.9 | 0.0 | 0.0 | 0.0 | 0.0 | 51.8 | 0.0 | 0.0 | 0.0 | 245.5 | 0.0 |
| `froxel_pass` | 8.6 | 6.7 | 8.0 | 6.8 | 7.5 | 7.5 | 7.6 | 6.1 | 5.4 | 369.3 | 7.7 |
| `lit_pass` | 401.6 | 312.7 | 451.4 | 372.7 | 295.2 | 185.8 | 278.8 | 369.8 | 197.2 | 3,293.0 | 278.5 |
| `phase_two_depth_pass` | 2.5 | 2.4 | 2.4 | 2.4 | 2.4 | 2.4 | 2.4 | 2.4 | 2.4 | 6.9 | 2.4 |
| `shadow_mask_pass` | 740.2 | 507.0 | 1,248.2 | 821.3 | 678.9 | 524.6 | 652.2 | 1,196.9 | 421.0 | 2,321.4 | 864.5 |
| `tonemapping_pass` | 187.1 | 187.1 | 192.4 | 187.4 | 185.8 | 185.9 | 191.5 | 184.2 | 185.4 | 219.1 | 193.0 |
| `bend_pass` | 39.3 | 0.0 | 0.0 | 0.0 | 0.0 | 0.0 | 0.0 | 0.0 | 0.0 | 0.0 | 0.0 |

RTX DX12, pass medians in µs:

| Pass | crowd | far-coplanar | helmet | minification | normal-tangent | orrery | pbr-sweep | shadows | texture-wall | town | uv-grid |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `culling_phase_one` | 61.4 | 14.3 | 141.3 | 14.3 | 49.7 | 24.9 | 25.2 | 26.0 | 14.6 | 1,411.4 | 14.3 |
| `culling_phase_two` | 22.9 | 14.5 | 14.4 | 14.0 | 14.3 | 17.4 | 14.5 | 14.0 | 15.3 | 1,025.4 | 14.3 |
| `depth_prepass` | 127.0 | 190.8 | 125.1 | 43.8 | 29.1 | 17.2 | 33.5 | 65.5 | 25.6 | 1,076.7 | 20.5 |
| `depth_pyramid_pass` | 173.2 | 171.7 | 168.5 | 173.8 | 165.9 | 159.8 | 163.9 | 177.9 | 165.9 | 203.0 | 166.0 |
| `dynamic_tlas_build` | 157.9 | 0.0 | 0.0 | 0.0 | 0.0 | 43.3 | 0.0 | 0.0 | 0.0 | 274.4 | 0.0 |
| `froxel_pass` | 10.9 | 9.6 | 10.0 | 9.6 | 9.2 | 10.0 | 9.2 | 8.4 | 8.2 | 350.3 | 9.3 |
| `lit_pass` | 436.8 | 402.1 | 471.0 | 423.2 | 295.7 | 165.9 | 274.4 | 393.5 | 189.5 | 3,433.5 | 274.9 |
| `phase_two_depth_pass` | 0.4 | 0.4 | 0.4 | 0.4 | 0.4 | 0.4 | 0.4 | 0.4 | 0.4 | 7.7 | 0.4 |
| `shadow_mask_pass` | 297.3 | 327.7 | 1,105.8 | 685.0 | 469.6 | 141.5 | 425.0 | 1,078.7 | 174.1 | 1,454.1 | 739.3 |
| `tonemapping_pass` | 188.4 | 188.5 | 188.4 | 191.4 | 188.6 | 188.5 | 188.5 | 186.8 | 188.3 | 213.0 | 188.8 |
| `bend_pass` | 36.2 | 0.0 | 0.0 | 0.0 | 0.0 | 0.0 | 0.0 | 0.0 | 0.0 | 0.0 | 0.0 |

`town`'s passes beside each other, with its shadow-ray time and the
dynamic TLAS's CPU time:

| Pass | M4 Pro | RTX Vulkan | RTX DX12 |
|---|---:|---:|---:|
| `culling_phase_one` | 1,513.0 | 990.4 | 1,411.4 |
| `culling_phase_two` | 897.8 | 482.5 | 1,025.4 |
| `depth_prepass` | 1,756.3 | 1,135.6 | 1,076.7 |
| `depth_pyramid_pass` | 250.4 | 183.4 | 203.0 |
| `dynamic_tlas_build` | 48.6 | 245.5 | 274.4 |
| `froxel_pass` | 517.2 | 369.3 | 350.3 |
| `lit_pass` | 8,714.4 | 3,293.0 | 3,433.5 |
| `phase_two_depth_pass` | 48.9 | 6.9 | 7.7 |
| `shadow_mask_pass` | 4,648.3 | 2,321.4 | 1,454.1 |
| `tonemapping_pass` | 3,825.2 | 219.1 | 213.0 |
| Shadow-ray time | 3,228.0 | 2,759.2 | 1,477.1 |
| Dynamic TLAS, CPU | 1,039.2 | 1,918.9 | 2,008.8 |

`town` on Vulkan, `praxis report` of the first run against the Baseline,
the second:

**town** on NVIDIA GeForce RTX 2070 SUPER, release, 2560x1440, 1800 measured frames

| Time, µs | Median | p95 | Baseline median | Baseline p95 | Δ median | Ratio | Budget |
|---|---:|---:|---:|---:|---:|---:|---:|
| CPU frame | 25,819.6 | 37,641.1 | 26,191.1 | 37,897.0 | -371.5 | 0.986 | 6,000.0 |
| Dynamic TLAS, CPU | 1,870.4 | 2,631.0 | 1,918.9 | 2,819.4 | -48.5 | 0.975 | 1,100.0 |
| GPU frame | 9,381.0 | 9,742.0 | 9,303.4 | 9,693.3 | +77.6 | 1.008 | 12,000.0 |
| Gate, rays off | 6,166.7 | 6,355.3 | 6,123.2 | 6,323.3 | +43.5 | 1.007 | 6,000.0 |
| Shadow-ray time | 2,793.6 | 3,174.2 | 2,759.2 | 3,280.0 | +34.4 | 1.012 | — |
| `bend_pass` | 0.0 | 0.0 | 0.0 | 0.0 | +0.0 | — | — |
| `blas_refit` | 0.0 | 0.0 | 0.0 | 0.0 | +0.0 | — | — |
| `culling_phase_one` | 993.8 | 1,020.0 | 990.4 | 1,018.0 | +3.4 | 1.003 | — |
| `culling_phase_two` | 482.0 | 503.8 | 482.5 | 499.8 | -0.4 | 0.999 | — |
| `depth_prepass` | 1,187.8 | 1,216.4 | 1,135.6 | 1,173.2 | +52.2 | 1.046 | — |
| `depth_pyramid_pass` | 184.0 | 186.1 | 183.4 | 186.0 | +0.6 | 1.003 | — |
| `dynamic_tlas_build` | 245.8 | 251.9 | 245.5 | 251.9 | +0.3 | 1.001 | 1,000.0 |
| `froxel_pass` | 369.7 | 371.7 | 369.3 | 371.2 | +0.4 | 1.001 | — |
| `lit_pass` | 3,300.4 | 3,457.0 | 3,293.0 | 3,453.3 | +7.4 | 1.002 | — |
| `phase_two_depth_pass` | 8.2 | 20.5 | 6.9 | 18.5 | +1.3 | 1.191 | — |
| `shadow_mask_pass` | 2,346.5 | 3,005.6 | 2,321.4 | 2,998.8 | +25.1 | 1.011 | — |
| `tonemapping_pass` | 219.1 | 219.5 | 219.1 | 219.3 | +0.0 | 1.000 | — |

| Counter | Value | Baseline | Δ | Ratio | Budget |
|---|---:|---:|---:|---:|---:|
| `draw_calls` | 4 | 4 | +0 | 1.000 | — |
| `instances_drawn` | 137,729 | 137,729 | +0 | 1.000 | — |
| `triangles_drawn` | 5,552,214 | 5,552,214 | +0 | 1.000 | — |
| `instances_overflowed` | 0 | 0 | +0 | — | — |
| `uploaded_bytes` | 1,969,344 | 1,969,344 | +0 | 1.000 | — |
| `gpu_memory_bytes` | 720,808,670 | 720,808,670 | +0 | 1.000 | 8,000,000,000 |
| `arena_bytes_in_use` | 85,280 | 85,280 | +0 | 1.000 | — |
| `heap_allocations` | 10,495 | 10,495 | +0 | 1.000 | — |

GPU memory, from the `gpu_memory` line that `praxis capture <scene> <png>
2560x1440` logs for its last frame on each backend, in bytes: the
engine's count (`gpu_memory_bytes`, acceleration structures by the
measured NVIDIA estimate) against wgpu's allocator report
(`allocator_report_bytes`). The engine counts the same on both backends.

| Scene | Engine count | Allocator, Vulkan | Ratio | Allocator, DX12 | Ratio |
|---|---:|---:|---:|---:|---:|
| crowd | 620,896,357 | 650,594,112 | 1.048 | 658,309,120 | 1.060 |
| far-coplanar | 620,108,091 | 648,878,144 | 1.046 | 656,867,328 | 1.059 |
| helmet | 640,366,671 | 669,272,128 | 1.045 | 677,380,096 | 1.058 |
| minification | 620,368,779 | 649,147,264 | 1.046 | 657,260,544 | 1.059 |
| normal-tangent | 639,908,546 | 668,713,792 | 1.045 | 676,790,272 | 1.058 |
| orrery | 625,768,011 | 655,372,416 | 1.047 | 662,372,352 | 1.058 |
| pbr-sweep | 620,175,579 | 648,953,152 | 1.046 | 656,932,864 | 1.059 |
| shadows | 620,171,029 | 648,937,280 | 1.046 | 656,867,328 | 1.059 |
| texture-wall | 620,634,171 | 669,403,728 | 1.079 | 1,312,030,720 | 2.114 |
| town | 720,808,670 | 749,594,128 | 1.040 | 758,317,056 | 1.052 |
| uv-grid | 625,700,523 | 654,472,768 | 1.046 | 662,503,424 | 1.059 |

This adapter's top three offenders are the first three below; the rest
are also seen.

- **1. `town`'s CPU frame: 26.2 ms against the 6 ms Budget**, and 17.7 ms
  on the M4 Pro. Its p95, 37.9 ms, is 1.45 times its median, where
  every other scene's on Vulkan is under 1.2. The dynamic TLAS takes 1.9 ms of it,
  over its 1.1 ms ceiling; on the orrery and the crowd it takes 0.59 and
  0.82 ms, 2 to 3 times the M4 Pro's. Where the rest goes is not yet
  measured.
- **2. `town`'s gate: 6.1 ms on Vulkan and 7.5 on DX12, over the 6 ms
  Budget**, which the M4 Pro breaches at 9.8. The lit pass, which costs
  the M4 Pro 8.7 ms, costs 3.3 here, both with rays on. After the lit
  pass, the two culling phases are the gate's largest part: 1.47 ms on Vulkan and 2.44 on
  DX12, against a depth pre-pass of 1.14 and 1.08.
- **3. Vulkan's shadow mask pass costs 1.1 to 3.7 times DX12's on the
  same GPU**, and more than 1.5 times on six scenes: 2,321 µs against
  1,454 on `town`, 525 against 142 on the orrery, 740 against 297 on the
  crowd, 421 against 174 on texture-wall; the shadows scene's, 1.11, is
  the closest.
  Both trace the same rays through the same ray queries; the cause is not
  yet measured. Corrected 2026-11-30: DX12 skipped the dynamic TLAS's
  queries until #1157, so on a scene with Moving Instances its figure is
  of less work.
- **DX12's allocator holds 2.1 times the engine's count on
  texture-wall**, 1.31 GB against 621 MB, where Vulkan's holds 1.08
  times and every other scene 1.04 to 1.06 on either backend. texture-wall
  binds 10,005 Textures, and DX12's allocator holds about 64 KB more per
  Texture than Vulkan's.
- **The M4 Pro's slow passes are not this adapter's.** Tonemapping, which
  reads 0.6 to 3.8 ms on the M4 Pro, reads 184 to 219 µs on every scene
  here; texture-wall's GPU frame, 15.9 ms there, is 1.1 ms here. Both
  point at the M4 Pro rather than at the passes.
- **The dynamic TLAS's build is not hidden here.** Metal runs it beside
  the previous frame's passes and reads 0 on the orrery and the crowd;
  this adapter reads 52 and 161 µs there, and 246 µs on `town`, under
  the 1 ms ceiling.

## `town`'s Baselines, ADR 0019's gate and the dynamic TLAS (2026-10-26, #207)

Apple M4 Pro, macOS 27.0.1, wgpu 30.0.1 on Metal, release builds of
#207's second part. `praxis bench <dir> town` at 2560×1440 with 4x MSAA,
248 warm-up and 1,800 measured frames, each run twice: with shadow rays
on, then off. Five runs of `town`. Load average about 3, from system
processes, with no other session benching. GPU medians agree within
1.2% across runs; CPU medians read 17.7 to 20.6 ms. The Baseline is
the run with the lowest CPU. At this load, main's binary reads the same
CPU frame as the branch on uv-grid and pbr-sweep (207 to 231 µs against
225 to 232). Every scene's CPU frame reads 15 to 35% above its earlier
Baseline, the load's doing, and the counters are unchanged.

**town** on Apple M4 Pro, release, 2560x1440, 1800 measured frames

| Time, µs | Median | p95 | Baseline median | Baseline p95 | Δ median | Ratio | Budget |
|---|---:|---:|---:|---:|---:|---:|---:|
| CPU frame | 17,652.7 | 18,184.2 | — | — | — | — | 6,000.0 |
| Dynamic TLAS, CPU | 1,039.2 | 1,109.5 | — | — | — | — | 1,100.0 |
| GPU frame | 13,568.3 | 14,188.4 | — | — | — | — | 12,000.0 |
| Gate, rays off | 9,820.7 | 10,483.3 | — | — | — | — | 6,000.0 |
| Shadow-ray time | 3,228.0 | 3,984.7 | — | — | — | — | — |
| `bend_pass` | 0.0 | 0.0 | — | — | — | — | — |
| `blas_refit` | 0.0 | 0.0 | — | — | — | — | — |
| `culling_phase_one` | 1,513.0 | 1,585.4 | — | — | — | — | — |
| `culling_phase_two` | 897.8 | 936.2 | — | — | — | — | — |
| `depth_prepass` | 1,756.3 | 1,814.6 | — | — | — | — | — |
| `depth_pyramid_pass` | 250.4 | 266.8 | — | — | — | — | — |
| `dynamic_tlas_build` | 48.6 | 462.8 | — | — | — | — | 1,000.0 |
| `froxel_pass` | 517.2 | 556.3 | — | — | — | — | — |
| `lit_pass` | 8,714.4 | 9,186.1 | — | — | — | — | — |
| `phase_two_depth_pass` | 48.9 | 98.6 | — | — | — | — | — |
| `shadow_mask_pass` | 4,648.3 | 4,940.3 | — | — | — | — | — |
| `tonemapping_pass` | 3,825.2 | 4,499.8 | — | — | — | — | — |

| Counter | Value | Baseline | Δ | Ratio | Budget |
|---|---:|---:|---:|---:|---:|
| `draw_calls` | 4 | — | — | — | — |
| `instances_drawn` | 137,730 | — | — | — | — |
| `triangles_drawn` | 5,552,214 | — | — | — | — |
| `instances_overflowed` | 0 | — | — | — | — |
| `uploaded_bytes` | 2,049,344 | — | — | — | — |
| `gpu_memory_bytes` | 616,555,272 | — | — | — | 8,000,000,000 |
| `arena_bytes_in_use` | 85,280 | — | — | — | — |
| `heap_allocations` | 10,478 | — | — | — | — |

The dynamic TLAS holds 10,000 Moving Instances. Shadow-ray time is each
frame's GPU frame with shadow rays on, less the same frame's with them
off. The GPU frame, the CPU frame and the gate are over their Budgets.

- **ADR 0019's gate breaches.** It runs from the start of culling phase
  one to the end of the lit pass, with rays off. It reads 9.6 to 10.3 ms
  over seven runs. It reads the same with the dynamic TLAS emptied (9.58
  ms) and with one frame in flight (9.58 ms). With rays off, the lit pass
  takes 5.15 ms, the depth pre-pass 1.76, the culling phases 1.52 and
  0.89, the Froxel pass 0.53 and the depth pyramid 0.25. As ADR 0019
  says, B and D are prototyped on `town` next: #296 and #297, which block
  M3's exit ([decision](https://github.com/gariasf/praxis/issues/17#issuecomment-6415601177)).
- **The dynamic TLAS's build hid behind the frame before.** Its
  submission comes before the frame's passes, and Metal ran it alongside
  the previous frame's lit and tonemapping passes. Timed from the end of
  that frame's shadow mask pass, it read 4.1 ms, and the GPU frame total
  counted that time twice: 17.6 to 18.1 ms. Timed from the end of that
  frame's last pass, as it now is, the build reads 48 µs and the total
  13.6 ms. Run alone, with one frame in flight, the build takes 665 µs.
  The build still slows the passes it runs beside: without it, the frame
  total with rays on read 12.8 ms. On the orrery and the crowd the build
  is now hidden entirely, and reads 0.
- **Ceilings.** The owner set them from these figures: 1.1 ms of CPU and
  1.0 ms of GPU build, both medians, which `compare` enforces on every
  scene. The CPU read 0.96 ms at load average 2.8 and 1.04 to 1.15 ms at
  3 to 3.6, so it sits near its ceiling under load.
- **Lit pass with rays on.** It reads 8.7 ms against 5.15 with rays off,
  and 8.66 ms with one frame in flight, so the 3.5 ms is not overlap. On
  the other Reference scenes, reading the mask cost 22 to 49 µs (#260).
  Where it goes on `town` is not yet measured.
- **Tonemapping reads 0.6 to 4 ms on every scene**, and 3.8 ms on `town`
  with one frame in flight. One full-screen pass should not take that
  long. It is outside the gate. Measured 2026-10-28 (#352, section
  above): it overlaps the lit pass, and its own cost is about 0.3 ms.
- **CPU frame.** 13 of its 17 ms are `queue.submit`, which wgpu-core
  30.0.1 spends walking the TLASes' per-Instance dependencies, not
  waiting on the GPU (#352, section above).

## The crowd's two forms (2026-10-26, #209)

Apple M4 Pro, macOS 27.0.1, wgpu 30.0.1 on Metal, release builds of
#209's second part on `bf85f77`. `praxis bench <dir> crowd` and
`praxis bench <dir> --crowd-form refit` at 2560×1440 with 4x MSAA, 248
warm-up and 1,800 measured frames, four rounds alternating the forms.
Load average 4.2 to 5.5, with a browser playing video: GPU medians agree
within 1% across rounds.

Form (b) casts the 100 figures' shadows through 1,600 rigid per-bone
proxies (#208). Form (a) gives each figure a BLAS, refitted to its bent
shape each frame through wgpu-hal: 100 BLASes, 512,000 triangles. The
Budget for the update is 0.5 ms of CPU and 1.0 ms of GPU per frame
(criterion 57):

- **CPU** is `dynamic_tlas_cpu_microseconds`: the dynamic TLAS's
  recording and submit, plus in form (a) the refits' recording and their
  submission, with the frame's commands up to the bend pass.
- **GPU** is the build between its markers (`dynamic_tlas_build`), plus
  in form (a) the refits (`blas_refit`), from the end of the bend pass to
  the start of a marker that reads their scratch. The bend pass, the
  stand-in for skinning that both forms run, is outside it: 21 to 27 µs.

| Form, round | Update CPU µs, median (p95) | Refit GPU µs, median (p95) | Build GPU µs, median (p95) | Update GPU µs, medians |
|---|---|---|---|---|
| Proxies 1 | 322.5 (466.1) | — | 603.3 (670.5) | 603.3 |
| Proxies 2 | 318.6 (396.9) | — | 597.5 (661.0) | 597.5 |
| Proxies 3 | 325.5 (452.5) | — | 600.5 (667.8) | 600.5 |
| Proxies 4 | 325.0 (449.4) | — | 596.8 (757.2) | 596.8 |
| Refit 1 | 450.5 (628.2) | 1,114.4 (1,284.9) | 253.2 (314.0) | 1,367.6 |
| Refit 2 | 394.2 (511.9) | 1,119.8 (1,267.5) | 257.3 (313.8) | 1,377.1 |
| Refit 3 | 393.0 (503.8) | 1,123.3 (1,268.2) | 259.2 (314.9) | 1,382.5 |
| Refit 4 | 418.2 (608.8) | 1,117.4 (1,302.9) | 256.9 (324.4) | 1,374.3 |

- **Proxies: within both.** The build takes 597 to 603 µs, 60% of the
  GPU Budget, and the CPU 319 to 326 µs at the median, its p95s 397 to
  466 µs.
- **Refit: over the GPU Budget.** The refits alone take 1,114 to 1,123
  µs, about 2.2 ns a triangle with some 15 to 25 µs of fixed cost between
  their command buffers, and the update 1.37 to 1.38 ms. Its CPU is
  within the Budget at the median, 393 to 451 µs, and over it at p95, 504
  to 628 µs; that stage also submits the frame's commands up to the bend
  pass, which form (b) submits with the rest of the frame, so form (a)'s
  CPU reads a little high. The build, over 100 entries rather than 1,600,
  takes 253 to 259 µs.
- **The refit's timing holds.** With every refit recorded three times (a
  local patch), `blas_refit` read 3,332 and 3,333 µs against 1,127 and
  1,131 once, and the GPU frame grew by the same 2.2 ms: the marker
  waits for the refits.
- **Strict event sync costs nothing measurable: every figure moved within
  noise or fell.** Form (a) turns on
  wgpu-hal's strict event sync for the queue, which adds a wait to each
  command buffer and a command buffer to each submission. Forcing it on
  in form (b) (a local patch, three rounds alternating) moved the
  update's CPU from 297–315 µs to 287–292, the CPU frame from 727–756 µs
  to 711–723, and the GPU frame from 3,301–3,308 µs to 3,181–3,257. The
  build read 483 to 520 µs against 593 to 610: its first marker no longer
  starts while the frame before still runs. Part of form (a)'s lower
  build time is this, so form (b)'s build figure is an upper bound.
- **Beyond the update** (medians, round 2):

  | | Proxies | Refit |
  |---|---|---|
  | CPU frame µs | 756.6 | 590.2 |
  | GPU frame µs | 3,314.3 | 4,121.2 |
  | Shadow mask pass µs | 1,174.6 | 1,224.4 |
  | Uploaded B per frame | 322,192 | 22,192 |
  | Heap allocations | 2,078 | 861 |
  | GPU memory B | 516,623,171 | 564,006,507 |

  - Form (a) places no proxies, so its CPU frame is lower, by 90 to 200
    µs across the rounds.
  - Its rays traverse 100 BLASes of 5,120 triangles rather than 1,600
    proxies: the shadow mask pass takes 50 µs more.
  - Its GPU memory is 47.4 MB more: the BLASes are uncompacted and keep
    their index streams for the refit, plus the refits' scratch.
- **Shapes.** At 1280×720 the two forms' images differ in 5,398 of
  921,600 pixels, all along the shadows' outlines: the proxies' shadows
  are a little thinner than the figures'.
- **The rebuild form**, the oracle, rebuilds every BLAS through wgpu, the
  update every backend can run. Its rebuild and build are not timed. In
  one run its GPU frame spanned 9,303 µs, waits between submissions
  included, and its update's CPU took 709 µs.

The owner picked form (b), the proxies, for M7, as recommended
([decision](https://github.com/gariasf/praxis/issues/17#issuecomment-6410351140)). It fits both Budgets with 40% of the GPU's to spare, runs on
every backend, and needs no `unsafe`. Form (a) is over the GPU Budget by
0.37 ms on Metal alone, where it also needs strict event sync. Form (b)'s
costs are the thinner shadows, 16 of the dynamic TLAS's 10,000 entries
per figure, and the heap allocations wgpu-core makes per entry.

## Shadow rays: from the lit pass to a shadow mask (2026-10-23, #260)

Apple M4 Pro, macOS 27.0.1, wgpu 30.0.1 on Metal, release builds of main at
`e198bcb` and of #260's branch on it. `praxis bench` at 2560×1440 with 4x
MSAA, 248 warm-up and 1800 measured frames. Four binaries, each scene's
rays on and off for main and the branch, run interleaved in three rounds
in rotated order, on a machine otherwise idle. Medians over the rounds of
each run's GPU medians, in µs; the rounds agreed within 1% for every scene
but texture-wall, and within 5% for main's orrery, pbr-sweep and helmet.

| Scene | Lit pass, inline: rays on / off | Rays' cost, inline | Lit pass, mask: rays on / off | Phase two's depth pass | Shadow mask pass | Rays' cost, mask | GPU frame, inline → mask |
|---|---|---|---|---|---|---|---|
| far-coplanar | 2,822 / 312 | +2.53 ms | 333 / 311 | 12 | 989 | +1.05 ms | 3,555 → 2,074 |
| minification | 3,811 / 461 | +3.36 ms | 487 / 459 | 12 | 1,048 | +1.11 ms | 4,547 → 2,292 |
| uv-grid | 3,502 / 404 | +3.11 ms | 433 / 406 | 12 | 1,175 | +1.23 ms | 4,184 → 2,310 |
| orrery | 5,694 / 289 | +5.69 ms | 328 / 287 | 12 | 1,115 | +1.20 ms | 6,645 → 2,317 |
| normal-tangent | 8,203 / 439 | +7.80 ms | 466 / 438 | 12 | 1,347 | +1.40 ms | 8,943 → 2,545 |
| shadows | 11,233 / 439 | +10.81 ms | 462 / 435 | 12 | 1,881 | +1.94 ms | 12,012 → 3,136 |
| pbr-sweep | 9,454 / 404 | +9.07 ms | 448 / 404 | 12 | 1,368 | +1.44 ms | 10,152 → 2,528 |
| helmet | 35,313 / 712 | +34.61 ms | 760 / 711 | 12 | 2,520 | +2.59 ms | 36,226 → 4,207 |
| texture-wall | 3,387 / 966 | +0.13 ms | 585 / 963 | 17 | 2,388 | +0.34 ms | 15,623 → 15,756 |

- **The rays cost 2.4 to 13.4 times less from the mask.** The cost is
  rays on minus rays off on the GPU frame. The rays are not quite the same:
  inline, one per fragment, from its centroid, and skipped where the
  shading normal turns from the light; from the mask, one per pixel, from
  its nearest sample, and skipped where the face turns from the light. The
  mask's cost is phase two's depth pass (12 µs as timed; Metal overlaps it
  with its neighbours), the mask pass, and the lit pass's read of the mask:
  rays-off time plus 22 to 49 µs.
- **texture-wall** spends its 15 ms frame in its 10,000 Textures (#183). Its
  timestamps swing by up to 1 ms from round to round, so its rows are
  within noise.
- **Rays off.** The branch's GPU frame with rays off is main's within ±4
  µs on every scene but texture-wall, inside its spread, and the orrery.
  The mask pass does not run, and phase two's depth stays in the lit pass.
  ADR 0019's gate does not move.
- **The orrery's dynamic TLAS build** is now counted with rays off: about
  160 µs, the +160 µs on its GPU frame. Main measured the build from the
  previous frame's lit pass, which the build no longer waits for once
  nothing in the lit pass reads the TLAS, so the build read 0 with rays off
  on main, and with rays on on the branch. It now starts no earlier than
  the end of the previous frame's shadow mask pass, which traces the rays,
  and reads about 170 µs with rays on, main's 178.
- **Ray-query code in the lit pass costs even where it never runs.** A
  first version kept an inline fallback in `fs_main` for lights past the
  mask's bits, which no Reference scene reached. With that fallback the lit
  pass took 1,362 to 4,611 µs, against 429 to 754 µs without it (two
  rounds each on uv-grid, pbr-sweep, shadows and the helmet, at `6fd3e2b`).
  The owner chose a fixed capacity of 59 lights per pixel over the
  fallback, with the overflow counted and warned
  ([decision](https://github.com/gariasf/praxis/issues/17#issuecomment-6369952061)).
- **Memory and allocations.** The mask takes 29,491,200 bytes at 1440p,
  8 bytes per pixel. The two new passes add 43 or 44 heap allocations a
  frame (279 to 322 on most scenes).
- **`crowd`.** #274 added it after this A/B. Its M4 Pro Baseline is 12,861 µs
  on main at `178e9f4` and 3,283 µs on this branch on it: lit pass 11,339
  µs against a shadow mask pass of 1,174. These are Baselines, not an
  interleaved A/B.
- **`town`.** On #206's branch, with inline rays, the GPU frame median was
  92.7 ms at 1440p over its circling path, with 0.6 to 0.8 point lights
  reaching each lit pixel and 6 or 7 listed per Froxel (#206's session,
  2026-10-23). #207 measures it with the mask.

## The crowd's per-bone proxies (2026-10-23, #208)

Apple M4 Pro, macOS 27.0.1, wgpu 30.0.1 on Metal, release builds of the
`crowd` scene without its shadow proxies (#274) and with them
(#276). `praxis bench <dir> crowd` at 2560×1440 with 4x MSAA,
248 warm-up and 1,800 measured frames, eight runs alternating the two
builds. Load average 5.4 to 10.3, from a peer session's build: CPU p95s
are noisy, GPU medians agree within 2% across runs.

The scene's 100 figures, 5,120 triangles each, sway in the fixed schedule
and are bent on the GPU every frame. Their Meshes have no BLAS. Form (b)
gives each figure's middle 16 bones, each with a shadow proxy of 168
triangles: **1,600 proxies, Moving Instances in the dynamic TLAS, 16% of
its 10,000 entries.** Every frame rebuilds the dynamic TLAS from them.

The Budget for the crowd's acceleration-structure update is 0.5 ms of CPU
and 1.0 ms of GPU per frame (decision on #17, item 14). CPU is the build's
recording plus its submit (`dynamic_tlas_cpu_microseconds`), GPU the build
between its markers (`dynamic_tlas_build`), as #204 times them:

| Run | Update CPU µs, median (p95) | Update GPU µs, median (p95) |
|---|---|---|
| 1 | 538.0 (1,282.4) | 521.5 (596.2) |
| 2 | 428.4 (588.1) | 543.6 (593.0) |
| 3 | 473.0 (902.5) | 539.3 (590.5) |
| 4 | 516.0 (1,143.6) | 526.2 (584.8) |
| 5 | 462.4 (894.0) | 527.2 (585.0) |

- **GPU: within the Budget.** The build takes 522 to 544 µs at the median
  and under 600 µs at p95, about half of the 1.0 ms.
- **CPU: at the Budget.** Medians of 428 to 538 µs straddle 0.5 ms; p95s
  run 588 to 1,282 µs on this loaded machine. On the orrery, 5 entries
  cost about 200 µs, most of it wgpu walking all 10,000 slots at every
  build (#204); 1,600 entries add the rest, and wgpu-core allocates a
  `Vec` per entry: the frame's heap allocations go from 295 to 2,034.
- **Beyond the update** (the quietest run of each build, medians):

  | | Without proxies | With proxies |
  |---|---|---|
  | CPU frame µs | 243.5 | 938.2 |
  | GPU frame µs | 7,414.6 | 12,860.9 |
  | Lit pass µs | 6,468.6 | 11,339.0 |
  | Uploaded B per frame | 2,192 | 322,192 |
  | Heap allocations | 295 | 2,034 |

  - The CPU frame grows by 695 µs: the update, plus placing 1,600
    proxies every Tick, propagating their World transforms and writing
    their Instances. In one frame that ran two Ticks, the update took
    465 µs (356 recording, 109 submitting); each Tick's sway placed the
    proxies in 21 to 22 µs and propagated their World transforms in 37 to
    39 µs; prepare wrote their Instances in 38 µs; and the frame's own
    encoding and submit grew by 95 and 94 µs. #204 found that wgpu-core
    walks a TLAS's entries at submit for each pass that sets a bind group
    holding it, four passes here.
  - The lit pass grows by 4.9 ms. Without proxies the figures cast no
    shadow and the dynamic TLAS is empty, which the lit pass skips; with
    them, every lit pixel's sun ray that the static TLAS lets through is
    traced against 1,600 proxies. This is shadow-ray cost, outside the
    update's Budget; form (a) traces 100 refitted BLASes of 5,120
    triangles instead.
  - Uploads grow by 320,000 B a frame: each proxy's 128-byte Instance
    and its 72-byte TLAS entry.
- **Shapes.** A proxy is an ellipsoid along its bone, 0.85 of the
  figure's radius across, so a figure's shadow is a chain of overlapping
  ellipsoids a little thinner than the figure. The end bones' proxies
  stop short of the head and the foot: reaching 2.8 cm past the head, the
  top one spotted every figure's top with its own shadow.

#209 times form (a), refit through wgpu-hal, against the same Budget, and
puts both forms to the owner, who picks M7's.

## The dynamic TLAS's build on the orrery (2026-10-23, #204)

Apple M4 Pro, macOS 27.0.1, wgpu 30.0.1 on Metal, release builds of
`3b79286` (#266) and of main at `b54ab92` (#264). `praxis bench` at
2560×1440 with 4x MSAA, 248 warm-up and 1800 measured frames. The machine
carried an antivirus scan and the owner's interactive use: GPU p95 ran 1.0
to 1.3 times the median; the orrery's three runs agreed within 1.5% at the
median.

The orrery's five planets are Moving Instances: every frame rebuilds the
dynamic TLAS from their five entries.

| Metric | Three runs, medians (p95) |
|---|---|
| Dynamic build on the CPU: recording, `finish` and its own submit (`dynamic_tlas_cpu_microseconds`) | 198.5 (269), 197.3 (252), 203.0 (291) µs |
| Dynamic build on the GPU (`dynamic_tlas_build`) | 174.2 (209), 175.9 (213), 174.7 (194) µs |
| GPU frame total, the build included | 2,588, 2,590, 2,553 µs |

- **Recording.** wgpu 30 walks every one of the TLAS's 10,000 entries at
  each build, filled or not, about 12 ns each (#202), which is most of the
  CPU time with 5 entries. ADR 0020's figure for 10,000 filled entries, 0.64
  to 0.92 ms of recording plus submit, comes from a scratch program; #207
  measures it on `town`.
- **Not in the CPU figure.** Each of the four passes that set the
  scene-geometry bind group makes the frame's own submit walk the dynamic
  TLAS's entries again, in wgpu-core's validation and Metal's residency
  set.
- **What timing the build adds.** Its own command buffer and submit and
  the two markers cost the orrery 73 heap allocations a frame (317 to 390)
  and, in an interleaved A/B of `0bfd654` against main (two rounds; the
  last commit only moves where the frame records the build), 27 µs of CPU
  frame. The GPU frame total grew by 177 µs, the build it now counts.
  Scenes where nothing moves build nothing, record no markers and did not
  change: helmet −3 µs of CPU and +6 µs of GPU, uv-grid −12 and −2, shadows
  +12 and −1.
- **Frames in flight.** The marker before the build can run while the
  previous frame still traces rays against the TLAS, and the build waits
  for it. Timed from that marker's end alone, the build read 1,650 to 1,750
  µs, the previous frame's whole lit pass. It now starts at the later of the
  marker's end and the previous frame's lit-pass end.
- **Bracketing on Metal.** Empty compute passes write no timestamps, and
  passes that touch no TLAS do not bracket the build, which Metal runs
  alongside them; markers that query the TLAS do. In a probe on an idle GPU
  at low clocks, the build took 0.14 ms at 0 entries, 0.27 at 5, 1.37 at
  1,000 and 2.26 at 10,000 (debug build, medians of 40).

## Anisotropy candidates (2026-10-22, #184)

Apple M4 Pro, macOS 27.0.1, wgpu 30.0.1 on Metal, release builds of
`dbb8f87`, and of `dbb8f87` with a measurement patch, not committed, that
gives each Material Channel its own sampler and reads each sampler's
anisotropy from an environment variable. `praxis bench <dir> minification`
at 2560×1440 with 4x MSAA, 248 warm-up and 1800 measured frames, three
rounds, each running every variant once in rotated order. Load average
about 13, from peer sessions' builds and a browser.

minification's floor samples three Textures, in the albedo, normal and
metallic-roughness Channels; occlusion and emissive sample Layer 0's 1×1
Textures. The colour Channels are albedo and emissive, the data Channels
normal, metallic-roughness and occlusion, as `MaterialPool::new` splits
them by encoding. The lit pass does all the sampling; GPU frame totals
are given too, since the tonemapping pass's timestamps overlap the lit
pass on Apple's tile-based GPU.

| Variant | Anisotropy: albedo, normal, metallic-roughness, occlusion, emissive | Lit pass µs (3 rounds) | GPU frame µs (3 rounds) |
|---|---|---|---|
| `dbb8f87`: one sampler | 16, 16, 16, 16, 16 | 556.7 / 557.2 / 557.5 | 1,274.3 / 1,274.2 / 1,274.8 |
| Patch at 16x | 16, 16, 16, 16, 16 | 557.5 / 558.0 / 557.8 | 1,272.7 / 1,272.8 / 1,274.9 |
| 8x | 8, 8, 8, 8, 8 | 446.5 / 446.9 / 454.0 | 1,162.6 / 1,163.2 / 1,193.5 |
| 4x | 4, 4, 4, 4, 4 | 368.8 / 368.0 / 369.5 | 1,085.6 / 1,082.9 / 1,088.5 |
| 2x | 2, 2, 2, 2, 2 | 341.7 / 343.9 / 346.3 | 1,058.5 / 1,060.6 / 1,067.8 |
| 1x | 1, 1, 1, 1, 1 | 343.0 / 343.9 / 340.0 | 1,059.1 / 1,061.8 / 1,057.1 |
| Colour 16x, data 8x | 16, 8, 8, 8, 16 | 486.6 / 483.6 / 482.9 | 1,207.7 / 1,199.7 / 1,199.2 |
| Colour 16x, data 4x | 16, 4, 4, 4, 16 | 430.6 / 430.8 / 432.9 | 1,147.1 / 1,147.5 / 1,155.7 |
| Colour 16x, data 2x | 16, 2, 2, 2, 16 | 399.1 / 397.4 / 401.5 | 1,115.2 / 1,113.1 / 1,121.4 |
| Colour 16x, data 1x | 16, 1, 1, 1, 16 | 392.1 / 384.7 / 383.8 | 1,128.0 / 1,101.0 / 1,099.5 |
| Albedo 1x | 1, 16, 16, 16, 16 | 470.2 / 473.5 / 473.1 | 1,186.0 / 1,193.9 / 1,192.0 |
| Occlusion and emissive 1x | 16, 16, 16, 1, 1 | 561.2 / 557.3 / 557.5 | 1,285.2 / 1,274.1 / 1,274.4 |

- The patch alone costs nothing: five samplers at 16x time as one, and
  their capture matches `dbb8f87`'s Golden pixel for pixel.
- 16x costs 214 µs of the lit pass, 38% of it (557.2 against 343.0 µs at
  1x, medians of the rounds' medians), as M2's exit measured in a single
  pass without MSAA (222 µs). Over 1x, 2x costs nothing, 4x 26 µs and 8x
  104 µs. GPU frame totals move by the same amounts, within 2.1 µs.
- The 1×1 Textures' anisotropy costs nothing. The Channels' costs
  overlap: albedo alone at 16x costs 42 µs over 1x everywhere, but
  dropping it to 1x from 16x everywhere saves 84 µs.
- Against `dbb8f87`: 8x saves 110 µs; colour 16x with data 8x 74 µs, data
  4x 126 µs, data 2x 158 µs. Data 4x saves 1.1% of ADR 0013's 12 ms GPU
  Budget.

Captures at the Golden's size, 640×360, against `dbb8f87`'s Golden:

| Variant | Pixels changed | Beyond 1 step | Largest step |
|---|---|---|---|
| 8x | 18,892 | 7,229 | 10 |
| Colour 16x, data 8x | 221 | 0 | 1 |
| Colour 16x, data 4x | 18,119 | 4,099 | 29 |
| Colour 16x, data 2x | 74,414 | 37,702 | 102 |

Every difference sits in the band below the horizon, where a pixel's
footprint is longer, in texels, than the lower anisotropy times its
width. The Golden's size hides some of it: colour 16x with data 8x
changes 221 pixels at 640×360 (0.1%) but 273,950 at 1440p (7.4%), whose
pixels sample finer mips that still hold the bumps.

Images, on the `pr-images` branch at `2a87cbb`: `dbb8f87`'s
[Golden](https://raw.githubusercontent.com/gariasf/praxis/2a87cbb5201eda665cb141a7ccf8a722226677d2/257/golden.png)
and, at 640×360, [8x](https://raw.githubusercontent.com/gariasf/praxis/2a87cbb5201eda665cb141a7ccf8a722226677d2/257/8x.png),
[colour 16x, data 4x](https://raw.githubusercontent.com/gariasf/praxis/2a87cbb5201eda665cb141a7ccf8a722226677d2/257/colour-16x-data-4x.png)
and [colour 16x, data 2x](https://raw.githubusercontent.com/gariasf/praxis/2a87cbb5201eda665cb141a7ccf8a722226677d2/257/colour-16x-data-2x.png),
each with its difference image against the Golden
([8x](https://raw.githubusercontent.com/gariasf/praxis/2a87cbb5201eda665cb141a7ccf8a722226677d2/257/8x-difference.png),
[data 4x](https://raw.githubusercontent.com/gariasf/praxis/2a87cbb5201eda665cb141a7ccf8a722226677d2/257/colour-16x-data-4x-difference.png),
[data 2x](https://raw.githubusercontent.com/gariasf/praxis/2a87cbb5201eda665cb141a7ccf8a722226677d2/257/colour-16x-data-2x-difference.png))
and against 16x at 1440p, halved
([8x](https://raw.githubusercontent.com/gariasf/praxis/2a87cbb5201eda665cb141a7ccf8a722226677d2/257/8x-difference-1440p.png),
[data 4x](https://raw.githubusercontent.com/gariasf/praxis/2a87cbb5201eda665cb141a7ccf8a722226677d2/257/colour-16x-data-4x-difference-1440p.png),
[data 2x](https://raw.githubusercontent.com/gariasf/praxis/2a87cbb5201eda665cb141a7ccf8a722226677d2/257/colour-16x-data-2x-difference-1440p.png));
and 1440p zooms of the band, doubled, beside the reference below:
[the highlight](https://raw.githubusercontent.com/gariasf/praxis/2a87cbb5201eda665cb141a7ccf8a722226677d2/257/highlight-zoom.png)
and [the checker](https://raw.githubusercontent.com/gariasf/praxis/2a87cbb5201eda665cb141a7ccf8a722226677d2/257/checker-zoom.png).

Image quality, against a reference: 16x at 7680×4320, 9 samples per
pixel, box-filtered to 2560×1440 in linear light. RMSE in 8-bit steps over
the band (rows 484 to 759, from 3 rows below the floor's far edge, at
row 481 across the middle of the frame), and within it over the
highlight's columns (1000 to 1559) and the checker either side (0 to 899
and 1660 to 2559):

| Variant | Band | Highlight | Checker |
|---|---|---|---|
| 16x | 16.09 | 33.89 | 2.98 |
| 8x | 16.72 | 35.05 | 3.44 |
| 4x | 16.89 | 34.50 | 5.40 |
| 2x | 16.04 | 28.98 | 9.54 |
| 1x | 19.39 | 29.92 | 15.15 |
| Colour 16x, data 8x | 16.63 | 35.02 | 2.98 |
| Colour 16x, data 4x | 16.34 | 34.32 | 3.06 |
| Colour 16x, data 2x | 13.61 | 28.09 | 3.55 |
| Colour 16x, data 1x | 13.42 | 27.65 | 3.59 |

- The checker is fixed in texture space, so the reference and every
  variant show it in the same place, and its error measures filtering:
  albedo at 16x is closest. 8x is 15% further off, 4x 81%. Keeping albedo
  at 16x keeps the checker within 3% (data 4x) or 19% (data 2x, through
  the bumps' shading).
- The highlight is not a fair test: the reference resolves glints that a
  one-sample render cannot place, so RMSE favours the smoother images
  there. By eye, the reference shows a narrow streak, the light's mirror
  image and glints below it; 16x and 8x a broad white column with
  single-pixel sparkle along its flanks and lower end, specular aliasing:
  their normal and roughness come from a finer mip, whose Toksvig
  widening covers the footprint's width but not its length. Data
  Channels at 4x or 2x show a smoother, narrower V without the sparkle.
  No variant shows the mirror image: Toksvig widens one lobe and keeps no
  sharp peak.

The owner chose colour Channels at 16x and data Channels at 4x on
2026-10-22, judging the images on #257; the Goldens and Baselines there
are that sampler's.

## M2 exit (2026-10-19, #154)

Apple M4 Pro, macOS 27.0.1, wgpu 30.0.1 on Metal, release build of
`ba87632`. `praxis bench` at 1440p, 248 warm-up and 1800 measured frames
per scene, one pass (the main pass), no MSAA yet. Load average 2.4 to 3.2
during the runs.

### Measurements

Three runs of `praxis bench <dir>` (medians; counters identical on every
run). The Baselines are a fourth run, the quietest (load 2.4 to 2.6). The
llvmpipe Baselines are CI's `bench-results` artifact from run
39276496878, with every counter unchanged.

| Scene | CPU median µs (3 runs) | CPU p95 µs (3 runs) | GPU main pass µs (3 runs) | Draws | Uploaded B | GPU memory B | Arena B in use | Heap allocations |
|---|---|---|---|---|---|---|---|---|
| helmet | 24.8 / 24.6 / 24.8 | 34.1 / 29.0 / 28.4 | 355.6 / 357.1 / 357.1 | 11 | 288 | 67,902,524 | 675,852 | 62 |
| pbr-sweep | 27.7 / 23.1 / 23.4 | 37.7 / 31.3 / 29.8 | 166.1 / 168.8 / 169.4 | 10 | 288 | 48,329,012 | 60,740 | 62 |
| uv-grid | 26.5 / 22.7 / 22.3 | 38.9 / 34.8 / 29.7 | 218.0 / 219.1 / 220.8 | 1 | 288 | 53,916,836 | 136 | 60 |
| normal-tangent | 28.0 / 22.5 / 22.1 | 48.3 / 27.0 / 26.8 | 199.2 / 202.5 / 202.3 | 1 | 288 | 67,897,916 | 204,812 | 60 |
| far-coplanar | 21.8 / 23.4 / 23.4 | 34.0 / 29.9 / 27.6 | 400.7 / 403.9 / 403.8 | 2 | 288 | 48,325,940 | 136 | 61 |
| orrery | 28.6 / 24.8 / 24.9 | 40.7 / 37.2 / 38.2 | 80.7 / 80.7 / 80.9 | 5 | 928 | 53,918,372 | 60,740 | 62 |
| minification | 24.3 / 22.9 / 23.0 | 40.4 / 39.5 / 31.5 | 474.9 / 475.7 / 478.1 | 1 | 288 | 48,586,628 | 136 | 60 |
| texture-wall | 1,782.9 / 1,373.7 / 1,139.2 | 2,054.9 / 1,851.0 / 1,772.7 | 445.1 / 444.8 / 444.6 | 100 | 288 | 48,866,356 | 136 | 64 |

Against M1's Baselines: GPU memory fell from 687–690 MB to 48–68 MB (90
to 93% less), with the 640 MiB of Channel arrays gone (#101). The
helmet's main pass fell from 598 to 357 µs (the cooked Mesh, #102 and
#151); pbr-sweep's, uv-grid's and orrery's fell 15 to 17%,
normal-tangent's 5% and far-coplanar's 1%. Heap allocations fell from
73–75 to 60–64; uploaded bytes are unchanged.

Noise floor across the three runs: GPU medians within 2.0% (pbr-sweep);
CPU medians within 5.9 µs on every scene but texture-wall, whose median
fell from 1,783 to 1,139 µs over the three runs (1,156 µs in the fourth).
texture-wall's GPU p95 jumps to 1.6–3.5 ms, against a 445 µs median, in
four of six runs: runs 1 and 2 here, this exit's verify and #153's
Baseline.

Against ADR 0013's Budgets, texture-wall's CPU frame is 19–30% of 6 ms
at the median and 30–34% at p95. Every other scene's is at most 28.6 µs
median and 48.3 µs p95 (0.5% and 0.8%). The worst GPU main pass,
minification's, uses 4.0% of 12 ms, and the worst GPU memory, the
helmet's, 0.85% of 8 GB.

### ADR 0017's gate, quiet

The four runs also log texture-wall's 10,005-entry bind-group build:

| Run | Build ms | Frame median / p95 ms | Build + frame median / p95 ms |
|---|---|---|---|
| 1 | 2.96 | 1.78 / 2.05 | 4.74 / 5.01 |
| 2 | 2.55 | 1.37 / 1.85 | 3.93 / 4.40 |
| 3 | 2.97 | 1.14 / 1.77 | 4.11 / 4.74 |
| 4 | 2.64 | 1.16 / 1.81 | 3.80 / 4.45 |

On a quiet machine the build plus one frame fits the 6 ms critical path
in every run, median and p95: at most 4.74 ms at the median and 5.01 ms
at p95. At load 6 to 10 (#153) it sat at the line.

### Scene setup after cooking

`State::new` per scene, from its `state_init` span (a local patch logs
span closes; not committed): the median of five launches of `praxis
bench <dir> --ci <scene>` per build, interleaved, at load 1.9 to 2.7.
M1's build (`c48376d`) decodes glTF and PNG sources. M2's dev launch
checks the Cook keys of what the scene loads, then loads its Blobs. M2's
shipping build (`--no-default-features`) only loads Blobs.

| Scene | M1, from sources ms | M2 dev launch ms | M2 shipping build ms |
|---|---|---|---|
| helmet | 146.0 | 39.7 | 19.8 |
| pbr-sweep | 12.5 | 5.3 | 4.1 |
| uv-grid | 16.1 | 14.5 | 3.7 |
| normal-tangent | 81.3 | 11.0 | 8.1 |
| far-coplanar | 11.3 | 2.9 | 2.6 |
| orrery | 17.6 | 14.5 | 3.6 |
| minification | | 4.7 | 3.1 |
| texture-wall | | 1,330 | 904 |

The shipping build sets the helmet up in 86% less time than M1 and
normal-tangent in 90% less: no PNG decode. `Renderer::new`, which at M1
created the 640 MiB of Channel arrays, fell from 10–11 ms to 1.7 ms. The
dev launch's Cook-key check costs the rest: about 20 ms to re-read and
hash SciFiHelmet's 30 MB of sources, 11 ms to regenerate and hash the
procedural 2048² grid (uv-grid, orrery), and 426 ms for texture-wall's
10,101 Assets.

texture-wall's setup is file opens. In `sample` (below), 1,546 of its
2,070 setup samples are in `open`: an index entry and a Blob for each of
its 10,000 Textures, and each index entry again in the dev launch's
check. Texture creation is 80 samples.

### Where the cost goes

- **GPU memory.** The two fixed Arenas (`ARENA_CAPACITY_BYTES`, 16 MiB
  each, 33,554,432 B) are 49% (helmet) to 69% (pbr-sweep) of each scene's
  GPU memory, with at most 675,852 B in use (helmet). The 1440p
  Depth32Float target is 14,745,600 B. BC Textures with full mip chains
  are 19.6 MB for the helmet's or NormalTangentTest's four 2048²
  Textures, 5.6 MB for the grid and 0.5 MB for texture-wall's 10,000.
- **GPU time.** minification's main pass is the most expensive, at
  478 µs. An interleaved A/B, three rounds, with the material sampler's
  anisotropy clamped to 1 (local patch): minification 478 → 256 µs,
  helmet 357 → 356 µs, normal-tangent 202 → 202 µs. 16x anisotropic
  filtering of the grazing ground costs 222 µs, 47% of the pass.
  texture-wall's 445 µs includes 347 µs for its 10,005 bound Textures
  (#153). far-coplanar's 401 µs is two planes covering most of the frame,
  as at M1.
- **CPU, per frame.** `sample` at 1 ms over `praxis bench` runs, at load
  2.6 to 5.3:
  - every scene but texture-wall, four runs, 11,128 main-thread samples:
    9,278 (83%) wait in `Device::poll`, outside the CPU frame time. About
    1,605 are per-frame work. `CommandEncoder::finish` is 1,096 of them
    (68%): 776 encode the render pass (273 open Metal's render encoder,
    116 reset the bench's timestamp queries), and 228 are the frame's
    upload copies (153 open a blit encoder, #140). `Queue::submit` is 304
    (19%) and `State::update` 134 (8%);
  - texture-wall, two runs, 7,342 main-thread samples: 4,424 (60%) are
    `Renderer::render`, about 1.1 ms a frame. Metal's `set_bind_group`
    adds every bound Texture to the command buffer's resource list
    (`useResource`): 2,205 (50%). wgpu-core's per-Texture tracking
    (usage-scope merges, barriers, initialisation) is 1,252 (28%), and
    `Queue::submit` 503 (11%).

### Top three offenders

Ranked by their share of a Budget, one per budgeted metric:

1. **texture-wall's 10,005 bound Textures, 1.1–1.8 ms of CPU per frame**
   (19–30% of the 6 ms Budget at the median, up to 34% at p95), half of
   it Metal's per-Texture `useResource`. They also cost 347 µs of its GPU
   main pass, and texture-wall alone shows GPU p95 jumps. #183
2. **minification's 16x anisotropic filtering, 222 µs of GPU time** (47%
   of its 478 µs main pass, the costliest; 1.9% of the 12 ms Budget).
   #184
3. **The fixed Arenas, 33.5 MB of GPU memory** (0.42% of the 8 GB Budget;
   49–69% of each scene's GPU memory), at most 2% in use. Their capacity
   is provisional until M4's Budget split. #185

M1's third offender, the frame's upload copies (#140), is still 14% of
the per-frame CPU of every scene but texture-wall: about 3 µs a frame.

### Also seen

- The bench sums every Texture's mip chain for the frame stats each frame
  (`MaterialPool::gpu_memory_bytes`): 613 of texture-wall's samples, about
  150 µs a frame. It runs outside the CPU frame time, and only the bench
  and capture call it, but it grows with the Textures resident.

## ADR 0017's gate: 10,000 bound Textures (2026-10-19, #153)

Apple M4 Pro, macOS 27.0.1, wgpu 30.0.1 on Metal, release build of the
#153 branch. `praxis bench <dir> texture-wall` at 1440p, three rounds,
each also running two variants built from local patches, not committed:
*rebuild every frame* rebuilds the material bind group in every frame,
and *sampled only* loads just the 100 Textures the quads sample. Load
average 6.3 to 9.9, from other processes.

texture-wall binds 10,005 Textures: its 10,000 in the albedo Channel and
each Channel's Layer 0. The variant binds 105 and renders the same image.
The build is timed once per process, as the scene loads (`material bind
group built` in the log).

| Round | Build at load ms | Frame median / p95 ms | Build + frame median / p95 ms | Rebuild every frame, median / p95 ms | Sampled only: frame median µs, GPU main pass µs |
|---|---|---|---|---|---|
| 1 | 2.90 | 2.20 / 3.12 | 5.10 / 6.02 | 3.14 / 3.75 | 41.9, 97.6 |
| 2 | 3.02 | 2.09 / 2.53 | 5.11 / 5.55 | 2.89 / 3.57 | 40.6, 97.5 |
| 3 | 2.53 | 2.12 / 3.40 | 4.65 / 5.93 | 3.83 / 7.61 | 38.4, 97.7 |

**The gate is at the line.** The build plus one frame fits ADR 0013's
6 ms critical path at the median in every round, and at p95 in two of
three (6.02 ms in round 1). An earlier set of three rounds, at load 6 to
12, gave builds of 3.3 to 4.4 ms and p95 sums of 6.8 to 9.3 ms, all over.
The decision on ADR 0017's fallbacks is on #173.

Binding the Textures costs more than rebuilding them. With no rebuild,
10,005 bound Textures cost 2.1 to 2.2 ms of CPU per frame (35 to 37% of
6 ms) against 38 to 42 µs with 105, about 0.21 µs per Texture per frame,
and 347 µs of GPU per main pass (445 against 98). A build costs 0.25 to
0.30 µs per Texture.

Where the frame goes, from `sample` at 1 ms over 3 s of the bench, 400
main-thread samples recording and submitting frames: 181 (45%) in
wgpu-hal's Metal `set_bind_group`, which calls `useResource` once per
bound Texture; 66 (17%) in wgpu-core merging each Texture into the
pass's usage scope and tracking its barriers; 37 (9%) in
`Queue::submit`.

Cooking texture-wall cold writes 20,202 files (its 10,101 Assets), each
flushed to the drive before it is renamed into place (`File::sync_all`,
`F_FULLFSYNC` on macOS, 3 to 5 ms per file here): 84 s on the M4 Pro.
CI's `praxis cook` of every scene takes 40 s on Linux.

## Helmet main pass: the Mesh, not the Textures (2026-10-19, #102)

Apple M4 Pro, macOS 27.0.1, wgpu 30.0.1 on Metal, release builds of
`556adfc` plus one local measurement patch per variant, none committed.
`praxis bench <dir> helmet` at 1440p, as M1 exit, run interleaved: each
round runs every variant once. Load average 9 to 18.

The helmet scene draws SciFiHelmet 11 times: the textured helmet and a
factor sweep of 10 copies on 1×1 neutral Layers. Only one draw samples the
2048² Textures. The runtime still loads the Mesh from glTF: 23,358
triangles on 70,074 vertices, three per triangle, so no vertex is shared.
pbr-sweep draws a 2,304-triangle indexed sphere 10 times, covering 0.64× the
pixels the helmets cover.

| Variant | Patch | GPU main pass µs (3 runs) |
|---|---|---|
| RGBA8, no mips | the build before #150 (`ec1e7a6`) | 578.4 / 578.3 / 578.1 |
| Full mip chain | none: BC7, BC5, BC4 with mips (#150) | 581.9 / 581.7 / 581.0 |
| Mip 0 only | sampler `lod_max_clamp: 0.0` | 579.7 / 579.8 / 579.4 |
| Cooked Mesh | the helmet's Mesh Blob decoded into today's vertex | 357.8 / 357.4 / 357.7 |

The helmet's main pass is within 0.7% across RGBA8, mip 0 and the full
chain, so mips are not its cost. M1's RGBA8 Baseline was 598.2 µs, at
higher load (M1 exit). The cooked Mesh (#160: welded, then re-split where
tangents differ, to 14,127 vertices, ordered for vertex cache and
overdraw) takes 224 µs off, 38.5%.

Where the time goes, from a second interleaved set of three rounds (full
chain 581.7 / 580.8 / 582.2). *Flat* returns the Material's base colour
before any Texture sample or light; *vertex only* moves every vertex
outside the clip volume, so nothing rasterises. The floor is the vertex-only
variant on pbr-sweep (48.7 / 54.8 / 48.7, run after the first set): clears
and draw overhead.

| Stage, µs (round-1 medians) | glTF Mesh | Cooked Mesh |
|---|---|---|
| Whole pass | 581.7 | 356.5 |
| Floor | 49 | 49 |
| Vertex (vertex only − floor) | 161 | 45 |
| Raster and depth (flat − vertex only) | 172 | 68 |
| Shading (whole − flat) | 200 | 195 |

Welding and the cooker's ordering remove 116 µs of vertex work and 104 µs of
raster and depth. Shading is unchanged. With the cooked Mesh the helmet
pass is still 2.1× pbr-sweep (169 µs), most of it shading.

**Cause:** the runtime's unwelded glTF Mesh, drawn 11 times. #151, which
renders every Reference scene from its Mesh Blob, takes it. #151 also packs
the vertex to 28 bytes, which this measurement does not include.

## M1 exit (2026-10-14, #123)

Apple M4 Pro, macOS 27.0.1, wgpu 30.0.1 on Metal, release build of
`ef8abd1`. `praxis bench` at 1440p, 248 warm-up and 1800 measured frames
per scene, one pass (the main pass), no MSAA yet. Load average 5 to 6 during
the runs, with a browser holding about two cores.

### Measurements

Three runs of `praxis bench <dir>` (medians; counters identical on every
run). The Baselines are a fourth run, the quietest; far-coplanar's are new
(it had none on either adapter, and CI now benches it):

| Scene | CPU median µs (3 runs) | CPU p95 µs (3 runs) | GPU main pass µs (3 runs) | Draws | Uploaded B | GPU memory B | Heap allocations |
|---|---|---|---|---|---|---|---|
| helmet | 44.0 / 52.5 / 56.2 | 111.6 / 242.9 / 183.7 | 602.8 / 606.4 / 603.1 | 11 | 288 | 689,751,040 | 75 |
| pbr-sweep | 30.9 / 26.2 / 26.9 | 62.2 / 52.2 / 48.0 | 199.7 / 200.5 / 199.9 | 10 | 288 | 687,173,920 | 75 |
| uv-grid | 28.8 / 33.5 / 31.8 | 53.1 / 85.1 / 72.1 | 263.8 / 266.3 / 267.0 | 1 | 288 | 687,169,312 | 73 |
| normal-tangent | 28.8 / 25.7 / 29.3 | 59.0 / 58.6 / 60.9 | 212.0 / 212.2 / 212.0 | 1 | 288 | 687,169,312 | 73 |
| far-coplanar | 31.5 / 30.1 / 43.3 | 70.1 / 97.5 / 157.3 | 405.5 / 405.2 / 405.7 | 2 | 288 | 687,170,848 | 74 |
| orrery | 40.4 / 25.3 / 35.5 | 192.5 / 44.7 / 129.2 | 99.5 / 97.1 / 99.3 | 5 | 928 | 687,170,848 | 75 |

Against M0: uploaded bytes fell from 416–1,856 to 288 per frame (#121's
persistent Instance slots: camera motion writes no Instance) and heap
allocations from 81–83 to 73–75; GPU medians are within 1.2% of M0's.

Noise floor across the three runs: GPU medians within 2.5% (orrery);
CPU medians within 15.1 µs (orrery), above M0's 5.4 µs and above the
compare's 10 µs floor, so a local `praxis compare` of CPU times fails on
noise at this load. Helmet, benched first in each process, runs 30–38 µs
when benched after pbr-sweep: part of its spread is warm-up of the
process, not the scene.

Against ADR 0013's Budgets the main-thread critical path (the CPU frame)
is at most 56.2 µs median and 242.9 µs p95, 0.9% and 4.0% of 6 ms; the worst
GPU main pass uses 5.1% of 12 ms and the worst GPU memory 8.6% of 8 GB.

### Where the cost goes

- **GPU memory.** Unchanged from M0: the five 2048² RGBA8 material
  Channel arrays are 671,088,640 B, 97.3–97.7% of each scene's GPU memory.
- **GPU time.** The helmet's main pass is 3.0× pbr-sweep's at about the
  same draw count. far-coplanar, new, is second at 405 µs: two 4 km planes
  each covering most of the 1440p frame.
- **CPU, per frame.** `sample` at 1 ms over four `praxis bench` runs of
  all six scenes; 11,259 main-thread samples:
  - 9,858 (87.6%) wait in `Device::poll`: the bench waits for each frame,
    and CPU frame time excludes the wait;
  - 520 (4.6%) are scene setup (`State::new`), 264 of them glTF load with
    PNG decode;
  - about 851 are per-frame work. Of those, `CommandEncoder::finish` is
    517 (61%): 353 encode the render pass (152 open Metal's render
    encoder), 120 are the frame's upload copies (77 open a blit encoder);
    `Queue::submit` is 195 (23%); `State::update` 89 (10%: Ticks 31,
    upload 27, prepare 20).

### Top three offenders

Ranked by their share of a Budget, one per budgeted metric:

1. **Material Channel arrays, 640 MiB of GPU memory** (8.4% of the 8 GB
   Budget). Carried over from M0. #101
2. **Helmet main pass, 598–606 µs of GPU time** (5.0% of the 12 ms
   Budget, 3.0× pbr-sweep). Carried over from M0. #102
3. **Per-frame upload copies open a blit pass, 14% of per-frame CPU**
   (the largest per-frame cost the engine controls; M0's `write_buffer`
   offender, #103, moved here when uploads went through the frame's
   staging ring). #140

## M0 exit (2026-10-13, #38)

Apple M4 Pro, macOS, wgpu 30.0.1 on Metal, release build of
`754ed98`. `praxis bench` at 1440p, 248 warm-up and 1800 measured frames
per scene, one pass (the main pass), no MSAA yet. Load average 11 during the runs.

### Measurements

Three runs of `praxis bench <dir>` (medians; counters identical on every
run). The helmet Baseline is run 1 as written; the other Baselines predate
these runs and pass `compare` against all three (CPU warns of 6–8%, under
the 10 µs floor):

| Scene | CPU µs (3 runs) | GPU main pass µs (3 runs) | Draws | Uploaded B | GPU memory B | Heap allocations |
|---|---|---|---|---|---|---|
| helmet | 36.9 / 36.7 / 37.0 | 602.6 / 602.4 / 602.9 | 11 | 1,856 | 689,745,136 | 83 |
| pbr-sweep | 31.0 / 35.3 / 30.0 | 199.5 / 199.2 / 198.2 | 10 | 1,712 | 687,168,016 | 83 |
| uv-grid | 35.0 / 29.6 / 34.8 | 264.0 / 264.4 / 265.5 | 1 | 416 | 687,168,016 | 81 |
| normal-tangent | 28.6 / 33.2 / 28.6 | 213.8 / 213.6 / 213.5 | 1 | 416 | 687,168,016 | 81 |

Noise floor across the three runs: GPU medians within 0.66%, CPU medians
within 5.4 µs. Against ADR 0013's Budgets the worst scene uses 0.6% of the
6 ms CPU frame, 5.0% of the 12 ms GPU frame and 8.6% of the 8 GB of GPU
memory.

### Where the cost goes

- **GPU memory.** The five material Channel arrays are 2048² RGBA8, eight
  Layers, one mip level each (`src/assets/material.rs`): 5 × 128 MiB =
  671,088,640 B, 97.3–97.7% of each scene's GPU memory, for at most a few used
  Layers. The rest: the 1440p Depth32Float target (14,745,600 B) and
  buffers (1.3 MB; 3.9 MB with the helmet).
- **GPU time.** The helmet's main pass costs 2.3–3.0× the other scenes' with
  about the same draw count as pbr-sweep. It samples four 2048² textures with
  one mip level, so minified texels miss the cache; that is the leading
  hypothesis, not yet measured.
- **CPU, per frame.** `sample` at 1 ms over 10 s of `praxis bench` across all
  four scenes; 5,624 main-thread samples:
  - 4,333 (77%) wait in `Device::poll`: the bench waits for each frame, and
    CPU frame time excludes the wait;
  - 575 (10%) are scene setup, mostly PNG decode of glTF images in
    `load_model` (load time, not frame time; cooked Blobs, ADR 0018, remove
    it);
  - about 700 are per-frame work. Of those, `CommandEncoder::finish`
    (with Metal's render encoder creation) is 268 (38%), `Queue::write_buffer`
    245 (35%; wgpu-core creates a staging buffer per call, three calls per
    frame, at least 115 samples in `StagingBuffer::new`), and `Queue::submit` 128
    (18%).

### Top three offenders

Ranked by their share of a Budget, one per budgeted metric:

1. **Material Channel arrays, 640 MiB of GPU memory** (8.4% of the 8 GB
   Budget, 97.3–97.7% of the scenes'). #101
2. **Helmet main pass, 603 µs of GPU time** (5.0% of the 12 ms Budget,
   2.3–3.0× the other scenes). #102
3. **Per-frame `write_buffer` uploads, 35% of per-frame CPU** (the largest
   cost the engine controls: encoder finish and submit are one pass's fixed
   cost inside wgpu and Metal). ADR 0017's `StagingBelt` is for streaming
   uploads only ([decision](https://github.com/gariasf/praxis/issues/17#issuecomment-6150843518)). #103

### Also seen

- The interactive app, while its surface reports `Occluded` (window not
  visible), still runs `State::update` on every redraw, three
  `write_buffer` calls and their staging buffers included, then skips
  render and submit: in a 5 s `sample`, 3,217 of 3,307 main-thread samples
  were in `update` and none in `render`. CPU stayed at about 6% and memory
  flat over 20 s.
