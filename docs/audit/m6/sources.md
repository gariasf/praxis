# M6 sources: Audit lane 7 on M6's ADR amendments and their sources

The M6 exit's source check, in the form `docs/agents/audit.md` gives for
Audit lane 7 (docs and rules drift), narrowed to the ADR text changed
since M6's charting (`7c676077`) and the research notes it rests on: the
amendments to ADRs 0002, 0003, 0013, 0014, 0017, 0018, 0020, 0021, 0023,
0026 and 0027 (`git diff 7c676077..82b6d1e0 -- docs/adr`, only the
clauses it adds or changes); `docs/research/light-lists-for-ray-hits.md`
and `docs/research/probe-lookup-and-leaks.md` in full; and the sentences
changed since in `docs/research/global-illumination-and-lighting.md`,
`docs/research/shadow-ray-cost.md`, `docs/research/stealthy-blue-noise.md`
and `docs/research/world-design-pre-mortem.md`. The charting's own
amendments were checked when M6 was decided and are out of scope, as is
`docs/research/contact-occlusion.md`, a survey no decision rests on yet.
Every `where` is a `path:line` at the frozen commit
`82b6d1e0b2358210171a677e3ea2efbebe2bc2a6`, `main` at the audit's start on
2026-12-03, read in a checkout detached at it. Prose claims were checked
by the source-check rubric (load-bearing claims in full, every fifth of
the rest in document order, a wrong sample opening its section); the 76
`docs/references.toml` entries the scoped clauses and notes cite were
each opened in full by one reader, with every sentence and code site that
cites them. Five readers at high effort, each with one shared brief that
quoted the lane brief verbatim: A on ADR 0020's Decision paragraph, D on
its Consequences, B on the other ten ADRs' amendments and the four notes'
changed sentences, L on the light-lists note, P on the probe-lookup note.
One adversarial verifier reopened every Finding and every tenth confirmed
registry entry. Finding ids carry the reader's letter. Severity is
`drift` throughout, as the lane brief sets; the magnitude says whether the
claim is load-bearing and whom it misleads. The rows of
`docs/audit/deviations.md` that touch the scope were read as deviations,
not defects. The readers' downloads (`sources/<key>` below) and the
measuring kits two figures rest on are kept off the tree; every source is
reopened from its registry url.

## Summary

M6's amendments hold against their sources and the code: of the 76
registry entries the scoped text cites, 73 were confirmed and the other
three keep their quotes but one, two being cited by the light-lists note
for what their quoted lines do not say, and of 470 prose claims checked,
the decisions on the Probes' Cascades, update, hit shading, Bounce
colour, Light grid and lookup match the code they describe. The verifier
confirmed all 18 Findings filed and split two into two locations each,
leaving 20 rows of `drift`, 9 of them load-bearing though none changes a
decision: three ADR 0020 clauses leave out a condition the code applies
and its own comment states (the hit offset's 1 m floor, a hit's dark sky
while the coarsest Cascade fills, the hysteresis's start after an update
that sampled every ray), ADR 0017 still says the `probes` switch is off as
it ships, the pre-mortem note overstates what a camera cut shows, and the
probe-lookup note says twice that Praxis has no lookup and credits
Overwatch 2's stencil with classing points against leaks. Three Rule
candidates stand, the first, that a clause restating a function keeps the
qualifiers of the function's own doc comment, on three Findings.

## Counts

| Reader | Prose claims checked | Registry entries opened | Findings filed | Surviving rows |
|---|---:|---:|---:|---:|
| A, ADR 0020's Decision paragraph (60 load-bearing, 1 sampled, 5 opened by a wrong sample) | 66 | 1 | 5 | 5 |
| D, ADR 0020's Consequences (47 load-bearing, 3 sampled, 15 read beyond the sample) | 65 | 4 | 2 | 2 |
| B, the other amendments and the four notes' changed sentences (64 load-bearing, 1 sampled) | 65 | 3 | 4 | 4 |
| L, `light-lists-for-ray-hits.md` (64 load-bearing, 25 sampled, 10 opened by a wrong sample) | 99 | 30 | 3 | 3 |
| P, `probe-lookup-and-leaks.md` (163 load-bearing, 12 sampled, of its 225 claims) | 175 | 38 | 4 | 6 |
| All | 470 | 76 | 18 | 20 |

Each reader of entries also read every sentence that cites them, so a
Finding may fall outside the reader's own text: L7-P04 is against the
registry itself.

| Registry verdict | Entries |
|---|---:|
| `confirmed` | 73 |
| `wrong` at a citing site, the quote verbatim (L7-L01, L7-L02) | 2 |
| `wrong` in the quote (L7-P04) | 1 |
| `unsupported`, `stale`, `dead`, `unopened` | 0 |

75 entries carry the date of this audit, 2026-12-03, in the change that
lands this report. `mcguire-2017-light-field-probes-visibility`, whose
quote L7-P04 finds wrong, keeps its date. The two the light-lists note
cites wrongly (`ue-5.9-preview-lumen-world-cache`,
`godot-4.7.2-gi-light-limits`) take the new date: each quote was read
verbatim at its section, and their Findings are against the note.

| Severity class | Surviving rows |
|---|---:|
| `drift`, load-bearing | 9 |
| `drift`, not load-bearing | 11 |
| `image`, `budget`, `correctness`, `health` | 0 |

| Verifier verdict | Findings |
|---|---:|
| `confirmed` | 18, as 20 rows after L7-P01's and L7-P02's splits |
| `narrowed` | 0 |
| `killed` | 0 |
| filed | 18 |

The verifier moved four Findings from load-bearing to not (L7-B02,
L7-B03, L7-L02, L7-P03): in each, what the engine does or the decision
rests on is stated right elsewhere, and only a list, a date, a citation's
place or a Summary's "every" is off.

## ADR 0020's Decision paragraph (reader A)

I read ADR 0020's Decision paragraph, `docs/adr/0020-ray-traced-probe-gi-and-hard-ray-traced-shadows.md:3`, at the frozen commit `82b6d1e0`, through `git diff --word-diff=porcelain 7c676077..82b6d1e0` restricted to that line, and took as my text every word added or changed there: the one changed word and the shortened clause inside the charting's amendment (`base` became `diffuse`; "which the Light grid does not cover and" was cut and a dated note added), and the whole appended passage from "The Probes are built and light every Reference scene" to "a ray's hit reads them in the same way". I split it into 66 claims in document order. Every claim that states what the Probes, the hit, the Bounce colour, the Light grid or the lookup do, or a number they use, I counted load-bearing, as the paragraph is the Decision; the six dated history notes (what a clause said before, when a change came, the figures measured behind the `82b6d1e0` amendment) I counted not load-bearing, and since there were only six I checked all of them rather than every fifth alone. I read the code at the frozen commit in the frozen checkout: `src/render/probes.rs`, `probe_update_pass.rs`, `light_grid.rs`, `bounce_colour.rs`, `renderer.rs` (the `RenderSwitches` default), the WGSL parts `probes.wgsl`, `probe_lookup.wgsl`, `probe_schedule.wgsl`, `probe_blend.wgsl`, `probe_trace.wgsl`, `hit_shading.wgsl`, `ray_scene.wgsl`, `light_grid.wgsl`, `light_grid_fill.wgsl`, `interior_volumes.wgsl`, `interior_belonging.wgsl`, `probe_light.wgsl`, `ambient_light.wgsl`, `shading.wgsl` and `main.wgsl`'s use of `indirect_illuminance`; and, for the Bounce colour, `src/assets/material.rs`, `src/assets/pools.rs`, `src/assets/mesh.rs`, `src/assets/cooked.rs`, `src/cook/texture.rs`, `src/cook/far_proxy/bake.rs` and the crowd's spawn in `src/scenes/mod.rs`. For the dated notes I read `git log` and `git show <rev>^:<path>` of the commits behind `0caf3daf`, `53d68c3f`, `59d68044` and `04217c7b`, `gh pr view` of PR `0caf3daf`, PR `53d68c3f`, PR `59d68044`, PR `04217c7b` and PR `82b6d1e0` (merge times and bodies), and `gh issue view --comments` on the ticket of `82b6d1e0`. I downloaded the one registry entry assigned to me, `gltf-2.0-metal-and-dielectric-brdf`, raw from GitHub at its pinned commit with `curl` into `sources/gltf-2.0-metal-and-dielectric-brdf.adoc` and read its lines 3805 to 3860, and grepped `ref:gltf-2.0-metal-and-dielectric-brdf]` and the bare key over `docs/adr`, `docs/research`, `docs/audit/deviations.md`, `docs/performance.md`, `CONTEXT.md`, `src`, `tests` and `scripts`, reading each site. I ran no build, test or bench, and changed nothing in the checkout.

### Claim verdicts

All rows are `docs/adr/0020-ray-traced-probe-gi-and-hard-ray-traced-shadows.md:3`; paths in the last column are in the frozen checkout.

