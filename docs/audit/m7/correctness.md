# Audit lane 1, correctness against intent, on what M7 landed in `src/render`

The lane's report, in the form `docs/agents/audit.md` gives, run inside
`M7.5` by a decision on the ladder's map, before that milestone builds on
this code. It reads what landed under `src/render` between the lane's last
frozen commit, `bd9cc910887526e11fd7b89decfb9fd23abe160a`, and this audit's,
`57ec6c907cc184046bee4547db0bf205d4eb58c7`: 53 files, +6,211 and −612 lines.
Two readers, one per half of the module, Rust and WGSL together, each a
section below: the Probes and the contact pass (`P`), the sky and the
Renderer (`K`). One verifier, independent of them, reopened every Finding.
The report session wrote the Summary, the counts, the stories no section
judged and the scope left unread. The verifier's verdicts fill each Findings
table's `verifier` column; each section's clause rows and Counts stay as its
reader wrote them, before the verifier, and *The verifier's rulings* lists
the rows it moved. Finding ids carry the section's letter: `L1-P<n>`,
`L1-K<n>`. The readers and the verifier ran no code of the engine: their
figures come from their own ports of its formulas, and from the pixels of a
committed Golden. The report session then took the runs the verifier named,
given under *Runs taken after the verifier*.

## Summary

M7's Probes, contact pass, sky pass and Renderer keep their ADRs, with one exception: of 389 decision clauses read, 338 hold and one is newly broken, ADR 0028's aerial perspective volume, whose rays stop at the planet's ground, so that ground near the horizon takes too little haze, which `world`'s Golden at frame 1500 shows (L1-K01). Three more Findings are `correctness`, with nothing visible shown: the gradient that carries a Probe's light to a ray's hit moves far borders of light as if they lay 2 spacings away (L1-P01), the contact term's filter brightens occluded surfaces under two pixels wide (L1-P03), and no oracle holds the sky's scattering integral to a figure from outside the engine (L1-K06). The other six are `drift` in comments and oracle tolerances; the verifier confirmed six Findings, narrowed four and killed none, and captures taken after it show L1-K01 in the engine and put L1-P01 at 0.04 EV or less in each of the 14 regions measured against Cycles.

## Counts

After the verifier. The owner placed all ten Findings on 2026-12-25, each as a
fix in `M7.5`; each table's `placement` column names the ticket.

| Severity class | Findings |
|---|---|
| `image` | 1 (L1-K01) |
| `budget` | 0 |
| `correctness` | 3 (L1-P01, L1-P03, L1-K06) |
| `drift` | 6 (L1-P02, L1-P04, L1-K02, L1-K03, L1-K04, L1-K05) |
| `health` | 0 |

| Verifier verdict | Findings |
|---|---|
| `confirmed` | 6 (L1-P03, L1-K01, L1-K02, L1-K03, L1-K05, L1-K06) |
| `narrowed` | 4 (L1-P01: smaller figures and a corrected history; L1-P02: 2.60 spacings, not 2.59; L1-P04: six tests, not seven, and none past its constant; L1-K04: one oracle, not two) |
| `killed` | 0 |

| Clause rows | Probes and contact | Sky and Renderer | All |
|---|---:|---:|---:|
| `holds` | 243 | 95 | 338 |
| `broken` | 0 | 1 (L1-K01) | 1 |
| `broken, known` | 0 | 1 (a sheared Instance's LOD distance, in fog since `M5.5`'s audit) | 1 |
| falls in another module | 17 | 13 | 30 |
| not applicable | 10 | 3 | 13 |
| not judged: it needs a measurement | 4 | 2 | 6 |
| All | 274 | 115 | 389 |

By ADR: 0003 has 26 rows, 0008 8, 0013 12, 0015 8, 0016 9, 0019 38, 0020
231, 0023 14 and 0028 43. ADRs 0020 and 0028 are judged whole; of the other
seven, only the clauses this code can break. The last audit's Findings in
these files, L1-S01 to L1-S05, are fixed.

## Scope left unread

What M7 landed outside `src/render` was read only where a clause led there,
and carries no verdict: 144 files, +6,772 and −862 lines under `src`, `tests`
and `scripts`. They are the assets, the cook, the scenes, streaming and
`src/state.rs`; the tooling (bench, capture, preflight, stats, scripts and
tests); and `src/gpu`, `src/environment` and the window shell with its frame
monitor. The next lane 1 over them starts from
`bd9cc910887526e11fd7b89decfb9fd23abe160a`. No verdict is given on the ADRs
the two sections do not name, 0014 and 0027 among them, whose clauses
`src/render` also carries.

## Probes and contact

I read, at the frozen commit `57ec6c90` and over the scope diff `bd9cc910..57ec6c90` of `src/render`, the half of the module that traces, stores and reads the Probes and finds the contact term. Whole: `src/render/probe_update_pass.rs`, `probes.rs`, `probe_view_pass.rs`, `contact_pass.rs`, and the WGSL parts `probe_blend`, `probe_gradient`, `probe_light`, `probe_lookup`, `probe_schedule`, `probe_trace`, `probe_view`, `probes`, `contact`, `contact_term`, `ray_scene`, `hit_shading` and `ambient_light`, with `light_grid_fill`, `interior_volumes`, `interior_belonging` and `shadow_mask`, which they lean on. By their diff and what it serves: `acceleration_structures.rs`, `prepare.rs`, `ray_scene.rs`, `bounce_colour.rs`, `interior_volumes.rs`, `light_grid.rs`, `blas_refit.rs`, `light_count.wgsl`, `light_grid.wgsl`, and of `renderer.rs`' tests those of the misses, the gutters, the relocation, the closed room and the ground beside a box. Of `shader_function_tests.rs` I read the oracles of these functions. Outside my half I opened `main.wgsl`, `shading.wgsl`, `renderer.rs`' frame, `targets.rs`, `readback.rs`' `frame_times` and `src/state.rs`' upload, only as far as a clause needed. I judged ADR 0020 whole and the clauses of ADRs 0003, 0008 and 0016 that this code can break. I built and ran nothing: a verdict that rests on a test says so, and the figures I give come from the code's own formulas, rewritten in Python.

These rows of `docs/audit/deviations.md` sit in my files: `point_light_luminance` with `shade_hit`, `hit_point_light_attenuation`, `probe_ray_directions`, `CascadePlace::about`, `CASCADE_FADE_SPACINGS`, `relocated_offset`, `PROBE_HYSTERESIS_PER_UPDATE`, `probe_cage_about`, `probe_visibility`, `shade_hit`'s missing Fresnel term, `blend_irradiance`, `IRRADIANCE_FORMAT`, `probe_state_after`, `is_selected`, `belonging_share` with `blend_cascade`, `trace_probe_rays`, `probe_edge_weight` with `probe_edge_term`, and `shadowed`. The code matches each; the row of `probe_edge_term` leaves out the clamp that L1-P01 is about.

### Clause verdicts

A test in the last column asserts the clause; I ran none. A clause whose code changed since M6's audit and one whose code did not were both read again at the frozen commit.

