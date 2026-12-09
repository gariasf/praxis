# The sky is one atmosphere's tables, rebuilt each frame

The sky behind a scene, the sun's light at the ground, the sky light, the haze between a surface and the camera and what a Probe ray reads where it misses all come from one atmosphere, held in four small tables that the GPU rebuilds each frame, as Hillaire 2020 has them [ref:hillaire-2020-atmosphere-luts-every-frame]: option S1 of `docs/research/sky-and-aerial-perspective.md`. Aerial perspective is a lookup into the aerial perspective volume by each fragment of the lit pass (A1), and a Probe ray that misses reads the sky-view table in its direction (P1). On `world` at 2560×1440 the three together add 265.6 µs to the GPU frame on the M4 Pro and 153.7 µs on the RTX 2070 SUPER, and 567,264 bytes of GPU memory. Accepted 2026-12-09 ([decision](https://github.com/gariasf/praxis/issues/17#issuecomment-7543411069)), on the sky prototype's figures from one engine source, `b8b5a4b9`, on both adapters ([the RTX 2070 SUPER's](https://github.com/gariasf/praxis/issues/1319#issuecomment-7527189938), [the M4 Pro's](https://github.com/gariasf/praxis/issues/1319#issuecomment-7532548759); ADR 0013). This is the ADR M7 implements. Not yet built: the sky and the light it gives ([#1321](https://github.com/gariasf/praxis/issues/1321)), aerial perspective ([#1322](https://github.com/gariasf/praxis/issues/1322)), the Probes' misses ([#1323](https://github.com/gariasf/praxis/issues/1323)).

## Decision

Each clause is what the prototype built and timed; what it did not measure is left to the tickets that build it, named under Consequences.

- **The tables (S1).** A transmittance table (256×64), a multiple-scattering table (32×32), a **sky-view table** (192×108: the distant sky around the camera by elevation and by azimuth from the sun) and an **aerial perspective volume** (32×32×32 over the view frustum: the light scattered in between the camera and a point, and the share of the point's own light that arrives), each `Rgba16Float`, each written by a compute stage. The multiple-scattering table replaces the iteration over scattering orders, which is what lets every table be rebuilt in a frame [ref:hillaire-2020-multiple-scattering-lut].
- **Rebuilt each frame, with no history.** The tables follow the sun, the camera's altitude and the atmosphere's composition in the frame that changes them: Temporal class (a), reading no screen-space history (ADR 0008).
- **The background.** Where no surface was drawn, the lit pass draws the sky from the sky-view table per pixel, with the sun's disc over it.
- **The light it gives.** A fifth stage integrates the sky's illuminance on level ground and takes the sun's illuminance at the ground, its illuminance above the atmosphere times the atmosphere's transmittance toward it. The first replaces the scene's constant ambient term and the second the sun's constant illuminance and white colour. Hillaire's model works in luminance and illuminance [ref:hillaire-2020-photometric-units], so both stay in ADR 0023's units.
- **Aerial perspective (A1).** Each fragment of the lit pass reads the aerial perspective volume once, at its own distance from the camera, in both lit pipelines, so it is taken per fragment under 4x MSAA (ADR 0019) and Far proxies take it with every other surface (ADR 0026). The volume the prototype timed spans 32 km in slices that are finer near the camera, the first ending at 31 m and the View distance taking 8 of the 32. The survey's A1 set its range to the View distance; `world` draws its flat ground past that, and the lit pass hazes it.
- **A Probe's miss (P1).** A Probe ray that misses reads the sky-view table in its direction, with no capture of the sky in between.

## Considered options

GPU time on `world` at 2560×1440 in µs, the median of three interleaved rounds of each run's frame medians, M4 Pro (Metal) / RTX 2070 SUPER (Vulkan); each model drew the background with A1 and P1 on:

| | S1 | S2 | S3 |
|---|---:|---:|---:|
| GPU frame over the sky off | +265.6 / +153.7 | +157.8 / +138.1 | +404.7 / +237.0 |
| Tables each frame, the stages' sum | 185.1 / 90.1 | 25.6 / 18.2 | 572.3 / 214.9 |
| Rebuild on a change of the atmosphere | in the row above | 88,715 / 53,574 in one frame, or 113 slices, one a frame: median 744.5 / 408.1, p95 873.4 / 744.0, largest 1,316.3 / 1,944.1 | none |
| GPU frame over the sky off while rebuilding | | +950.1 / +496.2 | |
| GPU memory over the sky off, bytes | 567,264 | 50,953,696 | 1,350,968, and 60,192,000 on the CPU |

S1's stages on the M4 Pro / the RTX 2070 SUPER: transmittance 15.0 / 10.2, multiple scattering 58.5 / 31.9, sky view 24.7 / 10.4, aerial perspective volume 70.5 / 31.5, sky lighting 16.5 / 6.2. On the M4 Pro a stage's timestamps overlap its neighbours', so the frame's figure is the one to judge by.

Error against Cycles, which path-traced the same atmosphere as a volume: log2 of Praxis's mean exposed luminance over Cycles' in a region of `world`'s frame 1500, the camera turned to the sun's azimuth; positive is brighter.

| Sun | Model | Sky 20–26° up | Sky 3–8° up, toward the sun | Sky 3–8° up, 26–36° aside | Ground 2.4–8 km | Ground about 200 m | Near buildings |
|---|---|---:|---:|---:|---:|---:|---:|
| 59.76° | S1 | +0.19 | +0.13 | +0.13 | −0.02 | −0.11 | −0.01 |
| 59.76° | S2 | +0.21 | +0.22 | +0.20 | −0.01 | −0.12 | −0.02 |
| 59.76° | S3 | +0.52 | +0.33 | +0.30 | −0.04 | −0.13 | −0.02 |
| 0° | S1 | +0.07 | +0.43 | +0.04 | +0.08 | +0.10 | +0.45 |
| 0° | S2 | +0.09 | +0.59 | +0.15 | −0.05 | +0.07 | +0.40 |
| 0° | S3 | −0.03 | +0.30 | −0.28 | −0.07 | −0.15 | +0.07 |
| −3° | S1 | +0.04 | −0.07 | −0.07 | +0.08 | +0.06 | +0.46 |
| −3° | S2 | +0.02 | +0.04 | +0.05 | +0.04 | −0.02 | +0.38 |
| −3° | S3 | −0.77 | −0.79 | −1.05 | −0.48 | −0.78 | −0.52 |

- **S2, Bruneton's precomputed tables** at his implementation's sizes, a 256×128×32 scattering table and a 64×16 irradiance table [ref:bruneton-2017-34f14e7-texture-sizes], built here in half precision to four scattering orders. Rejected on both adapters' figures. While the atmosphere stays as it is, it saves 108 µs a frame on the M4 Pro and 16 µs on the RTX 2070 SUPER, for 90 times S1's memory and a rebuild whenever the atmosphere's composition changes: 88.7 ms and 53.6 ms in one frame, or 113 frames of slices, 1.9 s at 60 frames a second, in which the sky lags the change. The sun moves without a rebuild, since the tables are indexed by its zenith angle; the RTX 2070 SUPER's resolution comment has a change of sun rebuild them, which the prototype's code does not do. It is as close to the reference as S1: over the sky and ground regions within 0.22 EV at noon and 0.05 at −3°, against S1's 0.19 and 0.08.
- **S3, a fitted model:** the Prague model's ground-level dataset at its clearest visibility, 131.8 km, its sky-view table evaluated on the GPU. Rejected on both adapters' figures: it costs the most a frame on each, its own sky view 274.9 µs and 135.1 µs, and it still needs S1's transmittance, multiple-scattering and aerial perspective tables for A1. It holds 60 MB on the CPU from a 103 MB dataset that would not be committed [ref:prague-sky-model-2385c91-licence], and it answers clear skies only [ref:wilkie-2021-prague-sky-model]. Its planet and aerosols are its own, so its error mixes the model's with the difference in atmosphere: 0.48 to 1.05 EV dark at −3°.
- **A2, aerial perspective as a full-screen pass** over the resolved colour, with A1 kept for transparent surfaces. Not priced: it was to be priced only if A1's lookup cost the lit pass more than a pass would. A1 costs 66.2 µs on the M4 Pro and 24.9 µs on the RTX 2070 SUPER, each from the lookup run eight times a frame; the sky's draw and A1 together add 111.6 µs to the M4 Pro's lit pass. A full-screen pass, the tonemapping pass, costs 371.8 µs and 192.7 µs.
- **P2, a small sky capture each frame, and P3, the capture time-sliced.** Not built. P1 costs the Probe update 3.3 µs on the M4 Pro and 3.6 µs on the RTX 2070 SUPER, from the read run eight times.

## Consequences

- **ADRs 0020 and 0023 are amended.** ADR 0020's clause on a Probe ray's miss names P1 in place of "an atmosphere", and ADR 0023's first paragraph names where the background, the ambient term and the sun's illuminance come from once #1321 lands. Until each ticket lands, a miss reads the scene's ambient illuminance over π and the background and the ambient term are constants.
- **The cost is not yet accepted.** These figures are `world`'s at `b8b5a4b9`, which pinned wgpu 30. The PRs that build the sky put its cost on `town` and `world` to the owner, on `main`'s source, and re-record the Baselines it moves.
- **The transmittance and multiple-scattering tables read neither the sun nor the camera,** only the atmosphere: the first is indexed by altitude and zenith angle, and the second is valid for any point of view and light direction [ref:hillaire-2020-multiple-scattering-lut]. With the atmosphere fixed, the stages a frame still needs (sky view, aerial perspective volume, sky lighting) sum to 111.7 µs on the M4 Pro and 48.1 µs on the RTX 2070 SUPER. Whether the build skips the other two while nothing changes them was not timed as a frame and is #1321's to price.
- **Twilight is purple where a spectral sky is blue.** S1 and S2 hold the atmosphere in three bands. With the sun at −4° a second build of the prototype read the sky's illuminance on level ground at a red-to-blue ratio of 1.05, against 0.18 for Blender's Sky Texture and 0.31 for the Prague model; by day S1 was within 0.12 EV of Blender's sky over its two sky regions and the near ground. The reference in the table above shares the three bands, so it shows that S1 solves its atmosphere and not that the hue is right. The cause was not measured. It is placed as [#1353](https://github.com/gariasf/praxis/issues/1353), which waits for the first Reference scene whose sun stands under about 5° or for the charting of the time of day, since M7 keeps each scene's sun fixed. Hillaire names spectral rendering as future work [ref:hillaire-2020-limits].
- **Toward a sun on the horizon the sky reads 0.43 EV bright.** The tables light the air from a point at the centre of the sun's disc, which is still up when the planet hides half of Cycles' 0.545° disc. The prototype's reading is that a sun's visibility averaged over its disc would close it; that was not built.
- **The near buildings' +0.45 EV at a low sun is not the sky's.** S1 at −3° reads +0.45 EV there with P1 off, so it is the engine's indirect light on walls under a low sun. This and the horizon's excess show only under a low sun, and are noted on [#1273](https://github.com/gariasf/praxis/issues/1273), the ticket that gives `town` one.
- **The model's own limits.** Multiple scattering ignores visibility, so nothing casts a shadow into the air, and the hue drifts at very high scattering coefficients [ref:hillaire-2020-limits]. The sky-view table loses accuracy seen from space [ref:hillaire-2020-space-view-ray-march], which is outside ADR 0013's scale targets. Clouds, fog and shafts of light are `docs/research/volumetrics-without-screen-space-history.md`'s.
- **The top-of-atmosphere illuminance is not decided here.** The prototype took 128,000 lx; #1321 takes a published figure into `docs/references.toml`.
- **Capability floor.** The tables are `Rgba16Float` storage textures written from compute, one of them 3D. The prototype ran on the M4 Pro's Metal and the RTX 2070 SUPER's Vulkan; no other backend has run it (ADR 0021).
- **Adapted code carries its source.** The prototype's atmosphere and table coordinates are adapted from Bruneton's implementation (BSD-3-Clause [ref:bruneton-2017-reference-code-licence]) and Hillaire's reference code (MIT [ref:hillaire-2020-reference-code-licence]); what the build keeps of them cites both (ADR 0025).
- **Not decided:** night, a sun that moves through the day with exposure that adapts, and the sky in the Cycles export. Each is a line of the ladder's map or a criterion of #1321.