| doc:line | claim (quoted, shortened) | load-bearing | verdict | where / evidence |
|---|---|---|---|---|
| 0020:3 | "a probe ray's hit is shaded with its Instance's Bounce colour, the mean diffuse colour and emissive of its Mesh's Materials or of the Material its Placement overrides them with" | yes | confirmed | `src/render/bounce_colour.rs:65-77` (override Material first, else the Mesh's mean); `src/assets/material.rs:98-111` |
| 0020:3 | "past the Load radius, where no Chunk's point light is in the frame, only the sun, the sky and emissive surfaces bounce" (the clause as shortened) | yes | wrong | L7-A03: `src/render/shaders/light_grid_fill.wgsl:34-43` lists any light with `bounces` whose range reaches a cell, the grid spanning past the Load radius; the same line's later clause says "a spawned entity's would be listed" |
| 0020:3 | "(amended 2026-11-30, [...]: this clause said the Light grid does not cover it ...)" | sample (1st of 6, all checked) | confirmed | `git show 7c676077:docs/adr/0020...md` line 3 read "which the Light grid does not cover and"; the amendment's commit fec4f068 is dated 2026-11-30 21:57 +0100 |
| 0020:3 | "The Probes are built and light every Reference scene, the `probes` Render switch on by default" | yes | confirmed | `src/render/renderer.rs:185` `probes: true`; `probes: false` appears only in tests (`src/capture/mod.rs:873`, `src/render/renderer.rs:1275`, `:1452`, `:1510`, `:1549`) and behind `traverse --no-probes` |
| 0020:3 | "(amended 2026-12-02, [...]; until then a constant ambient term stood in ...)" | sample (2nd of 6, all checked) | wrong | L7-A02: the switch turned on in 04217c7b, "Turn the Probes on by default ([...])", 2026-12-03 08:45:43 +0100, PR merged 2026-12-03T07:45:44Z |
| 0020:3 | "with it off, that term, the sky light alone, still does" | yes | confirmed | `src/render/shaders/ambient_light.wgsl:2-3` returns `light.ambient_illuminance.rgb` |
| 0020:3 | "Four nested Cascades of 32 × 16 × 32 Probes" | yes | confirmed | `src/render/probes.rs:5` `PROBE_COUNTS = [32, 16, 32]`, `:14` four spacings; test `a_texel_of_the_irradiance_reads_back_in_its_probe` (`:432`) |
| 0020:3 | "1, 3, 8 and 24 m apart" | yes | confirmed | `src/render/probes.rs:12` |
| 0020:3 | "follow the camera, each in whole steps of its spacing" | yes | confirmed | `src/render/probes.rs:79-88` (centre rounded to whole spacings of the camera); `src/render/probe_update_pass.rs:516-520` each frame; test `a_cascade_stands_at_the_whole_spacings_nearest_its_camera` (`probes.rs:352`) |
| 0020:3 | "Probes stand at the middles of the cells of a grid of the Game world" | yes | confirmed | `src/render/probes.rs:96-100`: first Probe at centre − 15.5 / 7.5 spacings, so every Probe at (n + ½) spacings |
| 0020:3 | "stored at their cell modulo the counts, in a layer of their own" | yes | confirmed | `src/render/probes.rs:109-114` (`scroll`), `src/render/shaders/probes.wgsl:84-86`; layer per Cascade `probes.rs:186` |
| 0020:3 | "so a step moves none of those it keeps" | yes | confirmed | follows from the stored index being the cell modulo the counts (`probes.wgsl:81-86`) |
| 0020:3 | "the frame that steps it resets only those that enter" | yes | confirmed | `src/render/shaders/probe_schedule.wgsl:20-25` reads a Probe outside the filled box as `PROBE_EMPTY`; `probes.rs:139-153` keeps the rest |
| 0020:3 | "until 2026-11-29 the one Cascade, the finest, stood where the camera of the first frame stood, and the three past it came that day, [...]" | sample (3rd of 6, all checked) | confirmed | `git show 0caf3daf^:src/render/probe_update_pass.rs:84` "Set from the camera of the first frame uploaded", spacing 1 m; PR `0caf3daf` merged 2026-11-29T18:26Z; PR `53d68c3f` merged 2026-11-29T23:00:19Z, which is 2026-11-30 00:00 local |
| 0020:3 | "each frame a compute pass traces 128 fixed directions" | yes | confirmed | `src/render/probe_update_pass.rs:26`, `:723-731` (one Fibonacci set, the same every update) |
| 0020:3 | "from each of 2,048 Probes of one Cascade, 262,144 rays" | yes | confirmed | `probe_update_pass.rs:28`, `:44`; dispatch `:645` |
| 0020:3 | "which read the sky where they miss" | yes | confirmed | `src/render/shaders/probe_trace.wgsl:109-111`: ambient illuminance over π |
| 0020:3 | "each Cascade filled in turn, finest first" | yes | confirmed | `probe_update_pass.rs:539`, `:693-698` (`first_unfilled`, finest first) |
| 0020:3 | "the finest updated in 12 frames of 16, the next in 2 and each of the others in 1" | yes | confirmed | `probe_update_pass.rs:703-709`: 3 of 4 to the finest; of the rest, (k + 1)'s trailing zeros give 1, 2, 1, 3 over k = 0..3 |
| 0020:3 | "(8 of 12, 2 and 1 until 2026-11-30, [...])" | sample (4th of 6, all checked) | confirmed | `git show 59d68044^:src/render/probe_update_pass.rs:658-664` (`updates % 3`, 0 and 1 to the finest); 59d68044 dated 2026-11-30 23:55 +0100 |
| 0020:3 | "but in a Settled frame's hold, which updates the one it has updated least" | yes | confirmed | `probe_update_pass.rs:540-543` |
| 0020:3 | "two render passes blend them into those Probes' irradiance and depth moments" | yes | confirmed | `probe_update_pass.rs:650-687`: two render passes, the irradiance one also writing the belonging alpha |
| 0020:3 | "keeping a tenth of what each held after its first update since it entered the Cascade" | yes | wrong | L7-A05: a tenth is kept only after the first update that sampled every ray (`probes.wgsl:52-60`, `probe_blend.wgsl:39`) |
| 0020:3 | "(half until [...], [...])" | sample (5th of 6, the fifth) | confirmed | `git show 59d68044^:src/render/probe_update_pass.rs:37` `PROBE_HYSTERESIS_PER_UPDATE: f32 = 0.5`; now `0.1` (`probe_update_pass.rs:36`) |
| 0020:3 | "A ray's hit fetches its triangle through the Instance slot its TLAS entry names and the Mesh table" | yes | confirmed | `probe_trace.wgsl:113-123` (`instances[hit.instance_custom_data]`, `meshes[instance.mesh]`) |
| 0020:3 | "sends back its Instance's emissive and what a Lambertian surface of its Instance's diffuse colour facing the ray would under each directional light whose shadow ray ... meets nothing" | yes | confirmed | `probe_trace.wgsl:48`, `:59-61`, `:78-82`, `:137-138` (normal turned to face the ray); `hit_shading.wgsl:21-23` |
| 0020:3 | "the hit point, rebuilt from the triangle at the hit's barycentrics" | yes | confirmed | `probe_trace.wgsl:125-126` |
| 0020:3 | "along the triangle's normal by 2^-16 of the largest coordinate of it, of the ray's origin and of the triangle's corners about the Instance's pivot" | yes | wrong | L7-A01: `probe_trace.wgsl:132` takes the largest of those and 1 m |
| 0020:3 | "a hit whose Instance has no Mesh gives no sample" | yes | confirmed | `probe_trace.wgsl:115-117` writes `NO_SAMPLE` |
| 0020:3 | "a texel no sampled ray reaches keeps what it held, or holds none until an update of its Probe, since it entered, has had a sample from every ray" | yes | confirmed | `probe_blend.wgsl:58-63`: discard only where `replaced < 1`, i.e. a `PROBE_FILLED` Probe; `probes.wgsl:52-60` |
| 0020:3 | "That diffuse colour and emissive are the Instance's Bounce colour, in a store of 8 bytes an Instance slot" | yes | confirmed | `bounce_colour.rs:16` `[u32; 2]`; `probe_update_pass.rs:715-717` |
| 0020:3 | "written with the slot" | yes | confirmed | `probe_update_pass.rs:574-577`: one write per `instance_writes` entry |
| 0020:3 | "a Material's diffuse colour is its base colour less the share glTF's metal BRDF reflects only specularly [ref], and so none of a metal's" | yes | confirmed | `material.rs:93-111`; source: `material = mix(dielectric_brdf, metal_brdf, metallic)`, `metal_brdf = metal_fresnel * specular_brdf` (registry below); the dropped Fresnel weight is `deviations.md:36` |
| 0020:3 | "its base colour factor times its albedo Texture's coarsest mip times 1 less its metallic factor times its metallic-roughness Texture's" | yes | confirmed | `material.rs:106-108`, `:1103-1108` (the MR mean's green, metallic, per `material.rs:396-398` and `src/cook/texture.rs:411-414`); test `a_materials_bounce_colour_is_its_diffuse_colour` (`cook/texture.rs:814`) |
| 0020:3 | "and its emissive its factor times its emissive Texture's coarsest mip" | yes | confirmed | `material.rs:109`; test `a_materials_bounce_colour_is_its_factors_times_its_textures_means` (`cook/texture.rs:760`) |
| 0020:3 | "mips which the CPU decodes at load" | yes | confirmed | `material.rs:1175` `coarsest_texel()` in `load_texture`; `src/assets/cooked.rs:438-458` |
| 0020:3 | "which are those Textures' means where their sides are powers of two" | yes | confirmed | `src/cook/texture.rs:448-455`: each mip the mean of a 2×2 box, in linear light (`:385`) |
| 0020:3 | "(amended 2026-12-03, [...]: ... each steel lamp head, 15 cm above its light, lit the near tree's face toward it 1.5 EV over Cycles, and with the diffuse colour the tree reads within an 8-bit step of it)" | sample (6th of 6, all checked) | confirmed | the ticket of `82b6d1e0`: "the tree's box rises 1.47 / 1.55 / 1.46 EV per channel", "Each head's underside sits 15 cm above its point light"; PR `82b6d1e0` Criterion 2: tree 40.6 / 63.8 / 27.6 against Cycles' 41.2 / 63.8 / 28.2; merged 2026-12-03 14:05 +0100 |
| 0020:3 | "as every colour Texture's the scenes cook are" | yes | confirmed | sampled every source: `SciFiHelmet` 2048², `BlueNoise` 64², `GRID_TEXTURE_SIZE` 2048 (`src/scenes/mod.rs:1636`), `FACADE_TEXTURE_SIDE` 2048 (`src/scenes/world.rs:87`), 4×4 (`scenes/mod.rs:1248`), Far proxy atlases doubled from `GRID_TEXELS` = 4 (`src/cook/far_proxy/bake.rs:197-222`); `NormalTangentTest.glb`'s embedded images not opened |
| 0020:3 | "though the cooker requires only multiples of 4" | yes | confirmed | `src/cook/texture.rs:205-208` |
| 0020:3 | "a Mesh's is the mean of its Primitives' Materials', each counted once a Primitive whatever its area" | yes | confirmed | `src/assets/pools.rs:636-645` over `Mesh::materials`, one per Primitive (`src/assets/mesh.rs:17-19`); `bounce_colour.rs:20-33` unweighted mean |
| 0020:3 | "a Far proxy's included, whose baked atlas's mean takes in the texels no chart covers" | yes | confirmed | `bake.rs:25` "dilated, the charts' mean elsewhere"; `bake.rs:479-497`; the atlas's coarsest mip is the mean of every texel |
| 0020:3 | "a Shadow proxy carries its figure's Material, so its colour" | yes | confirmed | `src/scenes/mod.rs:1411-1418`: each bone's proxy spawned with `MaterialRef(material)`, the figure's |
| 0020:3 | "An emissive past 65,408 cd/m², the store's largest, counts as that" | yes | confirmed | `bounce_colour.rs:50` clamps to 65,408; RGB9E5's largest is 511 × 2^(31 − 15 − 9) = 65,408 |
| 0020:3 | "A hit takes light too from the point lights the Light grid lists for the cell that holds it" | yes | confirmed | `probe_trace.wgsl:49-53`, `:62-63` |
| 0020:3 | "each whose range reaches it" | yes | confirmed | `probe_trace.wgsl:66` |
| 0020:3 | "and that it faces" | yes | confirmed | `probe_trace.wgsl:66`, `:78` |
| 0020:3 | "through a shadow ray that ends at the light" | yes | confirmed | `probe_trace.wgsl:73-74`, `:79` |
| 0020:3 | "in light order up to 4; the lights past them are counted" | yes | confirmed | `src/render/light_grid.rs:25` `HIT_POINT_LIGHTS = 4`; `probe_trace.wgsl:69-72`, `:85-87` |
| 0020:3 | "The grid is 16 × 8 × 16 cells a Cascade, each two of its spacings wide" | yes | confirmed | `light_grid.rs:8`, `:11-15` |
| 0020:3 | "over all four Cascades" | yes | confirmed | `light_grid.rs:54`, `:95` |
| 0020:3 | "filled each frame on the GPU from the light buffer" | yes | confirmed | `light_grid.rs:91-96`, recorded in every update (`probe_update_pass.rs:641`); `light_grid_fill.wgsl:33-43` |
| 0020:3 | "a block of 4 × 4 × 4 cells culled first and then each cell" | yes | confirmed | `light_grid.rs:21`; `light_grid_fill.wgsl:40`, `:49` |
| 0020:3 | "and holds 31 lights a cell in light order, the lights past them counted" | yes | confirmed | `light_grid.rs:18`; `light_grid_fill.wgsl:46-61` (indices ascend) |
| 0020:3 | "a hit reads the cell of the finest Cascade that holds it, and past the Cascades takes no point light" | yes | confirmed | `probe_trace.wgsl:29-38`, `:51-53` |
| 0020:3 | "The grid covers the Cascades whole, 384 m along X and Z" | yes | confirmed | `light_grid.wgsl:15-26`: cells from −½ to 31½ spacings of the first Probe, 32 × 24 m = 768 m about the coarsest's centre, so 384 m from it each way (read as a reach, like "336 m" below) |
| 0020:3 | "so past `world`'s Load radius too, where no Chunk's light is in the frame and a spawned entity's would be listed" | yes | confirmed | Load radius 256 m (`probes.rs:9-11`); fill lists any bouncing light in range (`light_grid_fill.wgsl:38-43`) |
| 0020:3 | "from `docs/research/light-lists-for-ray-hits.md`'s option L1" | yes | confirmed | `light-lists-for-ray-hits.md:110`, `:112`: "L1 was taken on 2026-11-30 ([...]): 16 × 8 × 16 cells a Cascade, each two spacings wide ... 31 lights a cell and 4 a hit" |
| 0020:3 | "With the switch on, the lit pass takes a fragment's indirect light from them in place of the ambient term" | yes | confirmed | `probe_light.wgsl:2-3`; `main.wgsl:463` |
| 0020:3 | "at the point DDGI 2021's self-shadow bias moves it to" | yes | confirmed | `probes.wgsl:117-120`; `probe_lookup.wgsl:2-9`, `:33`; the whole cage read there is `deviations.md:34` |
| 0020:3 | "weights the eight Probes ... by Snowdrop's weights, trilinear, a squared wrap of each Probe's height over the surface's plane and Chebyshev's bound ..., crushed below 0.2" | yes | confirmed | `probes.wgsl:171-195` (`wrap * wrap * visibility`, `PROBE_CRUSH_THRESHOLD = 0.2`, cube over 0.2² below it) |
| 0020:3 | "and blends the irradiance each holds along the normal" | yes | confirmed | `probe_lookup.wgsl:116-120`; `probes.wgsl:197-222` |
| 0020:3 | "both read as the frame before left them" | yes | confirmed | the update records after the lit pass reads; test `a_lamp_that_does_not_bounce_lights_room_a_directly_alone` (`light_grid.rs:206-225`) |
| 0020:3 | "through bilinear samples kept half a texel inside the Probe's map" | yes | confirmed | `probes.wgsl:104-115`; linear sampler `probes.rs:223-228` |
| 0020:3 | "diffuse and rough specular reflection read it as they read the ambient" | yes | confirmed | `shading.wgsl:259-267`; `main.wgsl:463` |
| 0020:3 | "a fragment takes them from the finest Cascade that holds it, out to 14 spacings from the camera along X and Z and 6 along Y" | yes | confirmed | `probes.rs:35-43`: (32 − 1)/2 − 1.5 = 14, (16 − 1)/2 − 1.5 = 6; test `the_lookups_box_moves_with_the_camera_within_the_filled_probes` (`probes.rs:375`) |
| 0020:3 | "whose light gives way to the next one's over the last 2 of them" | yes | confirmed | `probes.rs:29`; `probes.wgsl:131-136` |
| 0020:3 | "and where none of its eight Probes is usable ([...], under Consequences)" | yes | confirmed | `probes.wgsl:154-161`, `interior_volumes.wgsl:63-75`; Consequences, `0020:20`, states the belonging and the sky's share |
| 0020:3 | "and past the last, which reaches 336 m along X and Z, to the ambient in the same way" | yes | confirmed | 14 × 24 m = 336 m; `probe_lookup.wgsl:51`, `probes.wgsl:163-165` |
| 0020:3 | "a Cascade holding none whose eight Probes are not all among those that have stood in it for its last 8 updates" | yes | confirmed | `probe_update_pass.rs:46-48` (16,384 / 2,048 = 8), `:521-523`; `probes.rs:120-153` |
| 0020:3 | "which update each Probe that is not disabled at least once" | yes | confirmed | `probe_schedule.wgsl:27-30`, `:32-75`: selected Probes take slots in index order from where the last update stopped |
| 0020:3 | "a ray's hit reads them in the same way" | yes | wrong | L7-A04: `probe_trace.wgsl:20-26` gives a hit no light past the Cascades while no cage of the coarsest is filled, where the lit pass gives the ambient |

66 claims checked: 60 load-bearing, 1 fifth sample, 5 opened by a wrong sample (the six not load-bearing were all checked; the second, a wrong date, opens their section).

### Registry verdicts

| key | registry line | verdict | what was opened, what it says, and whether each citing site holds |
|---|---|---|---|
| `gltf-2.0-metal-and-dielectric-brdf` | `docs/references.toml:105-109` | confirmed | Opened raw at the pin, `https://raw.githubusercontent.com/KhronosGroup/glTF/7cee0fcddd5730e90d488bfb5aa2e52171483dde/specification/2.0/Specification.adoc` (saved as `sources/gltf-2.0-metal-and-dielectric-brdf.adoc`). A primary source, Khronos's specification. Line 3815 is "=== Metal BRDF and Dielectric BRDF" and line 3851 closes the "full code" block, so the section and L3815-L3852 point right. The quote is verbatim: line 3825 "Note that the dielectric index of refraction `ior = 1.5` is now `f0 = 0.04`.", line 3834 "The full code is given below:", lines 3838-3850 the eleven code lines, blank lines dropped, joined by " / ". Citing sites: ADR 0020:3 (diffuse colour = base colour less the metal's share, since `metal_brdf = metal_fresnel * specular_brdf` has no diffuse term and `material = mix(dielectric_brdf, metal_brdf, metallic)`) holds; `src/assets/material.rs:96` holds, the dropped `(1 − dielectric_fresnel)` weight being `docs/audit/deviations.md:36`, whose account ("weighs its diffuse term by 1 less its Fresnel term and adds a specular one") the source bears out; `src/render/shaders/hit_shading.wgsl:20` (`albedo / PI`, `diffuse_brdf = (1 / π) * baseColor.rgb`) holds; `src/render/shaders/shading.wgsl:13` holds for the 0.04 the quote states (the `((1−ior)/(1+ior))²` form it also names sits at line 3807, just above the range, in `fresnel_mix`); `src/render/shaders/shading.wgsl:163` holds and is implemented right: the shader's diffuse share `(1 − metallic)(1 − F_dielectric)/π` and one specular lobe at F0 = mix(0.04, base, metallic) expand to the source's mix exactly, Schlick's F being linear in F0; `src/render/shader_function_tests.rs:1313` (`reference_brdf`, lines 1331-1340) transcribes the full code line for line; `tests/shadows.rs:378` (`(1 − fresnel) * diffuse + fresnel * specular`, metallic 0) holds; `docs/research/source-audit.md:17` holds. |

1 confirmed, 0 wrong, 0 unsupported, 0 stale, 0 dead.

## ADR 0020's Consequences (reader D)

I read ADR 0020 at the frozen commit `82b6d1e0` in the frozen checkout, taking as my text the clauses `git diff -U0 --word-diff=plain 7c676077..82b6d1e0` shows added or changed on lines 18 to 21 and 25 (with zero context the hunks are `@@ -18,4 +18,4 @@` and `@@ -25 +25 @@`; with default context git folds them into one `@@ -15,11 +15,11 @@` hunk). I also read the per-commit word diffs of every commit that touched the ADR since `7c676077`, to tie each clause to the PR that wrote it. I split the text into 65 claims in document order: 47 load-bearing (every statement of what the code does, every measured figure, and every attribution to a source, since all of them sit in the ADR's decision clauses) and 18 incidental (dates, ticket attributions, pointers). I checked every load-bearing claim and every fifth incidental one. In fact I read all 18 incidental ones, and they hold. For code I read `src/render/probe_update_pass.rs` (constants, `hold_next_frame`, `reset`, `record`, `cascade_in_turn`, `probe_ray_directions`), `src/render/probes.rs`, `src/capture/mod.rs` (`render_frames`, `ProbeHold`), `src/bench/mod.rs` (`traverse`, `render_run`), `src/state.rs` (`ProbesFillClock`, the reset call), `src/streaming/io.rs` (`fast_travel_hold`), `src/scenes/mod.rs` (`load_radius_metres`), `src/scenes/house.rs` (the doorway's reach), `src/render/interior_volumes.rs`, `src/render/prepare.rs` (`InstanceSlots`, `Waiting::take_traced`), `src/render/acceleration_structures.rs` (`traced_through`), `src/assets/pools.rs`, `src/assets/mesh.rs`, `src/render/blas_refit.rs`, `src/render/shaders/mod.rs`, and the WGSL parts `probe_lookup.wgsl`, `probes.wgsl`, `interior_volumes.wgsl`, `interior_belonging.wgsl`, `probe_schedule.wgsl`, `probe_trace.wgsl`, `ray_scene.wgsl` and `shadow_mask.wgsl`. For the figures I read, read-only through `gh`, the ticket and the PR behind each amendment in my lines, with their comments and merge dates (the hit-keying decision's, and those of `7a309a88`, `1070f2f8`, `a6800eda`, `72d70450`, `3dc3b22d`, `53d68c3f`, `31902a9d`, `f31b78e4`, `f1112b4b`, `a817f636`, `59d68044`, `0e254e4f`, `be8a16fd` and `7dc66871`, and the RTX 2070 SUPER's cost ticket); the owner's ruling comment on the ladder's map (`issuecomment-7287786473`); the M6 milestone's description; `docs/performance.md` (Measurements behind the code, and "Cascades past the Load radius on `world`"); `bench/budgets.json`; `CONTEXT.md` (Cascade, Cage, Interior volume, Opening, Fast travel, Settled frame, Load radius); and `docs/audit/deviations.md` rows 30, 33 and 41. I downloaded the three source PDFs with `curl -sSL` from the registry's URLs into `sources/` and extracted their text with `pdftotext -layout`, one page at a time for the cited pages. The ACS deck is `leblanc-conte-2025-acs-interior-classification.pdf`/`.txt`, the Tsushima deck `patry-2021-got-interior-mask-blend.pdf`/`.txt`, and the Yōtei deck `wohllaib-2026-yotei-probes-and-interiors.pdf`/`.txt`, which is hard-linked as `wohllaib-2026-yotei-interior-blend.pdf`/`.txt` because both keys cite the one deck. I grepped `ref:<key>]` for my four keys over `docs/adr`, `docs/research`, `docs/audit/deviations.md`, `docs/performance.md`, `CONTEXT.md`, `src`, `tests` and `scripts`, and I read deviations row 41, which names two of the keys without the `ref:` form.

### Claim verdicts

| doc:line | claim (quoted, shortened) | load-bearing | verdict | where / evidence |
|---|---|---|---|---|
| 0020:18 | "(the 0.5 s: 2026-11-30, steady state: 2026-12-02, below)" | no (1st) | confirmed | Not in the sample, but read: PR `59d68044` merged 2026-11-30, PR `0e254e4f` 2026-12-02 |
| 0020:18 | Settled hold "until every Cascade has had a fixed count of updates (... 112, 64 since [...] ...)" | yes | confirmed | `src/render/probe_update_pass.rs:42` `SETTLED_UPDATES: u32 = 64`; `:454-460` ends the hold when the least of `held_updates` (per Cascade) reaches it; PR `f1112b4b` "every Cascade has had 112 updates in the hold"; PR `59d68044` "`SETTLED_UPDATES` falls from 112 to 64" |
| 0020:18 | the hold is "for each frame whose image a capture reads back" | yes | confirmed | `src/capture/mod.rs:394-395` `ReadBack::Target => ProbeHold::UntilConverged`, the shadow mask and Probes read-backs `Never`; `:483-486` holds only frames in `read_back` |
| 0020:18 | "the bench's Settled frames wait for their loads alone" | yes | confirmed | `src/bench/mod.rs:880` and `:927` pass `SETTLED_FRAMES` with `ProbeHold::Never`; `CONTEXT.md:274` agrees |
| 0020:18 | "built 2026-11-30, [...]" | no (2nd) | confirmed | Read beyond the sample: PR `f1112b4b` merged 2026-11-30 |
| 0020:18 | Fast travel "reset as the Chunks' hold ends" | yes | confirmed | `src/state.rs:196-198` calls `reset_probes(frame.number)` when `fast_travel_hold.is_some()`, which `src/streaming/io.rs:666-667,703` sets only on the frame the hold ends |
| 0020:18 | "filled once rays trace what it placed" | yes | confirmed | `src/render/probe_update_pass.rs:438-443` stores the arrival; `:610-619` fills no Probe until `bound_traced_through() >= arrival` |
| 0020:18 | "the fill timed apart from that hold" | yes | confirmed | `src/state.rs:295-327` `ProbesFillClock` times `probes_fill` from the hold's end, beside `fast_travel_hold` |
| 0020:18 | "built 2026-12-02, [...]" | no (3rd) | confirmed | Read beyond the sample: PR `a817f636` merged 2026-12-02 |
| 0020:18 | "Measured 2026-11-30 on the M4 Pro ([...])" | no (4th) | confirmed | Read beyond the sample: PR `59d68044` and the `docs/performance.md:35` row (M4 Pro, f1112b4b with `59d68044`'s change, 2026-11-30) |
| 0020:18 | "at a hysteresis of 0.1 an update in every Cascade" | yes | confirmed | `src/render/probe_update_pass.rs:36` `PROBE_HYSTERESIS_PER_UPDATE: f32 = 0.1`, one constant; `src/render/shaders/probe_blend.wgsl:39` |
| 0020:18 | "with the finest updated in three frames of four" | yes | confirmed | `src/render/probe_update_pass.rs:700-708`, `updates % 4` in `0..3` gives Cascade 0 |
| 0020:18 | the three steps "make at least 91% of the change in what a room's Probes hold by 0.5 s" | yes | confirmed | PR `59d68044`'s test output: sun 0.931 of the mean's change and 0.986 of the texels'; lamp 0.920 and 0.920; door 0.915 and 0.926. At PR `0e254e4f`'s head: 0.933, 0.921 and 0.914. The phase sweep's 0.898 or 0.899 for the sun's mean is stated later in the same clause |
| 0020:18 | the next Cascade "makes 90% of the lamp's and the door's in its second update of the room, 1.5 s after" | yes | confirmed | `docs/performance.md:35`: "first 35 frames after the step, make nine tenths of the lamp's and the door's change in 91 frames"; PR `59d68044`: "(1.5 s)". 91 frames at 60 a second is 1.52 s. 91 − 35 = 56 frames, a whole number of the 8-frame steps (`cascade_in_turn`) at which Cascade 1 updates |
| 0020:18 | "and 2.1 s at most" | yes | unsupported | No issue, PR, milestone or `docs/performance.md` row gives 2.1 s or a range over places in the cycle for the next Cascade. See L7-D01 |
| 0020:18 | "Measured 2026-12-02 on the M4 Pro ([...])" | sample (5th) | confirmed | `docs/performance.md:36`: M4 Pro, Metal, 7dc66871 with `0e254e4f`'s change (2026-12-02); PR `0e254e4f` merged 2026-12-02 |
| 0020:18 | "the 128 rays of every update in one fixed set of directions" | yes | confirmed | `src/render/probe_update_pass.rs:26` `PROBE_RAYS: u32 = 128`; `:719-731` `probe_ray_directions`, a fixed Fibonacci spiral with no per-update turn |
| 0020:18 | "`house` held still keeps every pixel within one step of its median over 64 frames at that hysteresis" | yes | confirmed | PR `0e254e4f`, Metal and lavapipe: "1 steps from the median at most, 0 channels over one" for both views; test `house_held_still_keeps_every_pixel_within_one_step_of_its_median_over_64_frames` (`probe_update_pass.rs:1141`) |
| 0020:18 | turned at random each update, the set "leaves pixels 21 steps from theirs" | yes | confirmed | `docs/performance.md:36`: "turned at random each update, it leaves them 2 and 21 steps off"; PR `0e254e4f`'s table, room B 21 |
| 0020:18 | "as DDGI turns its spiral" | yes | confirmed | Registry `majercik-2019-ddgi-ray-directions` (another reader's entry): "a stochastically-rotated Fibonacci spiral pattern"; deviations row 30 |
| 0020:18 | "a fixed hysteresis meets the 0.5 s and steady state together, so the thresholds do not enter" | yes | confirmed | PR `0e254e4f`: "A fixed hysteresis meets both criteria, so no thresholds enter"; `probe_blend.wgsl:39` has one fixed share and no threshold logic |
| 0020:18 | "At one of 31 other counts ... room B's Probes make 0.899 of its change in their mean" | yes | confirmed | `docs/performance.md:36`: over each count from 89 to 120 (32 counts, the tests' 120 among them), "the least share ... in room B's mean is 0.899 for the Fibonacci set about Y". The row gives the least, not how many counts read it; "once" is PR `59d68044`'s word for the earlier 0.898 |
| 0020:18 | "a share that moves more with which fixed set is drawn than with its kind" | yes | confirmed | `docs/performance.md:36`: Fibonacci fixed sets 0.899, 0.901 and −1.82, stealthy sets 0.949 and 0.870, "so that share follows the set drawn, not its kind" |
| 0020:18 | "Measured 2026-12-02 on the M4 Pro ([...])" | no (6th) | confirmed | Read beyond the sample: PR `be8a16fd` merged 2026-12-02; M6 milestone "Criterion 4 on the M4 Pro (2026-12-02, [...], PR [...])" |
| 0020:18 | "at 128 rays from each of 2,048 Probes a frame" | yes | confirmed | `probe_update_pass.rs:26,28`; 262,144 rays a frame (PR `59d68044`) |
| 0020:18 | "the update adds 1,508 µs to `town`'s GPU frame at the median, read in one bench against the update frozen, three rounds" | yes | confirmed | M6 milestone table: updating 19,673.1, frozen 18,165.5, **+1,507.6** (rounds 1,733.2 / 1,507.6 / 1,503.0); PR `be8a16fd` |
| 0020:18 | "the lit pass's lookup adds 594 µs to it, under the 1,418 µs first set" | yes | confirmed | M6 milestone table "The lit pass's lookup": GPU frame +594.3 against set figure +1,418.3 (`67d5ef68`, PR `67d5ef68`) |
| 0020:18 | "as it returns early outside the filled Probes" | yes | confirmed | M6 milestone and PR `be8a16fd` give this reason; `src/render/shaders/probe_lookup.wgsl:46-52` skips a Cascade whose cage has no share inside its lookup box |
| 0020:18 | "The RTX 2070 SUPER's figure is [...]'s" | no (7th) | confirmed | Read beyond the sample: the RTX 2070 SUPER's cost ticket is open, with the script attached per PR `be8a16fd` |
| 0020:19 | beyond the Load radius "lit by the same Probes as far as the Cascades reach, in outer Cascades whose rays meet the Far proxies" | yes | confirmed | `src/render/probes.rs:9-12,39-43`: the last Cascade is read out to 14 spacings (24 m), 336 m; probe rays trace both TLASes with mask `0xff` (`probe_trace.wgsl:107`) |
| 0020:19 | "built to 336 m along X and Z, past `world`'s 256 m" | yes | confirmed | `probes.rs:12` spacings [1, 3, 8, 24]; `LOOKUP_REACH_SPACINGS` (32 − 1)/2 − 1.5 = 14 along X and Z; 14 × 24 = 336; `src/scenes/mod.rs:637-652` `World => 256.0` |
| 0020:19 | "2026-11-29, [...]" | no (8th) | confirmed | Read beyond the sample: PR `53d68c3f` merged 2026-11-29T23:00Z |
| 0020:19 | "`town`'s 1,024 m and `far_coplanar`'s 4,352 m, set to hold every Chunk they have, are not covered" | yes | confirmed | `src/scenes/mod.rs:634-641`: "one that holds every Chunk they have", `FarCoplanar => 4352.0`, `Town => 1024.0`; both exceed 336 m |
| 0020:19 | "amended 2026-11-30, [...], ruling" | no (9th) | confirmed | Read beyond the sample: ruling comment created 2026-11-30T18:23Z; PR `f31b78e4` merged 2026-11-30 |
| 0020:19 | "the four ship and none past them" | yes | confirmed | `probes.rs:12` four spacings; ruling: "the four Cascades ship, 1, 3, 8 and 24 m, and none past them" |
| 0020:19 | "a fifth, at 64 or 192 m, passes the `probes` Budget by 55,972 bytes before the Light grid" | yes | confirmed | `docs/performance.md:86` `probes` bytes 134,273,700 for +64 m and for +192 m; `bench/budgets.json:18` 134,217,728; the difference is 55,972; `docs/performance.md:47-48` "before the Light grid ([...]) takes any" |
| 0020:19 | "moves `world`'s Golden frames by an 8-bit RMSE of at most 0.73" | yes | confirmed | `docs/performance.md:113-119`: +64 m 0.35 to 0.62, +192 m 0.53 to 0.73 |
| 0020:19 | "the M4 Pro's growth of the GPU frame, the RTX 2070 SUPER's not taken, is reported in `docs/performance.md` and rejects nothing" | yes | confirmed | `docs/performance.md:48-53`: "These GPU figures are the M4 Pro's alone; none of them rejects a Cascade until the RTX 2070 SUPER's are in"; the ruling's Grounds |
| 0020:19 | "revived when a Reference scene shows the far field's missing bounce" | sample (10th) | confirmed | Ruling: "**Revive when** a Reference scene shows the far field's missing bounce" |
| 0020:20 | each point is "classed as inside or outside by planes in Assassin's Creed Shadows, which classes its probes by the same planes" | yes | confirmed | ACS deck p. 107 notes "We reuse the list of planes from our baked GI solution."; p. 108 "With these planes, we classify our secondary hits and our probes. [...] Each probe is classified to be either interior or exterior." |
| 0020:20 | "and by volume geometry in Ghost of Yōtei" (points classed as inside or outside) | yes | wrong | Yōtei deck p. 40: "every surface is marked as interior or exterior or a mix of the two"; p. 47: volume geometry is "a base line", "Other mark up takes precedent over these volumes", "So we still had to vertex paint windows and doors". See L7-D02 |
| 0020:20 | Yōtei's "probes are marked by the surfaces they see" | yes | confirmed | Yōtei deck p. 41: "If a probe can see mostly interior surfaces, we mark it as interior, and the same for exterior." |
| 0020:20 | "corrected 2026-11-30, [...]" | no (11th) | confirmed | Read beyond the sample: PR `f31b78e4` (merged 2026-11-30): "ADR 0020's clause on Ghost of Yōtei's probes is corrected in the same edit" |
| 0020:20 | "two states leave leaks between adjacent interiors" | yes | confirmed | Yōtei deck p. 55: "Only two states / Can't prevent light leaks between interiors"; notes: "There's no good way to prevent light leaking between adjacent interior areas" |
| 0020:20 | where a cage holds no Probe of the point's belonging, or only disabled ones, "the next coarser Cascade gives the point that cage's share of its light" | yes | confirmed | `src/render/shaders/interior_volumes.wgsl:63-75` `usable_share` (a Probe is usable if its moment is ≥ 0 and it is of the belonging); `src/render/shaders/probes.wgsl:152-161` `blend_cascade` gives `share × usable_share` and passes on `remaining × (1 − given)` |
| 0020:20 | "where no Cascade has a usable Probe, nothing does, the sky's share staying what the Cascades' edges leave it" | yes | confirmed | `probes.wgsl:158-165`: `outside_share` is multiplied by `(1 − share)` alone, not by the usable share; `probe_lookup.wgsl:54` |
| 0020:20 | "amended 2026-11-30, [...]: this clause had the point take no light from such a cage, 2026-11-29, [...]" | no (12th) | confirmed | Read beyond the sample: commit 3dc3b22d's text "the point takes no light from it (2026-11-29, [...])". PR `7dc66871` was opened 2026-11-30 and merged 2026-12-02 (see Scope questions) |
| 0020:20 | "the survey's L3, `docs/research/probe-lookup-and-leaks.md`" | no (13th) | confirmed | Read beyond the sample: `docs/research/probe-lookup-and-leaks.md:77` is L3 |
| 0020:20 | "an Opening is a rectangle authored on a face of the volumes' boxes" | yes | confirmed | `src/components.rs:105` `InteriorOpening`; `src/render/interior_volumes.rs:66-100` belongings on its two sides; `src/scenes/house.rs:214` authors one; `CONTEXT.md:187` |
| 0020:20 | "within its reach, 0 while shut" | yes | confirmed | `interior_volumes.rs:79` skips an Opening whose `reach_metres <= 0.0`; `house.rs:293` sets the doorway's reach when it opens |
| 0020:20 | the two belongings' Probes "weigh as Ghost of Tsushima's mask weighs interior and exterior ones" | yes | confirmed | `interior_volumes.wgsl:57-62` `belonging_share` multiplies the own belonging's Probes by 1 − w and the other's by w; `probes.wgsl:202-222` renormalises by the weight sum. Tsushima deck p. 52 notes: "multiply each one by [...] w if the coordinate belongs to an interior probe, [...] or by 1-w if it belongs to an exterior probe. [...] We then renormalize". The fallback differs, which deviations row 41 records |
| 0020:20 | "by a value from the point's distance to it" | yes | confirmed | `interior_volumes.wgsl:41-55` `blend_at_opening`: `share = 1 − smoothstep(-1, 1, length(...))` of the offset in reaches |
| 0020:20 | "built 2026-11-30, [...]" | no (14th) | confirmed | Read beyond the sample: PR `31902a9d` merged 2026-11-30 |
| 0020:20 | "a cage with usable Probes of one of the two alone giving that one's share of the point's light and the next Cascade the rest" | yes | confirmed | `interior_volumes.wgsl:73-74` returns the sum of the shares of the belongings that have a usable Probe; `probes.wgsl:154-161` passes the rest on |
| 0020:20 | "(amended 2026-11-30, [...]): such a cage lit the point with that one's alone, up to the reach" | sample (15th) | confirmed | PR `7dc66871`: "a cage with none of the point's own Probes no longer lights it with the other side's light alone up to the reach"; PR `31902a9d`, under "Limits kept" |
| 0020:20 | "the seam of a shut door's yard side, and of two Openings of different belongings within a reach of each other, stays" | yes | confirmed | PR `31902a9d`, under "Limits kept": "of two Openings to different belongings in reach, the nearer one wins [...] a shut door's yard side still shows [...]'s line"; `interior_volumes.wgsl:51-53` keeps one beyond belonging, the largest share |
| 0020:21 | "The bound static TLAS is frames older than the Instances, so a freed slot waits, with no Mesh, until the static TLAS that rays trace no longer names it" | yes | confirmed | `src/render/prepare.rs:306-335` (freed slots take an Instance with no Mesh, then wait), `:354-364` and `:554-556` (`freed_in > traced_through` keeps one waiting); `src/render/acceleration_structures.rs:734-751` |
| 0020:21 | "a hit reads the Instance its entry was built from or none" | yes | confirmed | Follows from the wait above: until the TLAS rays trace drops the entry, the slot holds the no-Mesh Instance (`prepare.rs:152`, `src/render/instance.rs:20`) |
| 0020:21 | "decided 2026-11-27, [...]; built 2026-11-29, [...]" | no (16th) | confirmed | Read beyond the sample: the hit-keying decision closed; PR `7a309a88` merged 2026-11-29 |
| 0020:21 | the index Arena is read by "BLAS builds and refits" "and the Probe update, which fetches a hit's triangle from it" | yes | confirmed | Every caller of `index_arena()`: `src/render/blas_refit.rs:226,347`, `src/render/probe_update_pass.rs:309`, and the BLAS builds in `src/assets/pools.rs:207-217`; `src/render/shaders/probe_trace.wgsl:8-13` `triangle_corner` reads `indices` |
| 0020:21 | "the Probe update since 2026-11-29, [...]" | no (17th) | confirmed | Read beyond the sample: PR `a6800eda` merged 2026-11-29 and added the clause (commit a6800eda) |
| 0020:25 | tracing the Ray scene "is one shared WGSL part, `first_intersection`" | yes | confirmed | `src/render/shaders/ray_scene.wgsl:37`; `src/render/shaders/mod.rs:101` `RAY_SCENE_TRACING`, assembled into both modules at `:193` and `:229` |
| 0020:25 | "through which the shadow mask pass and the Probe update trace" | yes | confirmed | Every caller: `shadow_mask.wgsl:134`, `probe_trace.wgsl:79,107` |
| 0020:25 | "a probe ray asks it for the nearest hit, a shadow ray for the nearest and then any" | yes | confirmed | `probe_trace.wgsl:107` flags `0u` (nearest); `shadow_mask.wgsl:126-148` traces nearest, then sets `RAY_FLAG_TERMINATE_ON_FIRST_HIT`. The clause is dated 2026-11-28; see Scope questions for the Probe update's own shadow rays since 2026-11-29 |
| 0020:25 | "(2026-11-28, [...] ...)" | no (18th) | confirmed | Read beyond the sample: PR `72d70450`, "Part 1 of [...]", merged 2026-11-28, wrote the clause (commit 72d70450) |

65 claims checked: 47 load-bearing, 3 fifth samples, 0 opened by a wrong sample. The other 15 incidental claims were read beyond the sample, and all hold.

### Registry verdicts

| key | registry line | verdict | what was opened, what it says, and whether each citing site holds |
|---|---|---|---|
| `leblanc-conte-2025-acs-interior-classification` | `docs/references.toml:6919` | confirmed | Downloaded the 141-page SIGGRAPH 2025 Advances PDF from the registry URL. The `#page=108` anchor is right, and the PDF's page numbers 103, 107, 108, 122 and 133 hold every fragment of the quote verbatim: p. 103 "The visibility test is not precise enough for thin wall, angled wall or corners."; p. 107 "We reuse the list of planes from our baked GI solution."; p. 108 "Each probe is classified ... only use probes having the same classification."; p. 122 "our nearest probes are spaced at 2m from each others"; p. 133 "Probe interpolation always leaks", "Leaks are bound to happen with this algorithm, visibility is a big factor in this.", "Probe grid and buffer resolutions limit details". The printed slide numbers differ by 1 to 3; the section uses PDF pages, as the URL does. The source is primary (the authors' course deck). Citing sites: `docs/adr/0020:20` holds (p. 108 notes: "With these planes, we classify our secondary hits and our probes"). `docs/research/probe-lookup-and-leaks.md:51` holds (p. 103). `:73` holds: hits and probes are classed against baked planes, and the deck has no blend at an opening (a grep of the text for blend, opening, door and window finds none for indoor volumes). `docs/research/global-illumination-and-lighting.md:134` holds (secondary hits and probes, leaks still reported, p. 133). `:176` holds (p. 133, item one) |
| `patry-2021-got-interior-mask-blend` | `docs/references.toml:14023` | confirmed | Downloaded the 179-page SIGGRAPH 2021 Advances PDF; `#page=52` is right. Every fragment is verbatim in the speaker notes: p. 18 "When loaded, the tet meshes override the grid, and they blend at the boundary."; p. 22 "there is a smooth transition between the regular grid lighting and the tet mesh lighting."; p. 52 the authoring routes, the w and 1 − w multiplies, the renormalisation and the fallback. One nit, not a defect of meaning: the quote runs p. 18, p. 52, p. 22, p. 52, so its fragments are out of page order, though each gap is marked. The source is primary. Citing sites: `docs/adr/0020:20` holds (the weights as Tsushima's, the fall-through stated apart). `src/render/shaders/interior_volumes.wgsl:57` `belonging_share` implements the w and 1 − w multiply, and `probes.wgsl:202-222` renormalises. It does not fall back to the original weights; deviations row 41 records that. `docs/research/probe-lookup-and-leaks.md:75` holds (default 0.5 and the four authoring routes are in p. 52's notes), as do `:77` and `:87` (p. 18). Deviations row 41 holds |
| `wohllaib-2026-yotei-interior-blend` | `docs/references.toml:14029` | confirmed | Downloaded the 147-page GDC 2026 PDF; `#page=40` is right. Every fragment is verbatim: p. 6 (Tsushima's surfaces "having a blend of both for transitions"); p. 40 (doors, windows and cave mouths "marked up as a blend"); p. 41 ("If a probe can see mostly interior surfaces ..."); p. 43 ("render it similar to classic stenciled shadows"); p. 47 ("pixel perfect, with no blending", "vertex paint windows and doors"); p. 53 ("blend with last frame's result"). The source is primary. Citing sites: `docs/adr/0020:20` holds for "whose probes are marked by the surfaces they see", but the same sentence's "classed as inside or outside ... by volume geometry" is not what pp. 40 and 47 say (L7-D02, a defect of the citing clause, not of the entry). `docs/research/probe-lookup-and-leaks.md:73` holds: probes by surfaces seen, pixels by stencilled watertight meshes, and "no blending" from p. 41, inside the section's pp. 40-41. `:75` holds and states the markup and blend correctly, as do `:79` (pp. 52-53) and `:83` (p. 43). Deviations row 41 holds |
| `wohllaib-2026-yotei-probes-and-interiors` | `docs/references.toml:7129` | confirmed | The same PDF; `#page=10` is right. Every fragment is verbatim, at PDF pages 10, 30, 41, 43, 55, 69, 73, 106, 115 and 118; the cost line is verbatim at p. 143 (total 6.12 and 2.78 ms; "about 1.4 million rays per frame at 1440p"). Page 59 is in the section with no fragment quoted (the probes' mini G-buffers, sky visibility 1 byte). Citing sites: `docs/adr/0020:20` holds (p. 55: "Only two states / Can't prevent light leaks between interiors"). `docs/research/probe-lookup-and-leaks.md:73` holds (p. 55). `docs/research/global-illumination-and-lighting.md:154` holds (pp. 10, 41, 43, 55, 115, 118, 143). `:251` holds (p. 59: "Sky visibility – 1 byte" in BC7 atlases, so baked) |

Counts: 4 confirmed, 0 wrong, 0 unsupported, 0 stale, 0 dead.

## The amendments to ADRs 0002, 0003, 0013, 0014, 0017, 0018, 0021, 0023, 0026 and 0027, and four notes' changed sentences (reader B)

I read, at the frozen commit `82b6d1e0` in the frozen checkout, every clause that `git diff --word-diff=plain 7c676077..82b6d1e0` shows added or changed in ADRs 0002, 0003, 0013, 0014, 0017, 0018, 0021, 0023, 0026 and 0027, and every changed sentence of `docs/research/global-illumination-and-lighting.md`, `shadow-ray-cost.md`, `stealthy-blue-noise.md` and `world-design-pre-mortem.md`. I split each into claims in document order: 64 load-bearing (every decision clause, every number a Budget, test or limit rests on, and every note sentence, which my module makes load-bearing), and 5 non-load-bearing clauses (a moved amendment tag in ADR 0003, the history parentheses of ADRs 0014 and 0017, ADR 0023's "which white surfaces bounced several times can reach", ADR 0027's "allowed then"), of which the 5th is sampled below; I read the other four and found none wrong. The code I read: `src/render/prepare.rs` (`InstanceSlots`, `begin_frame`, `get_or_take`, `prepare`), `src/render/acceleration_structures.rs` (`StaticTlas`, `FAR_PROXY_BUILD_WAIT_FRAMES`, `update`, `traced_through`), `src/render/renderer.rs` (`RenderSwitches` and its `Default`, the Probe pass creation, `traced_through`), `src/assets/pools.rs` and `src/render/blas_refit.rs` (every `index_arena()` user), `src/render/bind_groups.rs` (`FRAME`, `SCENE_GEOMETRY`, `RAY_SCENE`, `FRAME_DRAW`, `SHADOW_MASK_BUILD`, `PROBE_TRACE_INPUTS`, counted by hand for storage buffers), `src/render/shadow_mask_pass.rs`, `src/gpu/mod.rs` (the Capability floor's limits), `src/stats/gpu_memory.rs`, `bench/budgets.json` (and its text at `7c676077`), `src/render/probes.rs`, `src/render/probe_update_pass.rs`, `src/render/light_grid.rs`, `src/render/bounce_colour.rs`, `src/render/shaders/probe_trace.wgsl`, `probe_blend.wgsl`, `probe_lookup.wgsl`, `src/cook/texture.rs`, `src/cook/mod.rs` and `src/cook/launch.rs` (the held Cook keys), and `src/scenes/mod.rs` (`SUN_ILLUMINANCE`). Measured figures I read in `docs/performance.md` (rows 35 and 36 of Measurements behind the code), `docs/audit/deviations.md` (rows 30 and 33), PR `59d68044`'s body (`gh pr view` on PR `59d68044`), the runtime-checks prototype's comments (`gh issue view --comments` on the runtime-checks prototype), the bodies of commits `e9a713c8`, `0e254e4f` and `3bca2ab4`, the decision comment `issuecomment-7223047291` (`gh api`), and the local measuring kit the convergence kit's `` (`phase-3-0.0.txt`, `final-grid.txt`), which holds the raw rounds behind `59d68044`'s figures. I dated each amendment against `git log` of the commit that closes its issue. For the registry I downloaded the two JCGT PDFs with `curl` (`https://jcgt.org/published/0008/02/01/paper-lowres.pdf`, `https://jcgt.org/published/0010/02/01/paper.pdf`), saved them as `sources/majercik-2019-ddgi-hysteresis.pdf`, `sources/majercik-2019-ddgi-ray-directions.pdf` (the same file, SHA-1 `afb7b65b`, identical to the `ddgi-2019.pdf` already there) and `sources/majercik-2021-ddgi-lag.pdf` (SHA-1 `f11fb8da`), ran `pdftotext -layout` beside each, and located every quote fragment by page with `python3 -I`. I grepped `ref:<key>]` for each of my three keys over `docs/adr`, `docs/research`, `docs/audit/deviations.md`, `docs/performance.md`, `CONTEXT.md`, `src`, `tests` and `scripts`, and grepped `src`, `docs/adr`, `docs/research`, `CONTEXT.md` and `docs/agents` for other statements that the Probes ship off.

### Claim verdicts

| doc:line | claim (quoted, shortened) | load-bearing | verdict | where / evidence |
|---|---|---|---|---|
| adr/0002:3 | "the index Arena feeds only the BLAS builds and refits [...] and the Probe update" | yes | confirmed | `index_arena()` users: `src/assets/pools.rs:908` (BLAS build), `src/render/blas_refit.rs:226,347`, `src/render/probe_update_pass.rs:309`; no other |
| adr/0002:3 | "which fetches a probe ray's hit's triangle from it through the Mesh table" | yes | confirmed | `probe_trace.wgsl:119-123` reads `meshes[instance.mesh].first_index`, then `triangle_corner` reads `indices[index]` (`:10-11`) |
| adr/0003:3 | "keeps a slot [...] until it stops being a Renderable or draws another Mesh" | yes | confirmed | `prepare.rs:370-382` (`get_or_take`: another Mesh pushes the slot to `freed`) |
| adr/0003:3 | freed slot "taken again once the static TLAS that rays trace holds every static change up to the frame that freed it" | yes | confirmed | `prepare.rs:354-365` (`begin_frame`), `:554-558` (`take_traced`: `freed_in > traced_through` waits) |
| adr/0003:3 | "the next frame when none is pending or a capture waits for the build, a build later otherwise" | yes | confirmed | `acceleration_structures.rs:735-751`: with nothing behind, `traced_through` is the newest Frame data; with `wait` the spare is submitted in the frame and counted as traced next |
| adr/0003:3 | "up to 120 frames and a build after a Far proxy's release" | yes | confirmed | `acceleration_structures.rs:197-199` `FAR_PROXY_BUILD_WAIT_FRAMES: u64 = 120` |
| adr/0003:3 | "what a ray's hit reads [...] is the Instance the entry was built from or one with no Mesh, never another's" | yes | confirmed | follows from the two rows above; tested by `prepare.rs:2013` `a_freed_slot_and_an_unloaded_range_wait_until_they_are_traced_through` and `renderer.rs` `mesh_read_at_the_origin` |
| adr/0003:3 | "A Renderable drawn with another Mesh than its slot last drew gives the slot back [...] and takes another" | yes | confirmed | `prepare.rs:318` `drew_by_slot`, `:376-383` |
| adr/0003:3 | "Prepare numbers its Frame data" | yes | confirmed | `prepare.rs:861` `frame.number += 1` |
| adr/0003:3 | "the static TLAS stamps the static changes it takes with that number" | yes | confirmed | `acceleration_structures.rs:400-425` (`ChangeBatch { frame: self.frame, .. }`) |
| adr/0003:3 | "after each upload the Renderer answers the newest Frame data whose changes the TLAS traced in the next frame holds, which the next prepare is handed" | yes | confirmed | `renderer.rs:1103-1104` → `StaticTlas::traced_through`; `prepare(.., traced_through, ..)` `prepare.rs:720-724`, callers `renderer.rs:2621,2651` |
| adr/0003:3 | unloaded Chunk's range "joins the free ranges as a freed slot is taken again, once the static TLAS [...] no longer names it" | yes | confirmed | `prepare.rs:359-364,501-505` (`waiting_ranges`, `join_freed_ranges(traced_through)`) |
| adr/0003:3 | "refused only once every slot is taken or waits to be taken again" | yes | confirmed | `prepare.rs:383-399`: only `free`, fresh and free ranges are tried; waiting slots are not |
| adr/0013:3 | eighth Budget "`probes`, is for ADR 0020's Probes, the Probe update's ray results, the Instances' Bounce colours [...] and the Light grid" | yes | confirmed | `GpuMemoryKind::Probes` charged by `probes.rs:180,215` (Cascades), `probe_update_pass.rs:170` (rays, Bounce colours, uniforms), `light_grid.rs:57` |
| adr/0013:3 | Bounce colours "since 2026-11-29, [...]" | yes | confirmed | `c5c2b227` (2026-11-29) "Closes [...]" |
| adr/0013:3 | "134,217,728 bytes" | yes | confirmed | `bench/budgets.json` `"probes": 134217728` |
| adr/0013:3 | "from the 2,044,088,320 of the 8 GB that no kind held" | yes | confirmed | 8,000,000,000 − 5,955,911,680 = 2,044,088,320 (computed; `gpu_memory_bytes` 8000000000) |
| adr/0013:3 | "no other kind's Budget moves" | yes | confirmed | `budgets.json` at `7c676077` and now: the seven others equal |
| adr/0013:3 | "the eight come to 6,090,129,408" | yes | confirmed | sum of `budgets.json`'s eight = 6,090,129,408 (computed) |
| adr/0013:3 | "it moves down at M6's exit to what ships" | yes | confirmed | decision `issuecomment-7223047291` item 13 and exit criterion 9 |
| adr/0014:21 | Probes "stand at the middles of the cells of one grid of the Game world" | yes | confirmed | `probes.rs:66-100`: centre an integer count of spacings from the origin, lowest Probe 15.5 (7.5 on Y) spacings below it |
| adr/0014:21 | "whose spacing is a whole number of metres" | yes | confirmed | `probes.rs:12` `[1.0, 3.0, 8.0, 24.0]`; const assertion `:17-24` |
| adr/0014:21 | "a Cascade's centre is an Anchor plus a whole number of metres, which f32 holds" | yes | confirmed | `probes.rs:91-94` and `probe_update_pass.rs:520` `anchor_and_offset(place.centre())` |
| adr/0014:21 | "a Probe composes to the same point in whichever place of its Cascade and whichever Ray scene's frame" | yes | confirmed | follows from the anchor plus whole-metre offset sent in `ProbeCascade` (`probe_update_pass.rs:62-79`) |
| adr/0014:21 | "a lookup places its point [...] from the lowest one's offset from the camera, which the CPU takes in f64" | yes | confirmed | `probes.rs:103-105` (`first_from` in `DVec3`), `probe_update_pass.rs:524` `.as_vec3()`; read `probe_lookup.wgsl:3`, `probe_trace.wgsl:31` |
| adr/0017:18 | "`probes`, holds ADR 0020's Probes under a Budget of 134,217,728 bytes, which ADR 0013 records" | yes | confirmed | as adr/0013 rows |
| adr/0017:18 | what it holds: "the Cascades' irradiance, depth moments and state [...] and [...] a Bounce colour" | yes | wrong (incomplete) | L7-B02: the ray results, the Light grid and the update's own buffers are charged to it too |
| adr/0017:18 | "at dimensions no Budget sets" | yes | confirmed | `probes.rs:5` `PROBE_COUNTS`, a constant |
| adr/0017:18 | "four since 2026-11-29" | yes | confirmed | `CASCADE_COUNT` 4 (`probes.rs:14`); PR `53d68c3f` merged 2026-11-29T23:00Z |
| adr/0017:18 | "a Bounce colour of 8 bytes per Instance slot" | yes | confirmed | `bounce_colour.rs:16` `[u32; 2]`; `probe_update_pass.rs:715-717` |
| adr/0017:18 | "created only with the `probes` Render switch on" | yes | confirmed | `renderer.rs:609` `(switches.probes).then(\|\| ProbeUpdatePass::new(..))` |
| adr/0017:18 | "which is off as it ships" | yes | stale | L7-B01: `renderer.rs:185` `probes: true`, since `04217c7b` (2026-12-03) |
| adr/0018:18 | "A process finds the key of a Texture a scene generates once [...] a later launch in it takes the key held" | yes | confirmed | `cook/texture.rs` `held_cook_keys` and `image_fixed_by_build`; every scene Texture is marked (`cook/mod.rs:827`); test `a_launch_takes_a_held_cook_key_and_still_re_cooks_a_stale_blob_under_it` |
| adr/0018:18 | "(amended 2026-11-30, [...])" | yes | confirmed | `3bca2ab4` (2026-11-30) "Closes [...]" |
| adr/0021:16 | "`max_storage_buffers_per_shader_stage` at least 10" | yes | confirmed | `gpu/mod.rs:356` and the floor test `:897` |
| adr/0021:16 | "the shadow mask pass's compute stage reads and writes ten once it reads the dynamic TLAS's footprint" | yes | confirmed | `SHADOW_MASK_BUILD` (`bind_groups.rs:214-296`): 4 read-only (`lights`, `froxel_lists`, `instance_offsets`, `dynamic_footprint`) + 6 read-write; `RAY_SCENE` holds none; `cb0f6265` "Closes [...]", 2026-11-28 |
| adr/0021:16 | "as the culling pass's reads and writes nine" | yes | confirmed | `FRAME_DRAW` 5 storage + `SCENE_GEOMETRY` 4 visible to compute = 9 |
| adr/0023:13 | "A Probe's light is therefore not pre-exposed" | yes | confirmed | `probe_blend.wgsl:62` multiplies by `PROBE_LIGHT_SCALE` only; no exposure |
| adr/0023:13 | "stored as its irradiance in lux times 2⁻⁴" | yes | confirmed | `probes.rs:51` `PROBE_LIGHT_SCALE: f32 = 0.0625`; divided back in `probe_lookup.wgsl:101` |
| adr/0023:13 | "clamped to 65504" | yes | confirmed | `probe_blend.wgsl:63` `min(irradiance, vec3<f32>(LARGEST_HALF))`, `hdr.wgsl:7` |
| adr/0023:13 | "fp16 holds 1,048,064 lx, ten times the sun's 100,000 lx" | yes | confirmed | 65,504 × 16 = 1,048,064 (computed); `scenes/mod.rs:752` `SUN_ILLUMINANCE = 100_000.0` |
| adr/0023:13 | "its smallest normal value holds 2⁻¹⁰ lx, about 0.001 lx" | yes | confirmed | fp16's smallest normal 2⁻¹⁴ × 16 = 2⁻¹⁰ = 0.000977 (computed) |
| adr/0023:13 | "(2026-11-28, [...])" | yes | confirmed | `1070f2f8` (2026-11-28) "Closes [...]" |
| adr/0026:65 | Far proxy's Cook key, "a generated Texture's once per process" | yes | confirmed | as adr/0018 row |
| adr/0027:26 | "binds nine storage buffers, as many as the Capability floor allowed then" | sample (5th) | confirmed | ADR 0021 at `7c676077`: "at least 9" |
| adr/0027:26 | "ten since 2026-11-28, for the shadow mask pass" | yes | confirmed | as adr/0021 rows |
| research/global-illumination-and-lighting.md:126 | "Measured on `house` (2026-11-30, M4 Pro, [...]): a room's bounces take an update each" | yes | confirmed | PR `59d68044`: "A room's light bounces once an update" |
| …:126 | "Updated every 10.7 frames with no Probe disabled" | yes | confirmed | 8 frames per Cascade cycle (16,384 / 2,048) × 16/12 = 10.67 (computed from `cascade_in_turn`, `probe_update_pass.rs:703-709`) |
| …:126 | "makes 0.915 of the door's opening in 0.5 s at α = 0.1" | yes | confirmed | PR `59d68044`: "the door's opening, room A, Cascade 0: [...] 0.915 of the mean's change" |
| …:126 | "and 0.896 at 0.15" | yes | confirmed | `docs/performance.md:35` ("with 3 of 4 [...] 0.896 at 0.15"); the convergence kit's `final-grid.txt` "3/4 h 0.15 door 0.896" |
| …:126 | "every 12, at α = 0, it makes 0.891 to 0.946 as the step falls in the cycle" | yes | confirmed (raw kit only) | `performance.md:35` gives 0.891 only; the 0.946 upper end is in the convergence kit's `phase-3-0.0.txt` (door 0.946 at 115 and 117 frames), unpublished; see Scope questions |
| research/global-illumination-and-lighting.md:193 | "since 2026-11-29 the Probe update's trace binds the Instances, the Mesh table and both Arenas for compute, [...]" | yes | confirmed | `PROBE_TRACE_INPUTS` (`bind_groups.rs:356-411`): `instances`, `meshes`, `vertices`, `indices`, all `COMPUTE`; `a6800eda` (2026-11-29) "Closes [...]" |
| research/shadow-ray-cost.md:17 | "ray-query tracking, 0.84 of their 1.30 ms" | yes | confirmed | the runtime-checks prototype part 1: `no-ray` −838.6 µs on `town`; 1.30 = tracking 0.84 + loop bounding 0.46, the checks the runtime-checks prototype's call turns off (comment line 115) |
| …:17 | "went off with [...] on 2026-11-30" | yes | confirmed | `e9a713c8` (2026-11-30) "Closes [...]": `shadow_mask` and `probe_trace` built through `create_with_untracked_queries` |
| research/stealthy-blue-noise.md:13 | "Praxis's trace one fixed spiral since 2026-12-02" | yes | wrong | L7-B03: fixed since the trace's first commit, `72d70450` (2026-11-28) |
| …:36 | "flicker against lag is M6's check, answered 2026-12-02" | yes | confirmed | `0e254e4f` (2026-12-02) "Closes [...]" |
| …:46 | "Answered 2026-12-02, at 128 rays and a hysteresis of 0.1, on `house` held still" | yes | confirmed | `probe_update_pass.rs:26` `PROBE_RAYS = 128`, `:36` `0.1`; `performance.md:36` |
| …:46 | "a stealthy set with every mode to ℓ = 15 suppressed leaves pixels 22 8-bit steps from their median over 64 frames and the spiral 21" | yes | confirmed | `performance.md:36`: Fibonacci turned "2 and 21 steps off", stealthy turned "2 and 22" |
| …:46 | "so neither can be turned at that hysteresis" | yes | confirmed | the flicker test's bound is one step (`0e254e4f`'s test name) |
| …:46 | "fixed, each holds within one step and passes the convergence tests" | yes | confirmed | `performance.md:36`: fixed sets within one step; Ticks to nine tenths 29/29/29 and 22/29/29, within 32 |
| …:46 | "which set of a kind is drawn moves the share of the sun's step in a room's mean more than which kind" | yes | confirmed | `performance.md:36`: "that share follows the set drawn, not its kind" (0.899, 0.901, −1.82 Fibonacci; 0.949, 0.870 stealthy) |
| …:46 | "The Probes keep the fixed spiral" | yes | confirmed | `probe_update_pass.rs:719-731`; deviations row 30 |
| research/world-design-pre-mortem.md:59 | "Since [...] (2026-11-29) a Probe's first update where it stands drops it" (the hysteresis) | yes | confirmed | `probe_blend.wgsl:58-63` (`texel.replaced`), ADR 0020's "after its first update since it entered the Cascade" |
| …:59 | "a cut to a place its Cascade shared none of shows the constant ambient for 8 frames, then Probes one update old" | yes | wrong (in part) | L7-B04: true only when every Cascade is emptied; a wider Cascade that still holds the place is read meanwhile |
| …:59 | "since [...] that is the finest Cascade, and each wider one the cut also emptied follows 8 frames later" | yes | confirmed | `probe_update_pass.rs:539-544,693-698` (`first_unfilled`, finest first), `probes.rs:139-153` (filled = shared with the last 8 places) |

65 claims checked: 64 load-bearing, 1 fifth sample, 0 opened by a wrong sample (the one sample was confirmed; the wrong claims are load-bearing and were checked in full anyway).

### Registry verdicts

| key | registry line | verdict | what was opened, what it says, and whether each citing site holds |
|---|---|---|---|
| `majercik-2019-ddgi-hysteresis` | `docs/references.toml:6857` | confirmed | JCGT 8(2) 2019, `paper-lowres.pdf`. p. 10 §4.4: "We set α between 0.85 and 0.98 for all of our results." p. 8, above §4.1: "indirect illumination can sometimes appear to “flow” in and out of areas with dramatic visibility changes, due to the latency in the indirect illumination update". p. 15 §5.3: "This leads to a time-lag artifact for indirect bounces that is most evident in static scenes viewed by a static camera". url, section and quote hold, verbatim. Sites: `global-illumination-and-lighting.md:126` (range and "lag is named, never timed") holds; `:246` (correction that "a frame more each" is the note's inference) holds; `light-lists-for-ray-hits.md:52` (α 0.85 to 0.98) holds; `maxime-heckel-articles.md:59` ("inside the 0.85 to 0.98") holds; `src/render/probe_update_pass.rs:33` (`PROBE_HYSTERESIS_PER_UPDATE`, the share kept) cites it for the meaning of α and departs from the range under `docs/audit/deviations.md` row 33, so it holds |
| `majercik-2019-ddgi-ray-directions` | `docs/references.toml:6345` | confirmed | Same PDF. p. 9 §4.2: "At each of the m active probes, we uniformly sample n spherical directions according to a stochastically-rotated Fibonacci spiral pattern, similar to [McGuire et al. 2017b]." p. 19 Table 1 caption: "For reference, we used 32×8×32 probes with 64 rays/probe for our largest scenes." Verbatim. Sites: `stealthy-blue-noise.md:13` quotes it and gives "64 rays a probe in its largest scenes (Table 1, p. 19)", holds; `src/render/probe_update_pass.rs:720` (a Fibonacci spiral, the same every update) implements the spiral and departs from the rotation under deviations row 30, so it holds |
| `majercik-2021-ddgi-lag` | `docs/references.toml:6882` | confirmed | JCGT 10(2) 2021, `paper.pdf`, p. 9 §4.2: "If the irradiance probes are slow to converge, abrupt lighting changes in a scene can create noticeable lag in the diffuse indirect illumination. The lag is most salient in light-to-dark transitions. [...] We determined experimentally that an exponent of 5.0 leads to best results". Verbatim. Site: `global-illumination-and-lighting.md:126` ("the lag is named, never timed") holds: the passage names the lag and times nothing |

Counts: 3 confirmed, 0 wrong, 0 unsupported, 0 stale, 0 dead.

## `docs/research/light-lists-for-ray-hits.md` (reader L)

I read `docs/research/light-lists-for-ray-hits.md` in full (130 lines) at the frozen commit `82b6d1e0` in the frozen checkout, with its history since `7c676077` (`5b633d3d` added it, `53d68c3f` touched nothing in it, `fec4f068` added the dated L1 record and the corrections), and ADR 0020's Light grid clause at `docs/adr/0020-ray-traced-probe-gi-and-hard-ray-traced-shadows.md:3`. I split the note into claims in document order: load-bearing are the decision record, every statement of what Praxis does, measured or decided, every arithmetic figure about `town`, techniques 1 and 4 (L1's rows) and technique 5 (L2, which I took as the runner-up, see Scope questions), the L1 and L2 options and the Options preamble; the rest I numbered and checked every fifth. Against the code I read `src/render/light_grid.rs`, `src/render/shaders/light_grid.wgsl`, `light_grid_fill.wgsl`, `hit_shading.wgsl`, `probe_trace.wgsl`, `froxel.wgsl`, `src/render/froxel_pass.rs`, the `probes` kind's use in `light_grid.rs:55-65`, `src/render/probes.rs:5-14`, `src/render/prepare.rs:1144-1151`, `src/scenes/town.rs:127-190`, `:328-342`, `src/scenes/mod.rs:637-651` and `src/bench/counters.rs:23`. Figures I checked against `bench/baselines/{apple-m4-pro,nvidia-geforce-rtx-2070-super}/town.json` (now and at `5b633d3d`), `docs/audit/m5.5/scalability.md` (B21, B22, M17, M18), `docs/audit/m5.5/probe-rays/prototype-resolution.md:55-62`, `docs/research/shadow-ray-cost.md`, the bodies and comments of the issues the note links (the spec issue, the two prototype issues that timed 361 and 378 µs, the Light grid ticket) and the merged PR's body (`git show fec4f068`), and the counted log of that ticket's kit (the Light grid kit's `town-counts.log`, frames 60 to 419, recomputed with `python3 -I`). I re-ran the survey's own arithmetic script (the light-list survey's kit's `scripts/town_lamps.py 1.0 skip`, ground points only; its saved output predates the `kept_share_of_all_unshadowed` field) and recomputed the rays table in Python. I downloaded all 30 of my registry entries' sources fresh with `curl` on 2026-12-03 into `sources/<key>.<ext>`: 17 PDFs (each run through `pdftotext -layout` to `<key>.txt`, and matched per page from `pdftotext`'s plain output), 9 pinned GitHub blobs fetched raw at their commits, the 4A Games article live, and three web.archive.org snapshots as pinned; also Godot's `voxel_gi.glsl` at `ed1daf0` (`godot-4.7.2-voxel_gi.glsl`), which no entry pins. Every quote was matched by a script (`python3 -I`, whitespace, quotes and hyphenation normalised, each `[...]` segment searched and its page reported), and I read each section by eye. The live Unreal EULA answered 403 to an automated fetch; the live Lumen World Cache page served a 31 KB shell without the text. I grepped `ref:<key>]` for every key over `docs/adr`, `docs/research`, `docs/audit/deviations.md`, `docs/performance.md`, `CONTEXT.md`, `src`, `tests` and `scripts`, and read each citing site.

### Claim verdicts

| doc:line | claim (quoted, shortened) | load-bearing | verdict | where / evidence |
|---|---|---|---|---|
| :3 | "L1 was taken on 2026-11-30 by [...] ..., whose source check corrected rows 4 and 5 and two sentences about Godot" | yes | confirmed | `fec4f068` merged 2026-11-30; its word diff changes rows 4 and 5 and the Godot sentences at :7 and :69 |
| :5 | "a hit is reached by about one lamp and no point tested by more than four" | yes | confirmed | `town_lamps.py` rerun: means 0.94 and 1.35, maximum 4 |
| :5 | lamp rays take "41 to 50% of the 2 ms", "by arithmetic" | yes | confirmed | recomputed: 41.2% and 50.1% |
| :5 | "65,536 cells would take about 2 ms more (arithmetic)" | yes | confirmed | 549.125 µs × 65,536 / 18,432 = 1,952 µs |
| :7 | "Metro Exodus Enhanced and id Tech 8 list a hit's lights in world-space cells" | yes | confirmed | `4a-2021-...`: "partition our scenes using a world-space grid"; `sousa-2025-...` p. 13, p. 20 |
| :7 | id Tech 8 "8 cascades of 16³ cells with at most 64 ids a cell, lights, reflection probes and decals together" | yes | confirmed | Sousa deck p. 13: "3 id types: Lights (16bit), Reflection Probes (8bit), and Decals (16bit)" (outside the registry quote, inside its section) |
| :7 | "Godot keeps a list of at most 128 per cascade" | yes | confirmed | `gi.cpp:1912`, `:1915`, `:1960`; `gi.h:565` |
| :7 | "Lumen's surface cache samples shadow maps and traces only the shadow rays they cannot resolve" | yes | confirmed | Wright 2022 p. 75 |
| :7 | Godot's SDFGI and VoxelGI trace toward each light of a list at a voxel; "no source read traces a shadow ray to every local light at a hit" | yes | confirmed | SDFGI: `sdfgi_direct_light.glsl:180`, `:318`, `:404`; VoxelGI: `voxel_gi.glsl:297-331`, which no entry cites (L7-L02) |
| :8 | "0.94 lamps on average, 1.35 on streets and sidewalks, at most 4" | yes | confirmed | script rerun: 0.941, 1.346, max 4 |
| :8 | "a cell of 1 to 8 m lists at most 4 lamps, a 16 m cell at most 5" | yes | confirmed | the light-list survey's kit's `town_lamps_output.txt`: max 4, 4, 4, 4, 5 |
| :8 | "65,536 cells of 8 lights takes 2.4 MB, 1.8% of the `probes` Budget" | yes | confirmed | 65,536 × 9 × 4 = 2,359,296; / 134,217,728 = 1.76% |
| :8 | Froxel-style fill "about 2 ms ..., 0.49 ms for the one Cascade" | yes | confirmed | 1,952 µs; 549.125 × 16,384 / 18,432 = 488 µs |
| :8 | id Tech 8 "fills its 32,768 cells in about 0.2 ms on consoles" | yes | confirmed | Sousa p. 13 (16³ × 8), p. 14 "~0.2ms consoles" |
| :9 | every lamp: "664,000 to 782,000 probe rays against 1,331,000" | yes | confirmed | recomputed 664,170 and 782,007; M17 reads 1,331,000 |
| :9 | strongest one "0.63 to 0.80 rays, 836,000 to 908,000 probe rays, keeping 87 to 88%" | yes | confirmed | share reached 0.625, 0.795; 835,602 and 907,739; kept share 0.885 and 0.869 (rerun) |
| :9 | lamp ray "priced at the shadow mask pass's 1.84 ns" | yes | confirmed | `docs/research/shadow-ray-cost.md:33`, "The lamps ... 1.84" |
| :10 | "A deterministic list adds no frame-to-frame variance under a fixed ray set" | yes | confirmed | ADR 0020:3, "128 fixed directions"; `probe_trace.wgsl:106` reads a fixed direction buffer |
| :11 | grid lookup in the shadow mask kernel "cost 361 µs on `town` ([...]), skipping or not" | yes | confirmed | prototype issue's resolution: "Grid read, never skipping \| +361.4 (+2.9%)"; "Its lookup alone costs 361 µs" |
| :12 | "Nothing here was measured. No RTX 2070 SUPER figure was taken, and no cost here rejects a technique." | yes | confirmed | true of the Summary's own figures; the later measured counts sit at :110, :127, outside the Summary |
| :18 | a light reaches a point within its range, where KHR_lights_punctual's window falls to zero | yes | confirmed | `probe_trace.wgsl:66`, `light_grid_fill.wgsl:12` |
| :18 | "The 2 ms ... buys 1,331,000 probe rays, each with the sun ray from its hit and no light work" | yes | confirmed | `docs/audit/m5.5/scalability.md:221` (M17) |
| :24 | row 1: cells in one lookup; id Tech 8 "~0.2 ms consoles, ~0.1 ms PC, 30 MB mostly decals"; class a; shipped Metro, id Tech 8, Just Cause 2, Godot; "Godot MIT" | yes | confirmed | Sousa pp. 13-14; Persson p. 3; `gi.cpp:1907-1978`; `godot-4.7.2-licence` |
| :27 | row 4: exact unshadowed sum; class a; "Godot at voxels (128 lights a cascade, directional ones among them); Lumen only where its shadow maps fail"; 0.94 to 1.35, 41 to 50% | yes | confirmed | `gi.cpp:1914-1951` directional first; Wright p. 75; arithmetic above. VoxelGI's tracing rests on no entry (L7-L02) |
| :28 | row 5: "None read (corrected ...: GI-1.0's lists feed its resampling, row 6)"; K = 1: 0.63 to 0.80, 32 to 37%; K = 2: 0.86 to 1.20, 39 to 47% | yes | confirmed | GI-1.0 p. 9 "select the most important lights for a given point to initialize the reservoirs"; K = 2 from the histogram 0.861 and 1.201, 39.1% and 47.2% |
| :36 | Metro's 256 lights a sample, lights in range per cell | yes | confirmed | `4a-2021-...` quote, live page |
| :36 | id Tech 8: 8 cascades of 16³, first 32 m, 64 ids, OBB against cell box, one async dispatch, 0.2 ms, 30 MB, "Mostly same code ...", coarser cascades over-list | yes | confirmed | Sousa pp. 13, 14, 15, 20 |
| :36 | "Just Cause 2 kept 4 lights per 4 m × 4 m world-space tile" | yes | confirmed | Persson p. 3 |
| :36 | GI-1.0 grid over the hits' bounds; light sphere against a sphere around the cell's box | yes | confirmed | GI-1.0 p. 10 |
| :36 | Godot: a list per SDFGI cascade, cascade box against light box; each voxel traces its distance field toward each light | yes | confirmed | `gi.cpp:1976`; `sdfgi_direct_light.glsl:179-180`, `:318`, `:404` |
| :36 | ReGIR cells around the camera, rebuilt every frame, filled by RIS samples | yes | confirmed | RTXDI `Doc/Integration.md:159`, `:163` |
| :36 | Persson: per cluster an offset and counts into one packed list | yes | confirmed | Persson p. 16 |
| :36 | Froxel pass "tests each of 1,024 point lights against each of 18,432 Froxels in 549 µs on `town`" | yes | confirmed | `froxel.wgsl:36-59`; `froxel_pass.rs:17-31` (32 × 18 × 32); `bench/baselines/apple-m4-pro/town.json` `gpu_pass_microseconds.froxel_pass.median` 549.125 (549.25 at `5b633d3d`) |
| :36 | "3.6 times as many pairs, about 2 ms", two-level cull into a workgroup bit array | yes | confirmed | 65,536 / 18,432 = 3.56; Sousa p. 14 "Gather results into group shared memory, flat bit array buckets"; "which is why" is the note's reading |
| :40 | "most cells are reached by a lamp (65 to 87% from 1 to 8 m, arithmetic below)" | yes | confirmed | occupied share 0.654 to 0.866 |
| :44 | "Praxis's Froxels at 127 in light-buffer order, counting the rest (`froxel.wgsl`, `FroxelLightsOverflowed`)" | yes | confirmed | `froxel_pass.rs:29`; `froxel.wgsl:54-62`; `src/bench/counters.rs:23` |
| :44 | light order on `town` "follows only the light buffer's cut, farthest from the camera first (`prepare.rs`)" | yes | confirmed | `prepare.rs:1144-1151`: query order kept, cut farthest first |
| :44 | "no cell of 1 to 8 m is reached by more than 4 lamps" | yes | confirmed | output file, max 4 |
| :48 | ADR 0020's clause, "a shadow ray to each light of the hit's cell that reaches the hit, up to a cap that Frame stats count"; deterministic; 0.94 to 1.35, "1.04 by B21's uniform density"; Lumen traces this form only where its maps fail | yes | confirmed | ADR 0020:3; `probe_trace.wgsl:49-87`; `scalability.md:183` (B21 "1.04 lamps reach a point"); Wright p. 75 |
| :50 | "the strongest lamp carries 87 to 88% ... and the strongest two 98% (arithmetic), so K = 1 drops 12 to 13% ... and K = 2 under 2%" | yes | confirmed | rerun: kept 0.8846 / 0.8687 (one), 0.9827 / 0.9802 (two) |
| :50 | stays class (a) and deterministic; fits "up to a cap" if the counter counts what the order drops | yes | confirmed | ADR 0020:3 wording; reasoning holds |
| :56 | "The spec already gives a light a flag that keeps it out" | yes | confirmed | spec issue, *The Light grid*: "A light carries a flag that keeps it out"; `light_grid_fill.wgsl:39`, `town.rs:190` |
| :58 | the TLAS-boxes prototype's 361 µs "whether or not it skipped a ray", the query-order prototype's "378 µs for code never taken" | yes | confirmed | first prototype issue: "the code alone costs 378 µs, the occupancy that [...] and [...] found for any code in the ray-query kernel" |
| :58 | "a pass, about 22 heap allocations a frame each (M18)" | yes | confirmed | `scalability.md:222` |
| :75 | 1,024 lamps at the lowest-ranked of 1,600 corners, 4.85 m up, 1.2 m over the street, range 18 m | yes | confirmed | `town.rs:131`, `:136`, `:178-190`, `:335-342`; script's self-check |
| :79-83 | the reach table, every cell | yes | confirmed | rerun and saved output agree to the digit (37.5, 23.6, 6.7; 20.5, 40.6, 12.1; 35.4, 25.0, 7.4; 35/30/23/13/3%) |
| :85 | "A coarser cell lists more lamps a hit then tests and skips, not more rays" | yes | confirmed | `probe_trace.wgsl:66-71`: range tested before any ray |
| :87 | probe ray 1.50 ns, 60.9% hitting, lamp ray 1.84 ns | yes | confirmed | 2 ms / 1,331,000 = 1.503 ns; `prototype-resolution.md:61` "1,277,424 (60.9%)"; `shadow-ray-cost.md:33` |
| :91-95 | the rays table, every cell | yes | confirmed | recomputed: 907,739 / 835,602; 810,559 / 702,176; 782,007 / 664,170; 749,622; shares and added ms to the stated digits |
| :97 | at 262,144 rays "every lamp adds 0.28 to 0.40 ms"; published updates "66,000 to 524,288 rays a frame" | yes | confirmed | 0.277 and 0.395 ms; `shadow-ray-cost.md:117` |
| :99 | memory: 589,824 at K = 8 (0.4%), 8,388,608 at 127; four Cascades 2,359,296 (1.8%), 17,039,360 (12.7%), 33,554,432 (25%) | yes | confirmed | arithmetic; layout `light_grid.rs:60-61` |
| :103 | "Nothing in this note was measured." | yes | stale | the note's own :110 (counted on the M4 Pro) and :127 (timed), added 2026-11-30 (L7-L03) |
| :103 | no RTX figure; "its `town` Baselines come from another engine source" | yes | confirmed | `provenance.source_hash`: M4 Pro `6bb1c689`, RTX `1d0e2e93` (and `bbc81ee5` on the M4 Pro at the survey) |
| :106 | "`town`'s Load radius is 1,024 m (`src/scenes/mod.rs`), not the 256 m of `world`" | yes | confirmed | `src/scenes/mod.rs:640`, `:651` |
| :110 | L1 as taken: 16 × 8 × 16 a Cascade, two spacings, 8,192 cells in 1 MiB, 64-cell blocks, 31 a cell, 4 a hit | yes | confirmed | `light_grid.rs:8-25`, `:54-61`; `probes.rs:5`, `:14`: 4 × 2,048 × 32 × 4 = 1,048,576 |
| :110 | "161,041 hits a frame, 0.48 lamp rays a hit and 1.30 lamps listed for each, at most 4 lamps at a hit, no cell or hit past its capacity" | yes | confirmed | kit log, frames 60 to 419: 161,041.3; 0.4804; 1.3026; most 4; `cell_over` and `hit_over` 0. The PR body carries all but 1.30 |
| :110 | "a hit traces only those it faces too" | yes | confirmed | `probe_trace.wgsl:66` |
| :110 | fill "about 2 ms over 65,536 cells ..., 0.49 ms over the one Cascade" | yes | confirmed | as at :8 |
| :112 | L1: "0.94 to 1.35 rays a hit, 41 to 50%; ... 3.4 to 4.0 ms. A capacity and a cap of 8 never fill on `town`, and 65,536 cells take 2.4 MB. Amends nothing" | yes | confirmed | 2 + 1.40 and 2 + 2.01 ms; reach max 4 to 5 for the cells sized |
| :113 | L2: K = 1 "0.63 to 0.80 rays, 32 to 37%, 12 to 13% ... dropped"; K = 2 "0.86 to 1.20 rays, 39 to 47%, under 2%" | yes | confirmed | as above |
| :127 | "the 77,360 lamp rays a frame of `town`'s street add 217 µs to its GPU frame on the M4 Pro, about 2.8 ns a ray" | yes | confirmed | `fec4f068` body: "A lamp ray costs about 2.8 ns of GPU frame (217 µs over 77,360 rays)"; kit log mean 77,360.1; medians of rounds 10,170.5 − 9,953.8 = 216.7 |
| :128 | "counted since, above, 2026-11-30" | yes | confirmed | :110 |
| :130 | fill cost basis, "549 µs, `town`'s M4 Pro Baseline" | yes | confirmed | baseline 549.125 |
| :7 | (5th) "GIBS and GI-1.0 pick one light by resampling and trace one ray" | sample (5th) | confirmed | Apers p. 41; GI-1.0 p. 9 |
| :14 | (10th) sources: "papers from 2012 to 2023 ..., SIGGRAPH Advances (2022, 2024, 2025), GDC 2024, ..." | sample (10th) | confirmed | Olsson 2012 to Boissé 2023; Wright 2022, Apers 2024, three 2025 decks; Kuenlin GDC 2024 |
| :18 | (15th) "The classes are `CONTEXT.md`'s Temporal classes" | sample (15th) | confirmed | `CONTEXT.md`, Temporal class entry |
| :25 | (20th) row 2 fit, "Amends the spec's 'world-space cells'" | sample (20th) | confirmed | spec issue: "World-space cells over the Cascades" |
| :26 | (25th) row 3 class "b where reservoirs persist" | sample (25th) | confirmed | GI-1.0 p. 9: reservoirs kept in a hash grid; reasoning holds |
| :29 | (30th) row 6 buys "One ray a hit whatever the light count, unbiased" | sample (30th) | confirmed | Bevy `world_cache_update.wesl:86-118`; RIS weight then one visibility ray |
| :29 | (35th) row 6 rays "0.63 to 0.80; 32 to 37%" | sample (35th) | confirmed | recomputed 31.8% and 37.2% |
| :30 | (40th) row 7 maturity "Metro Exodus Enhanced, GIBS, Lumen; DDGI's paper" | sample (40th) | confirmed | 4A article; Apers p. 41; Wright p. 75; DDGI 2019 p. 11 |
| :31 | (45th) row 8 cost "None" | sample (45th) | confirmed | no rays, nothing to price |
| :31 | (50th) row 8 reference code "n/a" | sample (50th) | confirmed | nothing to adapt |
| :32 | (55th) row 9 fit "Fits" | sample (55th) | confirmed | ADR 0020:3 names no pass for the lookup |
| :38 | (60th) Conty Estevez and Kulla "traverse one at each shading point with a single random number, offline" | sample (60th) | confirmed | Conty p. 1 quote and cost ("20 minutes on a quad core Intel i7") |
| :40 | (65th) "The world-space hashed caches of `global-illumination-and-lighting.md`, row 11, hold radiance" | sample (65th) | confirmed | `global-illumination-and-lighting.md:23`, row 11 "Secondary-hit radiance from a cache" |
| :40 | (70th) "Kept across frames in world space, a hashed reservoir is class (b) and fits ADR 0008" | sample (70th) | confirmed | ADR 0008 excludes screen-space history only |
| :44 | (75th) "GI-1.0 alone orders: ... 'a fixed-size list of the most important lights', by each light's radiance at the cell's eight corners" | sample (75th) | confirmed | GI-1.0 p. 10 |
| :52 | (80th) "GIBS does it at its surfels' secondary hits and taps a shadow map when the light has one" | sample (80th) | confirmed | Apers p. 41 |
| :52 | (85th) "Stochastic light culling restricts shadow rays to one by the same resampling" | sample (85th) | confirmed | Tokuyoshi PDF p. 17, §5.3.2 |
| :52 | (90th) "DDGI's α between 0.85 and 0.98 [ref:majercik-2019-ddgi-hysteresis]" | sample (90th) | confirmed | that entry's registry quote, "We set α between 0.85 and 0.98" |
| :54 | (95th) Metro gives each light a shadow map "to provide accurate secondary occlusion" | sample (95th) | confirmed | 4A article |
| :58 | (100th) Lumen builds "a compacted list of shadow rays, which couldn't be resolved by shadow maps", traced afterwards | sample (100th) | confirmed | Wright p. 75 |
| :63 | (105th) Assassin's Creed Shadows: "How local lights are found and shadowed at a hit the deck does not say" | sample (105th) | confirmed | ACS deck pp. 43, 46; no slide of the probe section names a local light's shadow |
| :67 | (110th) "Unreal 5.9's world cache, filled by paths from the screen, says nothing of lights" | sample (110th) | wrong | the pinned snapshot: "At each surface a path hits, Lumen ... samples one light with a shadow ray" (L7-L01); opens *Shipped practice at probe hits* |
| :62 | opened: DDGI hits shaded by the pixel routine; RTXGI's integrations not in the sources | opened | confirmed | DDGI 2019 pp. 10-11 |
| :63 | opened: ACS hits relit from a stored G-buffer, sun from a shadow map else a ray, "the direct lighting from all lights", "0.49 ms of its 1.24 ms on a PS5" | opened | confirmed | ACS pp. 43, 46; `leblanc-conte-2025-acs-probe-timings` cost, "Lighting update 0.49 ms [...] Total (No Async) (0.91) 1.24 ms", its PS5 column |
| :64 | opened: Snowdrop, sun from the CSM else a ray, point lights through the light BVH, shadows not stated | opened | confirmed | Kuenlin pp. 15-16 |
| :65 | opened: id Tech 8 cache hits read the grid and run the raster light loop | opened | confirmed | Sousa p. 20 |
| :66 | opened: GIBS one light by reservoir sampling, a shadow-map tap else a ray | opened | confirmed | Apers p. 41 |
| :67 | opened: Lumen's surface cache, first 8 lights a tile, shadow maps first, compacted rays for the rest | opened | confirmed | Wright p. 75 |
| :68 | opened: Metro, clusters of lights in range, a shadow map each | opened | confirmed | 4A article |
| :69 | opened: "SDFGI: a list per cascade, 128 dynamic lights, each traced through the distance field" | opened | confirmed | `gi.h:565`; `sdfgi_direct_light.glsl:318`, `:404` |
| :69 | opened: "VoxelGI: 32 lights, each raymarched from the voxel where it casts a shadow [ref:godot-4.7.2-gi-light-limits]" | yes (row 4) | unsupported | the cited entry holds the 32 alone; the raymarch is in `voxel_gi.glsl:297-331`, cited by no entry (L7-L02) |
| :69 | opened: "Godot is MIT" | opened | confirmed | `godot-4.7.2-licence` |
| :70 | opened: Bevy Solari, one resampled light from presampled tiles, one visibility ray; MIT or Apache-2.0 | opened | confirmed | `world_cache_update.wesl:86-118`; README L106-L109 |
| :71 | (115th) ReGIR fills cells by resampling and leaves shadowing to the caller; RTXDI under NVIDIA's RTX SDK licence; Cyberpunk not in the sources | sample (115th) | confirmed | `Integration.md:163`, `:165`; `LICENSE.txt` at `fdbd9b3` |
| :115 | (120th) L4: "The same rays; removes the lookup from the ray-query kernel ...; the 361 µs it would avoid is the shadow mask pass's, unmeasured in the Probe update" | sample (120th) | confirmed | as at :11 |
| :123 | (125th) Not verified 3: no Epic documentation of Unreal's ray-tracing light grid found; third-party page not read | sample (125th) | confirmed | a statement of what was read; nothing opened contradicts it |

99 claims checked: 64 load-bearing, 25 fifth samples, 10 opened by a wrong sample. Each multi-cell table row and each run of figures on one line counts once among the load-bearing; :69's VoxelGI clause, which row 4 rests on, is counted there. Of the 129 claims outside the load-bearing set, numbered in document order, the samples are numbers 5 to 125; the 110th was wrong and opened *Shipped practice at probe hits*.

### Registry verdicts

| key | registry line | verdict | what was opened, what it says, and whether each citing site holds |
|---|---|---|---|
| `4a-2021-metro-exodus-enhanced-light-clusters` | 13737 | confirmed | Live article (HTTP 200), all three segments verbatim. Sites: note :36, :54, :68; `shadow-ray-cost.md:117` ("each of up to 256 lights ... a shadow map"): all hold |
| `apers-2024-gibs-one-shadow-ray` | 13784 | confirmed | PDF p. 41, both segments verbatim. Sites: note :52, :66: hold |
| `bevy-0.20.1-licence` | 8689 | confirmed | README at `a0577b5`, L106, L108, L109 verbatim. Sites: note :70; `rain-snow-wetness-and-wind.md:117`; `open-engines-register.md:77`: hold |
| `bevy-0.20.1-solari-world-cache-light-sampling` | 13848 | confirmed | `world_cache_update.wesl` at `a0577b5`, L86 to L118, all four segments verbatim; one of 128 tiles of 1,024, one `trace_visibility`. Sites: note :52, :70: hold |
| `bitterli-2020-restir` | 13590 | confirmed | PDF pp. 1, 9 (quote), 1, 10 (cost) verbatim. Sites: note :52; `shadow-ray-cost.md:71` ("15 to 50 ms at 1080p on an RTX 2080 Ti and a Titan RTX"): hold |
| `boisse-2023-gi-1.0-light-grid` | 13834 | confirmed | arXiv v1 PDF, pp. 9-10 and p. 1 (cost), all segments verbatim. Sites: note :36, :40, :44, :52: hold |
| `conty-kulla-2018-light-tree` | 13821 | confirmed | PDF p. 1, quote and cost verbatim. Site: note :38: holds |
| `falcor-licence` | 13618 | confirmed | `LICENSE.md` at `759aad0`, a three-clause BSD text. Sites: note :38; `shadow-ray-cost.md:71` ("where the light BVH and ReSTIR were built": Moreau p. 4 and Bitterli p. 9 name Falcor): hold |
| `godot-4.7.2-gi-light-limits` | 13854 | wrong (citing site :69) | `gi.h` at `ed1daf0`, L222 and L565-L566 verbatim. Note :44 holds; note :69 cites it for VoxelGI's per-light raymarch, which `gi.h` does not show (L7-L02) |
| `godot-4.7.2-licence` | 8539 | confirmed | `LICENSE.txt` L1, L4 verbatim, MIT. Sites: note :69; `rain-snow-wetness-and-wind.md:111`; `open-engines-register.md:69`: hold |
| `godot-4.7.2-sdfgi-cascade-light-list` | 13860 | confirmed | `gi.cpp` L1907 to L1978 verbatim; directional lights fill the list first (L1914-L1951). Sites: note :36, :44: hold |
| `godot-4.7.2-sdfgi-light-trace` | 13866 | confirmed | `sdfgi_direct_light.glsl` L313, L318, L404 verbatim; one invocation a voxel (L179-L180). Site: note :36: holds |
| `jms55-2026-solari-0.19-world-cache` | 7188 | confirmed | Archive snapshot of 2026-10-14, quote and cost verbatim (the live post also holds the cost line). Sites: note :52; `global-illumination-and-lighting.md:167`: hold |
| `kuenlin-2024-snowdrop-probe-hit-lights` | 13778 | confirmed | PDF pp. 15, 16, 61 (also 62) verbatim; p. 61 is the RTGI performance slide, Xbox Series S. Sites: note :38, :56, :64: hold |
| `leblanc-conte-2025-acs-probe-hit-lighting` | 13765 | confirmed | PDF pp. 43, 46 verbatim. Site: note :63: holds |
| `majercik-2019-ddgi-hit-shading` | 13796 | confirmed | JCGT low-res PDF pp. 10, 11 verbatim. Sites: note :54, :62: hold |
| `majercik-2021-ddgi-hysteresis-thresholds` | 6888 | confirmed | JCGT PDF pp. 10, 11, 25 verbatim. Sites: note :52; ADR 0020:18 ("thresholds that lower it on a change"); `global-illumination-and-lighting.md:132`; `maxime-heckel-articles.md:59`: hold |
| `moreau-2019-dynamic-many-light-sampling` | 13583 | confirmed | PDF pp. 1, 4 verbatim. Sites: note :38; `shadow-ray-cost.md:71` (16.1 ms, RTX 2080 Ti, 1080p): hold |
| `narkowicz-costa-2025-megalights-visible-light-list` | 13604 | confirmed | PDF pp. 14, 24 verbatim. Sites: note :52; `shadow-ray-cost.md:75` (a visible list per 8×8 tile from history), `:77` (quarter rate, "Stochastic bilinear upsampling", p. 24 slide): hold |
| `nvidia-rtx-sdks-licence` | 13610 | confirmed | RTXDI `LICENSE.txt` at `fdbd9b3` verbatim. Sites: note :71; `shadow-ray-cost.md:71`: hold |
| `olsson-2012-clustered-shading` | 13808 | confirmed | Preprint pp. 5 (quote), 1 and 7 (cost) verbatim. Site: note :38: holds |
| `persson-2015-world-space-tiles-and-list-memory` | 13815 | confirmed | PDF pp. 3, 16, 18, every segment verbatim. Sites: note :36 (twice), :44: hold |
| `rtxdi-fdbd9b3-regir-world-space-grid` | 13719 | confirmed | `Doc/Integration.md` at `fdbd9b3`, section at L151, segments at L159, L163, L165. Sites: note :36, :71; `shadow-ray-cost.md:101`: hold |
| `sousa-2025-idtech8-cascaded-light-grid` | 13771 | confirmed | PDF (38 pages, the same 2,877,347 bytes as the kit of 2026-11-28) pp. 13, 14, 15, 20 verbatim; cost p. 14 and p. 13. Sites: note :36, :44, :65; `light_grid_fill.wgsl:6` ("A bit per light of the batch, set where the light reaches into the block"), which implements p. 14's coarse cull into a workgroup bit array: hold |
| `tokuyoshi-harada-2016-stochastic-light-culling` | 13576 | confirmed | JCGT PDF pp. 1, 5, 17 (journal pp. 35, 39, 51) and pp. 9-10 for the cost, verbatim. Sites: note :52; `shadow-ray-cost.md:71`: hold |
| `ue-5.9-preview-lumen-world-cache` | 7176 | wrong (citing site :67) | Archive snapshot of 2026-11-09, all five segments verbatim; the live page served a shell without the text. Note :67 says the page "says nothing of lights"; the same snapshot says each path's hit "samples one light with a shadow ray" (L7-L01). `global-illumination-and-lighting.md:165` and `unity-and-unreal-horizon.md:46` hold |
| `ue-eula-2026-11-engine-code` | 9433 | confirmed | Archive snapshot of 2026-11-05, all three segments verbatim; the live EULA answered HTTP 403 to an automated fetch, so the pinned copy is the one that says the quote. Sites: note :58; `rain-snow-wetness-and-wind.md:17`; `open-engines-register.md:121`: hold |
| `wright-2022-lumen-surface-cache-direct-lighting` | 13790 | confirmed | PDF p. 75, every segment verbatim. Sites: note :44, :48, :58, :67 (its surface-cache half): hold |
| `wyman-panteleev-2021-presampled-light-tiles` | 13841 | confirmed | PDF p. 8; Figure 7's top row is the RTX 3090, "18.3 ms / 0.8 ms" for Amusement Park. Site: note :52: holds |
| `yuksel-2019-stochastic-lightcuts` | 13828 | confirmed | PDF p. 1 verbatim. Site: note :38: holds |
| `majercik-2019-ddgi-hysteresis` (reader B's) | 6857 | not opened | Note :52 "DDGI's α between 0.85 and 0.98" says what its registry quote says |
| `leblanc-conte-2025-acs-probe-timings` (reader P's) | 6912 | not opened | Note :63 "0.49 ms of its 1.24 ms on a PS5" says what its cost field and PS5-column section say |

Counts: 28 confirmed, 2 wrong (citing site), 0 unsupported, 0 stale, 0 dead; 2 other readers' entries judged at their citing sentences only, both holding.

## `docs/research/probe-lookup-and-leaks.md` (reader P)

I read `docs/research/probe-lookup-and-leaks.md` in full at the frozen commit `82b6d1e0` in the frozen checkout, beside ADR 0020's amended lookup clause (0020:3, from "With the switch on, the lit pass takes a fragment's indirect light") and its cage fall-through and Opening clauses (0020:20). I split the note into sentences in document order, merging bare labels ("Sources:", "Published:", "Lookup:", "- **A.") into the sentence they introduce, which gives 225 claims. I counted as load-bearing every claim of the sections and table rows of the options the ADR took or rests on and their runners-up (W1 to W5, P1, L1 to L3, X1, C1 to C3, the Summary bullets that restate them, options A to C), every figure the ADR, a code comment or `docs/audit/deviations.md` repeats, and every sentence saying what Praxis does: 163 claims. The other 62 went by the fifth-sample rule. I read the code the clauses describe: `src/render/shaders/probe_lookup.wgsl`, `probes.wgsl`, `interior_volumes.wgsl`, `interior_belonging.wgsl`, `src/render/probes.rs`, the lookup-box and cycle code of `src/render/probe_update_pass.rs`, `src/render/targets.rs` (depth format), `src/gpu/mod.rs` (storage-buffer limit), `src/render/shaders/main.wgsl:303`, and the oracle tests citing my keys in `src/render/shader_function_tests.rs`. I downloaded every source with `curl` into `sources/` (both JCGT DDGI papers, McGuire et al. 2017, the Snowdrop, Overwatch 2 and The Division decks, Godot's `gi.glsl` raw at `ed1daf0`, NVIDIA's `License.txt`, `docs/DDGIVolume.md` and `docs/ShaderAPI.md` raw at `f33e496`, GPU Gems 3 chapter 8 and the three Unity HDRP 17.0.4 manual pages), reused reader D's copies of the Assassin's Creed Shadows, Ghost of Tsushima and Ghost of Yōtei decks, ran `pdftotext -layout` on each PDF, hardlinked each copy under every key it serves, and matched each quote fragment by script (`python3 -I`) against the text of each page, reading the misses by hand (all were line-break hyphenation or two-column layout, but one). I rendered DDGI 2021's page 19 to read Figure 8, which is an image. I grepped `ref:<key>]` for all 38 keys over `docs/adr`, `docs/research`, `docs/audit/deviations.md`, `docs/performance.md`, `CONTEXT.md`, `src`, `tests` and `scripts`, and read each citing site; I also read the spec (M6's spec) and `7dc66871`'s body with `gh` for the clauses that quote them.

### Claim verdicts

Rows group adjacent claims of one paragraph; a claim number counts the note's 225 claims in document order.

| doc:line | claim (quoted, shortened) | load-bearing | verdict | where / evidence |
|---|---|---|---|---|
| probe-lookup-and-leaks.md:5 (claim 4) | "Every shipped lookup read here that holds depth moments follows DDGI: ... a sample point moved off the surface, and small weights crushed" | yes | unsupported | L7-P03: Snowdrop's and Overwatch 2's decks state no sample-point bias, Overwatch 2's no crush; the note's own W4 and W5 rows do not list them |
| :5 (claim 5) | "They differ in constants and in what replaces the plain normal weight." | sample (4th, not sampled) | not checked | |
| :5 (claim 6) | "None stops light through a wall thinner than the Probe spacing; ... the only blend at an opening found is a value authored per surface" | yes | confirmed | NVIDIA DDGIVolume.md:791-792, Unity leak fixes, Overwatch p. 77, ACS p. 133; GoT p. 52 and Yōtei p. 40 per their registry quotes |
| :7 (claims 7 to 10) | wrap answers a zeroed cage (ACS, Snowdrop); bias 0.2 n + 0.8 view × 0.75 spacing × 0.3; crush below 0.2 | yes | confirmed | ACS p. 105; Snowdrop p. 18 listing; DDGI 2021 p. 8 eq. (2); code `probes.wgsl:119`, `:179`, `:186-193` |
| :8 (claim 11, claim 12, claim 14) | Probes inside geometry turned off by DDGI 2021, NVIDIA, ACS; moved by at most half a cell and 45%; Snowdrop dropped relocation; off weight goes to the rest of the cage | yes | confirmed | DDGI 2021 pp. 14, 16; DDGIVolume.md:734, 745; ACS p. 52; Snowdrop p. 11; code `probes.wgsl:194`, `:221` renormalises |
| :8 (claim 13) | "Unity fills a culled Probe from its neighbours in a bake, Ghost of Yōtei at runtime from a list baked beside it." | sample (5th) | confirmed | Unity panel reference, Probe Dilation Settings (a bake setting); Yōtei p. 22 "at bake time, we capture a list ... at runtime ... we blend those neighbors" |
| :9 (claims 15 to 17) | thin-wall leaks: NVIDIA, ACS "Probe interpolation always leaks", Snowdrop, Overwatch 2, Unity | yes | confirmed | DDGIVolume.md:791-792; ACS p. 133; Snowdrop p. 65; Overwatch p. 77; Unity "Create thicker walls" |
| :9 (claims 18 to 19) | "The shipped answers classify Probes and points: ... The Division and Overwatch 2 by a stencil per volume" | yes | wrong (Overwatch 2 part) | L7-P02 |
| :9 (claims 20 to 22) | GoT and Yōtei blend by w per surface; Yōtei's volumes "pixel perfect, with no blending"; no system gives each interior an identity | yes | confirmed | registry quotes of `patry-2021-got-interior-mask-blend`, `wohllaib-2026-yotei-interior-blend`; ADR 0020:20 |
| :10 (claims 23 to 26) | DDGI 2021 fades over the last cell, finest first, stops at 1; Godot over two cells, last to ambient; C2 against pops; scrolling keeps Probes in place | yes | confirmed | DDGI 2021 pp. 22, 24; `gi.glsl:336-363`; DDGIVolume.md:696; ACS p. 36 |
| :11 (claims 27 to 28) | DDGI 2019's 0.5 ms on an RTX 2080 Ti, Overwatch 2's 330 µs on a GTX 1080, neither at a stated resolution; 16 texture samples | yes | confirmed | DDGI 2019 p. 19 Table 2 and Table 1's caption; Overwatch pp. 17, 28 |
| :11 (claim 29) | "No lookup exists in Praxis ([...] builds it), so nothing here was measured" | yes | stale | L7-P01 |
| :11 (claim 30) | options' costs given as counts, marked arithmetic | sample (6th) | not checked | |
| :13 (claims 32 to 34) | sources list; restrictive licences not read for code; every claim relied on is in the registry | sample (claim 34 is the 9th, claim 35 the 10th) | claim 34 confirmed in passing | all 42 keys the note cites exist in `docs/references.toml` (script) |
| :15 (claim 35) | "Boundaries, ruled out by the ticket: ... a per-pixel gather or anything that keeps screen-space history (ADR 0008), which also rules out Assassin's Creed Shadows' inverse-ray offset as it ships, at the hits of a per-pixel gather" | sample (10th) | confirmed | ACS p. 104: the inverse-ray offset "moves the position backwards along the ray", the ray being its per-pixel gather's |
| :21 (claim 40) | "\"none\" means it publishes none for that part." | sample (15th) | confirmed | every "None" cell checked against its sources: none of W2, W3', W4, W5, W6, P0, P1, P3, L1 to L4, C1 to C3 has a published cost in the decks read |
| :25-:43 (claim 42-claim 44, claim 46, claim 47, claim 50, claim 53-claim 55, claim 57-claim 60) | table rows W1, W2, W3, W4, W5, P1, L1, L2, L3, X1, C1, C2, C3: costs, maturity, ADR fit, reference code | yes | confirmed, but for L1's "Overwatch 2 (stencil)" | as each section below; L1's maturity cell is L7-P02 |
| :34 (claim 51) | P2 row: "0.11 ms, PS5 (AC Shadows)"; "dropped by Snowdrop; Unity in a bake"; "[...] rules it out unless disabling fails" | sample (20th) | confirmed | ACS p. 129 PS5 column "Probe relocation 0.11 ms", header "1024 probes"; Snowdrop p. 11; Unity Virtual Offset; `deviations.md:39` |
| :47 (claims 61 to 65) | W1: DDGI 2019 "standard trilinear interpolation", DDGI 2021 lists it first, Snowdrop and Godot one minus offset; McGuire's two leaks; Yōtei's octree faces | yes | confirmed | DDGI 2019 p. 14; DDGI 2021 p. 4; Snowdrop p. 18; `gi.glsl:228`; McGuire p. 7; Yōtei p. 25; code `probes.wgsl:183-185` |
| :49 (claims 66 to 75) | W2: McGuire's clamped dot; DDGI 2019's soft threshold; Yōtei's wall; ACS wrap; Snowdrop `saturate((d + 1.f) / 2.f)` squared, d in cell units for opaque surfaces; Godot floor 0.005 | yes | confirmed | McGuire p. 6; DDGI 2019 p. 13; Yōtei pp. 27-28; ACS p. 105; Snowdrop p. 18 (`transmissionOpacity == 1` branch, cascade-space positions); `gi.glsl:229`; code `probes.wgsl:186-188` matches Snowdrop |
| :51 (claims 76 to 83) | W3: McGuire's moments; DDGI 2019's biased interpolants; variance highest at the surface; Snowdrop's precision; ACS clamps depth to 3 spacings; one bilinear fetch per Probe | yes | confirmed | McGuire p. 6; DDGI 2019 p. 14; DDGI 2021 p. 8; Snowdrop p. 65; ACS p. 49 (`depth = min(depth / (probeSpacing * 3), 1)`); code `probe_lookup.wgsl:107-113` |
| :53 (claims 84 to 91) | W4: DDGI 2019 normal and view offset; DDGI 2021 eq. (2), 0.3 default, leak from too high a bias; NVIDIA `DDGIGetSurfaceBias`, scale warning; Unity bias in metres; Godot normal only; at most 0.225 m at 1 m | yes | confirmed | DDGI 2019 p. 13; DDGI 2021 pp. 8-9; ShaderAPI.md:119-121; DDGIVolume.md:806-808; Unity options page; `gi.glsl:195`; code `probes.wgsl:118-119`, comment `probe_lookup.wgsl:35` "under a quarter of a spacing" agrees |
| :55 (claims 92 to 97) | W5: DDGI 2019's 5% curve and epsilon tests; Snowdrop and ACS crush below 0.2, Snowdrop by w²/t²; Lauritzen's light-bleeding reduction; uniform `if` 10 to 12% | yes | confirmed | DDGI 2019 pp. 14-15; ACS p. 105; Snowdrop p. 18; GPU Gems 3 §8.4.3; `docs/performance.md:27`; code `probes.wgsl:188-193` |
| :61 (claim 100) | P0: DDGI 2021 back faces record zero irradiance and 80% shorter depth; zero depth would drive the weight to zero and skew Probes seeing a few back faces | sample (25th) | confirmed | DDGI 2021 pp. 8-9: "(1) it would drive the computed Chebyshev weight towards 0 ... (2) probes that see some backfaces ... could have overly skewed average depths" |
| :61 (claim 103) | "Praxis's probe rays see every triangle opaque (ADR 0020)" | yes | confirmed | ADR 0020 "A probe ray sees what a shadow ray sees, every triangle opaque"; `probes.wgsl:44` (back face gives a negative distance) |
| :63 (claims 104 to 111) | P1: DDGI 2019 ignores Probes in walls; DDGI 2021 off states; NVIDIA 32 fixed rays; ACS disables; Snowdrop validity volume; off weight to the cage; `56e566cd` on the state word; 8 loads or none | yes | confirmed | DDGI 2019 pp. 8-9; DDGI 2021 pp. 16-18; DDGIVolume.md:745, 763-765; ACS pp. 41, 52; Snowdrop p. 19; code `probes.wgsl:38`, `:48`, `:194`; disabled read from the moments' sign, belonging from irradiance alpha (`probe_lookup.wgsl:76-85`), so no extra load |
| :65 (claim 114) | "Assassin's Creed Shadows moves a Probe whose nearest depth is too small toward its largest depth, disabling it where that fails" | sample (30th) | confirmed | ACS p. 52 |
| :65 (claims 117 to 118) | a moved Probe adds an offset off `0caf3daf`'s grid; `56e566cd` rules it out | yes | confirmed | `deviations.md:39` "moving Probes is ruled out while disabling them passes its tests" |
| :67 (claim 121) | "A full cage moves no weight across a wall by renormalisation, but a neighbour past the wall may stand in." | sample (35th) | confirmed | follows from Unity's warning ("in different lighting conditions ... light leaks") and the renormalisation in `probes.wgsl:221` |
| :71 (claim 126) | Overwatch 2 leaks "mainly due to probe spacing and thin geometry"; outdoor light "many factors stronger"; lowering weights "does not compensate" | sample (40th) | confirmed | Overwatch p. 77; ACS p. 103 |
| :71 (claim 127) | "M6's charting declined the rule on content these imply" | yes | confirmed | ADR 0020:20 "No rule sets a wall's thickness" |
| :73 (claims 128 to 136) | L1: ACS planes and same classification; Yōtei stencil and two states; Division stencil, sharp transition; Overwatch 2 stencil; Unity four masks; many-state form ships nowhere; compare per Probe | yes | confirmed, the Overwatch 2 sentence as quoted | ACS p. 108; Division pp. 56, 66; Overwatch p. 41; Unity leak fixes; code `interior_volumes.wgsl:58-61` compares the identity held in irradiance alpha |
| :75 (claims 137 to 142) | L2: GoT mask w, 1 − w, renormalise, fallback; Yōtei keeps it; only shipped opening blend; `31902a9d` took the weights, w from the distance to an Opening, not the fallback; since `7dc66871` the next Cascade gives the missing share | yes | confirmed | GoT p. 52; Yōtei registry quote; code `interior_volumes.wgsl:41-61`, `:65-75`, `probes.wgsl:154-161`; `deviations.md:41` |
| :77 (claims 143 to 150) | L3: Yōtei moves the sample into an adjacent node; GoT fallback reads the other side; DDGI 2019's one cage per room; `house` black gap at `3dc3b22d`; `7dc66871` takes the coarser Cascade, sky keeps the edges' weight; a step remains at the cage face | yes | confirmed | Yōtei pp. 31-32; DDGI 2019 p. 9; `7dc66871` body ("6,581 pixels of the gap"); code `probe_lookup.wgsl:39-51`, `probes.wgsl:154-165`; `deviations.md:41` "`house`'s faint step" |
| :79 (claim 153) | "A Praxis fragment takes its belonging from the volumes whatever its Instance" | yes | confirmed | `probe_lookup.wgsl:11-12`, `interior_belonging.wgsl:2-10` take the position alone |
| :81 (claims 155 to 157) | ray-query code cost 1,362 to 4,611 µs against 429 to 754 µs; light through a door arrives by the update's rays | yes | confirmed | `docs/performance.md:4816`; ADR 0020:20 |
| :83 (claims 158 to 161) | X1: DDGI 2021's loop "fast to evaluate" under 10 volumes; stencils; `Depth32Float`, no stencil; storage buffers nine, ten since 2026-11-28 | yes | confirmed | DDGI 2021 p. 24; `targets.rs:12`; `gpu/mod.rs:354-356`, raised to 10 by `cb0f6265` (2026-11-28) |
| :87 (claims 162 to 168) | C1: DDGI 2021 fade and order; NVIDIA blend weight; Godot from 2.5 to 0.5 cells inside along the longest axis, last to ambient; baked systems; 23% of cells | yes | confirmed | DDGI 2021 p. 22; ShaderAPI.md:126; `gi.glsl:315-363`; GoT p. 18; Yōtei p. 36; Overwatch p. 13; 1 − 12,600/16,384 = 0.231 |
| :89 (claims 169 to 172) | C2: popping; tightened by a cell and centred on the camera | yes | confirmed | DDGI 2021 p. 24 |
| :91 (claims 173 to 180) | C3: NVIDIA, DDGI 2021, ACS, Snowdrop scrolling; hysteresis 0; `0caf3daf` keeps an entering plane out for 8 updates; `53d68c3f` built C1 over two cells and C2 | yes | confirmed | DDGIVolume.md:696; DDGI 2021 p. 21; ACS p. 36; Snowdrop pp. 12, 14; code `probes.rs:29`, `:35-43`, `:120-136`; `probe_update_pass.rs:48` (16,384 / 2,048 = 8), `:521-523` |
| :95 (claim 183) | Overwatch 2's apply 330 µs full, 115 µs half, GTX 1080, pixel count unstated | sample (45th) | confirmed | Overwatch p. 28 ("~115", notes "about 116") |
| :97 (claim 186) | "Praxis has no lookup to measure" | yes | stale | L7-P01 |
| :97 (claims 187 to 189) | ADR 0020 gives the lookup a line of its own beside ADR 0019's gate; rejection needs both machines | yes | confirmed | ADR 0020:18 |
| :99-:103 (claims 190 to 200) | `fs_main` reads `sample_mask`, no `sample_index`; 16 fetches, 59.0 million a frame; state in a fetched channel; Metal loop figures; `textureSampleLevel` under non-uniform flow | yes | confirmed | `main.wgsl:303`; 3,686,400 × 16 = 58,982,400; `docs/research/source-audit.md:97`; `docs/performance.md:27`; `probe_lookup.wgsl:44-45` samples with `textureSampleLevel` under a per-fragment `if` |
| :107-:109 (claim 202-claim 209, claim 211, claim 213, claim 214, claim 216, claim 217, claim 219, claim 220) | options A to C: their parts, lookups and amendments; `31902a9d` built L2's weights with w from a rectangle | yes | confirmed | M6's spec holds "stored at a fixed scale that fp16 holds", "Interior volume's identity, or none, and a flag", "oriented boxes under one identity", "Chunk Blobs do not change"; code as above |
| :110 (claim 225) | D "amends [...]'s \"the lookup gives it no weight\" (a ticket's text, not an ADR or spec clause)" | sample (50th) | confirmed | ADR 0020 and M6's spec do not hold the phrase (grep) |
| :118 (claim 231) | "The code supplements of McGuire et al. 2017 and of both DDGI papers were not opened, nor their licences." | sample (55th) | confirmed | consistent with the table's "None read" cells and the Sources line; nothing cites them |
| :121 (claim 237) | "Lumen's 2022 Advances deck was searched, not read in full ... and none was found." | sample (60th) | unsupported (no record), not a defect | a statement of the author's search; no artifact records it, nothing contradicts it |

225 claims; 175 checked: 163 load-bearing, 12 fifth samples, 0 opened by a wrong sample (no sample was wrong).

### Registry verdicts

| key | registry line | verdict | what was opened, what it says, and whether each citing site holds |
|---|---|---|---|
| `godot-4.7.2-sdfgi-cascade-blend` | references.toml:14005 | confirmed | `gi.glsl` raw at `ed1daf0` (tag 4.7.2-stable); every fragment at L336-L363, inside L315-L366. Sites: note :10, :87; `deviations.md:32` "Godot's SDFGI fades over two cells" holds (`blend_to = blend_from + 2.0`). |
| `godot-4.7.2-sdfgi-probe-weights` | :13999 | confirmed | same file, L195, L228, L229, L246 inside L194-L257. Note :47, :49, :53 hold (normal-only bias, floor 0.005). |
| `kuenlin-2024-snowdrop-cascade-placement` | :14053 | confirmed | GDC Vault PDF; fragments on pp. 11, 12, 13, 14 as the section says. Note :65, :91 hold. |
| `kuenlin-2024-snowdrop-indoor-filtering` | :14059 | confirmed | pp. 65, 72. Note :51, :81 hold; the deck heads p. 72 "What's Next?" while its notes say "we have added", which the note's *Not verified* line records. |
| `kuenlin-2024-snowdrop-probe-cascades` | :7079 | confirmed | pp. 7, 13, 14, 15, 17, 65, 68; cost on p. 59. Note :91; GI note :149, :249 hold (4 × 32×32×8, 1,024 a frame, ~162 retraced, 400 rays; 0.715 / 1.868 / 0.258 ms). |
| `kuenlin-2024-snowdrop-probe-sampling` | :14047 | confirmed | pp. 18-19 listing and notes. Note :47, :49, :55, :63 hold; `probes.wgsl:181-195` and the oracle `shader_function_tests.rs:2424-2459` implement the listing (trilinear + 1e-5, squared wrap, floor 1e-6, w³/0.2²). |
| `lauritzen-2007-vsm-light-bleeding` | :13939 | confirmed | NVIDIA's online GPU Gems 3 ch. 8, §8.4.3; every fragment there; the code block is captioned "Example 8-3", the text calls it "Listing 8-3". Note :55 holds. |
| `leblanc-conte-2025-acs-probe-relocation` | :14017 | confirmed | reader D's copy of the deck; pp. 36, 41, 52. Note :63, :65, :91 hold. |
| `leblanc-conte-2025-acs-probe-timings` | :6912 | confirmed | p. 129 (slide 132), PS5 column, header "1024 probes"; quote and cost there. Note :65 holds; ADR 0020:3 "about 66,000" and :12, GI note :128, `light-lists-for-ray-hits.md:63`, `shadow-ray-cost.md:117` hold (164 probes × 20 × 20 texels, the texel count from p. 37 under the companion key). |
| `leblanc-conte-2025-acs-probe-weights` | :14011 | confirmed | pp. 49, 103, 104, 105, 106. Note :7, :49, :51, :55, :71 hold; `probes.wgsl:178` (0.2) and `deviations.md:34` ("builds every Probe's weight at its offset position") hold. |
| `majercik-2019-ddgi-lookup-weights` | :13872 | confirmed | JCGT 8(2) `paper-lowres.pdf`, pp. 13-15. Note :49, :51, :53, :55 hold. |
| `majercik-2019-ddgi-probe-encoding` | :6870 | confirmed | pp. 6, 9, 14, 19, 25. Note :51; `probes.rs:46` (8 and 16 texels); GI note :174, :176; `maxime-heckel-articles.md:57`; `deviations.md:38` (R11G11B10F) hold. |
| `majercik-2019-ddgi-probes-in-walls` | :13878 | confirmed | pp. 8-9 (the elision spans the page break). Note :63, :77 hold. |
| `majercik-2019-ddgi-timings` | :6863 | confirmed | p. 19, Table 2 and Table 1's caption. Note :95; ADR 0020:3 "524,288" (8,192 × 64); GI note :127; `shadow-ray-cost.md:117` hold. |
| `majercik-2019-ddgi-trilinear-blend` | :13390 | confirmed | p. 14. Note :47; `maxime-heckel-articles.md:57` hold. |
| `majercik-2021-ddgi-perceptual-encoding` | :13896 | confirmed | JCGT 10(2) `paper.pdf`, pp. 9-10. Note :57 holds, its "fewer fireflies" from p. 10 within the section. |
| `majercik-2021-ddgi-probe-off-state` | :13908 | confirmed | pp. 16-18. Note :63; `probes.wgsl:51`, `shader_function_tests.rs:2552`; `deviations.md:39`, `:40` hold. |
| `majercik-2021-ddgi-probe-query` | :13884 | confirmed | p. 4. Note :47 holds. |
| `majercik-2021-ddgi-probe-relocation` | :13902 | confirmed | pp. 12-14, 16. Note :65 holds. |
| `majercik-2021-ddgi-rays-against-hysteresis` | :6894 | confirmed | pp. 17, 18, 21, 25; Figure 8 (p. 19, rendered) reads baselines 2.05, 3.7, 2.7 and 0.75 ms. Note :63, :91; GI note :132 (corrected by :247), :141, :195, :247 ("0.75 to 3.7 ms over four scenes") hold. |
| `majercik-2021-ddgi-self-shadow-bias` | :13890 | confirmed | pp. 8-9, eq. (2), Figure 3. Note :51, :53, :61; `probes.wgsl:117-119`; `deviations.md:34` ("adds its self-shadow bias to the sample point for the visibility test": "a new point which we use for the visibility test") hold. |
| `majercik-2021-ddgi-tracking-window` | :13921 | confirmed | pp. 21, 24. Note :89, :91; `probes.rs:34`, `probes.wgsl:82`; `deviations.md:31` ("further from its centre than the distance between two Probes") hold. |
| `majercik-2021-ddgi-volume-blending` | :13927 | confirmed | pp. 22, 24. Note :83, :87; `probes.rs:28`, `probes.wgsl:153`; `deviations.md:32`, `:41` hold. |
| `mcguire-2017-light-field-probes-visibility` | :13933 | wrong (quote) | authors' copy, pp. 6-7; every fragment there, but the quote's "spatiallysmooth" is "spatially-smooth" broken at its hyphen across a line: L7-P04. Note :47, :49, :51 hold. |
| `nvidia-rtxgi-f33e496-licence` | :13951 | confirmed | raw `License.txt` at `f33e496` (2024-02-05); L1 and L27 as quoted. Note :119 holds. |
| `nvidia-rtxgi-f33e496-relocation-classification` | :13957 | confirmed | raw `docs/DDGIVolume.md`; fragments at L734, L745, L751, L763, L765, inside the three named ranges. Note :63, :65 hold. |
| `nvidia-rtxgi-f33e496-scrolling` | :13963 | confirmed | L696, L703 inside L686-L716. Note :91; `probes.rs:69` hold. |
| `nvidia-rtxgi-f33e496-shader-api` | :13975 | confirmed | raw `docs/ShaderAPI.md`, L93, L121, L126. Note :53, :61 ("does the same": the backface store takes a distance and no radiance), :87 hold. |
| `nvidia-rtxgi-f33e496-walls-and-view-bias` | :13969 | confirmed | L791, L792, L799, L806, L808. Note :53, :71 hold. |
| `patry-2021-got-interior-mask` | :6939 | confirmed | reader D's copy; pp. 16, 18, 51, 52. ADR 0020:20 "over tetrahedral probe sets made per streamed location" (p. 18 "Streamed in with location"); GI note :134, :250 hold. |
| `pearce-2025-overwatch-ddgi-apply` | :7202 | confirmed | REAC 2025 PDF; quote p. 17, cost p. 28. Note :95; GI note :158 hold. |
| `pearce-2025-overwatch-ddgi-volumes` | :14065 | confirmed | pp. 13, 17, 41, 77. Note :51, :71, :73, :83, :87 hold; the Summary's use of it, :9, does not (L7-P02). |
| `stefanov-2016-division-probes` | :7143 | confirmed | author's copy; pp. 21, 36, 54, 56, 57, 66. Note :73, :83; GI note :156 hold. |
| `unity-hdrp-17-apv-dilation-settings` | :13993 | confirmed | live manual page, footer 17.0.4. Note :65, :67 hold. |
| `unity-hdrp-17-apv-leak-fixes` | :13981 | confirmed | live page, 17.0.4. Note :67, :71 ("Create thicker walls" is listed first), :73 hold. |
| `unity-hdrp-17-apv-sampling-options` | :13987 | confirmed | live page, 17.0.4; View Bias is also "in meters". Note :53, :95 hold. |
| `wohllaib-2026-yotei-embedded-probes` | :14035 | confirmed | GDC Vault PDF; pp. 21-22. Note :67 holds. |
| `wohllaib-2026-yotei-octree-blend` | :14041 | confirmed | pp. 25, 27, 28, 31, 32, 36. Note :47, :49, :77, :87 hold. |

Other readers' keys, the note's citing sentences against their registry quotes: `leblanc-conte-2025-acs-interior-classification` (note :51, :73) holds; `patry-2021-got-interior-mask-blend` (:75, :77, :87) holds; `wohllaib-2026-yotei-interior-blend` (:73, :75, :79, :83) holds, :73's "no blending" for the Probes' marking being worded in the sibling quote ("Every probe is marked as interior or exterior only, no blending"), which the same sentence cites; `wohllaib-2026-yotei-probes-and-interiors` (:73) holds; `majercik-2019-ddgi-hysteresis` is not cited by the note.

38 entries: 37 confirmed, 1 wrong (quote), 0 unsupported, 0 stale, 0 dead.

## Scope rulings

The verifier's rulings on the questions the readers left open.

- **Splits.** L7-P01 named `:11` and `:97`, and L7-P02 named `:9` and `:36`. One Finding is one defect at one location, so they become L7-P01 (`:11`), L7-P05 (`:97`), L7-P02 (`:9`) and L7-P06 (`:36`).
- **The charting's amendment's later edits (reader A).** A word or clause changed after `7c676077` inside the charting's amendment is in scope, as is the clause it changed. The rest of that amendment is out. L7-A03 stands on this: `fec4f068` cut "which the Light grid does not cover and" from the clause and kept its "only".
- **"384 m" (reader A).** This is not a defect. Read as a reach from the coarsest Cascade's centre (`light_grid.wgsl:16-17`: cells from −½ to 31½ spacings, so 768 m across), it holds. The same sentence sets it against "`world`'s Load radius", a radius, and fec4f068's body reads it the same way. "384 m out along X and Z" would match `:19`'s "336 m", but nothing is wrong.
- **The nested Cascades' date, 2026-11-29 (readers A and B).** This is not a defect. PR `53d68c3f` merged 2026-11-29T23:00:19Z. A date that matches the merge in UTC holds.
- **Figures found only in an uncommitted kit (readers B and L).** The verifier re-ran both. In the convergence kit's `phase-3-0.0.txt` the door's mean runs from 0.891 (60 frames) to 0.946 (115 and 117). Over frames 60 to 419 of the Light grid kit's `town-counts.log`, listed lamps divided by hits is 1.3026, at 161,041.3 hits a frame. Both figures were measured, so they are not `unsupported` in the rubric's sense, and neither is a Finding. But no tracked record holds them (`docs/performance.md:35` gives only 0.891, and fec4f068's body omits 1.30). the kits are untracked, so the next audit cannot reopen them. For "Left for a full lane 7": add 0.946 to `docs/performance.md:35`'s row, and the 1.30 to a record behind `light-lists-for-ray-hits.md:110`.
- **An amendment dated by its decision (reader B).** This is not a defect. The tag "(amended 2026-11-27, [...], decision)" on ADRs 0013 and 0017 dates the decision it links, which made the clause, and it states no behaviour "since" that date. The test applied across this audit: an amendment tag may carry the decision's day or the day it was written (the `7dc66871` tag on ADR 0020:20 is the PR's opening day, 2026-11-30T21:47Z, merged 2026-12-02). A "since" or "until" that dates the code's behaviour must match the commit that changed the code (L7-A02, L7-B03). And a tag does not date the clause's present tense (L7-B01).
- **The dated `first_intersection` clause, ADR 0020:25 (reader D).** This is not a defect. It sits inside "(2026-11-28, [...]: a probe ray asks it for the nearest hit, a shadow ray for the nearest and then any)" and was true at that date (`git show 72d70450:src/render/shaders/probe_trace.wgsl:29`, a probe ray with flags `0u`; the Probe update's own shadow rays came with `a6800eda` on 2026-11-29). The M5 ruling covers it: a clause that carries its own date and was true at it is not a defect. For "Left for a full lane 7": "a shadow-mask ray" would read true today, since `probe_trace.wgsl:79` traces `RAY_FLAG_TERMINATE_ON_FIRST_HIT` alone.
- **The fall-through's date (reader D).** This is not a defect, by the ruling on an amendment dated by its decision. "(amended 2026-11-30, [...]: this clause had ...)" dates the amendment's writing and describes the old text. It dates no behaviour.
- **The probe-lookup note's header date (reader P).** "Researched 2026-11-28 ..., before [...] builds the lookup" dates the research only. Under the M5 ruling, the note's stale present-tense sentences stand. This is clearer here because 67d5ef68, which built the lookup, edited the note and left them. L7-P01 and L7-P05 stand, and so does L7-L03 under its note's header.
- **A key the brief listed that the note does not cite, and Godot's `ed1daf0` dated 2026-08-16 (reader P).** No action. The first is a module-list slip. The second holds in a timezone west of UTC, as the nested Cascades' date does.
- **L2 as L1's runner-up (reader L).** This stands. The note ranks none, and L2 is the option nearest L1 inside ADR 0020's clause.
- **Registry count.** The readers' tables hold 73 `confirmed` entries: A 1, D 4, B 3, L 28 and P 37. The verifier took every tenth of them.

## Findings

The 20 rows that survive the verifier, in id order; the `placement`
column is the triage's. The verifier's cell gives its verdict, its
reason and whether the Finding is load-bearing after its check. The
evidence blocks follow the table; L7-P05 and L7-P06 share their
parents' blocks.

| id | claim | severity | where | evidence | expected | verifier | placement |
|---|---|---|---|---|---|---|---|
| L7-A01 | The hit's shadow-ray offset is 2^-16 of the largest coordinate of the hit, the ray's origin and the triangle's corners, with no floor. | drift; load-bearing (a figure the Decision states), small; misleads whoever reimplements or judges the offset near the TLAS's origin | `docs/adr/0020-ray-traced-probe-gi-and-hard-ray-traced-shadows.md:3` | see block | 2^-16 of the largest of those coordinates and 1 m (`src/render/shaders/probe_trace.wgsl:132`) | `confirmed`: ADR 0020:3 says the shadow ray leaves the hit "along the triangle's normal by 2^-16 of the largest coordinate of it, of the ray's origin and of the triangle's corners". `src/render/shaders/probe_trace.wgsl:132` reads `HIT_OFFSET_SCALE * max(max(extent.x, extent.y), max(extent.z, 1.0))`, and its constant's comment (`:1-3`) says "and of 1 m at least". The 1 m floor is missing from the clause. Load-bearing after: yes. | fix #1256 |
| L7-A02 | The `probes` Render switch was turned on by default on 2026-12-02. | drift; not load-bearing (an amendment's date), small; misleads whoever dates Goldens, Baselines or Bench records by it | `docs/adr/0020-ray-traced-probe-gi-and-hard-ray-traced-shadows.md:3` | see block | amended 2026-12-03 | `confirmed`: ADR 0020:3 says "the `probes` Render switch on by default (amended 2026-12-02, [...]; until then a constant ambient term stood in)". `git show 04217c7b^:src/render/renderer.rs` has `probes: false`. 04217c7b, "Turn the Probes on by default ([...])", is dated 2026-12-03 08:45:43 +0100 and merged 2026-12-03T07:45:44Z. The tag's date is the day the PR was opened (2026-12-02T18:14Z), as `:20`'s `7dc66871` tag is. The defect is the "until then", which ties the code's behaviour to that day, one day early. Load-bearing after: no. | fix #1256 |
| L7-A03 | Past the Load radius only the sun, the sky and emissive surfaces bounce. | drift; load-bearing (a Decision clause, shortened by the `fec4f068` amendment), small; contradicts the same paragraph's Light grid clause and misleads on what bounces past the Load radius | `docs/adr/0020-ray-traced-probe-gi-and-hard-ray-traced-shadows.md:3` | see block | past the Load radius no Chunk's point light bounces; a spawned entity's light in the Cascades does, as do the Probes' further bounces | `confirmed`: In scope: `fec4f068` rewrote this clause by cutting "which the Light grid does not cover and" (word diff), and it kept "only the sun, the sky and emissive surfaces bounce". `src/render/shaders/light_grid_fill.wgsl:38-40` lists every light with `lights[index].bounces != 0u` that `reaches_box`, and tests no Load radius. The same line says "a spawned entity's would be listed", so the "only" contradicts the paragraph. Load-bearing after: yes. | fix #1256 |
| L7-A04 | A ray's hit reads the Probes as the lit pass does, falling to the ambient past the last Cascade. | drift; load-bearing, small; misleads on a hit's light during every fill of the coarsest Cascade, at start and after each reset | `docs/adr/0020-ray-traced-probe-gi-and-hard-ray-traced-shadows.md:3` | see block | a hit takes no light past the Cascades while no cage of the coarsest is filled, and the ambient once one is | `confirmed`: ADR 0020:3 says "a ray's hit reads them in the same way". `probe_trace.wgsl:23-24` reads `let none_filled = any(probe_cascades[last].filled_first + 1u >= probe_cascades[last].filled_end); let outside = select(light.ambient_illuminance.rgb, vec3<f32>(0.0), none_filled);`. The lit pass always passes the ambient (`probe_light.wgsl:3`). `first_unfilled` (`probe_update_pass.rs:690-697`) fills the finest first, so the coarsest Cascade is the last to fill. Load-bearing after: yes. | fix #1256 |
| L7-A05 | An update keeps a tenth of what a Probe held after the Probe's first update since it entered. | drift; load-bearing (the hysteresis's start), small; misleads on when blending begins for a Probe whose first update lacked a sample | `docs/adr/0020-ray-traced-probe-gi-and-hard-ray-traced-shadows.md:3` | see block | after its first update since it entered that had a sample from every ray | `confirmed`: ADR 0020:3 says "keeping a tenth of what each held after its first update since it entered the Cascade". `probes.wgsl:59` reads `select(state, PROBE_FILLING, sampled == PROBE_RAYS)`, and `probe_blend.wgsl:39` keeps the hysteresis only when `in.state == PROBE_FILLED`. `record`'s doc comment (`probe_update_pass.rs:583-586`) says the same: "replace what it holds until one ... has had a sample from its every ray". The impact is small: the next clause of the same sentence states the every-ray condition for an unreached texel. Load-bearing after: yes. | fix #1256 |
| L7-B01 | ADR 0017 says the `probes` Render switch "is off as it ships", but it has been on by default since 2026-12-03. | drift; load-bearing (it states when the `probes` kind and its Bounce colours exist, so what the ledger counts in a default run); misleads anyone sizing GPU memory or reading Bench records from the ADR | `docs/adr/0017-textures-stream-by-mip-geometry-lives-in-fixed-arenas.md:18` | below | "created only with the `probes` Render switch on, which is on as it ships (since 2026-12-03, [...])", or the clause dated, as ADR 0020:3 already is | `confirmed`: ADR 0017:18 says "created only with the `probes` Render switch on, which is off as it ships". `src/render/renderer.rs:185` reads `probes: true`, since 04217c7b (2026-12-03). The trailing "(amended 2026-11-27, [...], decision)" dates the decision, not the clause's present tense. The same sentence carries "since 2026-11-29 ([...])", which was added after that date. So the M5 ruling on dated clauses does not cover it. Load-bearing after: yes. | fix #1256 |
| L7-B02 | ADR 0017's list of what the eighth kind `probes` holds omits the Probe update's ray results, the Light grid and the update's own buffers, which the code charges to it and ADR 0013 names. | drift; load-bearing (it defines a GPU memory kind against its Budget); misleads a reader auditing the ledger or the Budget's headroom; the two ADRs disagree | `docs/adr/0017-textures-stream-by-mip-geometry-lives-in-fixed-arenas.md:18` | below | the list as ADR 0013:3 and the decision give it: the Cascades' irradiance, depth moments and state, the Probe update's ray results and buffers, the Bounce colours and the Light grid | `confirmed`: ADR 0017:18's list is "the Cascades' irradiance, depth moments and state ... and ... a Bounce colour". The code charges "Probe Rays", "Probe Schedule", "Probe Update Counts" and five more buffers (`probe_update_pass.rs:166-240`), and "Light Grid" (`light_grid.rs:57-59`), to `GpuMemoryKind::Probes`. ADR 0013:3 lists "the Probe update's ray results, the Instances' Bounce colours ... and the Light grid". Moved because the Budget's own record, ADR 0013:3, is complete and nothing reads ADR 0017's list. Load-bearing after: no (moved from yes). | fix #1256 |
| L7-B03 | The stealthy blue noise note says Praxis's Probes "trace one fixed spiral since 2026-12-02", but they have traced the same fixed spiral since the trace's first commit on 2026-11-28; 2026-12-02 is when keeping it was decided. | drift; load-bearing in the note (a statement of what Praxis does); low magnitude: misdates the behaviour, so a reader may think Probes were turned per update between 2026-11-28 and 2026-12-02 | `docs/research/stealthy-blue-noise.md:13` | below | "Praxis's trace one fixed spiral, kept on 2026-12-02 (What would decide it, 2)", or "since 2026-11-28" | `confirmed`: `docs/research/stealthy-blue-noise.md:13` says "Praxis's trace one fixed spiral since 2026-12-02". `git show 72d70450:src/render/probe_update_pass.rs:190-193` (2026-11-28) already has "Each ray's direction from a Probe, the same every update". 0e254e4f (2026-12-02) changed only that comment, adding the reason. Moved because what Praxis does is stated right; only the since-date is wrong. Load-bearing after: no (moved from yes). | fix #1256 |
| L7-B04 | The pre-mortem note says a cut to a place the finest Cascade shared none of shows the constant ambient for 8 frames, but a wider Cascade that still holds Probes about the new place is read in that time, so the ambient shows only where every Cascade was emptied. | drift; load-bearing in the note (it is the basis for planning cutscene pre-warm); moderate: overstates what a cut of 32 m to about 370 m shows | `docs/research/world-design-pre-mortem.md:59` | below | "shows the next Cascade that still holds the place, or past them all the constant ambient, for 8 frames, then the finest Cascade's Probes one update old" | `confirmed`: `docs/research/world-design-pre-mortem.md:59` says "a cut to a place its Cascade shared none of shows the constant ambient for 8 frames ... since [...] ... that is the finest Cascade". `probe_lookup.wgsl:39-51` uses the first Cascade whose `cage.share > 0.0` and reaches `blend_outside` only past them all. A wider Cascade keeps the Probes it shares with its last places (`probes.rs` `probes_also_in`, `lookup_box`), so its light is read meanwhile. 53d68c3f, which wrote the sentence, already had this fall-through, so the sentence was wrong at its own date. I did not redo the reader's bound of about 370 m. Load-bearing after: yes. | fix #1256 |
| L7-D01 | ADR 0020 states, as measured, that the next Cascade makes 90% of the lamp's and the door's change "2.1 s at most" after the step, but no measurement records that bound. | drift; low magnitude, since the coarser Cascades sit under no criterion. It misleads a reader who takes the worst case of the next Cascade's lag as measured. | `docs/adr/0020-ray-traced-probe-gi-and-hard-ray-traced-shadows.md:18` | See below | Either drop "and 2.1 s at most", or state it as arithmetic (two updates of a Probe that waits up to 64 frames, 128 frames at 60 a second) outside the "Measured" passage. The measured figure is 91 frames, at the tests' one place in the cycle (`docs/performance.md:35`) | `confirmed`: ADR 0020:18, under "Measured 2026-11-30", says "1.5 s after, and 2.1 s at most". `docs/performance.md:35` gives only "nine tenths ... in 91 frames", at the tests' one place in the cycle. PR `59d68044` (body and comments), the ticket of `59d68044`, commit 59d68044 and the convergence kit's `pr-body*.md` give no 2.1 s; the nearest is "updated once in up to 64 and 128 frames". 128 frames at 60 a second is 2.13 s, a bound worked out from the schedule but filed under "Measured". Load-bearing after: no. | fix #1256 |
| L7-D02 | ADR 0020 says that in Ghost of Yōtei each point the probes are read at is classed as inside or outside by volume geometry, but the cited deck marks surfaces interior, exterior or a blend. In the deck, authored markup takes precedence, and volume geometry is only the default. | drift; not load-bearing for Praxis's own belonging, which is its own identities. It misleads a reader comparing Praxis's Openings with shipped practice into thinking Yōtei classes points hard by geometry, with no blend at doors and windows. | `docs/adr/0020-ray-traced-probe-gi-and-hard-ray-traced-shadows.md:20` | See below | "... and in Ghost of Yōtei by authored surface markup, with its interior volume geometry as the default and doors and windows painted as a blend, whose probes are marked by the surfaces they see [ref:wohllaib-2026-yotei-interior-blend]" | `confirmed`: ADR 0020:20 says points are "classed as inside or outside ... by volume geometry in Ghost of Yōtei". The deck, fetched from its url, says on p. 40 "every surface is marked as interior or exterior or a mix of the two ... those surfaces are marked up as a blend". On p. 47 it says "Other mark up takes precedent over these volumes, but if none was present, we could default to this ... So we still had to vertex paint windows and doors". Load-bearing after: no. | fix #1256 |
| L7-L01 | The survey says Unreal 5.9's Lumen World Cache "says nothing of lights", but the page it cites says each path's hit samples one light through a shadow ray, chosen by energy-based light culling. | drift; not load-bearing for L1; misleads a reader of the survey's practice list and row 6 into missing a shipped (preview) case of one light and one shadow ray at a secondary hit | `docs/research/light-lists-for-ray-hits.md:67` | below | "Unreal 5.9's world cache, filled by paths from the screen, samples one light at each hit with a shadow ray, chosen by energy-based light culling"; row 6's Maturity (:29) could name it beside GIBS | `confirmed`: `light-lists-for-ray-hits.md:67` says Unreal 5.9's world cache "says nothing of lights". The registry's snapshot url, fetched, reads "At each surface a path hits, Lumen evaluates the hit material, adds its emissive light, samples one light with a shadow ray", and "To choose which light to sample, the World Cache uses the energy-based light culling". Load-bearing after: no. | fix #1256 |
| L7-L02 | The survey cites `godot-4.7.2-gi-light-limits` for VoxelGI raymarching toward each light, which that entry (`gi.h` L222, L565-L566) does not show; no registry entry carries `voxel_gi.glsl`, where the raymarch is. | drift; load-bearing (row 4's Maturity, "Godot at voxels", which the Light grid ticket's source check widened to VoxelGI); misleads a source checker, who finds only a constant at the cited lines | `docs/research/light-lists-for-ray-hits.md:69` | below | a registry entry for `servers/rendering/renderer_rd/shaders/environment/voxel_gi.glsl` at `ed1daf0`, L297-L331, cited at :69 (and at :7's VoxelGI clause); the march runs from the light's end of the segment toward the voxel, so "raymarched between the voxel and the light" is the closer wording | `confirmed`: `:69` cites `godot-4.7.2-gi-light-limits` for VoxelGI "raymarched from the voxel". `gi.h` at `ed1daf0`, fetched, has only `uint32_t voxel_gi_max_lights = 32;` at L222 and the SDFGI enum at L565-L566. The march is in `voxel_gi.glsl` at L295-L332 (`float occlusion = raymarch(distance, distance_adv, light_pos, light_dir);`), and no registry entry names that file. Moved: row 4's "Godot at voxels (128 lights a cascade ...)" is SDFGI, which `godot-4.7.2-sdfgi-light-trace` carries, and the VoxelGI clause is true, only cited to the wrong place. Load-bearing after: no (moved from yes). | fix #1256 |
| L7-L03 | The survey's fit section says "Nothing in this note was measured", but since 2026-11-30 the note reports counts measured on `town` on the M4 Pro (:110) and a timed lamp ray (:127); the clause was neither rewritten nor dated. | drift; not load-bearing for a decision; misleads a reader judging which figures in the note are measured (ADR 0013's reading) | `docs/research/light-lists-for-ray-hits.md:103` | below | "Nothing in this note was measured when it was written (2026-11-28); the counts of :110 and the timing of Not verified 7 were measured on the M4 Pro on 2026-11-30" | `confirmed`: `:103` says "Nothing in this note was measured.", but `:110` ("Counted on `town` on the M4 Pro over frames 60 to 419") and `:127` ("timed since, 2026-11-30 ... add 217 µs") were added by fec4f068, which left `:103` as it was. The header ("Researched 2026-11-28") dates only the research. Under the M5 ruling, a stale present-tense sentence under such a header stands. Load-bearing after: no. | fix #1256 |
| L7-P01 | The note says Praxis has no Probe lookup and nothing was measured, though the lookup was built and measured after it was written and the commit that built it edited the note. | drift; load-bearing (a statement of what Praxis does), misleads a reader judging the note's costs as still unmeasured | `docs/research/probe-lookup-and-leaks.md:11` | see block | Dated ("as of 2026-11-28") or rewritten: the lit pass reads the Probes since 2026-11-29 (`67d5ef68`), and ADR 0020:18 gives its figure | `confirmed` (split: `:11` only): `probe-lookup-and-leaks.md:11` says "No lookup exists in Praxis ([...] builds it), so nothing here was measured". 67d5ef68, "The lit pass reads the Probes ([...])" (2026-11-29), built the lookup and edited this note around the sentence. ADR 0020:18 says "the lit pass's lookup adds 594 µs". The header ("Researched 2026-11-28 ..., before [...] builds the lookup") dates the research, not the sentence (M5 ruling). Load-bearing after: yes. | fix #1256 |
| L7-P02 | The note counts Overwatch 2's stencil as a shipped classification of points against thin-wall leaks, which its deck presents as a performance step and not as a leak answer. | drift; load-bearing (L1's row, the chosen option's maturity), small: L1 stands on ACS, Yōtei, The Division and Unity without it | `docs/research/probe-lookup-and-leaks.md:9` | see block | Overwatch 2 left out of the shipped classifications, or named as a stencil that picks one volume per pixel for cost | `confirmed` (split: `:9` only): `:9` (Summary) says "The shipped answers classify Probes and points: ... The Division and Overwatch 2 by a stencil per volume". In the Overwatch 2 deck, fetched, the stencil sits on slides headed "Performance" (pp. 40-41): "Now each pixel will only receive full GI evaluation once". Leaks are answered on p. 77 by "Encourage the use of thicker geometry" and "child volumes to cover tricky areas", and child volumes "blend the last ring of probes ... towards ... the parent volume" (p. 13). The stencil does give each pixel one volume, but for cost, and it classes no Probe. The note's `:73` states this right. Load-bearing after: no. | fix #1256 |
| L7-P03 | The Summary says every shipped depth-moment lookup read moves the sample point and crushes small weights, which Snowdrop's and Overwatch 2's decks do not state and the note's own W4 and W5 rows do not claim. | drift; load-bearing by placement (the Summary of the chosen weights), small | `docs/research/probe-lookup-and-leaks.md:5` | see block | "Every" narrowed to the systems whose sources state each term, as the W4 and W5 rows list them | `confirmed`: `:5` says "Every shipped lookup read here that holds depth moments follows DDGI: ... a sample point moved off the surface, and small weights crushed". Snowdrop's p. 18 listing takes `samplingPosition` unbiased and defers to "the RTXGI presentation". The Overwatch 2 deck, fetched, has no bias and no crush, only "the DDGI algorithm is actually 16 texture samples". The note's own W4 and W5 rows (`:29`, `:30`) list neither deck for the bias. The claim is unsupported rather than refuted. Moved because no ADR clause rests on the "every"; ADR 0020 cites DDGI 2021's bias and Snowdrop's weights directly. Load-bearing after: no (moved from yes). | fix #1256 |
| L7-P04 | The registry quote of `mcguire-2017-light-field-probes-visibility` reads "spatiallysmooth", a word the paper does not hold. | drift; not load-bearing, misleads a script matching the quote | `docs/references.toml:13936` | see block | "spatially-smooth" | `confirmed`: The quote at `docs/references.toml:13936` reads "spatiallysmooth". The authors' copy, fetched, p. 6 (`pdftotext -raw`), reads "corresponding to a spatially-" / "smooth backface test)". Load-bearing after: no. | fix #1256 |
| L7-P05 | The note says Praxis has no Probe lookup and nothing was measured, though the lookup was built and measured after it was written and the commit that built it edited the note. | drift; load-bearing (a statement of what Praxis does), misleads a reader judging the note's costs as still unmeasured | `docs/research/probe-lookup-and-leaks.md:97` | see block | Dated ("as of 2026-11-28") or rewritten: the lit pass reads the Probes since 2026-11-29 (`67d5ef68`), and ADR 0020:18 gives its figure | `confirmed` (split from L7-P01: `:97`): `:97` says "Praxis has no lookup to measure; ADR 0020 gives its figure a line of its own ... from [...]'s first measurement". The evidence and ruling are L7-P01's. The lookup is at `probe_lookup.wgsl:27-52`, and its figure is in ADR 0020:18. Load-bearing after: yes. | fix #1256 |
| L7-P06 | The note counts Overwatch 2's stencil as a shipped classification of points against thin-wall leaks, which its deck presents as a performance step and not as a leak answer. | drift; load-bearing (L1's row, the chosen option's maturity), small: L1 stands on ACS, Yōtei, The Division and Unity without it | `docs/research/probe-lookup-and-leaks.md:36` | see block | Overwatch 2 left out of the shipped classifications, or named as a stencil that picks one volume per pixel for cost | `confirmed` (split from L7-P02: `:36`): `:36`, L1's row against "Leaks through walls thinner than the spacing", lists "Shipped: ... The Division, Overwatch 2 (stencil)". The evidence is L7-P02's. It is load-bearing by the rubric, as the chosen option's row, but small, since L1 stands on the other four systems. Load-bearing after: yes. | fix #1256 |

### L7-A01

ADR 0020, Decision (`0020:3`): "under each directional light whose shadow ray, leaving the hit point, rebuilt from the triangle at the hit's barycentrics, along the triangle's normal by 2^-16 of the largest coordinate of it, of the ray's origin and of the triangle's corners about the Instance's pivot, meets nothing".

Code, `src/render/shaders/probe_trace.wgsl:131-132`:

```
let extent = max(max(abs(origin), abs(position)), corners);
let offset = HIT_OFFSET_SCALE * max(max(extent.x, extent.y), max(extent.z, 1.0));
```

and its constant's comment, `probe_trace.wgsl:1-3`: "The share of the largest coordinate of a hit, rebuilt from its triangle, of its ray's origin and of its triangle's corners about their Instance's pivot, and of 1 m at least, that its shadow rays leave it by". Where every coordinate is under 1 m the offset is 2^-16 m, not 2^-16 of the largest coordinate.

### L7-A02

ADR 0020, Decision (`0020:3`): "The Probes are built and light every Reference scene, the `probes` Render switch on by default (amended 2026-12-02, [...]; until then a constant ambient term stood in for indirect light)".

`git log -S'amended 2026-12-02, [`04217c7b`]'` names 04217c7b, "Turn the Probes on by default ([...])", dated 2026-12-03 08:45:43 +0100; `gh pr view` on PR `04217c7b`: created 2026-12-02T18:14:38Z, merged 2026-12-03T07:45:44Z. On 2026-12-02 `main`'s default was still off. The paragraph's other amendments carry their merge day (`fec4f068`'s fec4f068, 2026-11-30; `82b6d1e0`'s 82b6d1e0, 2026-12-03).

### L7-A03

ADR 0020, Decision (`0020:3`), the charting's clause as `fec4f068` shortened it: "a light can be kept out of the Probe update, and past the Load radius, where no Chunk's point light is in the frame, only the sun, the sky and emissive surfaces bounce (amended 2026-11-30, [...]: this clause said the Light grid does not cover it; the grid covers the Cascades whole, as below)". The same line, later: "The grid covers the Cascades whole, 384 m along X and Z, so past `world`'s Load radius too, where no Chunk's light is in the frame and a spawned entity's would be listed".

Code: `src/render/shaders/light_grid_fill.wgsl:38-43` lists every light with `bounces != 0u` whose range reaches a cell of any Cascade, with no test of the Load radius, and `probe_trace.wgsl:49-82` lights a hit by the cell's lights. So past the Load radius a spawned entity's bouncing point light bounces, and the "only" no longer holds; the hit also reflects the Probes' light there (`probe_trace.wgsl:48`).

### L7-A04

ADR 0020, Decision (`0020:3`): "and past the last, which reaches 336 m along X and Z, to the ambient in the same way ([...], [...]), a Cascade holding none whose eight Probes are not all among those that have stood in it for its last 8 updates ...; a ray's hit reads them in the same way".

Code, `src/render/shaders/probe_trace.wgsl:15-26`: "Past the Cascades it is the sky's, and while no cage of the last one is filled none, so the first updates of a room no light reaches leave it none."

```
let none_filled = any(probe_cascades[last].filled_first + 1u >= probe_cascades[last].filled_end);
let outside = select(light.ambient_illuminance.rgb, vec3<f32>(0.0), none_filled);
```

The lit pass always passes the ambient (`src/render/shaders/probe_light.wgsl:3`). Since the Cascades fill finest first (`src/render/probe_update_pass.rs:693-698`), the coarsest is the last to fill, at start and after every reset (`probe_update_pass.rs:438-443`).

### L7-A05

ADR 0020, Decision (`0020:3`): "two render passes blend them into those Probes' irradiance and depth moments, keeping a tenth of what each held after its first update since it entered the Cascade".

Code: `src/render/shaders/probes.wgsl:52-60`, a Probe read as `PROBE_EMPTY` turns `PROBE_FILLING` only when `sampled == PROBE_RAYS`, and `PROBE_FILLED` only from `PROBE_FILLING`; `src/render/shaders/probe_blend.wgsl:39`, `select(1.0, 1.0 - PROBE_HYSTERESIS_PER_UPDATE, in.state == PROBE_FILLED)`, so every update replaces what the Probe holds until one has sampled every ray. `ProbeUpdatePass::record`'s doc comment (`src/render/probe_update_pass.rs:583-586`) says so: "A Probe's updates replace what it holds until one, since it entered the Cascade, has had a sample from its every ray; each later one keeps the hysteresis of it." A ray that meets an Instance with no Mesh gives no sample (`probe_trace.wgsl:115-117`).

### L7-B01

ADR 0017, the Budgets clause (line 18): "An eighth, `probes`, holds ADR 0020's Probes [...] a Bounce colour of 8 bytes per Instance slot, created only with the `probes` Render switch on, which is off as it ships (amended 2026-11-27, [...], decision)."

Code: `src/render/renderer.rs:111-115`: "Whether the Renderer creates the Cascades of Probes and updates one each frame (ADR 0020), as it ships." and `src/render/renderer.rs:185` `probes: true,` in `impl Default for RenderSwitches`. `git log`: `04217c7b 2026-12-03 Turn the Probes on by default (PR `04217c7b`)`. ADR 0020:3 already reads "the `probes` Render switch on by default (amended 2026-12-02, [...]; until then a constant ambient term stood in for indirect light)". The clause in ADR 0017 was written while the switch was off and was not rewritten or dated when it turned on. A grep of `src`, `docs/adr`, `docs/research`, `CONTEXT.md` and `docs/agents` for "off as it ships" or "off by default" about the Probes finds only this clause.

### L7-B02

ADR 0017 (line 18): "An eighth, `probes`, holds ADR 0020's Probes under a Budget of 134,217,728 bytes, which ADR 0013 records: the Cascades' irradiance, depth moments and state, at dimensions no Budget sets (four since 2026-11-29 [...]), and, since 2026-11-29 ([...]), a Bounce colour of 8 bytes per Instance slot".

ADR 0013 (line 3): "An eighth Budget, `probes`, is for ADR 0020's Probes, the Probe update's ray results, the Instances' Bounce colours (since 2026-11-29, [...]) and the Light grid".

Decision `issuecomment-7223047291`, item 13: "A new kind of GPU memory, `probes`, holds the Probes' textures and state, the update's ray results and the Light grid".

Code: `src/render/probe_update_pass.rs:166-240` creates under `GpuMemoryKind::Probes` "Probe Update Uniform", "Probe Cascades", "Probe Ray Directions", "Probe Rays", "Bounce Colours", "Interior Boxes", "Interior Openings", "Probe Schedule" and "Probe Update Counts"; `src/render/light_grid.rs:55-66` creates "Light Grid" under `GpuMemoryKind::Probes`. The clause's list has been the Cascades plus, since `c5c2b227`, the Bounce colours at every version since `0623045b` (2026-11-28); it never named the ray results or the Light grid.

### L7-B03

`docs/research/stealthy-blue-noise.md:13`: "M6's DDGI probes trace each update along "a stochastically-rotated Fibonacci spiral pattern" [...]. Praxis's trace one fixed spiral since 2026-12-02 (What would decide it, 2)."

`git show 72d70450:src/render/probe_update_pass.rs` (2026-11-28, PR `72d70450`, the commit that added `probe_ray_directions`), lines 190-193: "Each ray's direction from a Probe, the same every update: a Fibonacci spiral's even spread over the sphere about Y [ref:majercik-2019-ddgi-ray-directions]." Commit `0e254e4f` (2026-12-02) says: "The Probes keep the ray set they had, one fixed Fibonacci spiral." The behaviour dates from 2026-11-28; 2026-12-02 is the measurement that kept it.

### L7-B04

`docs/research/world-design-pre-mortem.md:59`: "Since [...] (2026-11-29) a Probe's first update where it stands drops it, so a cut to a place its Cascade shared none of shows the constant ambient for 8 frames, then Probes one update old; since [...] (2026-11-29) that is the finest Cascade, and each wider one the cut also emptied follows 8 frames later."

Code: `src/render/shaders/probe_lookup.wgsl:39-51`: the lookup walks the Cascades finest first and uses the first whose cage has a share (`if cage.share > 0.0`), and only past them all returns `blend_outside(blend, outside)`, the ambient. A Cascade's filled box is the Probes it shares with each of its last 8 places (`src/render/probes.rs:139-153`, `probe_update_pass.rs:521`), and the lookup box is clipped to it (`probes.rs:116-135`). After a cut of d metres along X, a Cascade of spacing s moves round(d/s) spacings and keeps the Probes it shares with its old places, held unchanged, since `first_unfilled` (`probe_update_pass.rs:539-544,693-698`) gives the next 8 frames to the finest. With 32 Probes along X and a reach of 14 spacings (`LOOKUP_REACH_SPACINGS`), the camera stays inside that kept box while round(d/s) is at most about 15, so for spacings 3, 8 and 24 m up to about 45, 120 and 370 m. A cut of 40 m empties the finest Cascade (32 m wide) while the 3 m Cascade still holds the place about the camera, so that Cascade's light is shown, not the constant ambient. The claim holds only for a cut past every Cascade's kept box (about 370 m along X or Z). The 8 frames and the finest-first fill order are confirmed.

### L7-D01

The ADR, `docs/adr/0020-ray-traced-probe-gi-and-hard-ray-traced-shadows.md:18`, Consequences: "Measured 2026-11-30 on the M4 Pro ([[...]]): ... the next Cascade, under no criterion, makes 90% of the lamp's and the door's in its second update of the room, 1.5 s after, and 2.1 s at most."

The records it rests on:

- `docs/performance.md:35`, Measurements behind the code, row `PROBE_HYSTERESIS_PER_UPDATE`: "The next Cascade's Probes in the room, updated once in 64 frames at most, first 35 frames after the step, make nine tenths of the lamp's and the door's change in 91 frames, in over 119 and 140 with 2 of 3 and 0.5; the widest two have none there."
- PR `59d68044`'s body: "Cascade 1 has not been updated in the room by 32 Ticks: its first update there comes 35 frames after the step, and it makes nine tenths of the lamp's and the door's change in 91 frames (1.5 s)".

Neither record, nor the ticket of `59d68044` or its comment, nor the M6 milestone, gives 2.1 s or any figure for the next Cascade at other places in the update's cycle. The 32-count phase sweep in the same row covers the finest Cascade only. 2.1 s matches 128 frames at 60 a second, two updates of a Probe that waits up to 64 frames (`src/render/probe_update_pass.rs:700-708`, Cascade 1 updated one frame in eight; `:46` eight updates a cycle). That is a bound derived from the schedule, and it holds only if two updates always bring 90%, which nothing measured shows. A `grep -rn '2\.1 s'` over `docs`, `CONTEXT.md` and `src` finds it only in the ADR.

### L7-D02

The ADR, `docs/adr/0020-ray-traced-probe-gi-and-hard-ray-traced-shadows.md:20`, Consequences: "each point the probes are read at is classed as inside or outside by planes in Assassin's Creed Shadows, which classes its probes by the same planes [ref:leblanc-conte-2025-acs-interior-classification], and by volume geometry in Ghost of Yōtei, whose probes are marked by the surfaces they see [ref:wohllaib-2026-yotei-interior-blend] (corrected 2026-11-30, [[...]])".

The source, `wohllaib-2026-yotei-interior-blend`, as opened (`sources/wohllaib-2026-yotei-interior-blend.txt`):

- PDF p. 40: "To start, every surface is marked as interior or exterior or a mix of the two. [...] For doors, windows, or cave mouths, we want to have a smooth transition between interior and exterior, so those surfaces are marked up as a blend."
- PDF p. 47: "After our interior volume geometry is rendered, we can use the results as a base line for the interior mark up. Other mark up takes precedent over these volumes, but if none was present, we could default to this. [...] The only downside is that it's pixel perfect, with no blending. So we still had to vertex paint windows and doors."

So a shaded point in Yōtei is not classed as inside or outside by volume geometry. It takes authored markup first, which can be a blend, and falls back to the volume geometry. The registry's quote carries both of these sentences, and the survey states it right (`docs/research/probe-lookup-and-leaks.md:75`: "Ghost of Yōtei keeps it: doors, windows and cave mouths 'are marked up as a blend' ... 'so we still had to vertex paint windows and doors'"). The ADR clause's probe half ("whose probes are marked by the surfaces they see", p. 41) is right.

### L7-L01

`docs/research/light-lists-for-ray-hits.md:67`, *Shipped practice at probe hits*: "**Lumen's surface cache.** First 8 lights a tile, shadow maps first, compacted rays for the rest [ref:wright-2022-lumen-surface-cache-direct-lighting]; Unreal 5.9's world cache, filled by paths from the screen, says nothing of lights [ref:ue-5.9-preview-lumen-world-cache]."

Source `ue-5.9-preview-lumen-world-cache`, opened at its registry url, the web.archive.org snapshot of 2026-11-09 (saved as `sources/ue-5.9-preview-lumen-world-cache.html`), section *How the World Cache Works*: "Every frame, Lumen fills the cache by tracing paths from the screen. It picks one random pixel in each 8 × 8 pixel tile and traces a path of up to three bounces from it. At each surface a path hits, Lumen evaluates the hit material, adds its emissive light, samples one light with a shadow ray, and stores the result in the cell at that point. [...] To choose which light to sample, the World Cache uses the energy-based light culling that 5.9 shares between MegaLights, Lumen hit lighting, LumenPT and the World Cache. Lights that would add too little energy at a point are skipped, so the cache spends its samples on the lights that matter."

The registry quote itself is verbatim on the same page; only the note's sentence misreads it. This claim was the 110th outside the load-bearing set, so its section was opened in full; every other claim there holds.

### L7-L02

`docs/research/light-lists-for-ray-hits.md:69`, *Shipped practice at probe hits*: "**Godot.** SDFGI: a list per cascade, 128 dynamic lights, each traced through the distance field; VoxelGI: 32 lights, each raymarched from the voxel where it casts a shadow [ref:godot-4.7.2-gi-light-limits]." The VoxelGI clause was added by `fec4f068` ("each raymarched from the voxel where it casts a shadow"), and :7 and row 4 (:27) rest on it ("Godot, whose SDFGI and VoxelGI trace a distance field or voxels toward each light"; "Shipped: Godot at voxels").

Registry `godot-4.7.2-gi-light-limits` (`docs/references.toml:13854`): section "gi.h, L222 (VoxelGI) and L565-L566 (SDFGI)", quote "uint32_t voxel_gi_max_lights = 32; [...] MAX_DYNAMIC_LIGHTS = 128, MAX_STATIC_LIGHTS = 1024,". Opened at `ed1daf0`: those lines hold the constants and nothing about tracing.

The claim is true at the same commit in a file no entry pins, `servers/rendering/renderer_rd/shaders/environment/voxel_gi.glsl` (saved as `sources/godot-4.7.2-voxel_gi.glsl`), L297-L331: "if (lights.data[index].has_shadow) { [...] light_pos = to - light_dir * distance; [...] float occlusion = raymarch(distance, distance_adv, light_pos, light_dir);", with `raymarch` at L180 stepping `from += direction * advance` through `texture_sdf`, so the march starts at the light's end of the segment.

### L7-L03

`docs/research/light-lists-for-ray-hits.md:103`, *Fit to Praxis*: "**ADR 0013.** Nothing in this note was measured. No RTX 2070 SUPER figure was taken; its `town` Baselines come from another engine source, so no ratio is quoted, and no cost here rejects a technique."

The same note, :110 (*Options*, added 2026-11-30): "Counted on `town` on the M4 Pro over frames 60 to 419 of its path, on the street: 161,041 hits a frame, 0.48 lamp rays a hit and 1.30 lamps listed for each [...]"; :127 (*Not verified* 7): "(timed since, 2026-11-30: the 77,360 lamp rays a frame of `town`'s street add 217 µs to its GPU frame on the M4 Pro, about 2.8 ns a ray)". Where measured: `fec4f068`'s PR body, *Metrics* and acceptance criteria, and the ticket's kit log the Light grid kit's `town-counts.log`. The Summary's "Nothing here was measured" (:12) speaks of the Summary's own bullets, which hold none of the new figures, so it is not filed.

### L7-P01

`docs/research/probe-lookup-and-leaks.md:11`, Summary, *Cost*: "No lookup exists in Praxis ([...] builds it), so nothing here was measured and no cost in this note rejects a technique". `:97`, *What it costs the lit pass*: "Praxis has no lookup to measure; ADR 0020 gives its figure a line of its own beside ADR 0019's gate, from [...]'s first measurement."

The note's header dates the research 2026-11-28 (`84fbb4e6`). The lookup was built by `67d5ef68` "The lit pass reads the Probes ([...])", 2026-11-29, which itself edited the note (W2, W4 and option A) and left these two sentences. Later edits date what they record ("[...] built the scrolling (2026-11-29)", "[...] (2026-11-29) built C1", "[...] (2026-11-30)", "[...] (2026-11-30)"), which these sentences do not. At the frozen commit the lookup exists (`src/render/shaders/probe_lookup.wgsl:27-52`, on by default since 2026-12-02 per ADR 0020:3) and is measured: ADR 0020:18 "the lit pass's lookup adds 594 µs to it, under the 1,418 µs first set". Whether the header's date covers the sentences is the verifier's call; the note's own practice of dating its later additions argues it does not.

### L7-P02

`docs/research/probe-lookup-and-leaks.md:9`, Summary, *Leaks the test lets through*: "The shipped answers classify Probes and points: Assassin's Creed Shadows and Ghost of Yōtei in two states, The Division and Overwatch 2 by a stencil per volume, Unity by up to four masks." `:36`, the L1 row (answers "Leaks through walls thinner than the spacing"): "Shipped: ... The Division, Overwatch 2 (stencil)".

`pearce-2025-overwatch-ddgi-volumes`, as opened: the stencil is on the slides headed "Performance" (pp. 40-41): "Now each pixel will only receive full GI evaluation once. The stencil fill draws are very cheap"; the leak slide (p. 77) answers leaks with "Encourage the use of thicker geometry" and child volumes: "There can still be light leaking in some areas. Mainly due to probe spacing and thin geometry. Balance between solving every case and using more memory with child volumes to cover tricky areas." The deck classifies no Probe, and presents the stencil as removing repeated evaluation, not leaks. The Division's stencil, by contrast, "Prevents light bleeding through walls" (p. 56). The note's L1 paragraph at :73 quotes Overwatch 2 accurately; the Summary and the row turn that into a leak classification.

### L7-P03

`docs/research/probe-lookup-and-leaks.md:5`, Summary: "Every shipped lookup read here that holds depth moments follows DDGI: a trilinear weight, a weight on the normal, a Chebyshev test on the depth moments, a sample point moved off the surface, and small weights crushed, multiplied together."

The shipped depth-moment lookups the note reads are Assassin's Creed Shadows, Snowdrop and Overwatch 2. Snowdrop's sampling slide (`kuenlin-2024-snowdrop-probe-sampling`, p. 18) takes `samplingPosition` with no bias and defers "to RTXGI presentation" for details; its deck has no sample-point bias anywhere (grep "bias" finds only ray origins and a luma average, pp. 25-27 and 42). Overwatch 2's deck (`pearce-2025-overwatch-ddgi-volumes`) names DDGI and "16 texture samples" and states neither a bias nor a crush. The note's own rows agree with the sources, not the Summary: W4's maturity is "DDGI 2021, NVIDIA SDK, Unity APV; Godot normal only" (:29), W5's "Shipped: Snowdrop, AC Shadows" (:30).

### L7-P04

`docs/references.toml:13936`, `mcguire-2017-light-field-probes-visibility`'s quote: "(i.e., projected area, corresponding to a spatiallysmooth backface test)". The authors' copy, p. 6, right column (`sources/mcguire-2017.txt:385-387`): "(i.e., projected area, corresponding to a spatially-" / "smooth backface test)": a hyphenated compound broken at its hyphen, which the quote joined without it. The rest of the quote is verbatim.

### L7-P05

Split by the verifier from L7-P01, whose block holds the evidence for both lines.

### L7-P06

Split by the verifier from L7-P02, whose block holds the evidence for both lines.

## Registry spot checks

The verifier reopened every tenth of the 73 entries the readers
confirmed, in the order the readers' tables list them, each from its url.

| key | reader | verdict | what the verifier opened |
|---|---|---|---|
| `apers-2024-gibs-one-shadow-ray` (10th) | L | confirmed | The PDF from its url. Both fragments are verbatim on PDF p. 41, whose notes open "For secondary rays ...", as the section says. |
| `jms55-2026-solari-0.19-world-cache` (20th) | L | confirmed | The web.archive.org snapshot of 2026-10-14 from its url. The quote and both cost fragments are verbatim in the post's Stochastic Updates part, the world cache's update. |
| `rtxdi-fdbd9b3-regir-world-space-grid` (30th) | L | confirmed | `Doc/Integration.md` raw at `fdbd9b3`. The section "World-Space sampling and ReGIR" is at L151, and the three fragments are verbatim at L159, L163 and L165. |
| `kuenlin-2024-snowdrop-indoor-filtering` (40th) | P | confirmed | The GDC Vault PDF from its url. The first two fragments are verbatim on p. 65, the last two on p. 72 ("What's Next?", Indoor/Outdoor Aware Probes), as the section says. |
| `majercik-2019-ddgi-timings` (50th) | P | confirmed | JCGT `paper-lowres.pdf` from its url. All three quote fragments are verbatim on p. 19, and every cost cell is there too, in Table 2 and Table 1's caption (the GPU). One form point, not a defect: the cost runs Table 2's rows as text ("Ray generation 0.1"), not as "cell: cell", which the registry's header asks of a quote only. |
| `nvidia-rtxgi-f33e496-licence` (60th) | P | confirmed | `License.txt` raw at `f33e496`. L1 is "NVIDIA RTX SDKs LICENSE", and L27-L28 are "(b) Modify and create derivative works of sample source code delivered in the" / "SDK, and", verbatim with the gap marked. |
| `unity-hdrp-17-apv-leak-fixes` (70th) | P | confirmed | The live manual page from its url, which names 17.0.4. All nine fragments are verbatim. The first one failed my match only because a link closes before its full stop (`colliders</a>.`). |

None of the seven failed.

## Rule candidates

Each candidate is a slip seen twice, with the ids of the Findings of
its kind; the verifier marked each `stands` (two or more surviving
Findings of its kind) or `falls`. The milestone's rules ticket decides.

| rule | finding ids | status |
|---|---|---|
| An amended clause leaves out a floor, a fill-time exception or a condition the code applies and its own comment states | L7-A01, L7-A04, L7-A05 | stands; fix #1256 |
| A shipping default, or a "since" or "until" date on behaviour, written from the decision or the PR's opening, not checked against the commit that changed the code (`git log -S`) | L7-A02, L7-B03 (L7-B01 is the same root: a default left as the decision set it, after the commit that flipped it) | stands; fix #1256 |
| A survey's Summary credits a source with what its deck or its own rows do not give | L7-P02, L7-P03 | stands; fix #1256 |

## Left for a full lane 7

Defects the readers or the verifier saw outside this audit's scope, in
clauses or lines it did not change, or in records it does not hold.
None is a Finding; each is a lead for the next full lane 7, with who saw
it.

- Two figures rest only on measuring kits outside the tree: the 0.946
  of `docs/research/global-illumination-and-lighting.md:126` ("0.891 to
  0.946"), which `docs/performance.md:35` gives only the low end of, and
  the 1.30 lamps listed a hit of
  `docs/research/light-lists-for-ray-hits.md:110`, which no committed
  record holds. Both re-run true from the kits, so neither is
  `unsupported`, but the next audit cannot reopen them (the verifier).
- ADR 0020:25's "a shadow ray for the nearest and then any" is dated
  and was true at its date; since the Probe update's own shadow rays ask
  for any hit alone (`src/render/shaders/probe_trace.wgsl:79`), "a
  shadow-mask ray" would read true today (reader D, the verifier).
- `src/render/shaders/shading.wgsl:11-13` cites `gltf-2.0-metal-and-dielectric-brdf` for "((1 − ior) / (1 + ior))²", which sits at `Specification.adoc:3807`, in `fresnel_mix`, just above the entry's L3815-L3852; the quoted 0.04 is in range, so it is not wrong, only cited a few lines short. (reader A; not verified)
- The quote of `patry-2021-got-interior-mask-blend` (`docs/references.toml:14023`) runs its fragments out of page order (p. 18, p. 52, p. 22, p. 52). Each fragment is verbatim and each gap is marked, so nothing is misquoted. (reader D; not verified)
- `docs/research/probe-lookup-and-leaks.md:73` (L1) says Ghost of Yōtei marks "a pixel by drawing watertight interior meshes into a stencil". That is the default only, the same simplification as L7-D02, though L2 two lines later states it fully. It is another reader's note, so it is not filed here. (reader D; not verified)
- `docs/research/shadow-ray-cost.md:138` (out of scope, unchanged): "The runtime checks ([...]), 1.30 ms, 10.8% of the pass as [...] measured it": the runtime-checks prototype measured all the checks at 1.44 ms (12.0%); 1.30 ms is only the two it recommends turning off (tracking 0.84 + loop bounding 0.46), so the label "the runtime checks" is loose. (reader B; not verified)
- `docs/research/global-illumination-and-lighting.md:126`, second cell (out of scope, unchanged): "The only figure either DDGI paper gives for convergence", which the same note's line 246 corrects (Figure 12's α = 0.8 and 0.95); the cell is not rewritten to match. (reader B; not verified)
- `docs/research/world-design-pre-mortem.md:59` (out of scope, unchanged): "inside the 2 ms probe Budget": the 2 ms is a ceiling on the Probe update's timing set by the decision, not one of ADR 0013's Budgets, which are bytes for `probes`. (reader B; not verified)
- `docs/research/probe-lookup-and-leaks.md:83` puts a point-in-box test at "about 12 ALU operations a box"; ADR 0020's boxes are oriented, and the code's test (`interior_volumes.wgsl:15`) is a 3×3 matrix product, a subtract, an `abs` and a compare, nearer 20; marked arithmetic and not sampled, so not a Finding. (reader P; not verified)
- `docs/research/global-illumination-and-lighting.md:132` still says DDGI 2021's "one performance figure is relative", corrected only further down at :247; outside the changed lines. (reader P; not verified)

## Killed

None: the verifier killed no Finding.