| ADR | Clause (quoted, shortened) | Verdict | Where |
|---|---|---|---|
| 0020 | "Indirect diffuse light comes from ray-traced irradiance probes in camera-centred clipmap cascades" | holds: four Cascades about the camera, each a layer of the Probes' textures, lit by traced rays | `src/render/probes.rs:5`, `:12`, `:109-119`; `src/render/shaders/probe_trace.wgsl:142-202` |
| 0020 | "irradiance plus depth moments per probe" | holds: an 8 × 8 irradiance map and a 16 × 16 depth-moments map a Probe, each with a gutter | `src/render/probes.rs:58-59`, `:245-305`; `src/render/shaders/probe_blend.wgsl:59-107` |
| 0020 | "a Chebyshev visibility test against leaks" | holds: `probe_visibility` over the moments held toward the point | `src/render/shaders/probes.wgsl:312-317`; `src/render/shaders/probe_lookup.wgsl:126` |
| 0020 | "updated a subset per frame" | holds: 2,048 of a Cascade's 16,384 | `src/render/probe_update_pass.rs:36`, `:56` |
| 0020 | "shaded from position and normal in ADR 0019's lit pass" | holds: the lit pass calls `indirect_illuminance` with the fragment's position and normal | `src/render/shaders/main.wgsl:469`; `src/render/shaders/probe_light.wgsl:2` |
| 0020 | "Direct light is one hard shadow ray per pixel per light" | holds: one `shadowed` call for each light a surface faces | `src/render/shaders/shadow_mask.wgsl:101-153`, `:209-225`, `:279-323` |
| 0020 | "where a directional light's verdict differs from a neighbour's ... one from each other sample that shows the same surface" | holds: `shadow_edge_lights` compares the 4-neighbours, and `trace_shadow_edges` traces from the other samples of the nearest surface | `src/render/shaders/shadow_mask.wgsl:519-531`, `:614-664` |
| 0020 | "or where the surface's nearest sample turns from it and another of its samples faces it" | holds: `turned_lights_other_samples_face` lists the pixel, and its lights join the edge rays | `src/render/shaders/shadow_mask.wgsl:535-573`, `:630` |
| 0020 | "Direct light is Temporal class (a)" | holds: the shadow mask reads this frame's depth, normals and lights alone | `src/render/shaders/shadow_mask.wgsl:371-460` |
| 0020 | "indirect light is class (b)" | holds: the Probes are world-space state blended per update; the contact term reads this frame alone, so class (a) | `src/render/shaders/probe_blend.wgsl:59-107`; `src/render/shaders/contact.wgsl:103-123` |
| 0020 | "class (c) is used nowhere" | holds in my files: no pass binds an earlier frame's screen target; the sky's and the Renderer's passes fall in sky and Renderer | `src/render/contact_pass.rs:85-124`; `src/render/probe_update_pass.rs:186-560` |
| 0020 | "every light bounces within the probe cascades" | holds: directional, listed point lights, emissive and sky, unless a point light's `bounces` is off | `src/render/shaders/probe_trace.wgsl:96-140`; `src/render/shaders/light_grid_fill.wgsl:15-63` |
| 0020 | "moving geometry changes indirect light, because the probe rays read the same TLAS as the shadow rays" | holds: both go through `scene_intersection`, static then dynamic | `src/render/shaders/ray_scene.wgsl:21-77` |
| 0020 | "a probe ray's hit is shaded with the Bounce colour ... of the Material of the Primitive it hits" | holds: `hit_material` walks the Mesh's Primitive table to the triangle's | `src/render/shaders/probe_trace.wgsl:17-28` |
| 0020 | "or of the Material its Placement overrides the Mesh's with" | holds: an override that is a Material wins | `src/render/shaders/probe_trace.wgsl:17-28` |
| 0020 | "lit by the sun through one shadow ray" | holds: a ray for each directional light the hit faces, any hit ends it | `src/render/shaders/probe_trace.wgsl:96-140` |
| 0020 | "by the sky where the ray misses, which on a frame with a sky is ADR 0028's sky-view table in the ray's direction, the sky the camera sees there without the sun's disc" | holds: the miss reads the table through the part the sky pass uses; tested to 0.1% | `src/render/shaders/probe_trace.wgsl:164`; test `src/render/renderer.rs:4279` |
| 0020 | "and on a frame without one the scene's ambient illuminance over π from every direction" | holds | `src/render/shaders/probe_trace.wgsl:164` |
| 0020 | "by each point light a world-space Light grid lists at the hit, through a shadow ray of its own" | holds | `src/render/shaders/probe_trace.wgsl:80-89`, `:96-140` |
| 0020 | "and up to a cap that Frame stats count" | holds: `HIT_POINT_LIGHTS` 4, the rest added to `hit_lights_overflowed`; tested | `src/render/light_grid.rs:25`; test `src/render/renderer.rs:4847` |
| 0020 | "and by the Probes as the frame before left them, which carry the further bounces" | holds: the update runs after the lit pass, and its trace reads the maps before its blends write them | `src/render/renderer.rs:1107-1113`; `src/render/probe_update_pass.rs:751-825`; `src/render/shaders/probe_trace.wgsl:35-42` |
| 0020 | "a light can be kept out of the Probe update" | holds for point lights, whose `bounces` the grid's fill reads; tested. A directional light has no such flag, as M6's audit noted | `src/render/shaders/light_grid_fill.wgsl:15-63`; test `src/render/light_grid.rs:212` |
| 0020 | "past the Load radius no Chunk's point light is in the frame to bounce" | holds: prepare takes the lights of drawn Chunks alone | `src/render/prepare.rs:1179-1264` |
| 0020 | "but the sun, the sky, emissive surfaces and a spawned entity's point light within the Cascades still do" | holds: the grid is filled from the whole light buffer over all four Cascades | `src/render/light_grid.rs:91-96`; `src/render/shaders/light_grid_fill.wgsl:15-63` |
| 0020 | "No cache of a Probe's hits is kept to relight without a trace" | holds: every update traces; the ray buffer is overwritten each frame | `src/render/probe_update_pass.rs:751-825` |
| 0020 | "each Mesh rays trace gets a BLAS at load, compacted unless it is loaded to be refitted or rebuilt each frame" | falls in assets | `src/assets/pools.rs` |
| 0020 | "it holds exactly the static Instances of the loaded, drawn Chunks, the drawn Far proxies ... and the static spawned Renderables" | holds with the small-Instance cull below: every static Instance write with a BLAS takes an entry, one with no Mesh gives it back; tested | `src/render/acceleration_structures.rs:610-735`; test `:2652` |
| 0020 | "each in an entry of its own whatever its slot" | holds: `entry_by_slot` maps them; tested | `src/render/acceleration_structures.rs:851-890`; test `:2629` |
| 0020 | "leaves out only those written while it is full, which take the entries it frees" | holds: `left_out` is drained lowest slot first as entries free; tested | `src/render/acceleration_structures.rs:715-727`; test `:2741` |
| 0020 | "it leaves out, too, each static Instance but a Far proxy's that is small for its distance from the camera" | holds: `Verdict`; a Far proxy's slot is never judged; tested | `src/render/acceleration_structures.rs:359-385`, `:645-690`; test `:2773` |
| 0020 | "which casts no shadow and which no Probe ray hits" | holds: it has no entry, and nothing else puts it in a TLAS | `src/render/acceleration_structures.rs:678-690` |
| 0020 | "one whose placed bounding sphere's radius is under 0.01 of its distance from where the camera stood when every one was last judged, less 192 m of slack, three Anchor cells" | holds: kept within radius / 0.01 + 192 m of `judged_from`; the sphere of a sheared Instance can be underestimated (Notes) | `src/render/acceleration_structures.rs:208-222`, `:359-390` |
| 0020 | "Every one is judged again once the camera strays two Anchor cells from there" | holds: over 128 m | `src/render/acceleration_structures.rs:212`, `:894-921` |
| 0020 | "a share each frame over 8 frames" | holds: `verdicts.len()` over 8, rounded up; tested | `src/render/acceleration_structures.rs:216`, `:912-918`; test `:2865` |
| 0020 | "or all at once in a capture's frame, which waits for the build" | holds: `at_once` is the `wait` of `update` | `src/render/acceleration_structures.rs:563`, `:912-915` |
| 0020 | "its changes join the builds others start until the last share starts one" | holds: `judge_share` returns false until its last share, then whether any verdict changed; tested | `src/render/acceleration_structures.rs:951-1021`; test `:2898` |
| 0020 | "a camera faster than that, or one that jumps, can stand nearer an Instance left out than the rule allows until the judgement ends" | holds: a judgement interrupted by another restarts at slot 0 from the new place and keeps `changed` | `src/render/acceleration_structures.rs:908-920` |
| 0020 | "One hard shadow ray per pixel is traced toward each directional light against the static TLAS" | holds | `src/render/shaders/shadow_mask.wgsl:209-225`, `:263-270` |
| 0020 | "skipped where the light adds nothing (... the test reads the interpolated normal ...)" | holds: a light that normal turns from is hidden with no ray | `src/render/shaders/shadow_mask.wgsl:206-213`, `:263-270` |
| 0020 | "from an origin offset along the surface's normal" | holds: along the triangle's stored normal | `src/render/shaders/shadow_mask.wgsl:32`, `:119-128` |
| 0020 | "and composed in the TLAS's frame" | holds: `camera.tlas_anchor`'s frame | `src/render/shaders/shadow_mask.wgsl:101-128` |
| 0020 | "and one toward each point light that reaches the pixel, ending at the light" | holds: a light out of range is skipped, and the ray's length is the distance to it | `src/render/shaders/shadow_mask.wgsl:279-323` |
| 0020 | "A compute pass traces them from the depth target, at each pixel's nearest sample" | holds | `src/render/shaders/shadow_mask.wgsl:371-430` |
| 0020 | "and, where its other samples show another surface, at the farthest of those too" | holds: listed as a second surface and traced by a dispatch of its own | `src/render/shaders/shadow_mask.wgsl:396-431`, `:464-485` |
| 0020 | "each fragment then reading its own surface's" | falls in sky and Renderer: the lit pass's read | `src/render/shaders/main.wgsl` |
| 0020 | "at a pixel whose verdict for one of the first seven directional lights differs from a 4-neighbour's among the lights both traced ... toward that light again from each other sample that shows its nearest surface" | holds: `differing_lights` compares only lights both words traced | `src/render/shaders/shadow_mask.wgsl:508-531`, `:614-664` |
| 0020 | "or whose nearest sample turns from that light while another sample of its nearest surface faces it" | holds | `src/render/shaders/shadow_mask.wgsl:535-573` |
| 0020 | "the fragment shading it by the share of its samples that see it" | falls in sky and Renderer: the lit pass counts the bits; the mask holds a bit a sample | `src/render/shaders/shadow_mask.wgsl:614-664` |
| 0020 | "where the nearest sample turns from a point light while another sample of its nearest surface faces it, the surface's one bit for that light is the verdict of a ray from the first such sample" | holds | `src/render/shaders/shadow_mask.wgsl:294-320` |
| 0020 | "into a shadow mask the lit pass reads, which holds 59 lights per pixel" | holds | `src/render/shaders/shadow_mask.wgsl:228-335` |
| 0020 | "a light past them casts no shadow there, and Frame stats count it" | holds: added once a surface to `shadow_mask_lights_overflowed` | `src/render/shaders/shadow_mask.wgsl:259-262`, `:286-289`, `:330-332` |
| 0020 | "Moving Instances form the dynamic TLAS, rebuilt each frame in the static TLAS's frame" | holds: filled after the static update, in the bound TLAS's Anchor | `src/render/ray_scene.rs:103-147`; `src/render/acceleration_structures.rs:1248-1304` |
| 0020 | "from at most 10,000 of them, those in the lowest slots" | holds; tested | `src/render/acceleration_structures.rs:17`, `:1255-1259`; test `src/render/prepare.rs:1950` |
| 0020 | "a shadow ray the static TLAS lets through is traced against it" | holds: the dynamic query runs unless the first one ended an any-hit ray, the TLAS is empty, or the ray misses its box or footprint | `src/render/shaders/ray_scene.wgsl:48-77`; `src/render/shaders/shadow_mask.wgsl:161-168` |
| 0020 | "its build's recording and submit, and the build itself on the GPU, are timed in each frame that builds it" | holds | `src/render/ray_scene.rs:180-202`; `src/render/readback.rs:745-749` |
| 0020 | "The `crowd` Reference scene's figures ... have no BLAS and cast their shadows through rigid per-bone shadow proxies, Moving Instances in that TLAS, the default form" | falls in scenes | `src/scenes/mod.rs` |
| 0020 | "The crowd's refit Render switch instead gives each figure a BLAS, refitted to its bent shape each frame through wgpu-hal on Metal" | holds: `record_refits` encodes through wgpu-hal on Apple alone | `src/render/blas_refit.rs:106-159` |
| 0020 | "its Instance a Moving Instance" | falls in scenes | `src/scenes/mod.rs` |
| 0020 | "the dynamic TLAS's build waits for the refits on the GPU through a Metal shared event" | holds: signalled by the refits' submission and waited on in the next; with no event it waits on the CPU | `src/render/blas_refit.rs:106-155`, `:496-508` |
| 0020 | "the refits are timed on the GPU from the end of the bend pass to a marker after them" | holds | `src/render/readback.rs:804-806`; `src/render/blas_refit.rs:20-22` |
| 0020 | "Its rebuild form ... rebuilds each figure's BLAS through wgpu each frame instead" | holds | `src/render/blas_refit.rs:114-116` |
| 0020 | "and times neither those rebuilds nor the dynamic TLAS's build, which reads as zero" | holds: `build_spanned` gives the build zero, and the markers are not taken | `src/render/readback.rs:740-749`; `src/render/ray_scene.rs:180-184` |
| 0020 | "The Probes are built and light every Reference scene, the `probes` Render switch on by default" | holds | `src/render/renderer.rs:202-203` |
| 0020 | "with it off, that term, the sky light alone, still does" | holds: `ambient_light.wgsl` takes the place of `probe_light.wgsl` | `src/render/shaders/ambient_light.wgsl:2` |
| 0020 | "Four nested Cascades of 32 × 16 × 32 Probes, 1, 3, 8 and 24 m apart" | holds | `src/render/probes.rs:5`, `:12` |
| 0020 | "follow the camera, each in whole steps of its spacing" | holds: `CascadePlace::about` rounds to whole spacings; tested | `src/render/probes.rs:109-119`; test `:437` |
| 0020 | "a Cascade's Probes have their grid points at the middles of the cells of a grid of the Game world" | holds | `src/render/probes.rs:121-133` |
| 0020 | "and are stored at their cell modulo the counts, in a layer of their own" | holds: `scroll` by `rem_euclid`, so negative cells wrap rightly; `stored_probe` and `probe_stored_at` are inverses | `src/render/probes.rs:141-145`; `src/render/shaders/probes.wgsl:203-215` |
| 0020 | "so a step moves none of those it keeps" | holds; tested on `house` | test `src/render/probe_update_pass.rs:1115` |
| 0020 | "and the frame that steps it resets only those that enter" | holds: a Probe outside `filled_first..filled_end` reads as empty, its word and maps with it | `src/render/probes.rs:172-190`; `src/render/shaders/probe_schedule.wgsl:22-31` |
| 0020 | "each frame a compute pass traces 128 fixed directions from each of 2,048 Probes of one Cascade, 262,144 rays" | holds | `src/render/probe_update_pass.rs:27`, `:36`, `:52`, `:856-866`; `src/render/shaders/probe_trace.wgsl:142` |
| 0020 | "which read the sky where they miss" | holds | `src/render/shaders/probe_trace.wgsl:164` |
| 0020 | "from where DDGI 2021's optimizer moved each Probe" | holds: the origin adds `probe_moved_by` of its word | `src/render/shaders/probe_trace.wgsl:151-158`; `src/render/shaders/probes.wgsl:115-119` |
| 0020 | "over its first 5 updates since it entered its Cascade" | holds: the word counts to 5 and reads 0 outside the filled box, so a Probe updated twice within its fill window counts once (Notes) | `src/render/shaders/probes.wgsl:90`; `src/render/shaders/probe_schedule.wgsl:128-137` |
| 0020 | "a Probe whose rays met static back faces on over a quarter of those that gave a sample crosses the closest" | holds: `4 * back_faces > sampled`, a dynamic hit left out of the count | `src/render/shaders/probe_schedule.wgsl:95-113`; `src/render/shaders/probes.wgsl:145-155` |
| 0020 | "by as much of 1.99 to 1.01 times its distance as keeps it within half a spacing on each axis" | holds: 99 scales from the largest, the first that stays inside; tested | `src/render/shaders/probes.wgsl:146-153`; test `src/render/shader_function_tests.rs:3214` |
| 0020 | "but by no less than 0.15 spacings, half the front-face gate below" | holds | `src/render/shaders/probes.wgsl:148` |
| 0020 | "one whose closest static front face lies nearer than 0.3 spacings ... steps toward its farthest by 0.2 spacings, or that face's distance if nearer" | holds | `src/render/shaders/probes.wgsl:92-97`, `:157-163` |
| 0020 | "unless the two lie within 60° or the step would leave that half spacing" | holds: a cosine over 0.5 holds it, and a candidate at or past 0.5 is dropped | `src/render/shaders/probes.wgsl:97`, `:158-162` |
| 0020 | "it keeps the offset while it stays in the Cascade" | holds: the word is written back unchanged past 5 iterations | `src/render/shaders/probe_schedule.wgsl:131-137` |
| 0020 | "a hit on a Moving Instance moves none" | holds: the trace marks it in the distance's lowest bit, which the optimizer skips for back, closest and farthest faces | `src/render/shaders/probe_trace.wgsl:200`; `src/render/shaders/probe_schedule.wgsl:99-101`, `:121-124` |
| 0020 | "Frame stats count the Probes moved in the Cascade a frame updates" | holds | `src/render/shaders/probe_schedule.wgsl:41-84`; `src/render/readback.rs:537` |
| 0020 | "each Cascade filled in turn, finest first" | holds | `src/render/probe_update_pass.rs:830` |
| 0020 | "from then on the finest updated in 12 frames of 16, the next in 2 and each of the others in 1" | holds: counted over 16 updates of `cascade_in_turn` | `src/render/probe_update_pass.rs:840-846` |
| 0020 | "but in a Settled frame's hold, which updates the one it has updated least" | holds | `src/render/probe_update_pass.rs:578-584`, `:635-707` |
| 0020 | "two render passes blend them into those Probes' irradiance and depth moments" | holds | `src/render/probe_update_pass.rs:783-825` |
| 0020 | "the irradiance's with each texel's translational gradient, its change per spacing the Probe moves along the texel's direction" | holds as a decision: a second attachment holds it; its value is wrong past 2 spacings (L1-P01) | `src/render/shaders/probe_blend.wgsl:59-82`; `src/render/shaders/probe_gradient.wgsl:8` |
| 0020 | "which a dispatch of the compute pass sums over the borders between the rays' cells on the sphere that face the texel's direction" | holds: `probe_texel_edges` lists those whose middle faces it; tested | `src/render/probe_update_pass.rs:962`; test `:1455` |
| 0020 | "each moving at the rate the nearer of its two rays' hits sets" | holds within 2 spacings; the next clause caps it | `src/render/shaders/probes.wgsl:52-58` |
| 0020 | "no farther than the moments hold a distance" | holds: the clamp at 2 spacings; it is what L1-P01 files against the source | `src/render/shaders/probes.wgsl:56`, `:80` |
| 0020 | "and carrying nothing where either ray found no sample" | holds; tested | `src/render/shaders/probes.wgsl:53-55` |
| 0020 | "its term held at fp16's precision and within its range" | holds: `packed_half3` clamps to ±65,504; tested | `src/render/shaders/probe_gradient.wgsl:8-27`; test `src/render/shader_function_tests.rs:2260` |
| 0020 | "a border weighted by the cosine of its middle, where theirs lies in a surface's tangent plane" | holds | `src/render/probe_update_pass.rs:936-944` |
| 0020 | "keeping a tenth of what each held after its first update with a sample from every ray since it entered the Cascade" | holds: `replaced` is 0.9 in state `PROBE_FILLED` alone, else 1 | `src/render/probe_update_pass.rs:44`; `src/render/shaders/probe_blend.wgsl:18-37`; `src/render/shaders/probes.wgsl:171-180` |
| 0020 | "A ray's hit fetches its triangle through the Instance slot its TLAS entry names and the Mesh table" | holds | `src/render/shaders/probe_trace.wgsl:10-13`, `:168-181` |
| 0020 | "sends back its Material's emissive" | holds | `src/render/shaders/probe_trace.wgsl:99` |
| 0020 | "and what a Lambertian surface of its Material's diffuse colour facing the ray would ... under each directional light" | holds: the normal is turned to the ray, then albedo / π × E × cos | `src/render/shaders/probe_trace.wgsl:96-140`, `:197-198`; `src/render/shaders/hit_shading.wgsl:21` |
| 0020 | "whose shadow ray, leaving the hit point, rebuilt from the triangle at the hit's barycentrics ... meets nothing" | holds | `src/render/shaders/probe_trace.wgsl:174-198` |
| 0020 | "along the triangle's normal by 2^-16 of the largest coordinate of it, of the ray's origin and of the triangle's corners about the Instance's pivot, and of 1 m at least" | holds | `src/render/shaders/probe_trace.wgsl:6`, `:182-187`, `:97` |
| 0020 | "a hit whose Instance has no Mesh gives no sample" | holds: `NO_SAMPLE`, which every reader of the rays skips | `src/render/shaders/probe_trace.wgsl:170`; `src/render/shaders/probe_blend.wgsl:59-107` |
| 0020 | "a texel no sampled ray reaches keeps what it held" | holds: the fragment is discarded while `replaced` is under 1 | `src/render/shaders/probe_blend.wgsl:59-107` |
| 0020 | "or holds none until an update of its Probe, since it entered, has had a sample from every ray" | holds; tested | `src/render/shaders/probe_blend.wgsl:59-107`; test `src/render/renderer.rs:4490` |
| 0020 | "That diffuse colour and emissive are the Material's Bounce colour, 8 bytes of its entry in the Material table, written with the Material" | holds for what the GPU reads: two words of the Material's entry; the write falls in assets | `src/render/shaders/probe_trace.wgsl:191-196`; `src/render/bounce_colour.rs:4-27` |
| 0020 | "a Material's diffuse colour is its base colour less the share glTF's metal BRDF reflects only specularly ... its emissive its factor times its emissive Texture's coarsest mip" | falls in assets | `src/assets/material.rs` |
| 0020 | "mips which the CPU decodes at load and which are those Textures' means where their sides are powers of two" | falls in assets | `src/assets/material.rs` |
| 0020 | "a Far proxy's Material's takes in the texels of its baked atlas that no chart covers" | falls in assets | `src/assets/material.rs` |
| 0020 | "a Shadow proxy carries its figure's Material, so its colour" | falls in scenes | `src/scenes/mod.rs` |
| 0020 | "An emissive past 65,408 cd/m², the store's largest, counts as that" | holds: 511 × 2⁷; the encode clamps and the decode agrees | `src/render/bounce_colour.rs:29-42`; `src/render/shaders/hit_shading.wgsl:9-17` |
| 0020 | "A hit takes light too from the point lights the Light grid lists for the cell that holds it, each whose range reaches it and that it faces through a shadow ray that ends at the light" | holds; tested | `src/render/shaders/probe_trace.wgsl:96-140`; test `src/render/renderer.rs:4847` |
| 0020 | "in light order up to 4; the lights past them are counted" | holds | `src/render/shaders/probe_trace.wgsl:105-138`; `src/render/light_grid.rs:25` |
| 0020 | "The grid is 16 × 8 × 16 cells a Cascade, each two of its spacings wide, over all four Cascades" | holds | `src/render/light_grid.rs:8-15`, `:54`; `src/render/shaders/light_grid.wgsl:7` |
| 0020 | "filled each frame on the GPU from the light buffer, a block of 4 × 4 × 4 cells culled first and then each cell" | holds | `src/render/shaders/light_grid_fill.wgsl:15-63`; `src/render/light_grid.rs:91-96` |
| 0020 | "holds 31 lights a cell in light order, the lights past them counted" | holds | `src/render/light_grid.rs:18`; `src/render/shaders/light_grid_fill.wgsl:59-62` |
| 0020 | "a hit reads the cell of the finest Cascade that holds it" | holds | `src/render/shaders/probe_trace.wgsl:80-89` |
| 0020 | "and past the Cascades takes no point light" | holds: `NO_LIGHT_GRID_CELL` | `src/render/shaders/probe_trace.wgsl:80-89`; `src/render/shaders/light_grid.wgsl:9` |
| 0020 | "The grid covers the Cascades whole, 384 m along X and Z" | holds: 16 cells of 48 m, 384 m each way | `src/render/light_grid.rs:8-15` |
| 0020 | "With the switch on, the lit pass takes a fragment's indirect light from them in place of the ambient term" | holds | `src/render/shaders/probe_light.wgsl:2-5`; `src/render/shaders/main.wgsl:469` |
| 0020 | "at the point DDGI 2021's self-shadow bias moves it to" | holds | `src/render/shaders/probes.wgsl:258-262`; `src/render/shaders/probe_lookup.wgsl:4-11` |
| 0020 | "it weights the eight Probes around it by Snowdrop's weights, trilinear about their grid points" | holds: the trilinear factor takes no offset | `src/render/shaders/probes.wgsl:324-339` |
| 0020 | "a squared wrap of each Probe's height over the surface's plane ... from where the optimizer moved it" | holds | `src/render/shaders/probes.wgsl:324-339` |
| 0020 | "Chebyshev's bound on the depth moments the Probe holds toward the point, both from where the optimizer moved it" | holds; a point over 2 spacings from a moved Probe is bounded at 0 even in the open (L1-P02) | `src/render/shaders/probe_lookup.wgsl:120-133`; `src/render/shaders/probes.wgsl:312-339` |
| 0020 | "cubed as DDGI's code does" | holds | `src/render/shaders/probes.wgsl:312-317` |
| 0020 | "crushed below 0.2" | holds | `src/render/shaders/probes.wgsl:319`, `:324-339` |
| 0020 | "blends the irradiance each holds along the normal" | holds | `src/render/shaders/probe_light.wgsl:19-23`; `src/render/shaders/probe_lookup.wgsl:58-118` |
| 0020 | "both read as the frame before left them" | holds: the update is recorded after the lit pass | `src/render/renderer.rs:1107-1113` |
| 0020 | "bilinear, a tap past the edge of the Probe's map reading the duplicated gutter about it ... a texel wide and holding the texel the octahedron's fold mirrors there" | holds: the blend shades the gutter's fragments at the folded texel; tested to the bit | `src/render/shaders/probes.wgsl:222-255`; `src/render/shaders/probe_blend.wgsl:40-49`; test `src/render/renderer.rs:4382` |
| 0020 | "diffuse and rough specular reflection read it as they read the ambient" | holds: one `ambient_luminance` for both | `src/render/shaders/main.wgsl:469-476`; `src/render/shaders/shading.wgsl:265-267` |
| 0020 | "a fragment takes them from the finest Cascade that holds it" | holds | `src/render/shaders/probe_lookup.wgsl:29-56` |
| 0020 | "out to 14 spacings from the camera along X and Z for the last Cascade" | holds: reach 14, lag 0 | `src/render/probes.rs:42-54` |
| 0020 | "for the others out to 12 from a centre that stays still until the camera strays 2 spacings from it" | holds: the reach less the lag, along X and Z; tested | `src/render/probes.rs:42-54`, `:152-170`, `:211-221`; test `:483` |
| 0020 | "and then slides toward it at twice the camera's speed" | holds; tested | `src/render/probes.rs:46`, `:211-221`; test `:498` |
| 0020 | "so 10 to 14 from the camera" | holds: 12 less and plus the lag, which `follow` never lets past 2, and inside the outermost Probes at 15 | `src/render/probes.rs:211-221`; test `:460` |
| 0020 | "and 6 from the camera along Y" | holds: no lag along Y | `src/render/probes.rs:42-54` |
| 0020 | "whose light gives way to the next one's over the last 2 of them" | holds; tested | `src/render/probes.rs:29`; `src/render/shaders/probes.wgsl:271-300` |
| 0020 | "and where none of its eight Probes is usable" | holds: `usable_share` 0 leaves the point to the next Cascade; tested | `src/render/shaders/interior_volumes.wgsl:65-75`; test `src/render/interior_volumes.rs:385` |
| 0020 | "and past the last, which reaches 336 m along X and Z, to the ambient in the same way" | holds: 14 × 24 m; tested | `src/render/shaders/probes.wgsl:303-305`; test `src/render/renderer.rs:5052` |
| 0020 | "a Cascade holding none whose eight Probes are not all among those that have stood in it for its last 8 updates" | holds: the lookup box is cut to the filled one | `src/render/probes.rs:152-190`; `src/render/probe_update_pass.rs:56` |
| 0020 | "which update each Probe that is not disabled at least once" | holds: 8 × 2,048 is the Cascade, and the schedule goes on where it stopped | `src/render/shaders/probe_schedule.wgsl:41-84` |
| 0020 | "a ray's hit reads them in the same way, but out to 14 spacings from the camera itself along X and Z, not from a lagging centre" | holds | `src/render/shaders/probe_trace.wgsl:46-66` |
| 0020 | "so the lag of the lookup boxes adds nothing to what a Probe holds" | holds: the trace's `read_box_first`, `read_box_last` and `camera_in_cascade` use no lagging centre | `src/render/shaders/probe_trace.wgsl:46-66` |
| 0020 | "where the optimizer left a moved Probe still depends on the route" | holds: the offset is kept from the Probe's first 5 updates | `src/render/shaders/probe_schedule.wgsl:131-137` |
| 0020 | "with each Probe's light carried from where the optimizer moved the Probe to the hit, before the self-shadow bias moves it, along the hit's normal by that Probe's gradient" | holds: the steps take the bias back off and subtract the Probe's own offset | `src/render/shaders/probe_trace.wgsl:70-77`; `src/render/shaders/probes.wgsl:62-64` |
| 0020 | "never below none" | holds; tested | `src/render/shaders/probes.wgsl:68-70`; test `src/render/shader_function_tests.rs:2340` |
| 0020 | "and past the Cascades takes no light while no cage of the coarsest is filled, and the ambient once one is" | holds | `src/render/shaders/probe_trace.wgsl:35-42` |
| 0020 | Considered options, A, B, D, E and the caches ("Nor is a world-space hash cache"; "The Probes stay") | not applicable: rejected or unsurveyed options; none is built in my files | `src/render/probe_update_pass.rs:186-560` |
| 0020 | Considered options, surfels: "the order of a draw built by atomics" | not applicable: a reason for an option not taken | — |
| 0020 | Considered options, a hit's shading: "the full Material ... stays possible behind the hit's one shading function" | holds: `shade_hit` is the one caller of the Bounce colour | `src/render/shaders/probe_trace.wgsl:96` |
| 0020 | Considered options, soft shadows: "contact shadows stay sharp either way" | holds: one unjittered ray a light | `src/render/shaders/shadow_mask.wgsl:101-153` |
| 0020 | "Ray queries are a required capability, not a high-preset path" | falls in gpu | `src/gpu/mod.rs` |
| 0020 | "cascaded shadow maps are dropped" | holds: no pass draws one | `src/render/renderer.rs:1000-1115` |
| 0020 | "Indirect light converges to 90% of its value within 0.5 s of a step change" | holds at its tests for the texels' summed change; the mean is held to 80% or to 1% of its end (Notes); not run by me | test `src/render/probe_update_pass.rs:1284-1376` |
| 0020 | "and does not flicker at steady state" | holds at its test; not run by me | test `src/render/probe_update_pass.rs:1404` |
| 0020 | "the probe update takes at most 2 ms of GPU on the dense Reference scene" | not judged: a measured gate | — |
| 0020 | "If the update cannot meet both, this decision reopens" | not judged: a trigger | — |
| 0020 | "the 0.5 s is read on the `house` Reference scene, on the finest Cascade, for a step of the sun, a point light toggled and a door, a Moving Instance, opened" | holds: three tests, asserting on Cascade 0 | test `src/render/probe_update_pass.rs:1361-1376` |
| 0020 | "a static change counts from the frame its static TLAS build is bound, and the frames it waited stay Frame stats' own line" | holds for the line: `frames_until_traced`; no step tested is a static change | `src/render/ray_scene.rs:127`; `src/render/acceleration_structures.rs:583-585` |
| 0020 | "the coarser Cascades report their figure under no criterion" | holds: printed, not asserted | test `src/render/probe_update_pass.rs:1284-1359` |
| 0020 | "Steady state is a scene and a camera that do not change, with the Probes converged: over 64 consecutive frames no pixel's 8-bit value leaves one step of its median" | holds at its test | test `src/render/probe_update_pass.rs:1404-1440` |
| 0020 | "A Settled frame's Probes are converged, its hold lasting until every Cascade has had a fixed count of updates (... 64 ...)" | holds | `src/render/probe_update_pass.rs:50`, `:578-584` |
| 0020 | "for each frame whose image a capture reads back; the bench's Settled frames wait for their loads alone" | falls in capture | `src/capture/mod.rs:595` |
| 0020 | "a Fast travel resets the Probes and holds until they are filled" | holds: `reset` empties every Cascade and its lookup centre, `unfilled` answers until the last is filled | `src/render/probe_update_pass.rs:561-576` |
| 0020 | "reset as the Chunks' hold ends, filled once rays trace what it placed" | holds: `reset` takes the arrival's Frame number, and no update counts before the bound TLAS traces through it; a small Instance the judgement has not yet taken back is the limit the cull's clause states | `src/render/probe_update_pass.rs:561-569`, `:635-707`; `src/render/renderer.rs:821-827` |
| 0020 | "the fill timed apart from that hold" | falls in window shell | `src/state.rs:204-240` |
| 0020 | "The 2 ms is what the Probe update adds to `town`'s GPU frame, the Probes updating against the update frozen" | holds for the switch: `probe_update` off fills, then keeps what the Probes hold; tested | `src/render/renderer.rs:130`; test `:5141` |
| 0020 | "at a fixed count of rays a frame" | holds | `src/render/probe_update_pass.rs:52` |
| 0020 | "the lit pass's lookup is outside it, on a line of its own" | not judged: a bench line, tooling's | — |
| 0020 | "Hysteresis is fixed per Cascade" | holds: one constant | `src/render/probe_update_pass.rs:44` |
| 0020 | "thresholds that lower it on a change ... enter only if a fixed one cannot meet the 0.5 s and steady state together" | holds: none is built | `src/render/shaders/probe_blend.wgsl:18-37` |
| 0020 | "at a hysteresis of 0.1 an update in every Cascade, with the finest updated in three frames of four" | holds | `src/render/probe_update_pass.rs:44`, `:840-846` |
| 0020 | "with the 128 rays of every update in one fixed set of directions" | holds | `src/render/probe_update_pass.rs:856-866` |
| 0020 | "it returns early outside the filled Probes" | holds | `src/render/shaders/probe_lookup.wgsl:38-44` |
| 0020 | "No bake is needed for correct lighting, and no lighting term is cooked" | holds in my files: every Probe input is found at run time; the cook falls in cook | `src/render/probe_update_pass.rs:186-560` |
| 0020 | "What is drawn beyond the Load radius is lit by the same Probes as far as the Cascades reach, in outer Cascades whose rays meet the Far proxies in the static TLAS" | holds: Far proxies take entries and are never judged small | `src/render/acceleration_structures.rs:645-690` |
| 0020 | "The Cascades cover the Load radius at the least (built to 336 m along X and Z ...)" | holds for the reach | `src/render/probes.rs:12`, `:50-54` |
| 0020 | "the four ship and none past them" | holds | `src/render/probes.rs:12-14` |
| 0020 | "past the last a surface takes sky light alone, the scene's ambient illuminance with nothing hiding it" | holds: no belonging applied. The contact term still scales it, as it scales every indirect term | `src/render/shaders/probes.wgsl:303-305`; `src/render/shaders/main.wgsl:469-472` |
| 0020 | "authored Interior volumes, each a set of oriented boxes under one identity, give every Probe and every shaded point a belonging, one volume or none" | holds: the lowest identity where boxes overlap | `src/render/interior_volumes.rs:118`; `src/render/shaders/interior_volumes.wgsl:14-18`; `src/render/shaders/interior_belonging.wgsl:2` |
| 0020 | "and a point reads only the Probes of its own" | holds; tested | `src/render/shaders/interior_volumes.wgsl:58-63`; test `src/render/renderer.rs:5188` |
| 0020 | "an identity per volume closes with the same comparison" | holds: one integer comparison | `src/render/shaders/interior_volumes.wgsl:58-63` |
| 0020 | "Where a point's cage holds no Probe of its belonging, or only disabled ones, the next coarser Cascade gives the point that cage's share of its light" | holds; tested | `src/render/shaders/interior_volumes.wgsl:65-75`; `src/render/shaders/probes.wgsl:294-301`; test `src/render/interior_volumes.rs:385` |
| 0020 | "where no Cascade has a usable Probe, nothing does, the sky's share staying what the Cascades' edges leave it" | holds: `outside_share` falls by the shares alone | `src/render/shaders/probes.wgsl:286-305` |
| 0020 | "The belonging limits which Probes a point reads, not what a probe ray sees" | holds: `trace_probe_rays` reads no belonging for its rays, only for a hit's own lookup | `src/render/shaders/probe_trace.wgsl:142-202` |
| 0020 | "an Opening is a rectangle authored on a face of the volumes' boxes" | holds: each side is probed 1 cm off for its belonging; tested | `src/render/interior_volumes.rs:25`, `:68-116`; test `src/render/prepare.rs:2643` |
| 0020 | "within its reach, 0 while shut" | holds: `reached_squared` | `src/render/interior_volumes.rs:45-50` |
| 0020 | "the Probes of its two belongings weigh as Ghost of Tsushima's mask weighs interior and exterior ones ... by a value from the point's distance to it" | holds | `src/render/shaders/interior_volumes.wgsl:41-63` |
| 0020 | "a cage with usable Probes of one of the two alone giving that one's share of the point's light and the next Cascade the rest" | holds; tested | `src/render/shaders/interior_volumes.wgsl:65-75`; test `src/render/shader_function_tests.rs:3473` |
| 0020 | "the seam of a shut door's yard side, and of two Openings of different belongings within a reach of each other, stays" | holds: a point blends at one Opening, the nearest | `src/render/shaders/interior_volumes.wgsl:41-55` |
| 0020 | "No rule sets a wall's thickness: a thin wall under no volume leaks, a limit the `house` Reference scene shows" | falls in scenes; no code of mine enforces a thickness | `src/scenes/house.rs` |
| 0020 | "Visibility traced at shading time ... is not built" | holds: neither lookup part names the Ray scene | `src/render/shaders/probe_lookup.wgsl:29-133`; `src/render/shaders/probe_light.wgsl:2-23` |
| 0020 | "A per-pixel gather by ray query is held, not rejected" | holds: none is built | `src/render/shaders/main.wgsl:469` |
| 0020 | "A separate probe set per interior waits" | holds: none is built | `src/render/probes.rs:235-305` |
| 0020 | "The TLAS holds the near field plus merged far proxies ..., so a 100k-Instance rebuild ... stays out of the frame" | holds: the build is recorded on a worker | `src/render/acceleration_structures.rs:779-845` |
| 0020 | "A static build keeps the static TLAS's Anchor until the camera's is more than a Chunk's edge from it along an axis" | holds; tested | `src/render/acceleration_structures.rs:200`, `:789-797`; test `:2038` |
| 0020 | "where a build runs though no static Instance changed and re-anchors it at the camera's" | holds | `src/render/acceleration_structures.rs:793-805` |
| 0020 | "so the camera adds less than 4.9 mm to a shadow ray's offset once that build is bound" | holds: 5 cells × 64 m × 2^-16 is 4.88 mm | `src/render/acceleration_structures.rs:200`; `src/render/shaders/shadow_mask.wgsl:32` |
| 0020 | "the frames drawn in between do not move the frame rays trace in" | holds: `anchor` is the bound TLAS's | `src/render/acceleration_structures.rs:1049-1051` |
| 0020 | "the dynamic TLAS, rebuilt each frame in the bound static TLAS's frame, follows in the frame a new one is bound" | holds | `src/render/ray_scene.rs:120-138` |
| 0020 | "two static TLASes, each with its own bind group" | holds | `src/render/ray_scene.rs:240-242`; `src/render/acceleration_structures.rs:1026-1033` |
| 0020 | "a worker thread takes the static Instance changes the spare lacks, records and finishes its build, which the main thread submits" | holds | `src/render/acceleration_structures.rs:741-770`, `:806-845` |
| 0020 | "the spare is bound from the frame after that submit" | holds: the swap runs before `collect`; tested | `src/render/acceleration_structures.rs:576-594`; test `:2388` |
| 0020 | "a build lands a frame or more after its change, and a capture waits for the worker so its images never depend on the worker's timing" | holds: `wait` loops until nothing is left to start | `src/render/acceleration_structures.rs:587-593` |
| 0020 | "That submit, and each frame's that binds a static TLAS, walks one dependency per distinct BLAS" | not judged: wgpu-core's code, which I did not open | — |
| 0020 | "a static TLAS in an anchor-relative frame (ADR 0014), rebuilt only when its static Instances change ... or the anchor moves" | holds, with the judgement's end as one more such change | `src/render/acceleration_structures.rs:779-812` |
| 0020 | "a Far proxy's entry change alone ... joins the next build and starts one only once it is 120 frames old" | holds; tested | `src/render/acceleration_structures.rs:204`, `:786-788`; test `:2452` |
| 0020 | "a dynamic TLAS of Moving Instances rebuilt each frame and capped at 10k Instances" | holds | `src/render/acceleration_structures.rs:17`, `:1339-1365` |
| 0020 | "Shadow and probe rays query both" | holds | `src/render/shaders/ray_scene.wgsl:48-77` |
| 0020 | "A probe ray's hit reads its triangle and its Instance's Material override through the Instance slot its TLAS entry names" | holds | `src/render/shaders/probe_trace.wgsl:168-191` |
| 0020 | "and its Bounce colour from that Material or its Primitive's" | holds | `src/render/shaders/probe_trace.wgsl:17-28` |
| 0020 | "a freed slot waits, with no Mesh, until the static TLAS that rays trace no longer names it (ADR 0003)" | holds; tested | `src/render/prepare.rs:358-370`; test `:2096` |
| 0020 | "and a hit reads the Instance its entry was built from or none" | holds | `src/render/acceleration_structures.rs:1054-1071`; `src/render/shaders/probe_trace.wgsl:170` |
| 0020 | "Every BLAS is built from its Mesh's LOD 0, a refitted Mesh's included" | falls in assets | `src/assets/pools.rs` |
| 0020 | "so a LOD switch changes no BLAS and starts no static TLAS build" | holds: a LOD writes no Instance, and only Instance writes and judgements reach the entries | `src/render/acceleration_structures.rs:610-735` |
| 0020 | "the index Arena ... holds LOD 0's indices alone, and after them each traced Mesh's Primitive table, where a hit finds its Primitive's Material" | holds for the read: `hit_material` steps the table after the Mesh's indices; the layout falls in assets | `src/render/shaders/probe_trace.wgsl:17-28` |
| 0020 | "Rough specular reads the irradiance probes" | holds | `src/render/shaders/main.wgsl:469-476` |
| 0020 | "Glossy specular's form is undecided"; "Mirror reflections (one ray, class a) return with water" | not applicable: neither is built | — |
| 0020 | "Probes are smooth, so contact darkening is missing beyond what a Material's occlusion Channel authors" | not applicable: history, as the next clause's term is built; the occlusion Channel and the term both scale indirect light | `src/render/shaders/main.wgsl:469-476`; `src/render/shaders/shading.wgsl:265-267` |
| 0020 | "a class (a) contact term is added when a Golden shows floating objects" | holds: its noise is a function of the pixel alone, and no pass of it reads an earlier frame | `src/render/shaders/contact.wgsl:103-123`; `src/render/contact_pass.rs:85-124` |
| 0020 | "XeGTAO's spatial form at one pixel in each 2×2" | holds: the horizons run over the lattice of stride 2, and the port matches the source at the cited commit; the filter is the engine's own, as the file says | `src/render/contact_pass.rs:34`; `src/render/shaders/contact.wgsl:1-6`, `:231-306` |
| 0020 | "scales indirect light" | holds: only `indirect` is multiplied, before haze; direct light and emissive are not | `src/render/shaders/main.wgsl:469-476` |
| 0020 | "within the finest Cascade's spacing" | holds: 1 m / 1.457 times 1.457; tested | `src/render/contact_pass.rs:26-30`; test `:165` |
| 0020 | "The trigger is first read at the `house` Reference scene's first probe-lit captures" | not applicable: a trigger that fired | — |
| 0020 | "The Probes do not promise detail under the finest Cascade's spacing beyond what the contact term gives, a lookup with no leak, or a Probe's entry into a Cascade without lag" | not applicable: limits, which no code of mine claims to beat | — |
| 0020 | "A defect of these kinds is judged by two measures ... and is not filed as a bug of the build" | not applicable to my Findings: L1-P01 is an error of the gradient, L1-P03 of the filter's fallback | — |
| 0020 | "Sun penumbrae reopen when area lights arrive or a Golden shows hard sun edges at distance" | not applicable: a trigger | — |
| 0020 | "the lit pass holds no ray query and takes shadows and indirect light from textures" | holds in my parts of it | `src/render/shaders/probe_light.wgsl:2-23`; `src/render/shaders/main.wgsl:469-472` |
| 0020 | "fog can read a Probe's average, and Interior volumes mask media" | not applicable: a seam; nothing is built for it | — |
| 0020 | "tracing the Ray scene is one shared WGSL part, `first_intersection`, through which the shadow mask pass and the Probe update trace" | holds | `src/render/shaders/ray_scene.wgsl:21-24` |
| 0020 | "a probe ray now asks `scene_intersection`, the part `first_intersection` wraps, which also says whether the dynamic TLAS holds the hit" | holds | `src/render/shaders/ray_scene.wgsl:21-77`; `src/render/shaders/probe_trace.wgsl:160` |
| 0020 | "a probe ray asks it for the nearest hit, a shadow-mask ray for the nearest and then any" | holds | `src/render/shaders/probe_trace.wgsl:160`; `src/render/shaders/shadow_mask.wgsl:136-153` |
| 0020 | "a hit's shadow ray asks it for any hit alone" | holds | `src/render/shaders/probe_trace.wgsl:96-140` |
| 0020 | "A probe ray sees what a shadow ray sees, every triangle opaque" | holds: `RAY_FLAG_FORCE_OPAQUE` in the one query | `src/render/shaders/ray_scene.wgsl:48-77` |
| 0003 | "Transform-propagation results live in one GPU buffer, the Instance buffer, in a slot per Renderable, and are updated incrementally" | holds for what prepare writes | `src/render/prepare.rs:115-139`, `:885-1010` |
| 0003 | "each Renderable keeps a slot in the Instance buffer until it stops being a Renderable or draws another Mesh" | holds; tested | `src/render/prepare.rs:375-418`; test `:1421` |
| 0003 | "a freed slot is taken again before a fresh one" | holds | `src/render/prepare.rs:387-399` |
| 0003 | "past which a Renderable is refused, warned about once, counted in Frame stats and retried every frame" | holds; tested | `src/render/prepare.rs:399-408`, `:960-964`; test `:1464` |
| 0003 | "the number is sized at device creation from the scene and pass buffers' GPU memory Budget ... 488,448 slots" | falls in sky and Renderer | `src/render/renderer.rs` |
| 0003 | "prepare writes only the slots of new Renderables and of those whose World transform, Mesh or Material changed ... so camera motion writes no Instance" | holds: the judgement of small Instances, which camera motion starts, writes TLAS entries and no Instance; tested | `src/render/prepare.rs:986-1010`; test `:1832` |
| 0003 | "A freed slot is written an Instance with no Mesh, which the GPU does not draw" | holds | `src/render/prepare.rs:547-556` |
| 0003 | "and is taken again once the static TLAS that rays trace holds every static change up to the frame that freed it" | holds; tested | `src/render/prepare.rs:358-370`; `src/render/acceleration_structures.rs:1054-1071`; test `src/render/prepare.rs:2096` |
| 0003 | "the next frame when none is pending or a capture waits for the build, a build later otherwise" | holds | `src/render/acceleration_structures.rs:1054-1071` |
| 0003 | "up to 120 frames and a build after a Far proxy's release" | holds | `src/render/acceleration_structures.rs:204`, `:786-788` |
| 0003 | "up to 8 frames and a build after a judgement of every static Instance has left its Instance out" | holds: `traced_through_by` answers from the oldest lacking batch, the judgement's shares included, and its last share starts the build | `src/render/acceleration_structures.rs:951-1021`, `:1068-1071` |
| 0003 | "what a ray's hit reads through the slot its TLAS entry names ... is the Instance the entry was built from or one with no Mesh, never another's" | holds: an Instance taken back by a judgement names its own slot, which its Renderable still holds, as a freed slot forgets its verdict | `src/render/acceleration_structures.rs:939-945`, `:975-1005` |
| 0003 | "A Renderable drawn with another Mesh than its slot last drew gives the slot back, to wait as any freed slot does, and takes another" | holds | `src/render/prepare.rs:376-387` |
| 0003 | "Prepare numbers its Frame data, the static TLAS stamps the static changes it takes with that number" | holds | `src/render/prepare.rs:886`; `src/render/acceleration_structures.rs:561-575` |
| 0003 | "the Renderer answers the newest Frame data whose changes the TLAS traced in the next frame holds" | holds | `src/render/acceleration_structures.rs:1054-1060`; `src/render/renderer.rs:1180` |
| 0003 | "the buffer stores an integer anchor plus an f32 offset per Renderable" | holds | `src/render/prepare.rs:167-184`; `src/render/acceleration_structures.rs:339-344` |
| 0003 | "prepare also rewrites every Moving Instance each frame, changed or not" | holds, unchanged since M6's audit | `src/render/prepare.rs:986-1010` |
| 0003 | "On the frame after the Mesh or Material pool frees an entry, prepare writes again every Renderable's Instance and the Placements of each drawn Chunk one of whose Placements names an entry no longer in its pool" | holds; tested | `src/render/prepare.rs:878-919`; test `:2224` |
| 0003 | "each loaded Chunk owns a contiguous range of slots, one per Placement, taken on the first frame prepare sees the Chunk, before new Renderables take theirs, and kept until it unloads" | holds | `src/render/prepare.rs:423-440`, `:888-919` |
| 0003 | "its Placements' Instances are written there in the order the Chunk holds them ... and its point lights join the frame's lights" | holds | `src/render/prepare.rs:1134-1176`, `:1179-1264` |
| 0003 | "A Placement whose Handles find nothing ... is written an Instance with no Mesh and, unlike a Renderable, not retried" | holds, unchanged since M6's audit | `src/render/prepare.rs:1134-1176` |
| 0003 | "A Chunk the buffer has no room for is refused, warned about once and its Placements counted as refused every frame" | holds; tested | `src/render/prepare.rs:450-487`, `:899-903`; test `:1506` |
| 0003 | "A range is the first free range long enough, else fresh slots past the highest taken" | holds | `src/render/prepare.rs:450-487` |
| 0003 | "an unloaded Chunk's range is written Instances with no Mesh, but a held Chunk's, which holds them already ... and joins the free ranges as a freed slot is taken again ... merged with those it touches" | holds; tested | `src/render/prepare.rs:492-534`; test `:1635` |
| 0003 | "A held Chunk keeps its range, written Instances with no Mesh until it is drawn again" | holds | `src/render/prepare.rs:423-440`, `:911-915` |
| 0003 | "a new Renderable takes the last slot of the highest free range ... refused only once every slot is taken or waits to be taken again" | holds; tested | `src/render/prepare.rs:388-399`; test `:1558` |
| 0008 | "TAA, upscaling stacks and frame generation are not mandatory, and native resolution is the default" | holds: the contact term is found at one pixel in four and filtered to every pixel in the same frame, so the image stays native | `src/render/shaders/contact.wgsl:351-413`; `src/render/targets.rs:281-293` |
| 0008 | "Nothing the image depends on reads screen-space history (Temporal class (c)): lighting terms are class (a) or (b)" | holds in my files | `src/render/contact_pass.rs:85-124`; `src/render/probe_update_pass.rs:186-560` |
| 0008 | "Lighting is ray-traced probe GI with hard ray-traced shadows" | holds | `src/render/shaders/shadow_mask.wgsl:101-153`; `src/render/shaders/probe_trace.wgsl:142-202` |
| 0008 | "the main pass is clustered forward with 4x MSAA" | falls in sky and Renderer | `src/render/main_pass.rs` |
| 0008 | "no stochastic per-pixel term in direct light or in coverage" | holds in my files: `pixel_noise` is read by `horizon_contact` alone; coverage falls in sky and Renderer | `src/render/shaders/contact.wgsl:103-123`, `:231-306` |
| 0008 | "a fixed grain is admitted in indirect terms" | holds: the contact term's noise is fixed to the pixel, and a Probe's rays are the same each update | `src/render/shaders/contact.wgsl:103-123`; `src/render/probe_update_pass.rs:856-866` |
| 0008 | "under a number read on the in-motion measure ... once it exists" | not applicable: the measure does not exist yet | — |
| 0008 | "Such noise reads no screen-space history" | holds | `src/render/shaders/contact.wgsl:103-123` |
| 0016 | "The main thread runs ... prepare and command recording, then submits and presents" | holds for my modules: `record`, `begin_frame` and `submit_build` run in the Renderer's frame | `src/render/ray_scene.rs:103-202`; `src/render/probe_update_pass.rs:718-749` |
| 0016 | "a worker thread records the static TLAS's build, which the main thread submits (ADR 0020)" | holds | `src/render/acceleration_structures.rs:741-770`, `:806-845` |
| 0016 | "prepare fills the Renderables' Instances on the pool once there are enough to split among its threads" | holds | `src/render/prepare.rs:186-280` |
| 0016 | "Frame data (ADR 0004) is an owned, `Send` value with no borrow into the ECS World" | holds: asserted at compile time | `src/render/prepare.rs:68-72` |
| 0016 | "Only the main thread submits, presents or polls the wgpu `Queue` and `Device`" | holds: the worker holds a `Device` to record with and no `Queue`; `collect` submits | `src/render/acceleration_structures.rs:741-770`, `:806-845`; `src/render/blas_refit.rs:106-155` |
| 0016 | "Workers record `CommandEncoder`s and return `CommandBuffer`s; they push no error scopes" | holds | `src/render/acceleration_structures.rs:820-838` |
| 0016 | "Per-frame data the GPU reads is written into the per-frame staging ring" | holds: `frame_uploads` hands the Probe update's writes to it, and `footprint_uploads` the footprint's | `src/render/probe_update_pass.rs:635-707`; `src/render/acceleration_structures.rs:1307-1322` |
| 0016 | "the GPU stats come back through a ring of mapped readback buffers on the same rule" | holds for the Probe counts, which it copies | `src/render/readback.rs:534-537` |
| 0016 | every other clause (winit, the schedules, the compute and IO pools, the frame monitor, Lua) | falls in window shell and streaming | `src/lib.rs`; `src/streaming/io.rs` |

### Spec stories

The other stories of M7's spec name nothing my files implement: they are the look's, the scenes', the sky's, the exit's or the tooling's.

| Story | Verdict | Where |
|---|---|---|
| M7 story 4, Cycles kept as the correctness check | falls in tooling; L1-P01 names two captures it can judge | `scripts/cycles-reference/` |
| M7 story 9, the light colours stated once and used by the Probes' miss | holds for the miss: it reads the sky-view table the sky pass draws from, or the light uniform's ambient illuminance, and holds no colour of its own | `src/render/shaders/probe_trace.wgsl:164` |
| M7 story 12, one Instance a building in `town` | holds for what a ray needs of it: a hit finds its Primitive's Material, so one Instance keeps its plaster and its glass apart; the scene falls in scenes | `src/render/shaders/probe_trace.wgsl:17-28` |
| M7 story 22, a Probe ray that misses reads the same sky the camera sees | holds: one WGSL function for both, tested to 0.1% of the table | `src/render/shaders/probe_trace.wgsl:164`; test `src/render/renderer.rs:4279` |
| M7 story 23, the sky's shading functions under oracle tests | falls in sky and Renderer | `src/render/shader_function_tests.rs` |
| M7 story 25, objects sit in contact shadow | holds: every fragment's indirect light takes the term; a surface under two pixels wide can miss it (L1-P03) | `src/render/shaders/contact.wgsl:231-413`; `src/render/shaders/main.wgsl:469-472` |
| M7 story 26, each new pass's timing cost accepted | holds for what the code owes it: the contact pass is timed under its own name and has a Render switch to price it against | `src/render/contact_pass.rs:22`; `src/render/renderer.rs:93-96` |
| M7 story 29, the Probe counts in Bench records | holds for the counts' source, read back into Frame stats; the record falls in tooling | `src/render/readback.rs:534-537` |
| M7 story 31, the oracles' tolerances sit at their floors | holds for the tests M6's audit named, which now state theirs; seven tests that landed since in my half state none (L1-P04) | `src/render/shader_function_tests.rs:686-2375` |
| M7 story 35, the ball's hard arcs fixed | holds: the gutters make a tap across the octahedron's fold continuous, under an oracle | `src/render/shaders/probes.wgsl:242-255`; test `src/render/shader_function_tests.rs:2615` |

### Oracles

u is 2⁻²⁴ for round to nearest and 2⁻²³ where Metal may round toward zero (`msl-4.1-rounding`); a division is held to 2.5 ULP (`wgsl-2026-float-accuracy`, `vulkan-spirv-precision`, `msl-4.1-fast-math`), `inverseSqrt` to 2 ULP (`vulkan-glsl-std-450-precision`); sums and products follow `higham-3.1`. Each floor is a first-order worst case over the test's own inputs. Tests are in `src/render/shader_function_tests.rs`. "Repeats" means that the expected value is the shader's own formula in f64, which catches a slip in the WGSL and not one in the formula; "independent" means that it comes from elsewhere.

| Function | Test | Constant | WGSL floor | Stated error | Stated floor | Verdict |
|---|---|---|---|---|---|---|
| `multi_bounce` | `:686` | 4e-6 | 2.3e-6; 4.6e-6 toward zero (Block P1) | within 1e-6 on the M4 Pro | no: "about 8 roundings of terms at most 4.8", no figure (L1-P04) | tight (1.7×); passed by the floor toward zero. Repeats the paper's printed fit |
| `contact_tap_weight` | `:724` | 1e-6 | 4.3e-7; 7.9e-7 toward zero (Block P2) | none | no (L1-P04) | tight (2.3×). Repeats |
| `probe_cage` | `:1950` | exact | 0 | none | yes | exact |
| `blend_cascade`, `blend_outside` | `:1989` | exact | 0: dyadic values | none | yes | exact |
| `probe_map_direction` with `octahedral_encode` | `:2038` | 4e-6 | 4.8e-7 and 5.4e-7 | none | yes | explained (about 8×), the axes' means taking four texels. Independent for the axes |
| `probe_texel_facing` | `:2121` | exact | 0 in effect: half a texel of room | none | yes | exact |
| `probe_edge_term` with `probe_edge_weight` | `:2176`, the disc | 5% | about 1e-6 of it; the rest is 128 rays' sampling, 2.4% in my model of it | none | no (L1-P04) | explained (2.1× the sampling error). Independent: the analytic change of a disc's irradiance, but at one distance, 1 spacing, inside the clamp |
| `probe_edge_term`, no sample and far | `:2176` | exact | 0 for the zeros; 0.2 / 2 is exact | none | no (L1-P04) | exact; the far case pins the clamp at 2 spacings that L1-P01 files. Repeats |
| `packed_half3`, `unpacked_half3` | `:2260` | exact on halves; 1e-3 at 1/3 | half an fp16 step at 1/3, 1.2e-4; a whole one, 2.4e-4, if the pack truncates | none | no (L1-P04) | loose (8×; 4× truncated) |
| `probe_map_direction` against its Rust twin | `:2277` | 1e-6 | 6e-7: 3.9e-7 on the GPU and 2.1e-7 on the CPU; 9.8e-7 with the GPU toward zero (Block P3) | none | no (L1-P04) | tight (1.7×). Repeats, by intent |
| `probe_carry_steps` | `:2302` | 1e-6 | 1.4e-7; 2.8e-7 toward zero, and f32's own on the expected value | none | no (L1-P04) | loose (about 4× over the two sides' sum). Repeats |
| `probe_light_carried` | `:2340` | exact | 0: dyadic values | none | no (L1-P04) | exact |
| `hit_point_light_attenuation` | `:2380` | 5.3e-6 relative | 5.25e-6 | none | yes | tight (1.01×); L1-S03 of M6's audit is fixed |
| `lambertian_radiance` | `:2438` | 1e-6 relative | 4.5e-7; 5.7e-7 toward zero | none | yes | tight (2.2×) |
| `probe_map_coordinates` | `:2523` | 2e-3 texel | 1.2e-3; 1.7e-3 toward zero | none | yes | tight (1.7×); L1-S04 of M6's audit is fixed |
| `probe_map_folded` | `:2575` | exact | 0: integers | none | yes | exact |
| `probe_map_coordinates` across the fold | `:2615` | 1e-3 | 1e-5, beside the field's own change of 6e-4 | none | yes | explained (1.6×). Independent: continuity |
| `hit_normal` | `:2688` | 1e-6; length within 1e-6 | 2.1e-7; 5.4e-7 | none | yes | loose (4.8×) on the direction; tight on the length |
| `lookup_normal` | `:2768` | exact | 0 | none | yes | exact |
| `probe_visibility` | `:2800` | 1e-6 | 1.5e-7 | none | yes | loose (6.7×); the cube is `probe_weight`'s, under the next row. Repeats |
| `probe_weight`, `probe_blend` | `:2971` | 1e-6 | 2.7e-6 for a weight and 7.2e-7 for their sum, by a linear worst case | none | yes, and that the worst case passes the constant | explained: errors that do not all align stay under it |
| `probe_blend`, a uniform field | `:3045` | 4e-6 relative | 1.2e-6; 2.1e-6 toward zero | none | yes | tight (3.3×). Independent |
| `probe_blend`, all disabled | `:3075` | exact | 0 | none | yes | exact |
| `probe_blend`, an occluded Probe | `:3100` | 1% of the light, and 4e-6 beside it | about 20u, 1.2e-6 | none | yes | explained: the 1% is the claim, not an error. Independent |
| `probe_state_after` | `:3179` | exact | 0: integers | none | yes | exact |
| `relocated_offset` | `:3214` | 1e-6 | 2.1e-7; 4.2e-7 toward zero | none | yes, in words, without a figure | loose (4.8×). Expected values worked by hand from the listing |
| `probe_word` and its readers | `:3325` | exact | 0: 256ths | none | yes | exact |
| `interior_belonging` | `:3365` | exact | 0 at the faces taken | none | yes | exact |
| `blend_at_opening`, `belonging_share` | `:3423` | 1e-5 | 2.3e-6 | none | yes | loose (4.3×) |
| `usable_share` | `:3473` | exact | 0: quarters | none | yes | exact |
| `blend_at_opening`, two Openings | `:3514` | exact | 0 | none | yes | exact |
| `light_grid_cell` | `:3543` | exact | 0 where the two divisions round correctly, as the comment says | none | yes | exact |
| `unpack_bounce_colour` | `:3588` | 0.51 of a step | half a step, the store's own | none | yes | tight. Independent: Rust's encoder |

The sky's oracles, which start at `:4562`, are reader K's.

#### Block P1

`multi_bounce` computes `((v c + q) v + l) v` with c = 2.0404 a − 0.3324, q = −4.7951 a + 0.6417, l = 2.7552 a + 0.6903. I carried an absolute error through each operation at the test's 24 inputs: each coefficient takes two roundings of its product and one of its constant and of its sum, each later sum and product one. The worst input is a = 1, v = 1, where the terms are 3.45, 4.15 and 1.71: 2.31e-6 at u = 2⁻²⁴ and 4.62e-6 at 2⁻²³. The constant, 4e-6, covers the first alone.

#### Block P2

`contact_tap_weight` is a division (2.5 ULP), a subtraction from 1 and an eighth power by three squarings, then two products. At a distance of 0.25 under a tolerance of 0.5 and an agreement of 0.9, and at 0.003 under 0.011 and 0.99, the result's error is at most 4.3e-7 at u = 2⁻²⁴ and 7.9e-7 at 2⁻²³.

#### Block P3

The GPU's side: the texel's coordinates and their fold are exact, then `normalize` takes a dot product (3u, halved by the root), an `inverseSqrt` (2 ULP, at most 4u) and a product, 6.5u or 3.9e-7. glam's side: the dot product, a root, a division and a product, each rounded correctly, 3.5u or 2.1e-7.

### Registry keys

"Opened" means that I fetched the source and found the quote at the place cited. The keys of lines that did not change, whose entries did not change either, carry M6's verdict by reference in the last row.

| File | Keys | Verdict |
|---|---|---|
| `src/render/probe_update_pass.rs`, `src/render/shaders/probe_gradient.wgsl`, `src/render/shaders/probes.wgsl` | `ward-heckbert-1992-translational-gradient` | broken (L1-P01): opened, section 3.2, equation (4). A border moves at the reciprocal of the nearer hit's distance, which the code matches up to 2 spacings; the equation has no upper limit on that distance and the code has one, which the row of `docs/audit/deviations.md` for this item does not record |
| `src/render/shaders/probe_trace.wgsl` | `ward-heckbert-1992-gradient-interpolation` | holds: opened, section 3.3, equation (5) adjusts each cached value by its gradient before weighing it, as `probe_irradiance_along` does |
| `src/render/shaders/probes.wgsl`, `src/render/probes.rs` | `majercik-2019-ddgi-probe-encoding` | holds: the entry's gutter of a texel is `padded_side_texels`' |
| `src/render/shaders/probes.wgsl` | `majercik-2019-ddgi-chebyshev-contrast` | holds: opened, the supplement's shader cubes the bound, as `probe_visibility` does |
| `src/render/shaders/probes.wgsl` | `majercik-2021-ddgi-probe-relocation`, `majercik-2021-ddgi-probe-relocation-listing` | hold as the row of `relocated_offset` states: opened, Listing 4 on page 15 |
| `src/render/shaders/probes.wgsl` | `nvidia-rtxgi-f33e496-relocation-crossing`, `nvidia-rtxgi-f33e496-relocation-front-face-gate` | hold: opened at the cited commit, `ProbeRelocationCS.hlsl` |
| `src/render/shaders/probes.wgsl` | `nvidia-rtxgi-f33e496-relocated-probe-sampling` | holds: opened at the cited commit, `Irradiance.hlsl` takes the trilinear weights about the unmoved Probe and the distance and wrap from the moved one, as `probe_weight` does |
| `src/render/shaders/probes.wgsl` | `kuenlin-2024-snowdrop-probe-sampling` | holds by its entry's quote, which the weights follow; I did not open the source |
| `src/render/probes.rs` | `nvidia-rtxgi-f33e496-scroll-trigger` | holds: opened at the cited commit, `DDGIVolume.cpp` steps by the whole spacings the translation passes |
| `src/render/contact_pass.rs` | `xegtao-a5b1686-radius-multiplier` | holds: opened, `XeGTAO.h` line 107, 1.457, and `XeGTAO_MainPass` multiplies the radius by it |
| `src/render/contact_pass.rs`, `src/render/shaders/contact.wgsl` | `xegtao-a5b1686-spatial-only` | holds: opened; the code runs at one pixel in four where the preset quoted runs at full resolution, and says that its filter is its own |
| `src/render/shaders/contact.wgsl` | `xegtao-a5b1686-hilbert-r2` | holds: opened, and the ported Hilbert index and R2 steps match the source |
| `src/render/shaders/shading.wgsl` (`multi_bounce`) | `jimenez-2016-gtao-multibounce` | holds: opened, equation (33), the six coefficients digit for digit |
| `src/render/shaders/shadow_mask.wgsl` | `tabellion-lamorlette-2004-ray-origin-offset` | holds as the row of `shadowed` states; the line changed in its wording alone, and I did not open the source again |
| `src/render/acceleration_structures.rs` | `wgpu-31-tlas-instance-fields`, `wgpu-31-tlas-instance-staging`, `wgpu-hal-30-instance-bytes`, `wgpu-hal-31-metal-command-state`, `wgpu-hal-31-metal-instance-bytes` | hold: opened in the crates the build uses, wgpu, wgpu-core and wgpu-hal 31.0.1, and wgpu-hal 30.0.2 for the 64-byte record; each quote is there and each comment says what it says |
| `src/render/ray_scene.rs` | `naga-30.0.2-hlsl-ray-query-tracker` | holds: opened in naga 30.0.2, its HLSL backend, lines 368 to 418 |
| every other key of my files | the unchanged ones, `majercik-2019-ddgi-hysteresis` to `wgpu-issue-9215` | carry M6's verdict by reference: neither the citing line nor the entry changed |

Of the 22 distinct keys on changed lines of my half, 21 hold, two of them read against their entry's quote alone, and one is broken (L1-P01).

### Findings

| id | claim | severity | where | evidence | expected | verifier | placement |
|---|---|---|---|---|---|---|---|
| L1-P01 | `probe_edge_term` moves every border of light farther than 2 spacings from a Probe as if it lay 2 spacings away, borders of the sky between two rays that miss included, so the gradient a hit's Probe light is carried by is too large there. | `correctness`: in a model of a street 6 to 12 m wide, carrying the light to a hit on a wall adds 16% to 49% where the exact change is 2% to 7%; no capture was run | `src/render/shaders/probes.wgsl:56` | Block L1-P01 | The nearer hit's own distance, as Ward and Heckbert's equation (4) divides by it, a border between two misses then carrying nothing; or a row of `docs/audit/deviations.md` that states the clamp and its reason | `narrowed`: Rewritten: "`probe_edge_term` divides by the nearer hit's distance but by no more than 2 spacings, so a border of light farther than that moves as if it lay 2 spacings away, and one between two rays that miss moves although it lies at infinity; the gradient that carries a Probe's light to a ray's hit, for later bounces alone, is wrong by that much there." The class stays `correctness`: in my model of a street 6 to 12 m wide, carrying the light half a spacing to a wall adds 14% to 42% under the reader's light (11% to 23% with brighter surfaces), where the exact change is 2% to 7%, and no capture shows it. I opened Ward and Heckbert, section 3.2: equation (4) divides by the smaller distance and has no upper limit. I rebuilt the 128 rays and 378 edges: the test's disc reads 1.02, 1.09, 1.64, 2.19 and 3.28 times its analytic gradient at 1, 2, 3, 4 and 6 spacings, and 1.02 at each without the limit. ADR 0020's "no farther than the moments hold a distance" states the limit, so that clause holds, but no reason is recorded in the ADR, in `docs/audit/deviations.md` or in either commit's message, and the same paragraph defines the gradient as the "change per spacing the Probe moves", which the limit breaks. The fix therefore also amends the ADR clause, or adds the missing row with a reason, and the test's `far` case. Three things in the reader's block are wrong: the clamp's line came with `4644fc9e`, while under `36b72679` the trace itself stored distances cut at 2 spacings, so the effect is as old as the gradient; the open-sky figures depend on the model, mine giving +26% to +32% with the sun at 20°, −2% to +6% at 45° and −4% to −18% at 70°, against changes of about 3% at most without the limit; and the closed room's two forms lie within 3.4 points in mine, not 11. Nothing downstream bounds the error: `probe_carry_steps` has no limit and `probe_light_carried` only floors at 0. The lit pass's own lookup does not read the gradient. | fix, in #1486 |
| L1-P02 | The comment on `PROBE_DEPTH_LIMIT_SPACINGS` says that 2 spacings lie past the farthest a point a Probe lights lies from it, false since `4644fc9e` moves Probes by up to half a spacing an axis: such a point can lie 2.59 spacings away, where the clamped moments bound a Probe in open space at none. | `drift`: the most trilinear weight a visible Probe loses is 4.0% of the cage's, at the largest move | `src/render/shaders/probes.wgsl:78` | Block L1-P02 | A comment that says what the limit does with a moved Probe, or a limit past the farthest such point | `narrowed`: Rewritten: "The comment on `PROBE_DEPTH_LIMIT_SPACINGS` says that 2 spacings lie past the farthest a point a Probe lights lies from it, false since `4644fc9e` moves Probes by up to half a spacing an axis: such a point can lie 2.60 spacings away, where the clamped moments bound a Probe in open space at none." `drift`, not load-bearing. `relocated_offset` keeps an offset under 0.5 (`src/render/shaders/probes.wgsl:91`, `:144-150`), but `probe_word` rounds it to 256ths (`:121-124`), so 128/256 is reachable and not only 127/256: √3 × 1.5 = 2.598. Searching the cell, the largest trilinear share lost is 4.1% at that move, 3.9% at 0.496, 1.5% at 0.4 and 0.3% at 0.3. | fix, in #1486 |
| L1-P03 | Where a pixel's row holds no lattice texel of its surface, `filter_across` stores the fallback visibility of 1 as an ordinary term, and `filter_down` weighs it as a whole tap, so an occluded surface under two pixels wide is brightened although lattice texels of it lie in the filter's own footprint. | `correctness`: a visibility of 0.72 where every sample of the surface found 0.3; surfaces under two pixels wide alone | `src/render/shaders/contact.wgsl:379` | Block L1-P03 | A row with no tap on the surface weighs nothing down the column, as its seed of 1e-4 would, so that 1 is left only where no lattice texel in the footprint shares the surface, as the comment at `:365` says | `confirmed`: I read `filter_across` and `filter_down` whole (`src/render/shaders/contact.wgsl:351-413`) and ported them: the reader's bar gives 0.72 at pixel (5, 4), and a bar one pixel wide slanting by 0.15 pixels a row gives a mean of 0.65 and a most of 1.00 where every sample found 0.3. At 1.5 pixels the most is 0.53, and at 2 pixels or more the error is gone, so "under two pixels wide" is right. The case is reachable: the lattice skips every other column and nothing marks a stored fallback. XeGTAO has no such case, as its denoiser starts from the centre pixel's own term, which every pixel has at full resolution. The messages of `51edeb6f` and `8a946071` list the filter's deliberate choices and do not name this one, and the code's comment at `:365` promises the opposite. | fix, in #1487, which blocks the build of the occlusion, #1474 |
| L1-P04 | Seven oracle tests that landed since M6's audit in my half state no WGSL floor beside their constant: those of `multi_bounce`, `contact_tap_weight`, `probe_edge_term`, `packed_half3`, the Rust twin of `probe_map_direction`, `probe_carry_steps` and `probe_light_carried`. | `drift`: the floors derived here sit under their constants at round to nearest; toward zero, `multi_bounce`'s 4.6e-6 passes its 4e-6 | `src/render/shader_function_tests.rs:718` | Block L1-P04 | Each oracle with the floor of its expression chain written beside the constant (`docs/agents/audit.md`, Lane 1), as `1e477422` wrote those of M6's | `narrowed`: Rewritten: "Six oracle tests that landed since M6's audit in the Probes' and contact's half give no figure for their constant's WGSL floor, which M7's spec asks of each: those of `multi_bounce`, `contact_tap_weight`, `probe_edge_term`, `packed_half3`, the Rust twin of `probe_map_direction` and `probe_carry_steps`." `drift`, not load-bearing: every constant sits above its floor. The claim that `multi_bounce` passes its constant toward zero is dropped: at the test's own 24 inputs, 20,000 random draws of either neighbour at each rounding give 7.4e-7 at most, and rounding toward zero gives 1.6e-7, against 4e-6. The 4.6e-6 was a linear sum of errors that these inputs cannot reach. `probe_light_carried` is dropped too: it asserts equality on dyadic values and has no tolerance to explain. My other floors, with WGSL's allowance for division and roots: `contact_tap_weight` 3.7e-7, `probe_map_direction` 2.7e-7 on the GPU's side, `probe_carry_steps` 4.5e-8, each against 1e-6, and `packed_half3` 1.2e-4, or 2.4e-4 if the pack truncates, against 1e-3. `packed_half3` is filed here alone and leaves L1-K04. | fix, in #1488 |

#### L1-P01

The code: `nearer = clamp(min(abs(first.w), abs(second.w)), 1e-3, PROBE_DEPTH_LIMIT_SPACINGS)`, then `(first.rgb - second.rgb) * (length / nearer)`. A miss holds a distance of 1e30, so two misses give `nearer` = 2. The source: Ward and Heckbert, section 3.2, equation (4), divides by the smaller of the two samples' distances, with no upper limit; a border at infinity does not move.

ADR 0020 states the clamp ("no farther than the moments hold a distance"), so its clause holds. Nothing gives a reason for it: not the ADR, not the message of `36b72679`, which added it, and not the row of `probe_edge_weight` and `probe_edge_term` in `docs/audit/deviations.md`, which records the sphere and the cosine alone. The test pins it (`far`, 0.1 = 0.2 / 2), and the test's disc lies 1 spacing away, where the clamp does nothing.

I rebuilt the 128 directions and their 378 borders in Python from `probe_ray_directions` and `probe_ray_edges`, and summed the gradient as the shader does. The test's own disc, held at the same angular size and moved away, against its analytic gradient:

| Disc's distance, spacings | Built / analytic | Without the upper limit / analytic |
|---|---|---|
| 1 | 1.02 | 1.02 |
| 2 | 1.09 | 1.02 |
| 3 | 1.64 | 1.02 |
| 4 | 2.19 | 1.02 |
| 6 | 3.28 | 1.02 |

A street with walls 12 m high on both sides, a uniform sky of 3,000 cd/m² and surfaces of 200 cd/m²: the change of the irradiance facing away from the wall, carried from a finest-Cascade Probe half a spacing before a wall to a hit on it, as built, without the limit, and exactly:

| Street's width | Height | Built | Without the limit | Exact |
|---|---|---|---|---|
| 6 m | 1.5 m | +49.1% | +7.8% | +6.7% |
| 6 m | 6.5 m | +34.7% | +8.4% | +7.2% |
| 8 m | 1.5 m | +38.8% | +6.0% | +5.5% |
| 8 m | 6.5 m | +28.2% | +5.1% | +4.6% |
| 12 m | 1.5 m | +34.2% | +3.8% | +3.2% |
| 12 m | 6.5 m | +15.6% | +1.9% | +2.1% |

Under an open sky alone, where the exact change is none, light carried half a spacing down to the ground changed by +40% with the sun at 20°, +0.6% at 45° and −17% at 70°, in a single-scattering model of the engine's atmosphere. In a closed room of 6 × 2.8 × 6 m with a sunlit patch the two forms stay within 11 points, which is why `house`'s rooms did not show it.

The excess enters each later bounce, as the hit's light is what the next update's rays bring back. It is a mechanism for the light over Cycles on the shaded facade of the narrow street in `town` at frame 500, whose cause is open; I do not know its share. The run that would settle it: captures of `town` at frame 500 and `house` at frame 1320 with the upper limit out of `probe_edge_term`, against their Cycles references.

#### L1-P02

A cage's corner lies at most √3 = 1.73 spacings from a point of its cell, which 2 passed. `relocated_offset` moves a Probe by up to 127/256 of a spacing an axis, and `probe_moments_toward` and `probe_weight` measure from there: √3 × (1 + 127/256) = 2.59. `blend_depth_moments` clamps each distance to 2 (`src/render/shaders/probe_blend.wgsl:98`), so a Probe in open space holds a mean of 2 and a variance of 0, and `probe_visibility` gives 0 for any point past 2: the crush then takes the Probe's weight to nearly none, though nothing hides it. The self-shadow bias shifts these distances by under a quarter of a spacing.

The Probe's trilinear weight is small so far away. Searching the cell, the most it loses is 3.97% of the cage's for a move of 0.496 on each axis, 1.5% for 0.4 and 0.3% for 0.3.

#### L1-P03

`filter_across` starts from `sum = vec2(1e-4)`, adds each tap on the centre's surface and stores `sum.x / sum.y`: exactly 1 where no tap has weight. The stored term keeps the centre's depth and normal but not that it is a fallback. `filter_down` then finds the texel on its own surface and gives it `contact_tap_weight`'s full weight.

The input: a bar one pixel wide that slants, over pixel column 5 in rows 0 to 5 and over columns 4 and 5 in rows 6 to 8, flat to the camera, with raw visibility 0.3 at its lattice texels (4, 6) and (4, 8). At pixel (5, 4) the column filter takes rows 0, 2, 4, 6 and 8. Rows 0, 2 and 4 hold no lattice texel on the bar, as the lattice's even columns miss it, so each stores 1; rows 6 and 8 store 0.3. The result is (1 + 1 + 1 + 0.3 + 0.3) / 5 = 0.72, where the footprint's two samples of the bar both say 0.3. The background behind the bar is out of the filter by the plane weight.

Bars, twigs and window frames under two pixels wide meet it, at the columns the lattice skips, so their contact shadow also changes with the pixel they fall on.

#### L1-P04

| Test | What it says | Floor derived here |
|---|---|---|
| `multi_bounce`, `:686`, constant at `:718` | "about 8 roundings of terms at most 4.8", no figure | 2.3e-6; 4.6e-6 toward zero, over the constant's 4e-6 |
| `contact_tap_weight`, `:724` | nothing | 4.3e-7; 7.9e-7 toward zero |
| `probe_edge_term`, `:2176` | nothing; 5% has no split between sampling and rounding | about 1e-6 of rounding, 2.4% of sampling |
| `packed_half3`, `:2260` | nothing | 1.2e-4; 2.4e-4 if the pack truncates |
| `probe_map_direction`'s twin, `:2277` | nothing | 6e-7; 9.8e-7 with the GPU toward zero |
| `probe_carry_steps`, `:2302` | nothing | 1.4e-7; 2.8e-7 toward zero |
| `probe_light_carried`, `:2340` | nothing | 0: dyadic values |

### Notes for the verifier

- **M6's Findings in my files.** The defects of L1-S01 to L1-S05 are fixed at the frozen commit: M6's oracles state their floors, `trace_probe_rays` has its row in `docs/audit/deviations.md`, the attenuation's constant is 5.3e-6, the map coordinates' floor is stated, and the retest comment at `src/render/shaders/probe_schedule.wgsl:5-9` says what the code does. L1-P04 is the same class of defect as L1-S01, in tests that landed after it.
- **The two stale rows the source check left.** `docs/audit/m7/sources.md` leaves the rows of `CascadePlace::about` and `probe_state_after` as stale. Both now read as the code does, so nothing is left of either.
- **What the convergence tests hold.** ADR 0020 asks for 90% of the change within 0.5 s. The tests assert 90% of the texels' summed departure, and of the mean 80%, or a mean within 1% of its end (`src/render/probe_update_pass.rs:1355`). The doc comment says so. The ADR's own measured figure, "at least 91% of the change in what a room's Probes hold", does not say which of the two it is. Not a Finding, as the clause names no statistic.
- **Contact term at a multisampled edge.** The term is found at a pixel's nearest surface, and every fragment of the pixel reads it (`src/render/shaders/main.wgsl:471`), so a farther surface's fragments at a silhouette take the nearer one's visibility, on indirect light alone. The shadow mask keeps a second surface a pixel and this does not. No clause asks for it.
- **Contact term, a negative base.** `pow(sum / 9, 2.2)` at `src/render/shaders/contact.wgsl:302` is undefined for a negative sum, which rounding could leave where every slice's arc is near 0. `max(0.03, ...)` around it returns 0.03 on a backend whose `max` drops a NaN. XeGTAO has the same form. A sweep of `horizon_contact` over grazing normals on each adapter would settle it.
- **Contact term and metals.** `multi_bounce` takes `base_color` as its albedo, and `ambient_luminance` uses it for a metal's rough specular too, where the paper fits diffuse albedo. `ambient_luminance` treats the two alike by design, so I file nothing.
- **A sheared Instance's sphere.** `Verdict::of` scales the bounds' radius by the longest column of `rotation_scale` (`src/render/acceleration_structures.rs:371-376`). For a rotation and a scale along the axes that is the largest stretch; a sheared matrix, as a turned child of a stretched parent has, can stretch a little more, by at most √3, so such an Instance could be left out nearer than the rule says. The 192 m of slack hides it unless the Instance is large. No Reference scene that I know of places one.
- **The belonging of a Probe that has just moved.** `write_belonging` reads the Probe's place after `classify_probes` moved it, while the light blended in the same update was traced from before the move. For one update a Probe that crosses a wall holds the far room's belonging over the near room's light, until its next update, which keeps a tenth of what it held.
- **The optimizer's five iterations.** `probe_word_at` reads 0 for a Probe outside the filled box, so one updated twice before its Cascade counts it as filled starts its iterations again. The clause's "first 5 updates since it entered" then counts from the second. It ends in the same place, a few updates later.
- **Fast travel and the small-Instance judgement.** The Probes' fill starts once the bound static TLAS traces the arrival's Frame data; a judgement spread over 8 frames can still hold back small Instances near the arrival, so the first updates can trace without them. ADR 0020 states the limit for the TLAS and not for the fill, and the later updates correct it at a hysteresis of 0.1.
- **The ground's light past the Cascades.** `hit_indirect_illuminance` calls the ambient illuminance past the last Cascade "the sky's" for any facing (`src/render/shaders/probe_trace.wgsl:30-34`), as the lit pass does. A wall or a ceiling there takes a level ground's. ADR 0020 decides it.
- **Resize.** The contact pass holds no group that reads a target: `target_groups` (`src/render/contact_pass.rs:85-124`) makes them from `BoundTargets::new`, at creation and on every resize, so none goes stale. The Probes' textures do not depend on the surface's size.
- **What I could not confirm.** I did not open Snowdrop's slides nor Tabellion and Lamorlette's paper; the registry table marks them. I ran no test, so every "tested" in the clause table means that the test exists and asserts the clause.

### Counts

| Severity | Findings |
|---|---|
| `image` | 0 |
| `budget` | 0 |
| `correctness` | 2 (L1-P01, L1-P03) |
| `drift` | 2 (L1-P02, L1-P04) |
| `health` | 0 |

4 Findings. 274 clause rows (26 of ADR 0003, 8 of ADR 0008, 9 of ADR 0016, 231 of ADR 0020): 243 hold, 17 fall in another module, 10 are not applicable, 4 are not judged. 10 story rows: 8 hold and 2 fall in another module. 33 oracle rows: 14 exact, 8 tight, 6 loose, 5 explained. 22 distinct registry keys on changed lines: 21 hold, two of them read against their entry's quote alone, and one is broken.

## sky and Renderer

I am reader K. I read against the frozen commit `57ec6c907cc184046bee4547db0bf205d4eb58c7`, with `bd9cc910887526e11fd7b89decfb9fd23abe160a` as the start of the scope. Under `src/render` I read whole `sky_pass.rs`, `targets.rs`, `bind_groups.rs` and the part of `renderer.rs` before its tests, and the WGSL parts `atmosphere.wgsl`, `sky_tables.wgsl`, `sky_draw.wgsl`, `sky_lookup.wgsl`, `sky_view.wgsl`, `hdr.wgsl`, `main.wgsl` and `tonemapping.wgsl`. I read by their diff, with the code each diff serves, `main_pass.rs`, `mod.rs`, `shaders/mod.rs`, `buffer_view_pass.rs`, `tonemapping_pass.rs`, `culling_pass.rs`, `readback.rs`, `staging.rs`, `uniforms.rs`, `coverage_tests.rs`, `shader_tests.rs`, `common.wgsl`, `culling.wgsl`, `shading.wgsl` and `buffer_view.wgsl`. I read the sky and resize tests of `renderer.rs`, the sky's oracles in `shader_function_tests.rs` and those in `sky_pass.rs`. I also opened, as far as the sky's data goes, `prepare.rs`, `probe_trace.wgsl`, `shadow_mask.wgsl`, `froxel.wgsl`, `gt7.wgsl`, `display.wgsl`, `src/environment/mod.rs`, `src/scenes/mod.rs` and `src/stats/`.

The decisions are every clause of ADR 0028, and the clauses of ADRs 0013, 0015, 0019 and 0023 that this code can break. For those four I started from the merged table of `docs/audit/m6/correctness.md`, mapped each of its references to the frozen commit by script, and reopened the code where the file is mine. The rows of `docs/audit/deviations.md` that sit in my files are those of `sky_tables.wgsl:build_sky_view`, `sky_tables.wgsl:build_multiple_scattering`, `shading.wgsl:point_light_luminance`, `display.wgsl:dither_noise` and `common.wgsl:selected_lod`; none is wrong about the code.

I ran no build, test, bench or capture. Every figure of my own comes from ports of the shaders to C and Python, outside the engine, and is marked as such.

### Clause verdicts

| ADR | Clause (quoted, shortened) | Verdict | Where |
|---|---|---|---|
| 0013 | "100k visible Instances, about 5M visible triangles" | holds in capacity: the Instance buffer holds 488,448 slots at the checked-in Budgets, as a test pins; whether they fit a frame's time needs a bench | `src/render/renderer.rs:307-331`, `:1273` |
| 0013 | "GPU memory ... counted as the bytes of the buffers and textures the engine has created, summed by the engine itself on every backend" | holds: the sky's four tables, its uniform and its lighting buffer, and the contact targets, are all created through `GpuMemory`; the only direct creation outside tests in `src/render` is the GPU stats readback's | `src/render/sky_pass.rs:104-162`; `src/render/targets.rs:146-260`; `src/render/readback.rs:203` |
| 0013 | "the GPU stats readback's buffers are left out of that sum" | holds: they are created on the device directly, and the field's doc says so | `src/render/readback.rs:202-233`; `src/stats/mod.rs:88-90` |
| 0013 | "so are the target the frame is presented into, a window's surface textures or capture's stand-in for them, and capture's read-back buffer" | falls in capture; the Renderer takes the target as a view and creates none | `src/render/renderer.rs:988-993` |
| 0013 | "so are the load staging's belt buffers, which ... count in `uploaded_bytes` instead" | holds: `upload` adds what `load_staging.submit` returns | `src/render/renderer.rs:888` |
| 0013 | checklist: per-frame GPU writes add to `uploaded_bytes` | holds: the sky's 80-byte uniform goes through `frame_staging.write` with the frame's other writes, and the field's doc names it; the sky's light reaches the light buffers by a copy on the GPU, which is no upload | `src/render/renderer.rs:941-964`; `src/stats/mod.rs:27-40`; `src/render/sky_pass.rs:281-294` |
| 0013 | "the 8 GB splits into Budgets for ... render targets ... and staging ...; a seventh Budget covers the scene and pass buffers" | holds for my kinds: a target sized by the frame is charged to `RenderTargets`, and the sky's tables, whose size no target sets, to `SceneAndPassBuffers`, as the kind's doc says; they add 567,408 bytes with their two buffers | `src/render/targets.rs:151-247`; `src/render/sky_pass.rs:106-153`; `src/stats/gpu_memory.rs:24-26` |
| 0013 | "M4 set the seven ...: 234,881,024 for the scene and pass buffers" | holds: the value is unchanged, and a test holds what the Renderer creates under it | `bench/budgets.json:17`; `src/render/renderer.rs:1306` |
| 0013 | "each capacity is its share of its kind's Budget at its real bytes per entry" | holds: `RenderCapacities::from_budgets`; the frame staging's share now counts the sky's uniform | `src/render/renderer.rs:307-346` |
| 0013 | an eighth Budget, `probes` | falls in Probes and contact | `bench/budgets.json:18` |
| 0013 | "acceleration structures join the count" | falls in Probes and contact | `src/render/acceleration_structures.rs:36-80` |
| 0013 | "the Bench record's counters hold the Instance slots in use" | holds on the Renderer's side: `upload` sets the counter each frame | `src/render/renderer.rs:965` |
| 0015 | "Depth is cleared to 0" | holds: the depth pre-pass clears to 0, and the sky is drawn at depth 0 at depth equal, so it covers the samples no surface wrote and no other | `src/render/targets.rs:457-466`; `src/render/shaders/sky_draw.wgsl:10-16`; `src/render/main_pass.rs:252-266` |
| 0015 | "compared with `Greater`" | holds: every depth pipeline takes `depth_stencil_state`, and the lit and sky pipelines take `depth_equal_state`, which writes nothing | `src/render/targets.rs:534-552`; `src/render/main_pass.rs:164`, `:248` |
| 0015 | "in `Depth32Float`" | holds | `src/render/targets.rs:13` |
| 0015 | "with no far plane" | holds: no plane is tested past the near one; the sky's direction is found at clip depth 1, the near plane, because depth 0 is a point at infinity whose w is 0 | `src/render/shaders/culling.wgsl:183-200`; `src/render/shaders/sky_lookup.wgsl:7-11` |
| 0015 | "shadow comparisons follow the same direction" | holds: depth at or under `FARTHEST_TRACED_DEPTH` traces no ray | `src/render/shaders/shadow_mask.wgsl:73-75`, `:233` |
| 0015 | "a Hi-Z pyramid keeps the minimum depth, which is the farthest" | holds: `occluded` compares with the minimum of the four texels; neither the pyramid's pass nor its shader changed in scope | `src/render/shaders/culling.wgsl:220-267`; `src/render/depth_pyramid_pass.rs:290-315` |
| 0015 | "`projection_matrix` in `src/camera/` is the one projection the window, capture and bench paths use" | holds: the sky's inverse is taken of the same `view_proj` that prepare gives the camera uniform | `src/render/prepare.rs:774`, `:834` |
| 0015 | "the `far-coplanar` Reference scene's Golden pins it" | falls in capture and its tests | `tests/goldens.rs:448` |
| 0019 | "a 4x MSAA reverse-Z depth pre-pass, then a lit pass at depth equal that ... reads each one's shadow from a shadow mask, which a compute pass traces from the depth target before it" | holds: culling phase one, Froxel lists, depth pre-pass, pyramid, culling phase two, phase two's depth pass, shadow mask, contact pass, sky pass, lit pass | `src/render/renderer.rs:1023-1099` |
| 0019 | "Geometric edges get 4x MSAA ..., alpha-to-coverage stays off, and partial coverage ... is a written `sample_mask`" | holds: `alpha_to_coverage_enabled: false` in the one multisample state every pipeline takes, the sky's included | `src/render/main_pass.rs:147-151`, `:266` |
| 0019 | "with shadow rays on, the depth passes also write each sample's triangle normal and the normal interpolated over it" | holds: both fragment stages call `surface_normals`; the contact pass now reads them too | `src/render/shaders/main.wgsl:50-77`, `:201-206`; `src/render/targets.rs:43-46` |
| 0019 | "a compute pass appends the Meshlets of the LOD selected for each Instance whose Mesh bounds reach into the view frustum to the compacted index buffer in slot order, in two phases" | holds: offsets are an exclusive scan over slots, never an atomic's order | `src/render/culling_pass.rs:342-390`; `src/render/shaders/culling.wgsl:397-482` |
| 0019 | "Phase one appends those visible the frame before, one bit per slot" | holds | `src/render/culling_pass.rs:279-284`; `src/render/shaders/culling.wgsl:374-378`, `:432` |
| 0019 | "a depth pre-pass draws them into 4x MSAA reverse-Z `Depth32Float` cleared to 0 (ADR 0015) and stores it" | holds | `src/render/main_pass.rs:381-432`; `src/render/targets.rs:457-466` |
| 0019 | "A compute pass reduces that depth into the Hi-Z pyramid, each texel the minimum of every sample below it" | holds: the pass and its shader are unchanged in scope, and it runs between the pre-pass and phase two | `src/render/renderer.rs:1047-1051`; `src/render/depth_pyramid_pass.rs:290-315` |
| 0019 | "Phase two appends the others whose bounds lie anywhere nearer than the pyramid's minimum ..., and rewrites the bits" | holds | `src/render/shaders/culling.wgsl:220-267`, `:424-456` |
| 0019 | "Phase two's Instances draw into depth: with shadow rays off, at the start of the lit pass; with them on, in a pass of their own" | holds: the sky is drawn after both phases' depth in either case | `src/render/main_pass.rs:467-482`; `src/render/renderer.rs:1060-1068` |
| 0019 | "after which a compute pass traces, from each pixel's nearest sample, one shadow ray toward each light that reaches it ..., into the mask's second layer" | holds: recorded after phase two's depth pass, its second surfaces through an indirect dispatch | `src/render/renderer.rs:1069-1074`; `src/render/shadow_mask_pass.rs:345-385` |
| 0019 | "A lit pass draws both phases' at depth equal into a transient 4x colour attachment ... that it resolves into the `Rgba16Float` HDR target, which a tonemapping pass then writes into the target" | holds: the sky is drawn in the same pass into the same attachment | `src/render/targets.rs:302-307`; `src/render/main_pass.rs:443-486` |
| 0019 | "with one `draw_indexed_indirect` per phase for the depth pipeline and one of both phases for the lit pipeline, and one more per phase and pipeline for Thin Primitives and small Instances" | holds: eight fixed draws, tonemapping's among them; the sky's and the probe view's direct draws are counted apart | `src/render/main_pass.rs:416-486`; `src/render/renderer.rs:1099-1131` |
| 0019 | "lit by every directional light and by the point lights of each pixel's Froxel ... each hidden where the shadow mask says so" | holds: the direct terms are unchanged; indirect light is now multiplied by the contact term and the sum hazed | `src/render/shaders/main.wgsl:369-480` |
| 0019 | "which a compute pass at the start of the frame lists from a light buffer of fixed capacity" | holds: the sky pass writes the first light's intensity after this listing, and the listing reads places and ranges only | `src/render/renderer.rs:406-409`, `:1033`; `src/render/shaders/froxel.wgsl:48-56` |
| 0019 | "up to 59 lights per pixel; a light past them casts no shadow there and is counted" | holds | `src/render/shadow_mask_pass.rs:37`; `src/render/shaders/shadow_mask.wgsl:286-289`; `src/render/readback.rs:475-481` |
| 0019 | "One compute culling pass composes each Instance's bounds centre camera-relative (...: the vertex shader still composes each vertex)" | holds: `allowed_lod_error`, new in scope, takes the centre from the same function | `src/render/shaders/culling.wgsl:133-142`, `:302-310`; `src/render/shaders/main.wgsl:231-237` |
| 0019 | "tests the frustum and a two-phase Hi-Z pyramid of minimum reverse-Z depth" | holds | `src/render/shaders/culling.wgsl:190-267` |
| 0019 | "No count draws" (its reasons amended for wgpu 31) | holds: only `draw_indexed_indirect`, and direct draws for the full-screen triangles | `src/render/main_pass.rs:416-486` |
| 0019 | "each index packs a Meshlet record in its high bits and a vertex within that Meshlet in its low six" | holds | `src/render/shaders/common.wgsl:411-417`; `src/render/culling_pass.rs:222-224` |
| 0019 | "the cooker builds Meshlets of at most 64 vertices into each Mesh Blob" | falls in cook | `src/assets/cooked.rs:45` |
| 0019 | "the vertex shader reads the record for its Instance, Material and vertex base, then pulls its vertex from the vertex Arena" | holds | `src/render/shaders/main.wgsl:221-251` |
| 0019 | "Each Primitive draws with its own Material unless its Instance overrides it" | holds | `src/render/shaders/culling.wgsl:613-619`; `src/render/shaders/main.wgsl:249` |
| 0019 | "Culling tests Instances; tests per Meshlet wait for a profile" | holds: every test runs once per slot in `offset_slots` | `src/render/shaders/culling.wgsl:397-456` |
| 0019 | "the Mesh table gives the culling pass each LOD's Meshlet range, triangle range and LOD error, for at most 8 LODs" | holds: two fields for the Primitive table were added after them | `src/render/shaders/common.wgsl:228-250` |
| 0019 | "The pass draws, of each Instance, the coarsest LOD whose LOD error times the Instance's scale is under the LOD threshold ... at the distance to the Instance's bounding sphere" | broken, known (L1-S04 of the M5.5 audit, not M6's Finding of the same id): `instance_lod` still takes the largest column length as the scale, which bounds a sheared Instance's error only for orthogonal columns; the function did not change in scope | `src/render/shaders/culling.wgsl:269-300` |
| 0019 | "It reads the camera and the Instance alone, so both phases draw the same LOD and no earlier frame decides it" | holds | `src/render/shaders/culling.wgsl:284-300`, `:447-454` |
| 0019 | "the switch is hard, and no Instance draws two LODs" | holds: one LOD per slot, in the slot word's top bits | `src/render/shaders/culling.wgsl:463-473` |
| 0019 | "Two passes that must agree on a sample's triangle ... both read a flat input" | holds: the depth passes' fragment stages read `material_id`, the thin ones their radius too; the sky's stage need not agree with another pass on a triangle | `src/render/shaders/main.wgsl:68-71`, `:185-206` |
| 0019 | "the shadow mask pass rebuilds each pixel's position from it and reads each sample's normals from the surface normals ..., so shadow rays need no G-buffer" | holds | `src/render/shaders/shadow_mask.wgsl:194-204` |
| 0019 | "each fragment reads the bits traced from the surface it shades: the nearest sample's, or ... the farthest such sample's" | holds | `src/render/shaders/main.wgsl:391-401`; `src/render/shaders/shadow_mask.wgsl:407-416` |
| 0019 | "the second surfaces ... are traced from a packed list" | holds | `src/render/shaders/shadow_mask.wgsl:417-430`, `:460-482` |
| 0019 | "listed from the light buffer, which holds its lights directional first ..., since the lit pass sums lights and the shadow mask gives them its bits in buffer order" | holds: the order is also what lets the sky pass write the sun's intensity at the first light, since prepare gives a sky only with a directional light | `src/render/shaders/main.wgsl:402-461`; `src/render/prepare.rs:829-838` |
| 0019 | "as many as it is sized for at device creation ..., 0.1% of it at 48 bytes a light" | holds: 4,893 lights, as a test pins | `src/render/renderer.rs:259`, `:1273`; `src/render/uniforms.rs:22-33` |
| 0019 | "past it the point lights farthest from the camera ... are cut and the rest keep their order" | falls in Probes and contact, whose reader has prepare; the directional lights are kept first, so the sun stays at place 0 | `src/render/prepare.rs:1224-1251` |
| 0019 | "Transparency is a sorted forward pass after the opaque pass" | not applicable: no transparent pass exists | `src/render/renderer.rs:1089-1106` |
| 0019 | "Render pipelines are vertex pipelines" | holds: seven of them in the main pass now, the sky's the seventh | `src/render/main_pass.rs:152-266` |
| 0019 | Reopen: "more than 6 ms of GPU ... timed from the first culling dispatch to the end of the lit pass with shadow rays off" | holds as measured code: the span ends at the latest end of the passes up to the lit pass, so the sky pass, which is recorded before it, is inside the gate; whether a scene breaches it is not judged | `src/render/readback.rs:811-818` |
| 0019 | "Shadow-ray time is reported beside the gate as its own line" | falls in bench | `src/bench/report.rs:93-98` |
| 0023 | "a `DirectionalLight` gives illuminance in lux and a `PointLight` luminous intensity in candela" | holds: the sky pass writes the sun's intensity in lux, the solar constant times a transmittance | `src/render/shaders/sky_tables.wgsl:204-210`; `src/render/uniforms.rs:29-31` |
| 0023 | "emissive and background give luminance in cd/m²" | holds: `fs_sky` sums the table's luminance times 133,800 lx and the disc's 1.97 × 10⁹ cd/m² times its transmittance | `src/render/shaders/sky_draw.wgsl:19-31`; `src/render/shaders/sky_view.wgsl:3-7` |
| 0023 | "a Reference scene's ambient term gives illuminance in lux" | holds: with a sky it is π over 256 directions of the summed luminance, in lux | `src/render/shaders/sky_tables.wgsl:202-209` |
| 0023 | amended: the sky gives "the background as its luminance, the ambient term as its illuminance on level ground and the sun's illuminance as its illuminance above the atmosphere times the transmittance toward it, each in these units" | holds | `src/render/shaders/sky_tables.wgsl:174-212`; `src/render/sky_pass.rs:281-294` |
| 0023 | "in `town`, `world` and `house` ...; elsewhere the three are constants of the scene" | holds: `is_sunny_day` names the three, and a frame without a sky keeps the uploaded values because both buffers are written each frame | `src/scenes/mod.rs:617-631`, `:796-801`; `src/render/renderer.rs:945-958` |
| 0023 | "Exposure is an EV100, which scales luminance by 1/(1.2 · 2^EV100)" | holds; the formula falls in the camera, and the shaders here read `camera.exposure` alone | `src/camera/mod.rs:52-58`; `src/render/shaders/main.wgsl:479` |
| 0023 | status: "under a sun of 100,000 lx, or, in `town`, `world` and `house` ..., of 133,800 lx above the atmosphere" | holds | `src/scenes/mod.rs:779-783`; `src/render/sky_pass.rs:44-47` |
| 0023 | status: "each scene has an EV100, which the lit pass applies before the `Rgba16Float` HDR target stores its colour, clamped to 65504" | holds: surfaces after the haze, the sky, the indirect view and the probe view each multiply by the exposure and clamp | `src/render/shaders/main.wgsl:466`, `:479`; `src/render/shaders/sky_draw.wgsl:30`; `src/render/shaders/probe_view.wgsl:47` |
| 0023 | status: "the tonemapping pass then maps it through GT7 for display" | holds | `src/render/shaders/tonemapping.wgsl:9-17`; `src/render/shaders/display.wgsl:21-24` |
| 0023 | "Shading runs in f32 and pre-exposes colour before fp16 stores it, and every path clamps it to 65504" | holds for colour; the sky's tables are fp16 and hold luminance relative to the sun's illuminance above the atmosphere, never cd/m², so none nears the limit | `src/render/shaders/sky_tables.wgsl:7-8`, `:237`, `:264` |
| 0023 | "Each Reference scene sets its EV100 by hand" | falls in scenes | `src/scenes/mod.rs:638-644` |
| 0023 | "A Probe's light is ... stored as its irradiance in lux times 2⁻⁴, clamped to 65504" | falls in Probes and contact | `src/render/shaders/probe_blend.wgsl:76` |
| 0023 | "Brighter emissives need KHR_materials_emissive_strength, which the cooker does not read yet" | falls in cook | `src/cook/mod.rs:973-976` |
| 0023 | "Point lights fall off by inverse square inside KHR_lights_punctual's range window" | holds: unchanged in scope | `src/render/shaders/shading.wgsl:233-237` |
| 0028 | "all come from one atmosphere": the sky, the sun's light, the sky light, the haze and a Probe ray's miss | holds: every stage calls `sky_medium` and the same transmittance table, and the miss reads the table the sky is drawn from | `src/render/shaders/atmosphere.wgsl:16-26`; `src/render/shaders/sky_tables.wgsl:94-111`; `src/render/shaders/probe_trace.wgsl:164` |
| 0028 | "held in four small tables that the GPU rebuilds each frame" | holds: the five stages are dispatched on every frame with a sky, and none is skipped | `src/render/sky_pass.rs:274-278`; `src/render/renderer.rs:1085-1088` |
| 0028 | Tables: "A transmittance table (256×64)" | holds: Bruneton's mapping, which the round trip reproduces, marched to the top of the atmosphere | `src/render/sky_pass.rs:53`; `src/render/shaders/sky_tables.wgsl:30-37`; `src/render/shaders/atmosphere.wgsl:96-126` |
| 0028 | Tables: "a multiple-scattering table (32×32)" | holds: 64 directions of 20 samples, L₂ / (1 − f_ms); its row mapping differs by the `deviations.md` row | `src/render/sky_pass.rs:54`; `src/render/shaders/sky_tables.wgsl:129-164` |
| 0028 | Tables: "a sky-view table (192×108: the distant sky around the camera by elevation and by azimuth from the sun)" | holds | `src/render/sky_pass.rs:55`; `src/render/shaders/sky_tables.wgsl:214-238` |
| 0028 | Tables: "an aerial perspective volume (32×32×32 over the view frustum: the light scattered in between the camera and a point, and the share of the point's own light that arrives)" | broken (L1-K01): in a row of texels whose rays point under the horizon, a slice past the ground holds the air up to the ground alone, and a point near the horizon is filtered from it | `src/render/shaders/sky_tables.wgsl:240-265`, `:68` |
| 0028 | Tables: "each `Rgba16Float`, each written by a compute stage" | holds | `src/render/sky_pass.rs:71`, `:186-245` |
| 0028 | "The multiple-scattering table stands in for the iteration over scattering orders" | holds: the series is a closed form, with no loop over orders | `src/render/shaders/sky_tables.wgsl:159-163` |
| 0028 | "The tables follow the sun, the camera's altitude and the atmosphere's composition in the frame that changes them" | holds: the uniform is uploaded in the frame's encoder before the stages run | `src/render/renderer.rs:941-964`, `:1085-1088`; `src/render/prepare.rs:829-837` |
| 0028 | "Temporal class (a), reading no screen-space history" | holds: no stage binds a target or an earlier frame's table; a stage reads only what an earlier stage of the same pass wrote | `src/render/sky_pass.rs:186-245` |
| 0028 | Background: "Where no surface was drawn, the lit pass draws the sky from the sky-view table per pixel" | holds: a full-screen triangle at depth 0, at depth equal, with no culling | `src/render/shaders/sky_draw.wgsl:10-32`; `src/render/main_pass.rs:479-482` |
| 0028 | Background: "with the sun's disc over it" | holds: the solar constant over the disc's solid angle, times the transmittance, none under the horizon | `src/render/shaders/sky_draw.wgsl:18-22`; `src/render/shaders/atmosphere.wgsl:174-184` |
| 0028 | Light: "A fifth stage integrates the sky's illuminance on level ground" | holds: 256 directions spread by the cosine, from 1 m above the ground, with no ground light | `src/render/shaders/sky_tables.wgsl:166-203` |
| 0028 | Light: "and takes the sun's illuminance at the ground, its illuminance above the atmosphere times the atmosphere's transmittance toward it" | holds | `src/render/shaders/sky_tables.wgsl:204-210` |
| 0028 | Light: "The first replaces the scene's constant ambient term" | holds: copied into the light uniform before the lit pass and the Probe update read it | `src/render/sky_pass.rs:281-287`; `src/render/renderer.rs:1085-1112` |
| 0028 | Light: "and the second the sun's constant illuminance and colour" | holds: copied over the first light's intensity, whose neighbours a test shows untouched | `src/render/sky_pass.rs:288-294`, `:430-434` |
| 0028 | Light: "both stay in ADR 0023's units" | holds, as the ADR 0023 rows | `src/render/shaders/sky_tables.wgsl:202-210` |
| 0028 | A1: "Each fragment of the lit pass reads the aerial perspective volume once, at its own distance from the camera" | holds as the read is written, one sample at the fragment's screen place and distance; what the sample holds near the horizon is L1-K01 | `src/render/shaders/sky_draw.wgsl:37-42`; `src/render/shaders/main.wgsl:473-476` |
| 0028 | A1: "in both lit pipelines, so it is taken per fragment under 4x MSAA" | holds: `fs_main` and `fs_thin_main` both return `lit` | `src/render/shaders/main.wgsl:303-305`, `:211-219` |
| 0028 | A1: "Far proxies take it with every other surface (ADR 0026)" | holds: a Far proxy is an Instance of the same draw and pipelines | `src/render/prepare.rs:813-815`; `src/render/main_pass.rs:473-478` |
| 0028 | A1: "spans 32 km in slices that are finer near the camera, the first ending at 31 m and the View distance taking 8 of the 32" | holds: slice k ends at 32 ((k + 1)/32)² km, so 31.25 m and 2 km at the eighth | `src/render/shaders/atmosphere.wgsl:192-197`; `src/render/sky_pass.rs:59-63` |
| 0028 | A1: "`world` draws its flat ground past that, and the lit pass hazes it" | broken (L1-K01): it hazes that ground with up to a fifth of its light left too much, on `world`'s frame 1500 | `src/render/shaders/sky_tables.wgsl:68`, `:242` |
| 0028 | P1: "A Probe ray that misses reads the sky-view table in its direction, with no capture of the sky in between" | falls in Probes and contact; on my side the table is built before the update reads it, and the read is the background's own function | `src/render/shaders/sky_view.wgsl:3-7`; `src/render/renderer.rs:1085-1112` |
| 0028 | Considered options, S2, S3, A2, P2 and P3 | not applicable: none is built | `src/render/sky_pass.rs:1-8` |
| 0028 | Consequences: "since ... the sky's illuminance at the ground is their ambient term and the sun's there their sun's intensity, from a sun of the luminous solar constant, white, above the atmosphere" | holds | `src/scenes/mod.rs:779-787`; `src/render/sky_pass.rs:281-294` |
| 0028 | Consequences: "The owner accepted the cost part by part" | not judged: the figures need a bench | — |
| 0028 | Consequences: the transmittance and multiple-scattering tables depend on no sun and no camera | holds: neither stage's group binds the sky's uniform | `src/render/sky_pass.rs:187-203` |
| 0028 | Consequences: "The build rebuilds all three each frame" | holds | `src/render/sky_pass.rs:274-278` |
| 0028 | Consequences: "That table takes 256 steps since 2026-12-14" | holds | `src/render/sky_pass.rs:64-66` |
| 0028 | Consequences: "Twilight is purple where a spectral sky is blue" | not judged: needs a capture under a sun no Reference scene has; three bands, as the clause says | `src/render/shaders/atmosphere.wgsl:10-26` |
| 0028 | Consequences: "The tables light the air from a point at the centre of the sun's disc" | holds: one test of the disc's centre against the ground | `src/render/shaders/sky_tables.wgsl:97-102` |
| 0028 | Consequences: the near buildings' excess at a low sun "is not the sky's" | falls in Probes and contact | — |
| 0028 | Consequences: "scattering past the second bounce is taken as isotropic" | holds: the uniform phase in the table's march | `src/render/shaders/sky_tables.wgsl:81-82`, `:145` |
| 0028 | Consequences: "The tables are marched with no shadow from the scene ...; the planet's own shadow is kept" | holds: no stage binds the Ray scene, and a point whose sun ray meets the ground takes none | `src/render/shaders/sky_tables.wgsl:98-102`; `src/render/sky_pass.rs:186-245` |
| 0028 | Aerosols: "an optical depth of 0.1", "Their extinction at the ground is that depth over his 1.2 km scale height" | holds | `src/render/sky_pass.rs:25-35` |
| 0028 | Aerosols: "they scatter 0.9 of it" | holds | `src/render/sky_pass.rs:28-34` |
| 0028 | Aerosols: "Rayleigh scattering, ozone and the Mie phase function stay his" | holds: compared with his `SetupEarthAtmosphere` value by value, and with his `hgPhase`, which his code defines as Cornette and Shanks's | `src/render/sky_pass.rs:23-39`; `src/render/shaders/atmosphere.wgsl:28-38` |
| 0028 | Aerosols: "at 256, the whole air's by up to 0.29%" | holds: the oracle asserts under 0.3% against 20,000 steps | `src/render/shader_function_tests.rs:4768` |
| 0028 | "The top-of-atmosphere illuminance is the luminous solar constant's yearly average, 133,800 lx" | holds | `src/render/sky_pass.rs:44-47` |
| 0028 | Capability floor: "The tables are `Rgba16Float` storage textures written from compute, one of them 3D" | holds: write-only storage bindings | `src/render/bind_groups.rs:690-725`, `:1229-1244` |
| 0028 | "Adapted code carries its source ... what the build keeps of them cites both (ADR 0025)" | holds: both headers name the repository, commit, licence and copyright | `src/render/shaders/atmosphere.wgsl:1-8`; `src/render/shaders/sky_tables.wgsl:1-8` |
| 0028 | "Not decided: night, and a sun that moves through the day" | not applicable: a sun under the horizon gives no disc and no direct light, which a test covers | `src/render/shaders/sky_tables.wgsl:204-208`; `src/render/sky_pass.rs:370-405` |
| 0028 | "The Cycles reference renders the same atmosphere as a volume" | falls in the Cycles reference scripts and `export-scene` | `scripts/cycles-reference/render.py:184` |

### Spec stories

The spec is M7's spec. The stories left out are the owner's process, content, the cooker, the bench or the Probes, with nothing in my files.

| Story | Verdict | Where |
|---|---|---|
| M7 story 8, the sun and the sky light carry daylight's colours | holds: both come from the atmosphere, and a test asserts that the sky's light is bluer than the sun's | `src/render/shaders/sky_tables.wgsl:174-212`; `src/render/sky_pass.rs:413-421` |
| M7 story 9, the light colours stated once and used by the lit pass, the Probes' miss and the Cycles export alike | holds for the engine: one set of constants in `sky_pass.rs` is declared into WGSL, and one copy lights the lit pass and the Probe update; the export falls in cook | `src/render/sky_pass.rs:20-51`; `src/render/shaders/mod.rs:669-670` |
| M7 story 16, a sky deep blue overhead and paler toward the horizon | holds in mechanism: the sky-view table drawn per pixel; the look is the owner's to judge | `src/render/shaders/sky_draw.wgsl:24-32` |
| M7 story 17, far blocks fade with distance | broken (L1-K01) at the horizon: they fade, but a wall's base there takes about half the haze its distance asks, by my port; ADR 0028 replaced "blue-grey" with the grey of a clear day's aerosols | `src/render/shaders/sky_tables.wgsl:240-265` |
| M7 story 18, ground under the horizon, never a void | holds: the sky-view table holds the planet's lit ground under the horizon, a `deviations.md` row | `src/render/shaders/sky_tables.wgsl:117-122`, `:230` |
| M7 story 22, a Probe ray that misses reads the same sky the camera sees | falls in Probes and contact; my side holds, one function for both reads | `src/render/shaders/sky_view.wgsl:1-7` |
| M7 story 23, the sky's shading functions under oracle tests | broken (L1-K06): eighteen of the sky's functions are, the scattering integral and the three stages built on it are not | `src/render/shader_function_tests.rs:4609-5130`; `src/render/shaders/sky_tables.wgsl:54` |
| M7 story 24, Cycles renders under the engine's exported sky | falls in cook and the Cycles reference scripts | `src/cook/export.rs:343` |
| M7 story 25, objects sit in contact shadow | falls in Probes and contact for the term; the lit pass multiplies the indirect light alone by it, as the spec decides | `src/render/shaders/main.wgsl:469-472` |
| M7 story 33, wgpu 31 with no vendored copy | holds in my files: every texture descriptor carries wgpu 31's field, and `bind_groups.rs` and `readback.rs` cite its sources; `vendor/` falls in tooling | `src/render/targets.rs:165`; `src/render/sky_pass.rs:125` |

### Oracles

u = 2⁻²⁴ for round to nearest and 2⁻²³ where Metal may round toward zero (`msl-4.1-rounding`); division 2.5 ULP (`wgsl-2026-float-accuracy`, `vulkan-spirv-precision`, `msl-4.1-fast-math`); `inverseSqrt` 2 ULP and `sqrt` inherited from 1/`inverseSqrt`, 4.5 ULP (`vulkan-glsl-std-450-precision`, `wgsl-2026-float-accuracy`); `exp` 3 + 2\|x\| ULP; a dot of n terms within γₙ Σ\|xᵢyᵢ\| (`higham-3.1`). I computed the floors by running each function's operations in Python, each rounded to f32, at the test's own inputs, in four ways: to nearest; toward zero; either neighbour at random, 20,000 trials; and the same with each function's full WGSL allowance. The random figures are the largest error met, so they are lower bounds of the worst case. "Stated floor" is a floor written beside the constant or in the test's doc comment. I ran none of these tests.

| Function | Test | Constant | WGSL floor | Stated error | Stated floor | Verdict |
|---|---|---|---|---|---|---|
| `sky_medium` | `sky_medium_sums_rayleigh_mie_and_ozone`, `shader_function_tests.rs:4609` | 1e-5 relative (`:4626`) | 2.8e-8 to nearest, 2.2e-7 toward zero, 2.9e-6 with allowances (Block K1) | none | yes, "about 1e-6", under the floor (L1-K03) | explained, 3.5×; the expected value repeats the formula in f64 with the pass's constants |
| `sky_rayleigh_phase`, `sky_mie_phase` | `sky_phase_functions_integrate_to_one_and_peak_forward`, `:4639` | integral 1e-4 (`:4672`), peak 1e-5 relative (`:4677`) | integral 1.6e-5, the midpoint rule's own error for Mie; peak 3.3e-6 to nearest, 4.1e-6 with allowances (Block K2) | none | yes, "under 2e-6", under the floor (L1-K03) | explained, 6× and 2.4×; independent: normalisation and a closed form |
| `sky_distance_to_top`, `sky_distance_in_atmosphere`, `sky_ray_meets_ground` | `sky_rays_cross_the_atmosphere_and_meet_the_ground_where_the_spheres_do`, `:4689` | 0.01 km (`:4722`, `:4726`) | 2.0 m to nearest, 8.7 m toward zero, 11.5 m under any rounding, at (6361 km, −0.05) (Block K3) | none | yes, "elsewhere within 2 m", under the floor (L1-K02) | tight: the floor exceeds the constant under any rounding; independent geometry in f64 |
| `sky_optical_depth` | `sky_optical_depth_is_the_midpoint_rules_through_the_medium`, `:4741` | 2e-4 relative (`:4765`); the rule 3e-3 (`:4768`) | 7.4e-5 to nearest, 3.1e-4 toward zero, 9.0e-4 with allowances (Block K4) | the rule's 0.29% | yes, "about 1.2e-4", under the floor (L1-K02) | tight: 2.7× to nearest, 0.65× toward zero; the 256-step sum repeats the rule in f64, the 20,000-step sum is independent of it |
| `sky_transmittance_uv`, `sky_transmittance_radius_and_zenith_cosine` | `sky_transmittance_coordinates_round_trip`, `:4782` | 2e-4 in the coordinate (`:4810`, `:4838`), 1e-3 km (`:4816`) | 2.1e-5 and 6.2e-4 km toward zero; 5.2e-3 and 3.0e-3 km with allowances (Block K5) | none | yes, "about 1e-4" and 5e-4 km (L1-K02) | loose, 10×, and tight, 1.6×, under correct rounding; the floor exceeds both under the allowances; round trip, with an independent radius |
| `sky_view_uv`, `sky_view_zenith_and_azimuth_cosines` | `sky_view_coordinates_round_trip_with_the_horizon_across_the_middle`, `:4854` | 2e-4 (`:4880`); 1e-3 at the horizon (`:4893`) | none: `acos` may be 4096 ULP off, 4.9e-4 rad | none | yes, and it says that no floor is this tight | unexplained by the specification, as the comment admits: it asks more of an adapter than WGSL does |
| `sky_azimuth_cosine` | `sky_azimuth_cosine_measures_about_up_and_takes_one_when_vertical`, `:4909` | 1e-6 (`:4935`) | 2.4e-7 under any rounding, 1.19e-6 with allowances (Block K6) | none | yes, "under 1e-6", under the floor (L1-K02) | explained, 4×, under correct rounding; the floor exceeds it under the allowances; independent |
| `sky_sun_disc_luminance`, `sky_camera_radius` | `sky_sun_disc_luminance_spreads_the_solar_constant_over_the_disc`, `:4948` | 1e-5 relative (`:4974`); the radius exact | about 1e-7 where naga folds the sine; a runtime sine's 2⁻¹¹ absolute allowance would be a fifth of the value (Block K7) | none | in words only, no figure (L1-K04) | loose, about 100×; independent: the solid angle in closed form |
| `sky_aerial_perspective_slice_distance`, `sky_aerial_perspective_depth_and_weight` | `the_aerial_perspective_lookup_finds_each_slice_at_its_texels_centre`, `:4996` | 1e-6 relative (`:5019`), 1e-6 absolute (`:5041`) | 0 for exact squares under correct rounding, 1.9e-6 relative with allowances; the near share 1.2e-7 and 7.2e-7 (Block K8) | none | yes, "about 2e-7", under the floor (L1-K02) | loose under correct rounding; the floor exceeds the first constant under the allowances; independent |
| `sky_screen_uv` | `the_aerial_perspective_volume_holds_a_points_ray_at_its_screen_coordinates`, `:5054` | 1e-6 (`:5086`) | 6.0e-8 with allowances | none | yes, named without a figure | loose, 17×; independent of the lookup, as it checks against the texel's centre |
| `sky_through_air` | `the_air_between_keeps_its_share_of_a_surface_and_adds_its_own`, `:5099` | 1e-6 relative (`:5123`); exact with no air | 2.0e-7 under any rounding | none | yes, "about six roundings" | explained, 5×; the expected value repeats the formula in f64 |
| `packed_half3` | `a_colour_packed_as_fp16_comes_back_clamped_to_its_range`, `:2260` | 1e-3 on 1/3 (`:2271`); the rest exact | half an fp16 step at 1/3, 1.2e-4; a whole step, 2.4e-4, toward zero | none | no (L1-K04) | loose, 4 to 8×; independent |
| `multi_bounce` | `multi_bounce_follows_gtaos_fit_and_never_darkens_below_the_visibility`, `:686` | 4e-6 absolute (`:718`) | 7.4e-7 under any rounding (Block K9) | within 1e-6 on the M4 Pro | yes, "about 8 roundings of terms at most 4.8" | explained, 5×; its coefficients are eq. (33)'s as printed |
| the sun's and the sky's light at the ground | `the_sun_at_towns_33_degrees_reaches_the_ground_through_the_atmosphere`, `sky_pass.rs:339` | 1% on the sun, 1e-3 on 88,600 lx, 4% on the sky | the 256-step rule alone is 0.08% over; my own f64 sum gives 88,621 lx | the sky 2.8% on the M4 Pro | reasons given for each | explained; the sun is independent, the sky's 4% compares two outputs of one integrator (L1-K06) |
| the aerial perspective volume's transmittance | `the_aerial_perspective_volume_keeps_the_airs_transmittance_to_each_slice`, `sky_pass.rs:469` | 1e-3 | 2.6e-4 at slice 7 and 7.2e-4 at slice 31, the march's steps and half an fp16 step | none | reasons given, no figure | tight, 1.4×; independent for transmittance; the light scattered in is checked for order only (L1-K06) |
| `sky_view_luminance` at a Probe's miss | `a_probe_ray_that_misses_holds_the_cameras_sky_in_its_direction`, `renderer.rs:4279` | 1e-3 relative | the sampler's filtering precision, which WGSL does not bound | 0.048% on the M4 Pro | the measured error, doubled | explained, 2×; it reads the table's own texels, so it pins the read and not the table |

The oracles of M6's Findings on tolerances now state their floors, so L1-S01, L1-S03 and L1-S04 of that audit are fixed (`shader_function_tests.rs:1930` onward, `:2406`, `:2533`).

#### Block K1: `sky_medium`

`atmosphere.wgsl:16-26`. At 60 km the two exponents are −7.5 and −50, so `exp`'s allowance of 3 + 2\|x\| ULP is 18 ULP, about 1.9e-6, on the Rayleigh term, which carries almost all of the extinction there. The exponent's own division adds up to 1.2e-6. The largest error met is 2.9e-6 relative. At the ground it is 4.4e-7 and at 25 km 1.3e-6.

#### Block K2: the phase functions

`atmosphere.wgsl:28-38`. At μ = 1 and g = 0.8 the sum 1 + g² − 2gμ is 0.04, a difference of terms near 1.6, so one rounding of 6e-8 there is 1.5e-6 relative and the power 3/2 makes it 2.2e-6. With the other roundings the peak is 3.27e-6 off under round to nearest alone. The midpoint rule over 4,096 steps gives 1 − 1.55e-5 for the Mie integral in f64.

#### Block K3: the ray crossings

`atmosphere.wgsl:42-69`. The discriminant is r²(μ² − 1) + R², a sum near 4.05e7 km² whose rounding step is 4 km². At r = 6361 km and μ = −0.05 its root is about 297 km, so 4 to 7 km² of error is 7 to 12 m of distance. The comment's own 8 km² gives 13 m there, not 2 m. The other cases stay within 3.4 m.

#### Block K4: `sky_optical_depth`

`atmosphere.wgsl:71-90`. Each step's radius is near 6,360 km, where f32 steps by 0.49 m, against a Mie scale height of 1.2 km: each sample's density is off by up to 4e-4 under a directed rounding. To nearest the errors average out, 7.4e-5 at worst. Toward zero they share a sign, and all four cases from the ground exceed 2e-4: 2.71e-4, 2.63e-4, 2.56e-4 and 3.08e-4. The comment counts the products' roundings and leaves out the radius's.

#### Block K5: the transmittance table's coordinates

`atmosphere.wgsl:96-126`. On the ground's row the radius returns from √(ρ² + R²) with R² = 4.04e7 km². A square root 4.5 ULP off moves it 2 to 3 m, and ρ = √(r² − R²) turns 3 m near the ground into about 6 km of the horizon's 1,132 km, 5e-3 of the coordinate. Under a correctly rounded root the same chain gives 2.1e-5.

#### Block K6: `sky_azimuth_cosine`

`atmosphere.wgsl:169-176`. A dot of two components over a product of lengths, taken with a root and a division at their allowances: 1.19e-6 at a cosine near 1.

#### Block K7: `sky_sun_disc_luminance`

`atmosphere.wgsl:178-186`. The half angle's sine is a constant expression, which naga 31.0.1 folds in Rust's f32, so the disc's figure is 4.5e-8 off f64's. The disc's luminance is 1.968e9 cd/m².

#### Block K8: the slice lookup

`atmosphere.wgsl:192-215`. The slices' ends are exact squares over 32, so a correctly rounded root returns each centre exactly. With the root's 4.5 ULP, the divisions' 2.5 and the final sum, the coordinate is up to 1.9e-6 off.

#### Block K9: `multi_bounce`

`shading.wgsl:272-277`. Horner's form with terms of at most 4.7951: 5.0e-7 to nearest and 7.4e-7 under any rounding.

### Registry keys

| File | Keys | Verdict |
|---|---|---|
| `src/render/shaders/atmosphere.wgsl` | `bruneton-2017-reference-code-licence`, `hillaire-2020-reference-code-licence` | hold: the header carries each repository, commit, licence and copyright; the coordinates are Bruneton's and the medium Hillaire's |
| `src/render/shaders/sky_tables.wgsl` | `hillaire-2020-multiple-scattering-lut` | holds: 64 directions, L₂ / (1 − f_ms), isotropic phase, read in the paper's §5.5; the row mapping is a `deviations.md` row |
| `src/render/shaders/sky_tables.wgsl`, `src/render/sky_pass.rs` | `hillaire-2020-aerial-perspective-volume` | holds for the size, the 32 km range and the mean transmittance in alpha, read in the paper's §5.4; the reference code's re-aimed voxel is not implemented (L1-K01) |
| `src/render/sky_pass.rs` | `hillaire-2020-earth-atmosphere` | holds: every constant compared with `SetupEarthAtmosphere`; the ground's albedo and the aerosols are ADR 0028's own |
| `src/render/sky_pass.rs` | `bruneton-2017-34f14e7-mie-from-optical-depth` | holds: extinction is the optical depth over the scale height, as the demo's lines do |
| `src/render/sky_pass.rs` | `kittler-darula-2014-luminous-solar-constant`, `nasa-earth-observatory-aerosol-optical-depth` | hold: both opened; 133.8 klx, and an optical depth under 0.1 for a crystal-clear sky |
| `src/render/sky_pass.rs` | `nasa-sun-apparent-diameter` | not re-verified: the archived page answered HTTP 503; the constant is half the entry's 1,919 seconds of arc |
| `src/render/shaders/shading.wgsl` | `gltf-2.0-fresnel`, `gltf-2.0-metal-and-dielectric-brdf` | hold: only the place of the citations in the comment changed |
| `src/render/shaders/shading.wgsl`, `src/render/shader_function_tests.rs` | `jimenez-2016-gtao-multibounce` | holds: the PDF opened, and the six coefficients are eq. (33)'s |
| `src/render/shaders/mod.rs` | `wgpu-types-30-ray-query-tracking` | holds: wgpu-types 31.0.1 on disk states the same rules; the key still names version 30 (Notes) |
| `src/render/bind_groups.rs` | `wgpu-31-bind-tlas-per-flush`, `wgpu-31-submit-tlas-dependencies`, `wgpu-pr-9835` | hold: the first two are verbatim in wgpu-core 31.0.1, and the change of the third is merged upstream |
| `src/render/readback.rs` | `wgpu-31-submit-maintains` | holds: verbatim in wgpu-core 31.0.1's `queue.rs` |
| `src/render/shader_function_tests.rs` | `msl-4.1-rounding`, `vulkan-glsl-std-450-precision`, `wgsl-2026-float-accuracy` | hold as the floors' sources; L1-K02 lists where a floor taken from them is stated too low |
| `src/render/shader_function_tests.rs` | `kuenlin-2024-snowdrop-probe-sampling`, `majercik-2019-ddgi-chebyshev-contrast`, `majercik-2021-ddgi-probe-relocation-listing`, `nvidia-rtxgi-f33e496-relocated-probe-sampling`, `nvidia-rtxgi-f33e496-relocation-crossing`, `nvidia-rtxgi-f33e496-relocation-front-face-gate` | fall in Probes and contact |
| every other file of my half | the 51 other keys cited | carry M6's verdict by reference: no line citing them changed in scope |

My files cite 77 distinct keys. 25 sit on lines changed in scope, and I read one more, `wgpu-pr-9835`, again. Of those 26, 19 hold, one of them with L1-K01 against it, one I could not open, and 6 fall in Probes and contact. The other 51 carry M6's verdict.

### Findings

| id | claim | severity | where | evidence | expected | verifier | placement |
|---|---|---|---|---|---|---|---|
| L1-K01 | A surface just under or just above the horizon takes too little haze, because each ray of the aerial perspective volume stops at the planet's ground and the lit pass filters between a row of texels that stopped short and one that did not: on `world` frame 1500 the ground 36 km off keeps 0.26 of its light where the engine's own air leaves 0.05. | image: `tests/goldens/metal/world-frame-1500.png`, up to 11 8-bit steps in blue on the eight rows of ground under the horizon, about 4 to 36 km off | `src/render/shaders/sky_tables.wgsl:242`, `:68`; `src/render/shaders/sky_draw.wgsl:37-42` | Block L1-K01: a port of the shaders reproduces the Golden's rows within one step through the volume, and a straight march to each point does not | each voxel holds the air up to its slice's distance, or, under the ground, is re-aimed at the ground as Hillaire's `RenderCameraVolumePS` does [ref:hillaire-2020-aerial-perspective-volume], so a fragment reads the air "at its own distance from the camera" (ADR 0028, A1) | `confirmed`: `image` holds. I ported the medium, the tables, the volume and its lookup in f64 from the WGSL. Through the volume, the port gives the Golden's medians on rows 76 to 82 of `tests/goldens/metal/world-frame-1500.png` within one 8-bit step. A straight march gives [123, 130, 138] on row 76, where the Golden has [116, 131, 128]. I opened the Golden beside a corrected copy: the ground meets the sky in a crisp greener line that the correction melts away, subtle but visible at native resolution. Hillaire's `RenderCameraVolumePS` at the cited commit does move a voxel under the ground onto it, aim the ray again and march to it; his paper says nothing of the case. ADR 0028 defines the volume as the light and air "in between the camera and a point" and records no exception, and neither `docs/audit/deviations.md` nor `scripts/cycles-reference/DIFFERENCES.md` has one. The message of `6c881ce8` decides it on purpose, but on the premise that no M7 camera meets the case, which `world`'s does. One figure to correct: 0.05 is the air at the volume's 32 km end; the air to the ground 36 km off leaves 0.033. The `town` figures hold in my port as well (0.50 to 0.54 of the haze at a wall's base from 500 m to 2 km), and no Golden shows them. | fix, in #1485 |
| L1-K02 | Five of the sky's oracles assert to a constant that a conforming backend's error can exceed, and each states a WGSL floor below the real one. | drift; load-bearing for the oracles: a conforming backend may fail the test while the function is correct; the floor is 1.15 to 26 times the constant | `src/render/shader_function_tests.rs:4685-4687`, `:4722`; `:4738-4739`, `:4765`; `:4778-4780`, `:4810`, `:4816`; `:4905-4906`, `:4935`; `:4993-4994`, `:5019` | Block L1-K02 | each constant at or above its floor, with the floor stated as the specifications give it, or a comment that says it asks more than they do, as the sky-view oracle's does | `confirmed`: I re-ran the five tests' inputs through an f32 emulation of my own, with either rounding at each operation and WGSL's allowances for division, roots and `exp`. The largest errors against the constants: ray crossings 11.6 m against 10 m; optical depth 1.2e-3 against 2e-4, and 3.1e-4 with every operation rounded toward zero, which Metal's specification permits; transmittance coordinate 5.3e-3 against 2e-4, and the row's radius 3.0 m against 1 m; azimuth's cosine 1.3e-6 to 1.5e-6 against 1e-6; slice lookup 2.7e-6 against 1e-6. Each passes at round to nearest. Each comment's stated floor is below these. It is the class of M6's L1-S04, `drift`, load-bearing for the oracles. | fix, in #1488 |
| L1-K03 | Three comments beside the sky's oracles give figures the arithmetic does not: the medium's floor "about 1e-6" is 2.9e-6, the phase peak's "under 2e-6" is 3.3e-6, and the horizon's dip a metre up, "5.4e-4 rad", is 5.6e-4. | drift; not load-bearing: each constant still sits above its floor, and a reader who tightens one to the stated figure is misled | `src/render/shader_function_tests.rs:4605-4607`, `:4636-4637`, `:4847` | Block L1-K03 | "about 3e-6", "about 4e-6" and "5.6e-4 rad" | `confirmed`: Recomputed: the medium at 60 km reaches 3.4e-6 when `exp` takes its full 3 + 2\|x\| ULP, 18 ULP at the Rayleigh exponent of −7.5, against "about 1e-6"; the Mie peak is off by 3.3e-6 at round to nearest already and by 4.7e-6 with the allowances, against "under 2e-6"; and √(2 / 6,360,000) is 5.61e-4 rad, against "5.4e-4". The constants, 1e-5 for the first two, stay above. With the allowances in full the two floors are best written "about 4e-6" and "about 5e-6". | fix, in #1488 |
| L1-K04 | The oracles of `packed_half3` and `sky_sun_disc_luminance` give no figure for their tolerance's WGSL floor, which M7's spec asks of each new oracle. | drift; not load-bearing: 1e-3 is 4 to 8 times fp16's step at 1/3, and 1e-5 about 100 times the disc's error | `src/render/shader_function_tests.rs:2257-2271`, `:4943-4945` | Block L1-K04 | a floor beside each constant: 2.4e-4 for the first, about 1e-7 for the second with naga's folding named | `narrowed`: Rewritten: "The oracle of `sky_sun_disc_luminance` names what floors its tolerance, WGSL's sine and division, and gives no figure, which M7's spec asks of each new oracle." `drift`, not load-bearing. `packed_half3` is the same line L1-P04 files and is kept there. The sine of half the disc's angle is 2.33e-3, and WGSL allows a runtime sine 2⁻¹¹ absolute, a fifth of it, so the 1e-5 holds only because both operands are constants that are folded before the adapter sees them, as the reader says. | fix, in #1488 |
| L1-K05 | The docs of `ambient_illuminance` in Rust and in WGSL call it the scene's ambient illuminance, while on a frame with a sky the sky pass overwrites it with the sky's illuminance on level ground. | drift; not load-bearing: a reader of the uniform takes a constant of the scene for the light that `town`, `world` and `house` are lit by | `src/render/uniforms.rs:1-6`; `src/render/shaders/common.wgsl:182-185`; `src/render/renderer.rs:121-123` | Block L1-K05 | "the scene's ambient illuminance, or, on a frame with a sky, the sky's on level ground, which the sky pass writes" | `confirmed`: `src/render/uniforms.rs:1-6` and `src/render/shaders/common.wgsl:181-185` call the field the scene's ambient illuminance, and `SkyPass::record` copies the sky's illuminance over it on a frame with a sky (`src/render/sky_pass.rs:279-286`). `src/environment/mod.rs:8-16` says so, which shows the intent. `drift`. The same pass overwrites the first light's intensity, so the group docs that say the CPU writes the lights (`src/render/bind_groups.rs:148`, `:720`) want the same words in the same fix. | fix, in #1485 |
| L1-K06 | No test compares the sky's scattered luminance with a number from outside the engine, so an error in the scattering integral that was there when it was written passes every one, and a later one is met by a run of `house` and by no oracle. | correctness: M7 story 23, and the spec's Testing Decisions, which name "the sky's transmittance and scattering"; four functions without an oracle, no wrong value shown | `src/render/shaders/sky_tables.wgsl:54-124`, `:132-164`, `:216-237`; `src/render/sky_pass.rs:339`, `:469`; `tests/house.rs:207` | Block L1-K06 | an oracle that integrates single scattering along one ray in f64, and one that checks a multiple-scattering texel against its series, each with its floor | `confirmed`: `correctness`, a story's clause unmet with no wrong value shown, as M6's L1-T01 was classed. M7's spec, Testing Decisions, asks oracles for "the sky's transmittance and scattering". I searched `src` and `tests`: `integrate_scattered_luminance` and the three stages built on it appear in no oracle. I read what does touch their output: the 4% check at `src/render/sky_pass.rs:339` compares two results of the same integral, the volume's test at `:469` asks of its light only that blue pass red and that it grow, the miss's test at `src/render/renderer.rs:4279` compares with the table itself, and `tests/house.rs:207` holds figures read from the engine, which cannot show an error present when they were read. A common factor of 2 passes the first three. The phase functions, the medium and the optical depth, which the integral is built from, are under oracles. | fix, in #1488 |

#### L1-K01

**Mechanism.** `build_aerial_perspective` marches each texel's ray to its slice's distance, but `integrate_scattered_luminance` cuts the march at the ground (`let march_length = min(ray_length, distance_limit)`, `sky_tables.wgsl:68`), and the comment at `:242` says so. A row of the volume's texels whose rays point under the horizon therefore holds, in every slice past its ground hit, only the air up to that hit. The volume has 32 rows over the target's height, so a surface near the horizon is filtered between the row below, which stopped early, and the row above, which did not. The filtered transmittance is too high and the filtered light scattered in is too low. The same filtering reaches walls that stand just above the horizon.

**What the source does.** Hillaire's reference code, `Resources/RenderSkyRayMarching.hlsl` at commit 183ead5, `RenderCameraVolumePS`, which I downloaded and read, says "If the voxel is under the ground, make sure to offset it out on the ground." It moves the voxel onto the ground, aims the ray at it again and marches to it, so a row under the horizon still holds the air of its slice's distance.

**What the project recorded.** Neither `docs/audit/deviations.md` nor `scripts/cycles-reference/DIFFERENCES.md` has a row for it. The message of `6c881ce8` made the call: "Hillaire's code lifts texels under the ground back onto it instead. No M7 camera looks at the ground from below the volume's rays." `world`'s camera at frame 1500 stands 60 m up, pitched 13.5° down over flat ground that runs to the horizon, so it does meet the case. `e07bd154` then raised the aerosols' optical depth from 0.0053 to 0.1, which is what makes the loss visible.

**Evidence.** I ported the medium, the transmittance table, the multiple-scattering table, the volume, its lookup and the GT7 display transform to C and Python in f64. No engine ran. The ground's own luminance, [4240, 9372, 2535] cd/m², is fitted from rows 96 to 99. The Golden's column is the median of columns 178 to 202 of the 640×360 image. "T read" is the transmittance the lookup returns and "T exact" the one a straight march to the point gives.

| Row | Distance, m | T read | T exact | Golden | Port, through the volume | Port, straight march |
|---|---:|---:|---:|---|---|---|
| 76 | 36,156 | 0.258 | 0.048 | [116, 131, 128] | [116, 131, 128] | [123, 130, 137] |
| 77 | 15,992 | 0.419 | 0.211 | [110, 131, 120] | [110, 131, 120] | [117, 130, 131] |
| 78 | 10,263 | 0.543 | 0.366 | [106, 132, 113] | [106, 131, 112] | [111, 130, 123] |
| 79 | 7,554 | 0.620 | 0.477 | [104, 132, 107] | [103, 132, 107] | [108, 131, 117] |
| 80 | 5,975 | 0.667 | 0.556 | [102, 132, 103] | [102, 132, 103] | [105, 131, 112] |
| 81 | 4,942 | 0.695 | 0.615 | [101, 132, 101] | [101, 132, 101] | [103, 132, 107] |
| 82 | 4,212 | 0.711 | 0.661 | [101, 132, 100] | [100, 132, 100] | [102, 132, 104] |
| 84 | 3,252 | 0.734 | 0.726 | [100, 132, 98] | [100, 132, 98] | [100, 132, 98] |

With Hillaire's re-aimed voxels in the same port, T on rows 76 to 81 is 0.056, 0.222, 0.374, 0.483, 0.560 and 0.618, within one to two 8-bit steps of the straight march.

**Reach beyond that image, by the port alone.** At `town`'s street camera (1.7 m up, level, the sun at 33.3°) the haze at the horizon is 0.50 to 0.54 of what it should be between 500 m and 2,000 m. At 1 km a wall's base reads T 0.951 where the air leaves 0.904. A shaded wall 900 m off reads [25, 28, 33] instead of [30, 33, 39] at 2 m up, and the two agree from about 17 m up. I saw this in no Golden, so the severity rests on `world`'s.

**Why no test met it.** `the_aerial_perspective_volume_keeps_the_airs_transmittance_to_each_slice` (`src/render/sky_pass.rs:469`) stands 2 km up and reads a near-level ray, which never reaches the ground inside the volume.

**The run that would settle it.** Capture `world` at frame 1500 with a volume that lifts its texels to the ground, beside the Golden.

#### L1-K02

I ran each function's operations in f32, outside the engine, at the tests' own inputs (Blocks K3 to K6 and K8). "Any" is the largest error when each operation may round either way. "Allowances" adds what WGSL grants `sqrt`, division and `exp`.

| Oracle | Constant | Stated floor | Toward zero | Any | Allowances |
|---|---:|---:|---:|---:|---:|
| ray crossings, ground from (6361 km, −0.05) | 10 m | 2 m | 8.7 m | 11.5 m | 11.6 m |
| optical depth, from the ground | 2e-4 | 1.2e-4 | 3.1e-4 | 2.7e-4 | 9.0e-4 |
| transmittance coordinate | 2e-4 | 1e-4 | 2.1e-5 | 2.3e-5 | 5.2e-3 |
| transmittance row's radius | 1 m | 0.5 m | 0.62 m | 0.67 m | 3.0 m |
| azimuth's cosine | 1e-6 | 1e-6 | under 1e-7 | 2.4e-7 | 1.19e-6 |
| slice lookup, relative | 1e-6 | 2e-7 | 0 | 0 | 1.9e-6 |

The optical depth is the strongest case, since Metal's specification permits rounding toward zero [ref:msl-4.1-rounding] and all four rays from the ground then exceed the constant. The ray crossing needs mixed rounding directions, and the last four rows need a root or a division as loose as WGSL allows. Under round to nearest every one of the five tests passes in my port. M6's audit filed the same defect for the Probe map's coordinates, as its L1-S04.

#### L1-K03

The medium's comment counts "two exponentials of about 3 ULP each", while the allowance is 3 + 2\|x\| ULP and the Rayleigh exponent at 60 km is −7.5, so 18 ULP (Block K1). The phase's comment counts ten roundings and leaves out the amplification of 1 + g² − 2g, which is 0.04 (Block K2). A metre above a 6,360 km sphere the horizon dips √(2/6,360,000) = 5.61e-4 rad; from the f32 radius nearest 6360.001 it is 5.54e-4. The comment's level coordinate, 0.4907, agrees with the right dip.

#### L1-K04

M7's spec says of each oracle for a new or changed shading function: "Each states its tolerance's WGSL floor beside the constant". `36b72679` added the first test with none. The second's comment says that "WGSL's sine of the half angle and the division floor it", with no figure. A runtime sine is allowed 2⁻¹¹ absolute, a fifth of this sine's 2.3e-3, so the assertion rests on naga's folding, which the comment does not say.

#### L1-K05

`prepare` uploads the scene's ambient term, and `SkyPass::record` then copies the sky's illuminance over it (`src/render/sky_pass.rs:280-287`), since `fec05de9`. The comment on `RenderSwitches::probes` has the same gap: with the Probes off, a surface under a sky takes the sky's illuminance and not the scene's constant.

#### L1-K06

`integrate_scattered_luminance` and the stages `build_multiple_scattering`, `build_sky_view` and `build_sky_lighting` have no oracle. I searched `src` and `tests` for each name; the Rust code holds only the pipelines' entry points. What the tests check of their output is the following.

- `sky_pass.rs:339` compares the sky's illuminance with the sky-view table's sum, within 4%. Both come from `integrate_scattered_luminance`.
- `sky_pass.rs:469` checks the volume's transmittance in f64. Of its light it asks only that blue pass red and that it grow with distance.
- `renderer.rs:4279` compares a Probe ray's miss with the table's own texels.
- `tests/house.rs:207` holds the open yard's Probe to a sky of [15,237, 17,616, 24,019] lx, within 10%, 7% and 4%. The message of `e07bd154` says that these figures were "read from the sky pass on the M4 Pro". They catch a later change of scale, after a capture of 119 frames of `house`, and not an error the sky pass had when they were read.

A concrete case: a factor of 2 on the scattered luminance doubles both sides of the 4% check, keeps blue over red, and keeps the miss equal to the table, so the first three pass. Only the `house` run and the Goldens would then move, which are the renders that story 23 wants an oracle to come before. The comparison with Cycles in ADR 0028 is an independent check of the scale, but it is a measurement of the prototype and no test. I found no such error: I compared the phase functions, the series and the units with Hillaire's code by reading. My port reproduces `world`'s Golden (L1-K01), but it is a port of the same code, so it shows no independence.

### Notes for the verifier

- **Horizon haze in `town`.** The half-strength haze that L1-K01 gives for `town`'s street camera is my port's prediction. A capture of `town` with the volume's texels lifted to the ground, beside the Golden, would settle whether it shows.
- **Precision near the ground.** The ground test of a ray agrees with f64's from 1 m to 400 m up. The distance to the ground is off by up to 41% of 1.4 m at an altitude of 1 m, and by 8% or less above about 8 m. The air over those distances is negligible, so I file nothing.
- **The ground lit by the sun alone.** The known defect of the planet's ground in the sky's tables sits at `src/render/shaders/sky_tables.wgsl:117-122`. I did not refile it.
- **A lost first upload.** The sky's uniform is written with the frame's other uploads. If the first frame's upload were refused, the stages would run on a zeroed matrix. I found no path that does this; a test that refuses the first upload would settle it.
- **No resize test with a sky.** The two resize tests (`src/render/renderer.rs:1372`, `:1416`) draw frames without a sky. The sky's tables have fixed sizes and no target group holds a stale view by my reading, so this is a gap in cover and not a defect.
- **The `indirect` buffer view.** It still draws the sky behind the surfaces, and leaves the haze off them (`src/render/shaders/main.wgsl:463-468`). The usage text does not say so.
- **Who writes the lights.** The docs of the `FROXEL` and light count groups say that the CPU writes the light buffer. On a frame with a sky the GPU also writes the first light's intensity. The `Writer` mark only decides whether a Rust twin of the layout is checked, so it is right as it stands.
- **A registry key's version.** `wgpu-types-30-ray-query-tracking` is cited by a build on wgpu 31. The rules read the same in 31.0.1.
- **ADR 0028's error table.** The clause of the prototype's errors was measured before the aerosols' optical depth rose to 0.1, and I found no later measurement. It belongs to the source check.
- **`6c881ce8`'s message.** It says that no M7 camera looks at the ground from below the volume's rays. `world`'s frame 1500 does (L1-K01).
- **M6's Findings in my files.** L1-S01 to L1-S04 are fixed. L1-S05 sits in the Probes' half; `src/render/shaders/probe_schedule.wgsl:5-6` now states the condition it lacked.
- **The `probes` Budget.** It rose in scope from 134,217,728 to 201,384,552 bytes (`bench/budgets.json:18`). ADR 0013's clause on it falls in Probes and contact.
- **What I could not open.** The NASA sun fact sheet, through the Internet Archive, answered HTTP 503.

### Counts

| Severity | Findings |
|---|---|
| `image` | 1 (L1-K01) |
| `budget` | 0 |
| `correctness` | 1 (L1-K06) |
| `drift` | 4 (L1-K02, L1-K03, L1-K04, L1-K05) |
| `health` | 0 |

115 clause rows: 94 hold, 2 are broken (both L1-K01), 1 is broken and known (L1-S04 of the M5.5 audit), 13 fall in another module, 3 are not applicable and 2 are not judged. By ADR they are 12 of 0013, 8 of 0015, 38 of 0019, 14 of 0023 and 43 of 0028. 10 story rows: 5 hold, 2 are broken (L1-K01, L1-K06) and 3 fall in another module. 16 oracle rows. 77 registry keys: 26 read again, of which 19 hold, one could not be opened and 6 fall in Probes and contact, and 51 carry M6's verdict.

## Spec stories no section judged

M7's spec has 42 stories; the two sections judge the 16 this code carries or
hands on. The report session judged two more, and the rest have nothing
under `src/render`.

| Story | Verdict | Where |
|---|---|---|
| M7 story 30, refusals in Bench records | holds for what the code owes it: the static TLAS counts the static Instances it had no room for apart from the small ones it leaves out, and prepare those of the dynamic TLAS and the bends; the records fall in tooling | `src/render/ray_scene.rs:128-130`; `src/render/prepare.rs:621-626`; `src/bench/counters.rs:107-109` |
| M7 story 36, `crowd`'s dotted line at a simplified LOD | holds: the culling pass gives a Shadow proxy the most LOD error the LOD threshold allows where it stands, which the shadow ray's tolerance reads, so a figure's own proxy no longer shades it; a State test and a cook test hold it | `src/render/shaders/culling.wgsl:302-310`, `:437-448`; `src/render/renderer.rs:2335`; `src/scenes/mod.rs:1900` |
| M7 stories 1, 2, 3, 5, 39, 40, 41 | the owner's process and documents | |
| M7 stories 6, 7, 10, 11, 13, 14, 15 | fall in scenes, cook and assets, unread here | |
| M7 stories 19, 20, 21, 27, 28, 32, 34, 37, 38, 42 | measurements, exits and tooling, unread here | |

## The verifier's rulings

In the verifier's own words. It reopened every Finding, every row marked
`broken` or `unexplained`, each reader's Notes, every tenth clause row and
every ADR 0020 row on the contact term, Probe relocation, the lookup box and
the static TLAS cull, and read the frame's recording for what falls between
the two sections. It filed no Finding of its own.

### Clause, story and oracle rows reopened

- **ADR 0028, "an aerial perspective volume (32×32×32 ...)"** (sky and Renderer): `broken` stands, by L1-K01.
- **ADR 0028, A1, "`world` draws its flat ground past that, and the lit pass hazes it"** (sky and Renderer): `holds`, moved from `broken`. The clause says only that the ground past the View distance is hazed, and it is; that the haze is too thin breaks the volume's own clause above.
- **ADR 0019, the LOD's error scale and bounding sphere** (sky and Renderer): `broken, known` stands. `instance_scale` still takes the longest column (`src/render/shaders/culling.wgsl:269-292`), the function is unchanged, and the M5.5 audit's L1-S04 keeps it for the day an Instance is sheared.
- **M7 story 17, far blocks fade with distance** (sky and Renderer): `holds`, with L1-K01 against it, moved from `broken`. The story asks that far blocks fade, and they do; that a wall's base takes about half its haze near the horizon rests on two ports and no image.
- **M7 story 23, the sky's shading functions under oracle tests** (sky and Renderer): `broken` stands, by L1-K06, for the scattering integral and the stages built on it.
- **The oracle row of `sky_view_uv` and `sky_view_zenith_and_azimuth_cosines`** (sky and Renderer): `explained`, moved from `unexplained`. The comment says that no floor is this tight, cites the specification's allowance for `acos`, and gives what the assertion asks of an adapter instead. Its 6e-6 rad agrees with mine: a step of 1e-3 in v at the horizon is a zenith error of 6.3e-6 rad.
- **The registry row `ward-heckbert-1992-translational-gradient`** (Probes and contact): `broken` stands, narrowed. The code follows equation (4) up to 2 spacings and departs from it past them, and `docs/audit/deviations.md` does not record that (L1-P01).

### The frame's order, between the two sections

**The seam.** I read `src/render/renderer.rs`'s `upload`, `render`, `resize` and `BoundTargets::new`. The order is: bends and TLAS builds, culling phase one, Froxels, depth pre-pass, depth pyramid, culling phase two, then with shadow rays on phase two's depth, the shadow mask and the contact pass, then the sky pass, the lit pass, tonemapping and the Probe update.

- **What runs before the sky pass** reads nothing the sky pass writes: the Froxel pass reads point lights and the shadow mask the lights' directions, ranges and counts, never the sun's intensity.
- **What runs after it**, the lit pass and the Probe update, reads the sun's intensity, the ambient term and the tables of the same frame.
- **First frame:** no Cascade is filled, so the lookup gives the sky's ambient term. A frame whose uploads are lost updates no Probe, and the next frame rewrites the tables.
- **Resize:** every group that reads a target is made again with the targets. The sky's tables and the Probes' textures have fixed sizes, and no group of theirs reads a target.
- **Fast travel:** `reset` empties every Cascade, and no update counts as filling one until the bound static TLAS traces the arrival's Frame data.
- **Switches off:** without shadow rays or without the contact term, `CONTACT_TERM` is false and the lit pass does not read the target nothing wrote. Without the Probes, the surface takes the ambient term. Without a sky, the haze has weight 0 and a Probe's miss reads the scene's ambient term.

### Notes ruled

| section | note | ruling |
|---|---|---|
| Probes and contact | M6's Findings in my files | stays a Note: a record that they are fixed. |
| Probes and contact | The two stale rows the source check left | stays a Note: `CascadePlace::about` rounds to the nearest whole spacing as its doc says, so nothing is open. |
| Probes and contact | What the convergence tests hold | stays a Note: ADR 0020 names no statistic, so no clause is broken. The ADR's "at least 91%" could say which it is when that paragraph is next edited. |
| Probes and contact | Contact term at a multisampled edge | stays a Note: ADR 0020 asks for the term at one pixel in each 2×2 on indirect light, and the pass's doc says it holds the visibility of the pixel's nearest surface (`src/render/contact_pass.rs:1-3`). |
| Probes and contact | Contact term, a negative base | stays a Note: the sum over nine slices nears 0 only where every slice's horizons both close on the view direction. With h the angle left open, a slice facing the camera gives about h², and the nearest sample, 1.3 pixels off, keeps that above f32's rounding except for a surface about a metre from the camera, closed in on all sides. XeGTAO has the same form. |
| Probes and contact | Contact term and metals | stays a Note: `ambient_luminance` treats a metal's rough specular as the base colour's diffuse by design, under an oracle that says so. |
| Probes and contact | A sheared Instance's sphere | stays a Note: it is the assumption of the known M5.5 defect L1-S04. The longest column can fall short of the largest stretch by √3 at most, but `src/transform/mod.rs:20-23` says that no hierarchy here shears. It belongs beside that defect's line, to be revived with it. |
| Probes and contact | The belonging of a Probe that has just moved | stays a Note: the order is as the reader says, since `classify_probes` runs before the blends. It lasts from one update of a Probe to its next, during its first five, and ADR 0020 names a Probe's entry into a Cascade without lag as something the Probes do not promise. |
| Probes and contact | The optimizer's five iterations | stays a Note: a Probe outside the filled box starts its count again, which gives it more iterations and never fewer. |
| Probes and contact | Fast travel and the small-Instance judgement | stays a Note: ADR 0020 states the limit for a camera that jumps, and updates at a hysteresis of 0.1 replace what the first ones held. |
| Probes and contact | The ground's light past the Cascades | stays a Note: ADR 0020 decides that a surface past the last Cascade takes the sky light alone, and `DIFFERENCES.md` records what it costs. |
| Probes and contact | Resize | stays a Note: I read `target_groups` and `BoundTargets::new`, and it holds. |
| Probes and contact | What I could not confirm | stays a Note, settled: I downloaded both sources. Snowdrop's listing has the trilinear, wrap, squared wrap and crush terms the entry quotes, and Tabellion and Lamorlette's section 4.3 has the offset sentence. |
| sky and Renderer | Horizon haze in `town` | a run needed, listed below. It decides only whether L1-K01's reach includes `town`, not its verdict. |
| sky and Renderer | Precision near the ground | stays a Note: the discriminant sums squares near 4e7 km², whose f32 step is 4 km², and that over the planet's diameter is about 0.3 m of distance, over which the air is negligible. |
| sky and Renderer | The ground lit by the sun alone | stays a Note: a known open defect, not refiled. |
| sky and Renderer | A lost first upload | stays a Note: a staging slot that fails to map could cause it, and `render` handles it by updating no Probe. No Instance is drawn on such a first frame, and the next frame rewrites the tables and the lights. |
| sky and Renderer | No resize test with a sky | stays a Note: a gap in cover. No sky resource depends on the target's size. |
| sky and Renderer | The `indirect` buffer view | stays a Note: the usage text says "the light the Probes alone leave on a white Lambertian surface", which already excludes the haze. |
| sky and Renderer | Who writes the lights | stays a Note: the mark is right as it stands, and the group docs' wording is folded into L1-K05's fix. |
| sky and Renderer | A registry key's version | stays a Note: the key names the version its text was read in, and the rule is unchanged. |
| sky and Renderer | ADR 0028's error table | stays a Note: the ADR says itself that the table "was not measured again under the new air". |
| sky and Renderer | `6c881ce8`'s message | stays a Note: a commit message is not corrected, and its false premise is evidence under L1-K01. |
| sky and Renderer | M6's Findings in my files | stays a Note: a record that they are fixed. |
| sky and Renderer | The `probes` Budget | stays a Note: `bench/budgets.json:18` reads 201,384,552 as said, and the clause is the other section's. |
| sky and Renderer | What I could not open | stays a Note, settled: the archived NASA fact sheet opened for me and gives 1919 seconds of arc at 1 A.U., as the entry quotes. |

### Spot check

Every tenth clause row of each section, then every ADR 0020 row on the contact term, Probe relocation, the lookup box and the static TLAS cull. Where a row names a test, I checked the code and not that the test passes.

| section | row (ADR, clause) | reopened verdict |
|---|---|---|
| Probes and contact | 0020, "Direct light is Temporal class (a)" | holds: the shadow mask binds this frame's depth, normals and lights |
| Probes and contact | 0020, "by each point light a world-space Light grid lists at the hit" | holds: `probe_trace.wgsl:99-140` |
| Probes and contact | 0020, "leaves out only those written while it is full, which take the entries it frees" | holds: `left_out` is drained lowest slot first |
| Probes and contact | 0020, "skipped where the light adds nothing" | holds: a light the interpolated normal turns from is hidden with no ray |
| Probes and contact | 0020, the nearest sample turned from a point light while another faces it | holds: the ray starts from the first such sample |
| Probes and contact | 0020, "waits for the refits on the GPU through a Metal shared event" | holds: signalled by the refits' submission, waited on in the next |
| Probes and contact | 0020, "so a step moves none of those it keeps" | holds: a grid point is the middle of a cell of the Game world's grid |
| Probes and contact | 0020, "unless the two lie within 60° or the step would leave that half spacing" | holds |
| Probes and contact | 0020, "each moving at the rate the nearer of its two rays' hits sets" | holds up to 2 spacings, as marked, which the next clause states (L1-P01) |
| Probes and contact | 0020, the offset of 2⁻¹⁶ of the largest coordinate | holds |
| Probes and contact | 0020, "A hit takes light too from the point lights the Light grid lists" | holds |
| Probes and contact | 0020, "it weights the eight Probes around it by Snowdrop's weights, trilinear about their grid points" | holds, against the slides |
| Probes and contact | 0020, "out to 14 spacings from the camera along X and Z for the last Cascade" | holds: 15.5 less 1.5, with no lag |
| Probes and contact | 0020, "a ray's hit reads them in the same way, but out to 14 spacings from the camera itself" | holds |
| Probes and contact | 0020, "Ray queries are a required capability" | falls in gpu, as marked |
| Probes and contact | 0020, "A Settled frame's Probes are converged ..." | holds: 64 updates of each Cascade end the hold |
| Probes and contact | 0020, "at a hysteresis of 0.1 ... the finest updated in three frames of four" | holds |
| Probes and contact | 0020, "an identity per volume closes with the same comparison" | holds: one integer comparison |
| Probes and contact | 0020, "Visibility traced at shading time ... is not built" | holds: no lookup part traces a ray |
| Probes and contact | 0020, "a worker thread takes the static Instance changes the spare lacks" | holds |
| Probes and contact | 0020, "a freed slot waits, with no Mesh, until the static TLAS that rays trace no longer names it" | holds |
| Probes and contact | 0020, "scales indirect light" | holds: the term multiplies `indirect` alone, before the haze |
| Probes and contact | 0020, "a probe ray asks it for the nearest hit, a shadow-mask ray for the nearest and then any" | holds |
| Probes and contact | 0003, "and is taken again once the static TLAS that rays trace holds every static change up to the frame that freed it" | holds |
| Probes and contact | 0003, "On the frame after the Mesh or Material pool frees an entry, prepare writes again ..." | holds |
| Probes and contact | 0008, "Nothing the image depends on reads screen-space history" | holds for the contact pass and the Probe update |
| Probes and contact | 0016, "Frame data (ADR 0004) is an owned, `Send` value" | holds: asserted at compile time |
| Probes and contact | 0020, static TLAS: "it holds exactly the static Instances ..." | holds, with the cull |
| Probes and contact | 0020, cull: "it leaves out, too, each static Instance but a Far proxy's that is small for its distance" | holds: a Far proxy's slot has no verdict |
| Probes and contact | 0020, cull: "radius is under 0.01 of its distance ... less 192 m of slack, three Anchor cells" | holds for an Instance that is not sheared: kept within radius / 0.01 + 192 m |
| Probes and contact | 0020, cull: "Every one is judged again once the camera strays two Anchor cells from there" | holds: past 128 m |
| Probes and contact | 0020, cull: "its changes join the builds others start until the last share starts one" | holds |
| Probes and contact | 0020, cull: "a camera faster than that, or one that jumps, can stand nearer an Instance left out ..." | holds: a new judgement starts at slot 0 and keeps `changed` |
| Probes and contact | 0020, "so the camera adds less than 4.9 mm to a shadow ray's offset" | holds: 320 m × 2⁻¹⁶ is 4.88 mm |
| Probes and contact | 0020, "rebuilt only when its static Instances change ... or the anchor moves" | holds, a judgement's end among the changes |
| Probes and contact | 0020, "What is drawn beyond the Load radius is lit by the same Probes ..." | holds: Far proxies are never judged |
| Probes and contact | 0003, "up to 8 frames and a build after a judgement ... has left its Instance out" | holds: `traced_through_by` answers from the oldest batch lacked |
| Probes and contact | 0003, "is the Instance the entry was built from or one with no Mesh, never another's" | holds: a freed slot forgets its verdict |
| Probes and contact | 0020, relocation: "from where DDGI 2021's optimizer moved each Probe" | holds |
| Probes and contact | 0020, relocation: "it keeps the offset while it stays in the Cascade" | holds: past 5 iterations the word is written back with the same offset |
| Probes and contact | 0020, relocation: "a hit on a Moving Instance moves none" | holds: the distance's lowest bit marks it, and the loop skips it |
| Probes and contact | 0020, lookup: the squared wrap and Chebyshev's bound, "both from where the optimizer moved it" | holds, two rows |
| Probes and contact | 0020, lookup box: "out to 12 from a centre that stays still until the camera strays 2 spacings from it" | holds |
| Probes and contact | 0020, lookup box: "so 10 to 14 from the camera" | holds: `follow` clamps the centre to the lag |
| Probes and contact | 0020, lookup box: "and 6 from the camera along Y" | holds: 7.5 less 1.5, with no lag |
| Probes and contact | 0020, lookup box: "a Cascade holding none whose eight Probes are not all among those that have stood in it for its last 8 updates" | holds: 16,384 Probes over 2,048 a frame are 8 updates, whose places `probes_also_in` intersects |
| Probes and contact | 0020, lookup box: "so the lag of the lookup boxes adds nothing to what a Probe holds" | holds |
| Probes and contact | 0020, relocation: "where the optimizer left a moved Probe still depends on the route" | holds |
| Probes and contact | 0020, "with each Probe's light carried from where the optimizer moved the Probe to the hit, before the self-shadow bias moves it" | holds: the bias is taken back off and the offset subtracted |
| Probes and contact | 0020, Fast travel: "reset as the Chunks' hold ends, filled once rays trace what it placed" | holds |
| Probes and contact | 0020, "past the last a surface takes sky light alone" | holds, times the contact term |
| Probes and contact | 0020, contact: "a class (a) contact term" | holds: the noise is a function of the pixel alone |
| Probes and contact | 0020, contact: "XeGTAO's spatial form at one pixel in each 2×2" | holds for the horizons; the filter is the engine's own (L1-P03) |
| Probes and contact | 0020, contact: "within the finest Cascade's spacing" | holds: 1 m |
| Probes and contact | 0020, contact: "contact darkening is missing beyond what a Material's occlusion Channel authors" and the two rows of limits | not applicable, as marked |
| sky and Renderer | 0013, "each capacity is its share of its kind's Budget at its real bytes per entry" | holds: the frame staging's share counts the sky's uniform |
| sky and Renderer | 0015, "`projection_matrix` ... is the one projection" | holds: the sky's inverse is of the camera uniform's own matrix |
| sky and Renderer | 0019, "Phase two's Instances draw into depth ..." | holds: the sky is drawn after them in either case |
| sky and Renderer | 0019, "each index packs a Meshlet record in its high bits ..." | holds |
| sky and Renderer | 0019, "the shadow mask pass rebuilds each pixel's position from it ..." | holds |
| sky and Renderer | 0023, "a `DirectionalLight` gives illuminance in lux ..." | holds: the sky pass writes lux |
| sky and Renderer | 0023, "Each Reference scene sets its EV100 by hand" | falls in scenes, as marked, and holds there |
| sky and Renderer | 0028, "each `Rgba16Float`, each written by a compute stage" | holds |
| sky and Renderer | 0028, "both stay in ADR 0023's units" | holds |
| sky and Renderer | 0028, the transmittance and multiple-scattering tables depend on no sun and no camera | holds: neither stage binds the uniform |
| sky and Renderer | 0028, "Rayleigh scattering, ozone and the Mie phase function stay his" | holds, against his code |

No row fails, so I opened no ADR's remaining rows.

### Runs taken after the verifier

The three runs the verifier names for L1-P01 and L1-K01, taken by the report
session on the Apple M4 Pro on 2026-12-25, on battery and beside
other sessions, so no timing is read from them. The engine is `edcebd8a`,
whose `src` is the frozen commit's, from a scratch build that replaces WGSL
text as it assembles each module; nothing of it is on `main`. Regions are
mean luminance over Cycles' at 2560×1440, in EV, read from the HDR view
against the renders of M7's closing gallery.

**L1-P01, the upper limit of `probe_edge_term` removed.** It moves nothing on
the narrow street's facade, so it is no part of that open defect's cause, and
every region it moves comes nearer Cycles. The room's seven regions are from
another session's captures of the same change, which gave the same figures as
this one's on the three `town` regions both read.

| Region | As it is | Limit removed |
|---|---:|---:|
| `town` 500, shaded facade | +0.92 | +0.92 |
| `town` 59, wall by the tree | +1.07 | +1.03 |
| `town` 59, inner corner | +0.56 | +0.54 |
| `town` 59, shaded wall, open | +0.32 | +0.29 |
| `town` 59, shaded wall, ochre | +0.23 | +0.21 |
| `town` 59, sunlit walls, pink and cream | +0.07, +0.05 | +0.07, +0.05 |
| `house` 1320, left wall, upper | +0.83 | +0.81 |
| `house` 1320, left wall by the corner | +1.70 | +1.69 |
| `house` 1320, wall above the box | +0.88 | +0.86 |
| `house` 1320, wall right of the box | +1.07 | +1.05 |
| `house` 1320, floor, left | +0.90 | +0.88 |
| `house` 1320, floor, middle | +1.05 | +1.03 |
| `house` 1320, wall in the sun's bounce | +0.29 | +0.27 |

**L1-K01, the volume's texels under the ground lifted onto it, as Hillaire's
code does.** `world` at frame 1500, 640×360, the median of columns 178 to
202. The unchanged capture differs from the committed Golden by one 8-bit
step at most. The lifted one comes within two steps of the straight march
that the port predicted, so the Finding holds in the engine as in the port.

| Row | As it is, R / G / B | Lifted | Straight march, by the reader's port |
|---|---:|---:|---:|
| 75 | 123 / 130 / 136 | 124 / 130 / 138 | |
| 76 | 116 / 131 / 128 | 122 / 130 / 138 | 123 / 130 / 137 |
| 77 | 110 / 131 / 120 | 116 / 130 / 131 | 117 / 130 / 131 |
| 78 | 106 / 132 / 113 | 111 / 131 / 123 | 111 / 130 / 123 |
| 79 | 104 / 132 / 107 | 108 / 131 / 117 | 108 / 131 / 117 |
| 80 | 102 / 132 / 103 | 105 / 132 / 112 | 105 / 131 / 112 |
| 81 | 101 / 132 / 101 | 104 / 132 / 108 | 103 / 132 / 107 |
| 84 | 100 / 132 / 98 | 100 / 132 / 98 | 100 / 132 / 98 |

**L1-K01's reach.** `town` at frame 300, 2560×1440: 1,032 pixels move by two
8-bit steps or more and four by eight, the most, all where the street meets
the horizon. So the Finding's images include `town`'s, faintly.

## Killed

No Finding was killed whole. Two parts of Findings are dropped, so that the
next audit does not file them again:

| id | claim dropped | verifier's reason |
|---|---|---|
| L1-P04, in part | `multi_bounce`'s error passes its constant of 4e-6 when a backend rounds toward zero | The 4.6e-6 was a linear sum of errors that the test's 24 inputs cannot reach: rounding toward zero gives 1.6e-7 there, and random directions at most 7.4e-7. |
| L1-K04, in part | The oracle of `packed_half3` states no floor | True, and the same line L1-P04 files; it is kept there alone. |
