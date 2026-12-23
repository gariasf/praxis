# M7 sources: Audit lane 7 on M7's ADR, its ADR amendments and their sources

The M7 exit's source check, in the form `docs/agents/audit.md` gives for
Audit lane 7 (docs and rules drift), narrowed to the ADR M7 wrote and to
what changed since the last source check's frozen commit (`6fbec51a`):
ADR 0028 in full; the clauses added to or changed in ADRs 0001, 0002,
0003, 0007, 0008, 0013, 0014, 0016, 0017, 0019, 0020, 0021, 0022, 0023,
0024, 0025 and 0027; the changed sentences of `docs/research/`; and the
rows of `docs/audit/deviations.md` added or changed. Out of scope: the
sky survey as it stood at `8b741c14`, whose own section *Source check,
2026-12-09* reopened its sources, and the 45 registry entries only it
cites; survey rows no decision rests on; registry entries only code
cites; and the field guides. Every `where` is a `path:line` at the frozen
commit `25d6e890`, `main` at the audit's start on 2026-12-22, read in a
checkout detached from other work. Prose claims were checked by the
source-check rubric (load-bearing claims in full, every fifth of the rest
in document order, a wrong sample opening its section); each of the 51
`docs/references.toml` entries in scope was opened by one reader, with
the sentences and code sites that cite it. Four readers at high effort
shared one brief: K on ADR 0028, ADR 0023 and the sky, G on ADR 0020's
Decision paragraph, H on the rest of ADR 0020 and the lighting notes, B on
the other ADRs and notes. One adversarial verifier reopened every Finding
and every tenth registry entry. Finding ids carry the reader's letter.
Severity is `drift` throughout, as the lane brief sets; the magnitude says
whether the claim is load-bearing and whom it misleads. The readers'
downloads (`sources/<key>` below) are kept off the tree; every source is
reopened from its registry url.

## Summary

M7's ADR and amendments hold against their sources: all 51 registry
entries in scope quote their source faithfully, and one, Spartan's, is
cited by ADR 0020 for more than it says. Of 273 prose claims checked, 29
rows of `drift` survive the verifier, 13 of them load-bearing. None shows
the engine doing the wrong thing, and no decision is reversed. Two reasons
ADR 0020 gives for rejecting options need rewording: the rule it sets
surfels against covers the frame's draw alone (L7-H02), and not every radiance
cache read leaves a pixel's own cell unread (L7-H01). With Unity's deck now
public, a second cache lights pixels directly, so whether that option's
rejection needs a reason of its own is the owner's call (*Left for a full
lane 7*).

The other load-bearing rows are figures and statements the code has moved
past: the sky's cost, accepted but still called open (L7-K04); the skip of
two sky tables, timed before one of them took four times the steps
(L7-K06); the sun at `house` (L7-K03); the `probes` kind given its Budget's
values (L7-G01); what a Probe holds along different routes (L7-G02); the
relocation row and note (L7-G04, L7-G05, L7-G06, L7-H05); and two clauses
of ADR 0016 that leave out a case (L7-B05, L7-B06). Eleven of the 29 rows
are one slip, a "since", "until" or "built" dated by the decision or the
pull request's opening and not by the commit. Three Rule candidates stand.

## Counts

| Reader | Prose claims checked | Registry entries opened | Findings filed | Surviving rows |
|---|---:|---:|---:|---:|
| K, ADR 0028, ADR 0023 and the sky (70 load-bearing, 2 sampled, 9 read beyond the sample) | 81 | 17 | 6 | 6 |
| G, ADR 0020's Decision paragraph and the Probes' deviations (48 load-bearing, 2 sampled, 12 read beyond the sample) | 62 | 9 | 9 | 8 |
| H, the rest of ADR 0020 and the lighting notes (52 load-bearing, all 10 others) | 62 | 14 | 8 | 8 |
| B, the other ADRs and notes (63 load-bearing, 5 sampled) | 68 | 11 | 7 | 7 |
| All | 273 | 51 | 30 | 29 |

| Registry verdict | Entries |
|---|---:|
| `confirmed` | 50 |
| `wrong` at a citing site, the quote verbatim (L7-H01) | 1 |
| `unsupported`, `stale`, `dead`, `unopened` | 0 |

All 51 entries take the date of this audit, 2026-12-22, in the change that
lands this report: Spartan's quote was read verbatim at its section, and
its Finding is against ADR 0020.

| Severity class | Surviving rows |
|---|---:|
| `drift`, load-bearing | 13 |
| `drift`, not load-bearing | 16 |
| `image`, `budget`, `correctness`, `health` | 0 |

| Verifier verdict | Findings |
|---|---:|
| `confirmed` | 24 |
| `narrowed` | 5 |
| `killed` | 1 |
| filed | 30 |

The verifier moved six Findings from load-bearing to not (L7-K01, L7-K02,
L7-B01 to L7-B04): in each, what the engine does is stated right and only
the date is wrong.

## ADR 0028, ADR 0023's amendments and the sky (reader K)

I read ADR 0028 in full, tables included, ADR 0023's clauses changed since `6fbec51a`, the sentences of `docs/research/sky-and-aerial-perspective.md` changed since `8b741c14`, and the two rows of `docs/audit/deviations.md` for `sky_tables.wgsl`, all in the frozen checkout at `25d6e890`. I split the text by sentence, one claim a row, and took each row of a table as one claim after comparing every cell. I read against `src/render/sky_pass.rs`, `src/render/shaders/atmosphere.wgsl`, `sky_tables.wgsl`, `sky_draw.wgsl`, `sky_lookup.wgsl` and `sky_view.wgsl`, the haze and the miss (`main.wgsl`, `probe_trace.wgsl`), `src/render/prepare.rs`, `src/environment/mod.rs`, the scenes' suns and exposures, `src/cook/export.rs` and `scripts/cycles-reference/render.py`. For measured figures I read the prototype's two resolution comments, its correction, its two committed summaries, and the descriptions and comments of the PRs that built the sky. I downloaded the sources of my 17 entries with `curl` (PDFs through `pdftotext`), matched each quote's fragments by script against the cited page, and recomputed the atmosphere's optical depths in f64. I ran no build, test or bench. I grepped each key over the ADRs, the notes, `deviations.md`, `docs/performance.md`, `CONTEXT.md`, `src`, `tests` and `scripts`.

### Claim verdicts

| doc:line | claim (quoted, shortened) | load-bearing | verdict | where / evidence |
|---|---|---|---|---|
| adr/0028:3 | "held in four small tables that the GPU rebuilds each frame, as Hillaire 2020 has them" | yes | confirmed | `src/render/sky_pass.rs:188-242`, `:274-278` dispatches every stage each frame; the paper, section 8: "constantly updating the LUTs" |
| adr/0028:3 | "the three together add 265.6 µs [...] and 153.7 µs [...] and 567,264 bytes" | yes | confirmed | the M4 Pro leg's comment (2026-12-08T21:58Z) and `1319/m4-summary.txt` at `1e7397a9`; the RTX 2070 SUPER leg's resolution comment (2026-12-08T18:39Z) and `1319/rtx-summary.txt` at `11cdff65` |
| adr/0028:3 | "from one engine source, `b8b5a4b9`, on both adapters" | yes | confirmed | both summaries' header line gives branch commit `b8b5a4b9` |
| adr/0028:3 | "since 2026-12-09 the sky pass rebuilds the [three] tables [...] and the lit pass draws the sky behind `town`, `world` and `house`" | yes | confirmed | `541fbbdf`, committed 2026-12-09; `src/scenes/mod.rs:616-618`, `:801` |
| adr/0028:3 | "since 2026-12-11 the stage that gives the light at the ground lights the three" | yes | confirmed | `fec05de9`, committed 2026-12-11 |
| adr/0028:3 | "since 2026-12-11 the sky pass builds the aerial perspective volume and both lit pipelines haze every surface from it" | yes | wrong | the mechanism holds (`src/render/shaders/main.wgsl:473`), the date does not: `6c881ce8`, committed 2026-12-12. L7-K01 |
| adr/0028:3 | "since 2026-12-13 a Probe ray that misses [...] reads the sky-view table in its direction" | yes | confirmed | `f7648de4`, committed 2026-12-13; `src/render/shaders/probe_trace.wgsl:164` |
| adr/0028:9 | the four tables' sizes: 256×64, 32×32, 192×108, 32×32×32, each `Rgba16Float`, each written by a compute stage | yes | confirmed | `src/render/sky_pass.rs:53-59`, `:71`, `:188-230` |
| adr/0028:9 | "stands in for the iteration over scattering orders", "99% of what a rebuild of Bruneton's tables costs" | yes | confirmed | paper, sections 5.5.3 and 7: "99% of this cost comes from the many iterations required to estimate multiple scattering" |
| adr/0028:10 | the tables follow the sun, the altitude and the composition in the frame that changes them; "Temporal class (a), reading no screen-space history" | yes | confirmed | no stage binds a history texture (`src/render/sky_pass.rs:188-242`); `CONTEXT.md:158-159` |
| adr/0028:11 | "the lit pass draws the sky from the sky-view table per pixel, with the sun's disc over it" | yes | confirmed | `src/render/shaders/sky_draw.wgsl:25-32` |
| adr/0028:12 | "A fifth stage integrates the sky's illuminance on level ground and takes the sun's [...] times the atmosphere's transmittance toward it" | yes | confirmed | `src/render/shaders/sky_tables.wgsl:174-212`; `src/render/sky_pass.rs:231-241` |
| adr/0028:12 | "The first replaces the scene's constant ambient term and the second the sun's constant illuminance and colour" | yes | confirmed | `src/render/sky_pass.rs:281-294` copies into `ambient_illuminance` and the first light's `intensity` |
| adr/0028:12 | "Hillaire's model works in luminance and illuminance" | yes | confirmed | paper, section 1: "we will be using photometric units (luminance/illuminance)" |
| adr/0028:13 | each fragment "reads the aerial perspective volume once, at its own distance from the camera, in both lit pipelines" | yes | confirmed | `src/render/shaders/main.wgsl:473`; `src/render/shaders/sky_draw.wgsl:37-42`; opaque and thin lit pipelines both run it |
| adr/0028:13 | "spans 32 km in slices that are finer near the camera, the first ending at 31 m and the View distance taking 8 of the 32" | yes | confirmed | 32 km × (1/32)² = 31.25 m; 32 km × (8/32)² = 2 km, `world`'s View distance (`src/scenes/mod.rs`, `view_distance_metres`); `atmosphere.wgsl`, `sky_aerial_perspective_slice_distance` |
| adr/0028:13 | "The survey's A1 set its range to the View distance" | no, read with its section | confirmed | `docs/research/sky-and-aerial-perspective.md:128` |
| adr/0028:14 | a missed Probe ray reads the sky-view table "with no capture of the sky in between" | yes | confirmed | `src/render/shaders/probe_trace.wgsl:164`; `src/render/shaders/sky_view.wgsl:3-7` |
| adr/0028:22 | GPU frame over the sky off, six cells | yes | confirmed | the M4 Pro leg's comment (2026-12-08T21:58Z) and `1319/m4-summary.txt` at `1e7397a9`; the RTX 2070 SUPER leg's resolution comment (2026-12-08T18:39Z) and `1319/rtx-summary.txt` at `11cdff65` |
| adr/0028:23 | stages' sums, six cells | yes | confirmed | same two summaries; S1's listed stages add to 185.2 and 90.2, the sums before rounding being 185.1 and 90.1 |
| adr/0028:24 | S2's rebuild: 88,715 / 53,574 whole, 113 slices, median, p95 and largest | yes | confirmed | same: 88715.2 / 53573.7; 744.5 / 408.1; 873.4 / 744.0; 1316.3 / 1944.1 |
| adr/0028:25 | +950.1 / +496.2 while rebuilding | yes | confirmed | same two summaries |
| adr/0028:26 | GPU memory 567,264, 50,953,696 and 1,350,968 bytes; 60,192,000 on the CPU | yes | confirmed | same two summaries; the CPU figure from the RTX leg's Memory table |
| adr/0028:28 | "S1's four tables hold 567,296 bytes; [...] a one-texel stand-in for each, 32 bytes" | yes | confirmed | (16,384 + 1,024 + 20,736 + 32,768) × 8 = 567,296; less 4 × 8 = 567,264 |
| adr/0028:28 | S1's five stages on both adapters | yes | confirmed | both summaries, line by line |
| adr/0028:28 | "a stage's timestamps overlap its neighbours', so the frame's figure is the one to judge by" | no, read with its section | confirmed | the M4 Pro leg: S3's multiple-scattering stage reads 220.9 µs against 58.5 for the same stage under S1 |
| adr/0028:34-36 | the 18 cells of the error table at 59.76° | yes | confirmed | the RTX 2070 SUPER leg's resolution comment (2026-12-08T18:39Z) and `1319/rtx-summary.txt` at `11cdff65`, every cell equal |
| adr/0028:37-39 | the 18 cells at 0° | yes | confirmed | same table, every cell equal |
| adr/0028:40-42 | the 18 cells at −3° | yes | confirmed | same table, every cell equal |
| adr/0028:44 | his sizes: "a 256×128×32 scattering table and a 64×16 irradiance table" | yes | confirmed | `sources/bruneton-2017-34f14e7-texture-sizes.h:47-61`: 8 × 32 wide, 128, 32; 64 × 16 |
| adr/0028:44 | "it saves 108 µs a frame on the M4 Pro and 16 µs on the RTX 2070 SUPER, for 90 times S1's memory" | yes | confirmed | 265.6 − 157.8 = 107.8; 153.7 − 138.1 = 15.6; 50,953,696 / 567,264 = 89.8 |
| adr/0028:44 | "113 frames of slices, 1.9 s at 60 frames a second" | yes | confirmed | 113 / 60 = 1.88 s |
| adr/0028:44 | "The sun moves without a rebuild"; the RTX comment says otherwise, "which the prototype's code does not do" | yes | confirmed | the correction comment on the prototype's ticket, 2026-12-09T07:43Z, naming the scattering table's sun-zenith index |
| adr/0028:44 | "within 0.22 EV at noon and 0.05 at −3°, against S1's 0.19 and 0.08" | yes | confirmed | largest magnitudes of the five sky and ground cells in rows :34, :35, :40, :41 |
| adr/0028:45 | "ground-level dataset at its clearest visibility, 131.8 km", "a 103 MB dataset" | yes | confirmed | `sources/prague-sky-model-2385c91-licence.md:54` and `:82` |
| adr/0028:45 | "its own sky view 274.9 µs and 135.1 µs"; costs the most on each adapter | yes | confirmed | `s3 sky_view` in both summaries; row :22 |
| adr/0028:45 | "it still needs S1's transmittance, multiple-scattering and aerial perspective tables for A1"; "0.48 to 1.05 EV dark at −3°" | yes | confirmed | RTX leg, "What was built"; row :42 |
| adr/0028:46 | "A1 costs 66.2 µs [...] and 24.9 µs", "the sky's draw and A1 together add 111.6 µs", the tonemapping pass "371.8 µs and 192.7 µs" | yes | confirmed | (2820.0 − 2290.5) / 8 = 66.2; 2402.1 − 2290.5 = 111.6; both summaries |
| adr/0028:46 | "to be priced only if A1's lookup cost the lit pass more than a pass would" | no, read with its section | confirmed | the prototype ticket's body: "with A2 priced if A1's lookup costs the lit pass more than a pass would" |
| adr/0028:47 | "P1 costs the Probe update 3.3 µs on the M4 Pro and 3.6 µs on the RTX 2070 SUPER" | yes | confirmed | both summaries |
| adr/0028:47 | "Lumen's misses sample a sky light that is updated over many frames" | yes | confirmed | `wright-2022-lumen-sky-misses`, PDF pages 46 and 169 |
| adr/0028:47 | "an 8×8 texture [...] and as a 128×128 cube map", each frame | yes | confirmed | `leblanc-conte-2025-acs-probe-cascades`, PDF page 47; `bevy-0.20.1-atmosphere-environment-light` |
| adr/0028:47 | "the test [...] that a miss reads what the camera sees in its direction" | no, read with its section | confirmed | `src/render/renderer.rs:4276` |
| adr/0028:51 | ADR 0020's miss clause names P1; ADR 0023's first paragraph names the background, ambient and sun; the three dates | yes | confirmed | `docs/adr/0020-*.md`, its Decision's miss clause; `docs/adr/0023-*.md:3`; `541fbbdf`, `fec05de9`, `f7648de4` |
| adr/0028:52 | "The cost is not yet accepted." | yes | stale | the owner accepted each part's cost on 2026-12-09, 2026-12-10 and 2026-12-11. L7-K04 |
| adr/0028:52 | "`b8b5a4b9`, which pinned wgpu 30" | sample (5th) | confirmed | `git show b8b5a4b9:Cargo.toml`: `wgpu = { version = "30", ...` |
| adr/0028:53 | the two tables change only with the atmosphere or the ground's albedo; "valid for any point of view and light direction" | yes | confirmed | neither stage binds the `sky` uniform (`src/render/sky_pass.rs:189-204`); paper, end of section 5.5.3 |
| adr/0028:53 | "sum to 111.7 µs on the M4 Pro and 48.1 µs on the RTX 2070 SUPER" | yes | confirmed | 24.7 + 70.5 + 16.5 and 10.4 + 31.5 + 6.2 |
| adr/0028:53 | "built the sky pass rebuilding all three each frame, which reads 197 µs on `town` and 185 µs on `world`" | no, read with its section | wrong | the figures are of a placement that was not merged. L7-K05 |
| adr/0028:53 | the M4 Pro's skip: 210 to 82, 208 to 83; 20,540 to 20,536; 8,750 to 8,736 | yes | confirmed | metrics of `fec05de9`'s PR, three rotated rounds of 2026-12-11: 210 against 81–83, 207–208 against 82–84; frame medians 4 µs and 14 µs lower |
| adr/0028:53 | the RTX 2070 SUPER's skip and its rounds | yes | confirmed | the linked comment, 2026-12-11T19:18Z: 63.6 to 25.6, 63.5 to 25.5; 9,117.7 to 8,957.4; 5,109.2 to 5,004.1; rounds −9, −4, −128 |
| adr/0028:53 | "the skip saves [...] at most its 38 µs of sky pass on the RTX 2070 SUPER" | yes | stale | true of a 64-step transmittance stage; `e07bd154` made it 256 steps. L7-K06 |
| adr/0028:54 | "a red-to-blue ratio of 1.05, against 0.18 [...] and 0.31"; "within 0.12 EV of Blender's sky" | yes | confirmed | M4 Pro leg: 92/87 = 1.06 as printed, its text 1.05; 38/213 = 0.18; 19/61 = 0.31; S1's noon row −0.12, −0.01, +0.00 |
| adr/0028:54 | "Hillaire names spectral rendering as future work" | yes | confirmed | paper, section 9 |
| adr/0028:54 | the twilight ticket's two triggers | no, read with its section | confirmed | its body: "the first Reference scene whose sun stands under about 5°, or [...] the charting of [the] time-of-day line" |
| adr/0028:55 | "0.43 EV bright"; a point at the disc's centre against "Cycles' 0.545° disc" | yes | confirmed | row :37; `sky_tables.wgsl:98-102` tests the centre alone; RTX leg, "What the errors show" |
| adr/0028:56 | "S1 at −3° reads +0.45 EV there with P1 off" | yes | confirmed | RTX leg, "What the errors show" |
| adr/0028:57 | the three limits; "marched with no shadow from the scene [...]; the planet's own shadow is kept" | yes | confirmed | paper, section 5.5.1 and the list with Figure 12; `sky_tables.wgsl:98-102` |
| adr/0028:57 | "The sky-view table loses accuracy seen from space" | no, read with its section | confirmed | paper, section 7 |
| adr/0028:58 | his aerosols "have an optical depth of 0.0053 straight up from the ground" | yes | confirmed | 4.44e-3 per km × 1.2 km = 0.00533 |
| adr/0028:58 | "hazes them by at most 18 8-bit steps" | no, read with its section | confirmed | the body of the ticket `e07bd154` closed: "by at most 13–18 8-bit steps" |
| adr/0028:58 | "Since 2026-12-13 [...] the aerosols have an optical depth of 0.1" | yes | wrong | the value holds (`src/render/sky_pass.rs:27`), the date does not: `e07bd154`, committed 2026-12-14. L7-K02 |
| adr/0028:58 | "the most a crystal clear sky holds" | yes | confirmed | NASA: "An optical thickness of less than 0.1 (palest yellow) indicates a crystal clear sky" |
| adr/0028:58 | extinction is depth over scale height, 0.9 of it scattered, "as Bruneton's code builds the medium"; the rest stays Hillaire's | yes | confirmed | `src/render/sky_pass.rs:21-39`; `demo.cc:230-234`, `:260-271`; `SkyAtmosphereCommon.cpp:16-47` |
| adr/0028:58 | at 64 steps −6.7% on the aerosols and up to −4.4% on the whole air; at 256 up to −0.29% | yes | confirmed | recomputed in f64 over 51 zenith cosines: −6.73%, −4.37% (red, straight up), −0.29% |
| adr/0028:58 | "34 to 55 µs to the sky pass"; the GPU frame within noise | yes | confirmed | metrics of `e07bd154`'s PR: +54.5, +37.5, +34.0; frames −101.4, −106.8, −81.5 |
| adr/0028:58 | grey at 0.3, in Cycles as in the tables; the owner chose 0.1 | yes | confirmed | the linked decision comment, 2026-12-13T09:40Z |
| adr/0028:59 | "133,800 lx [...]; the prototype took 128,000 lx" | yes | confirmed | `src/render/sky_pass.rs:47`; Kittler and Darula, p. 153: "its average 133.8 klx"; RTX leg, Reference |
| adr/0028:60 | storage textures from compute, one 3D; the prototype ran on Metal and Vulkan only | sample (10th) | confirmed | `src/render/sky_pass.rs:116-123`; the two summaries' adapter lines |
| adr/0028:61 | both licences; "what the build keeps of them cites both" | yes | confirmed | `src/render/shaders/atmosphere.wgsl:3-7`; `sky_tables.wgsl:3-5`; both LICENSE files |
| adr/0028:62 | "Each is a line of the ladder's map" | no, read with its section | confirmed | the map issue, *Not yet specified*: "Night and a sun that moves through the day" and "Exposure adaptation and local tone mapping" |
| adr/0028:63 | the Cycles reference "renders the same atmosphere as a volume"; `DIFFERENCES.md` lists the differences | yes | confirmed | `scripts/cycles-reference/render.py:184-330`, `:570-573`; `src/cook/export.rs:343-366` writes the sky pass's constants; `DIFFERENCES.md:165-203` |
| adr/0023:3 | the background, ambient term and sun's illuminance come from ADR 0028's sky, "each in these units" | yes | confirmed | `sky_draw.wgsl:28`; `sky_tables.wgsl:203-210` |
| adr/0023:3 | background since 2026-12-09, ambient and sun since 2026-12-11; "elsewhere the three are constants of the scene" | yes | confirmed | `541fbbdf`, `fec05de9`; `src/scenes/mod.rs:780-801` |
| adr/0023:13 | "since 2026-12-11 the sunny-day scenes' sun reaches the ground at up to [...] about 107,400 lx of luminance at `house`'s 36.7°" | yes | stale | about 91,700 lx since `e07bd154`. L7-K03 |
| sky-and-aerial-perspective.md:12 | "since 2026-12-13 [...] they read the sky-view table in their direction (P1)" | yes | confirmed | `f7648de4`; `probe_trace.wgsl:164` |
| sky-and-aerial-perspective.md:23 | EV100 15, a white sun of the luminous solar constant since 2026-12-11, "`house`'s rooms at 12.35" | yes | confirmed | `src/scenes/mod.rs:633-641`, `:780-787`, `:839`; `fec05de9` |
| sky-and-aerial-perspective.md:27 | the background "until 2026-12-09" | yes | confirmed | `541fbbdf` |
| sky-and-aerial-perspective.md:28 | the miss read the ambient over π "Until 2026-12-13" | yes | confirmed | `f7648de4` |
| deviations.md:44 | Hillaire's sky view has `ground = false`; the code adds the ground's light where a ray meets it | yes | confirmed | `sources/hillaire-2020-RenderSkyRayMarching.hlsl:581`, `:625`; `sky_tables.wgsl:117-122`, `:233` |
| deviations.md:45 | R + saturate(v + 0.01)(H − 0.01) against R + 0.01 + v(H − 0.01); first rows about 1.0 km and 10 m | yes | confirmed | `RenderSkyRayMarching.hlsl:431`: 0.01 × 99.99 + 0 = 1.0 km; `sky_tables.wgsl:137`. The mapping inverts the lookup to within the 10 m floor |

81 claims checked: 70 load-bearing, 2 fifth samples, 0 opened by a wrong sample. The other 9 are neither load-bearing nor fifth samples: I checked them because the module asks for ADR 0028 in full. One of them is wrong (L7-K05), and its section was already checked whole.

### Registry verdicts

| key | registry line | verdict | what was opened, what it says, and whether each citing site holds |
|---|---|---|---|
| `bevy-0.20.1-atmosphere-environment-light` | 14845 | confirmed | `probe.rs` L296-L327 at the pinned commit; every fragment verbatim, the size at L324. `mod.rs` L190-L196 runs `atmosphere_environment` each frame. ADR 0028:47 and the note's :94 and :145 hold. |
| `bruneton-2017-34f14e7-mie-from-optical-depth` | 14745 | confirmed | `demo.cc` L230-L234, L241, L260-L271, verbatim. ADR 0028:58 and `sky_pass.rs:32` hold, and the code implements it: depth over scale height, 0.9 scattered. |
| `bruneton-2017-34f14e7-texture-sizes` | 14739 | confirmed | `constants.h` L47-L61 and `demo.cc` L70, L219-L222, verbatim. ADR 0028:44 and the note's :66 and :84 hold. |
| `bruneton-2017-reference-code-licence` | 7505 | confirmed | LICENSE at the pinned commit, three-clause BSD, verbatim. ADR 0028:61, the two notes and `atmosphere.wgsl:5` hold. |
| `hillaire-2020-atmosphere-luts-every-frame` | 7441 | confirmed | `sources/hillaire-2020.pdf`, page 5 (section 5.5) and page 9 (section 8), verbatim. ADR 0028:3, the Heckel note :65 and the volumetrics note :43 hold; the sky note's :70 words it too widely and its own source check (:150) says so. |
| `hillaire-2020-earth-atmosphere` | 7480 | confirmed | `SkyAtmosphereCommon.cpp` L16-L47 at the pinned commit, verbatim. ADR 0028:58 and `sky_pass.rs:20` hold; the code keeps every constant but the aerosols' and states its own ground albedo at `:40-42`. |
| `hillaire-2020-limits` | 14622 | confirmed | `sources/hillaire-2020.pdf`, pages 6, 8 and 9, verbatim. ADR 0028:54 and :57 and the sky note's four sites hold. |
| `hillaire-2020-multiple-scattering-lut` | 14616 | confirmed | `sources/hillaire-2020.pdf`, pages 5 and 6, verbatim. ADR 0028:9 and :53, the sky note's :68 and :70 hold; `sky_tables.wgsl:129-163` implements the 64 directions and the series. |
| `hillaire-2020-photometric-units` | 14628 | confirmed | `sources/hillaire-2020.pdf`, pages 2 and 6, verbatim. ADR 0028:12 and the sky note's :70 and :151 hold. |
| `hillaire-2020-reference-code-licence` | 7474 | confirmed | LICENSE at the pinned commit, MIT, verbatim. ADR 0028:61, the two notes, `atmosphere.wgsl:7` and `sky_tables.wgsl:5` hold. |
| `hillaire-2020-space-view-ray-march` | 14646 | confirmed | `sources/hillaire-2020.pdf`, page 8, quote and cost verbatim. ADR 0028:57 and the sky note's :70 hold. |
| `hillaire-2020-vs-bruneton-update-cost` | 7467 | confirmed | `sources/hillaire-2020.pdf`, page 8, quote and cost verbatim. ADR 0028:9, the sky note's :66 and the volumetrics note :43 hold. |
| `kittler-darula-2014-luminous-solar-constant` | 7499 | confirmed | PDF pages 3 and 13, the journal's pp. 153 and 163, verbatim. ADR 0028:59 and `sky_pass.rs:46` hold. |
| `leblanc-conte-2025-acs-probe-cascades` | 7126 | confirmed | PDF pages 36, 42, 47 and 127, verbatim. ADR 0028:47, ADR 0020:12 (20 × 20 texels, 55 MB, 10,240 probes), the sky note's :94 and :145, the volumetrics note :47 and the lighting note's :128 and :180 hold. |
| `nasa-earth-observatory-aerosol-optical-depth` | 14761 | confirmed | the live page, verbatim. ADR 0028:58 and `sky_pass.rs:26` hold: 0.1 is the bound of "less than 0.1". |
| `prague-sky-model-2385c91-licence` | 14714 | confirmed | README.md and LICENSE.txt at the pinned commit; sizes at README L52 and L54, Apache-2.0. ADR 0028:45 and the sky note's :60 hold. |
| `wright-2022-lumen-sky-misses` | 14857 | confirmed | PDF pages 9, 46, 168 and 169, speaker notes, verbatim. ADR 0028:47 and the sky note's :92 and :145 hold. |

17 entries: 17 confirmed, 0 wrong, 0 unsupported, 0 stale, 0 dead.

## ADR 0020's Decision paragraph and the Probes' deviations (reader G)

I read lines 1 to 3 of ADR 0020 at the frozen commit `25d6e890`, and took as claims only what the word diff from `6fbec51a` shows added or changed, in document order. I also read three rows of `docs/audit/deviations.md` added since: `relocated_offset`, `trace_probe_rays` and `probe_edge_weight`. In the frozen checkout I read `src/render/probes.rs`, the `probes`, `probe_schedule`, `probe_trace`, `probe_gradient`, `probe_light`, `probe_lookup` and `probe_blend` shader parts in full, `src/render/probe_update_pass.rs` but for most of its tests, and the parts of `acceleration_structures.rs`, `material.rs`, `bounce_colour.rs`, `hit_shading.wgsl`, `hdr.wgsl` and `sky_view.wgsl` the clauses name. Figures I checked against the bodies and comments of the pull requests and tickets the amendments link, the M4 Pro Baselines and Budgets at each commit, `DIFFERENCES.md`, and, for one figure, the CPU model in the table wedge's local kit, which I ran. I downloaded the two DDGI papers, the 2019 supplement, Ward and Heckbert's paper (PDF text by `pdftotext -layout`) and four files of NVIDIA's SDK raw at f33e496, compared each quote with its source by script and by eye, and grepped every site of the 9 keys in the paths the brief names. "The body of" a merge commit below means the body of the pull request that merged as it. I ran no build, test or capture.

### Claim verdicts

| doc:line | claim (quoted, shortened) | load-bearing | verdict | where / evidence |
|---|---|---|---|---|
| `docs/adr/0020-ray-traced-probe-gi-and-hard-ray-traced-shadows.md:3` | a hit is shaded with the Bounce colour of "the Material of the Primitive it hits or of the Material its Placement overrides the Mesh's with" | yes | confirmed | `src/render/shaders/probe_trace.wgsl:17-28`, `:191-196` |
| `docs/adr/0020-ray-traced-probe-gi-and-hard-ray-traced-shadows.md:3` | "this was its Instance's, the mean of its Mesh's Materials" | no (read beyond the samples) | confirmed | the text at `6fbec51a`; merge commit `60e7a920` |
| `docs/adr/0020-ray-traced-probe-gi-and-hard-ray-traced-shadows.md:3` | on a frame with a sky a miss reads "ADR 0028's sky-view table in the ray's direction [...] without the sun's disc, and on a frame without one the scene's ambient illuminance over π" | yes | confirmed | `src/render/shaders/probe_trace.wgsl:163-166`, `src/render/shaders/sky_view.wgsl:1-7` |
| `docs/adr/0020-ray-traced-probe-gi-and-hard-ray-traced-shadows.md:3` | "this clause said the ambient over π until the miss reads that table"; before 2026-12-09, "until an atmosphere replaces it" | no (read beyond the samples) | confirmed | the ADR at `8b741c14` and at its parent; the code changed in `f7648de4`, 2026-12-13 |
| `docs/adr/0020-ray-traced-probe-gi-and-hard-ray-traced-shadows.md:3` | past the Load radius the sun, the sky, emissive surfaces "and a spawned entity's point light within the Cascades still do" bounce | yes | confirmed | `src/render/light_grid.rs:35-37`: the grid lists any light in the frame over every Cascade; `probe_trace.wgsl:79-89`, `:96-140` |
| `docs/adr/0020-ray-traced-probe-gi-and-hard-ray-traced-shadows.md:3` | the static TLAS leaves out a static Instance but a Far proxy's whose "placed bounding sphere's radius is under 0.01 of its distance from where the camera stood when every one was last judged, less 192 m of slack, three Anchor cells" | yes | confirmed | `src/render/acceleration_structures.rs:208`, `:212`, `:222`, `:359-389`; a Far proxy is never judged, `:654-683` |
| `docs/adr/0020-ray-traced-probe-gi-and-hard-ray-traced-shadows.md:3` | every one is judged again "once the camera strays two Anchor cells from there, a share each frame over 8 frames, or all at once in a capture's frame"; "its changes join the builds others start until the last share starts one"; a faster camera or a jump is the stated limit | yes | confirmed | `src/render/acceleration_structures.rs:890-923`, `:947-1010`; tests at `:2773`, `:2865`, `:2898` |
| `docs/adr/0020-ray-traced-probe-gi-and-hard-ray-traced-shadows.md:3` | "it held every one of them; [...] the builds beside 42 to 65 frames past 12 ms of GPU held up to 252,423 entries" | no (read beyond the samples) | confirmed | the resolution comment of the ticket that priced the forms: 42 / 55 / 65 frames unchanged, most entries 252,423; repeated in the ticket `caab8d7d` closed |
| `docs/adr/0020-ray-traced-probe-gi-and-hard-ray-traced-shadows.md:3` | the rigid shadow proxies are the form "M11 builds on" | no (read beyond the samples) | confirmed | `e77b6718` renumbers gameplay core from M8 to M11 |
| `docs/adr/0020-ray-traced-probe-gi-and-hard-ray-traced-shadows.md:3` | "amended 2026-12-03": the Probes on by default | sample (5th) | confirmed | `d4e60f44`, 2026-12-03 08:45 +0100 |
| `docs/adr/0020-ray-traced-probe-gi-and-hard-ray-traced-shadows.md:3` | a Cascade's Probes "have their grid points at the middles of the cells" | yes | confirmed | `src/render/probes.rs:96-135` |
| `docs/adr/0020-ray-traced-probe-gi-and-hard-ray-traced-shadows.md:3` | the rays leave "from where DDGI 2021's optimizer moved each Probe" | yes | confirmed | `src/render/shaders/probe_trace.wgsl:149-158` |
| `docs/adr/0020-ray-traced-probe-gi-and-hard-ray-traced-shadows.md:3` | the Probe under `house`'s table, "0.26 spacings under its top", saw the wall through the gap, "which no constant of the lookup's closed without failing room B's convergence" | no (read beyond the samples) | confirmed | the tickets `4644fc9e` closed: closest front face 0.262 spacings; the cube leaves 11.6 on row 585 and every bias over 0.3 fails the convergence test |
| `docs/adr/0020-ray-traced-probe-gi-and-hard-ray-traced-shadows.md:3` | "over its first 5 updates since it entered its Cascade", it then "keeps the offset while it stays in the Cascade" | yes | confirmed | `src/render/shaders/probe_schedule.wgsl:20-27`, `:129-137`; `probes.wgsl:90` |
| `docs/adr/0020-ray-traced-probe-gi-and-hard-ray-traced-shadows.md:3` | past a quarter of the sampled rays on static back faces a Probe crosses the closest "by as much of 1.99 to 1.01 times its distance as keeps it within half a spacing on each axis" | yes | confirmed | `src/render/shaders/probes.wgsl:91`, `:102-103`, `:144-155`; `probe_schedule.wgsl:95-110` |
| `docs/adr/0020-ray-traced-probe-gi-and-hard-ray-traced-shadows.md:3` | "the paper goes to 1.00, which can leave it on the face" | yes | confirmed | `majercik-2021-ddgi-probe-relocation-listing`: `i <= 100`, `scaleFactor - (i * 0.01)` |
| `docs/adr/0020-ray-traced-probe-gi-and-hard-ray-traced-shadows.md:3` | "by no less than 0.15 spacings, half the front-face gate below, the margin NVIDIA's SDK crosses to past the face" | yes | confirmed | `src/render/shaders/probes.wgsl:92`, `:148`; the SDK adds `probeMinFrontfaceDistance * 0.5f` |
| `docs/adr/0020-ray-traced-probe-gi-and-hard-ray-traced-shadows.md:3` | "with no least move, a Probe lying on the face did not move; `town`'s street fronts stand on half metres [...] a green patch with straight edges" | no (read beyond the samples) | confirmed | the ticket and body of `e43cd043`: 13,451 pixels of disabled unmoved Probes on its base, none after |
| `docs/adr/0020-ray-traced-probe-gi-and-hard-ray-traced-shadows.md:3` | one whose closest static front face is nearer than 0.3 spacings steps toward its farthest "by 0.2 spacings, or that face's distance if nearer, unless the two lie within 60° or the step would leave that half spacing" | yes | confirmed | `src/render/shaders/probes.wgsl:92`, `:96-97`, `:156-163` |
| `docs/adr/0020-ray-traced-probe-gi-and-hard-ray-traced-shadows.md:3` | "a hit on a Moving Instance moves none, and Frame stats count the Probes moved in the Cascade a frame updates" | yes | confirmed | `src/render/shaders/probe_schedule.wgsl:100-102`, `:121-125`, `:51`, `:82`; `src/stats/mod.rs:213` |
| `docs/adr/0020-ray-traced-probe-gi-and-hard-ray-traced-shadows.md:3` | the translational gradient is "its change per spacing the Probe moves along the texel's direction, which a dispatch of the compute pass sums over the borders between the rays' cells on the sphere that face the texel's direction" | yes | confirmed | `src/render/shaders/probe_gradient.wgsl:8-27`; `src/render/probe_update_pass.rs:774-776`, `:880-943` |
| `docs/adr/0020-ray-traced-probe-gi-and-hard-ray-traced-shadows.md:3` | each border moves "at the rate the nearer of its two rays' hits sets, no farther than the moments hold a distance, and carrying nothing where either ray found no sample" | yes | confirmed | `src/render/shaders/probes.wgsl:52-58`, `:80` |
| `docs/adr/0020-ray-traced-probe-gi-and-hard-ray-traced-shadows.md:3` | "its term held at fp16's precision and within its range" | yes | confirmed | `src/render/shaders/hdr.wgsl:11-18`, `probe_gradient.wgsl:13` |
| `docs/adr/0020-ray-traced-probe-gi-and-hard-ray-traced-shadows.md:3` | "a border weighted by the cosine of its middle, where theirs lies in a surface's tangent plane" | yes | confirmed | `src/render/probe_update_pass.rs:936-943`; Ward and Heckbert §3.2 projects the cells onto the tangent plane |
| `docs/adr/0020-ray-traced-probe-gi-and-hard-ray-traced-shadows.md:3` | an update keeps "a tenth of what each held after its first update with a sample from every ray" | yes | confirmed | `src/render/probe_update_pass.rs:44`; `probes.wgsl:171-179`; `probe_blend.wgsl:47` |
| `docs/adr/0020-ray-traced-probe-gi-and-hard-ray-traced-shadows.md:3` | a hit sends back "its Material's emissive" and what a Lambertian surface of "its Material's diffuse colour" would | yes | confirmed | `src/render/shaders/probe_trace.wgsl:96-140`, `:191-198` |
| `docs/adr/0020-ray-traced-probe-gi-and-hard-ray-traced-shadows.md:3` | the shadow rays leave by 2^-16 of the largest coordinate, "and of 1 m at least" | yes | confirmed | `src/render/shaders/probe_trace.wgsl:6`, `:186-187` |
| `docs/adr/0020-ray-traced-probe-gi-and-hard-ray-traced-shadows.md:3` | the Bounce colour is "8 bytes of its entry in the Material table, written with the Material" | yes | confirmed | `src/assets/material.rs:90`, `:875`; `probe_trace.wgsl:194` |
| `docs/adr/0020-ray-traced-probe-gi-and-hard-ray-traced-shadows.md:3` | "until then the Instance's" and "until 2026-12-10, [...] a hit read a Mesh's" | no (read beyond the samples) | wrong | the code changed on 2026-12-11, `60e7a920`: L7-G03 |
| `docs/adr/0020-ray-traced-probe-gi-and-hard-ray-traced-shadows.md:3` | "a Far proxy's Material's takes in the texels of its baked atlas that no chart covers" | yes | confirmed | `src/assets/material.rs:1173-1182` reads each Texture's whole mean, charts or not |
| `docs/adr/0020-ray-traced-probe-gi-and-hard-ray-traced-shadows.md:3` | glass windows, "11% to 14% of its area, halved the light its plaster bounced", and shaded facades on `town` 59 "read up to 15% darker" | no (read beyond the samples) | wrong | the areas and the halving hold; the ratio reads 0.844, 15.6% darker: L7-G08 |
| `docs/adr/0020-ray-traced-probe-gi-and-hard-ray-traced-shadows.md:3` | weighed by area "within 2% of that at three of five regions and 4.1% and 3.7% brighter at two"; per Primitive "within 0.8%"; `shadows`' mean difference from Cycles "from 3.146 to 2.362"; the sphere's Mesh holds 81 times its area of ground | sample (10th) | confirmed | bodies of `e81e6ac2` (1.0410, 1.0365, 1.0113, 1.0009, 1.0036; 256 m² against 3.14 m²) and `60e7a920` (0.9926 to 1.0003; 3.146, 2.362) |
| `docs/adr/0020-ray-traced-probe-gi-and-hard-ray-traced-shadows.md:3` | the lookup's weights are "trilinear about their grid points", the wrap and Chebyshev's bound "both from where the optimizer moved it" | yes | confirmed | `src/render/shaders/probes.wgsl:324-330`; `probe_lookup.wgsl:126-133` |
| `docs/adr/0020-ray-traced-probe-gi-and-hard-ray-traced-shadows.md:3` | the bound is "cubed as DDGI's code does" | yes | confirmed | `src/render/shaders/probes.wgsl:331`; the supplement's `pow3(chebyshevWeight)` |
| `docs/adr/0020-ray-traced-probe-gi-and-hard-ray-traced-shadows.md:3` | under the bound alone a hidden Probe "took nearly 7 times the weight a tenth of a metre aside of its plane" | no (read beyond the samples) | confirmed | the ticket's bounds, 0.13 on the plane and 0.26 aside; its CPU model over the Probes read back gives 6.8 times at 0.9 m on the south wall, where the bounds are 0.132 and 0.259 |
| `docs/adr/0020-ray-traced-probe-gi-and-hard-ray-traced-shadows.md:3` | both reads are "bilinear, a tap past the edge of the Probe's map reading the duplicated gutter about it, [...] a texel wide and holding the texel the octahedron's fold mirrors there" | yes | confirmed | `src/render/shaders/probes.wgsl:229-255`; `probe_blend.wgsl:39-49`; `src/render/probes.rs:80-85` |
| `docs/adr/0020-ray-traced-probe-gi-and-hard-ray-traced-shadows.md:3` | the half-texel inset "stepped where a direction crosses a seam of the fold, as the arcs on `house`'s ball in room B showed" | no (read beyond the samples) | confirmed | body of `89d95f66`: the largest step between neighbouring boxes 21 before, 3 after |
| `docs/adr/0020-ray-traced-probe-gi-and-hard-ray-traced-shadows.md:3` | "the gutters take the `probes` kind from 110,095,912 to 146,796,072 bytes" | yes | confirmed | `bench/baselines/apple-m4-pro/house.json` at `89d95f66` and its parent |
| `docs/adr/0020-ray-traced-probe-gi-and-hard-ray-traced-shadows.md:3` | the lookup reads the last Cascade to 14 spacings, "the others out to 12 from a centre that stays still until the camera strays 2 spacings from it and then slides toward it at twice the camera's speed, so 10 to 14 from the camera, and 6 from the camera along Y" | yes | confirmed | `src/render/probes.rs:35-54`, `:150-166`, `:198-218`; tests at `:458`, `:481`, `:496` |
| `docs/adr/0020-ray-traced-probe-gi-and-hard-ray-traced-shadows.md:3` | "this read 'out to 14 spacings from the camera along X and Z', a box that moved with the camera over still surfaces" | no (read beyond the samples) | confirmed | the text at `6fbec51a`; the body of `25d6e890` |
| `docs/adr/0020-ray-traced-probe-gi-and-hard-ray-traced-shadows.md:3` | a hit reads "out to 14 spacings from the camera itself along X and Z, not from a lagging centre" | yes | confirmed | `src/render/shaders/probe_trace.wgsl:44-63` |
| `docs/adr/0020-ray-traced-probe-gi-and-hard-ray-traced-shadows.md:3` | "so what a Probe holds does not depend on the path the camera took" | yes | wrong | where a moved Probe rests, and so its light, depends on the route: L7-G02 |
| `docs/adr/0020-ray-traced-probe-gi-and-hard-ray-traced-shadows.md:3` | each Probe's light is carried "from where the optimizer moved the Probe to the hit, before the self-shadow bias moves it, along the hit's normal by that Probe's gradient, [...] never below none" | yes | confirmed | `src/render/shaders/probe_trace.wgsl:68-77`; `probes.wgsl:60-70` |
| `docs/adr/0020-ray-traced-probe-gi-and-hard-ray-traced-shadows.md:3` | "past the Cascades takes no light while no cage of the coarsest is filled, and the ambient once one is" | yes | confirmed | `src/render/shaders/probe_trace.wgsl:35-42` |
| `docs/adr/0020-ray-traced-probe-gi-and-hard-ray-traced-shadows.md:3` | "a wall's hit read Probes half a spacing into the room, nearer what lights them" | no (read beyond the samples) | confirmed | the ticket `36b72679` closed, its Cycles reading of the same wall |
| `docs/adr/0020-ray-traced-probe-gi-and-hard-ray-traced-shadows.md:3` | room B's Probes "held 0.30 to 0.51 EV more than Cycles past the first bounce, and with the gradient they hold −0.03 to +0.19 EV, +0.04 EV on the mean" | yes | confirmed | body of `36b72679`: −0.026 to +0.190, mean +0.044; `scripts/cycles-reference/DIFFERENCES.md:100-115` |
| `docs/adr/0020-ray-traced-probe-gi-and-hard-ray-traced-shadows.md:3` | "the gradient takes the `probes` kind, and its Budget, from 146,796,072 to 201,384,552 bytes" | yes | wrong | true of the Budget; the kind went from 142,888,488 to 197,476,968: L7-G01 |
| `docs/adr/0020-ray-traced-probe-gi-and-hard-ray-traced-shadows.md:3` | `probe_update` costs "0.42 ms on `house` and 0.34 ms on `town` on the M4 Pro, under the 0.5 ms the owner set, and 0.30 ms and 0.23 ms on the RTX 2070 SUPER" | yes | confirmed | body of `36b72679` (+418, +344 µs); the linked comment and the body of `f3d22717` (+300.7, +234.0 µs) |
| `docs/audit/deviations.md:33` | the listing steps past 60° "by 0.2 in the scene's units times a vector it calls the direction 'scaled by distance'" and crosses to 1.00; it counts back faces over all `RAYS_PER_PROBE` | yes | confirmed | `majercik-2021-ddgi-probe-relocation-listing`, p. 15 |
| `docs/audit/deviations.md:33` | NVIDIA's SDK "gates at a default 1.0 in world units, holds a Probe only when the two faces lie within 90° (`dot <= 0`) and steps up to 1.0"; it crosses to half its `probeMinFrontfaceDistance` past the face | yes | confirmed | `ProbeRelocationCS.hlsl` L195-L213, `DDGIVolume.h` L151-L152 at f33e496 |
| `docs/audit/deviations.md:33` | the code's gate, step, crossing range and least move; the farthest front face "within the moments' 2 spacings, a miss counting as a face at that limit", ties to the one least toward the closest | yes | confirmed | `src/render/shaders/probes.wgsl:136-164`; `probe_schedule.wgsl:115-128` |
| `docs/audit/deviations.md:33` | "the listing moves 47 of `house`'s room A's 48 finest Probes", "the gate moves 18 of the 48", closest front face "at 0.262" | yes | confirmed | the first comment of the ticket `4644fc9e` closed, a CPU ray cast of the room with the update's 128 directions |
| `docs/audit/deviations.md:33` | the gate "keeps [...] row 585 within 3/255 on `house`" | yes | wrong | the change as merged read 7.6 at frame 180 and 4.4 at frame 300: L7-G04 |
| `docs/audit/deviations.md:33` | at 1.00 a yard Probe's light "moved by 256 lx as the Cascade stepped" | yes | confirmed | the message of `9738d5ea`, the branch commit that measured it |
| `docs/audit/deviations.md:33` | "with 1.01 it holds within the 200 lx M6 allows" | yes | stale | the test allows 550 lx since `36b72679`, before the row merged: L7-G05 |
| `docs/audit/deviations.md:33` | a multiple alone moves a Probe on a face by nothing; the listing's multiples still cross "a face 0.35 to 0.49 spacings off" | yes | confirmed | body of `e43cd043`: 0.35 to 0.495 spacings |
| `docs/audit/deviations.md:33` | a Moving Instance's hit "moves no Probe, [...] so it counts toward neither side of the share" | yes | wrong | it counts in the share's denominator: L7-G06 |
| `docs/audit/deviations.md:33` | "Read at any distance, the farthest hit in `world` lay on whichever far Chunks had streamed in when the Probe filled" | yes | confirmed | the last comment of the ticket `4644fc9e` closed |
| `docs/audit/deviations.md:43` | DDGI 2021 "records no irradiance for a probe ray that hits a back face and shortens its depth by 80%" | yes | confirmed | the 2021 paper, §4.1, p. 8 |
| `docs/audit/deviations.md:43` | the code "lights the back face as a front face turned to the ray and keeps its full distance in the depth moments"; past a quarter the Probe is disabled and weighs nothing | yes | confirmed | `src/render/shaders/probe_trace.wgsl:197-201`; `probe_blend.wgsl:97-100`; `probes.wgsl:171-174`, `:338` |
| `docs/audit/deviations.md:56` | Ward and Heckbert sum borders between hemisphere samples on the tangent plane; the code sums those of "a Probe's 128 rays' cells over the sphere, [...] each weighted by the cosine of its middle to that direction and by how far it runs across it" | yes | confirmed | §3.2 and Equation (4); `src/render/probe_update_pass.rs:880-943`; `probes.wgsl:52-58` |
| `docs/audit/deviations.md:56` | the row's place: a row of the table "where the code should not match the literature" | yes | wrong | it stands after the column definitions, outside the table: L7-G07 |

62 claims checked: 48 load-bearing, 2 fifth samples, 0 opened by a wrong sample. The other 12 of the rest I read too, beyond what the rubric asks. By verdict: 54 confirmed, 7 wrong, 1 stale.

### Registry verdicts

| key | registry line | verdict | what was opened, what it says, and whether each citing site holds |
|---|---|---|---|
| `majercik-2019-ddgi-chebyshev-contrast` | 14135 | confirmed | The supplement's zip downloaded, `supplement/code/sampleIrradianceField.pix` read from it. The section's lines 174 to 196 are the moment visibility test; the quote is verbatim (L190, L192, L193, L195). Sites: ADR 0020:3, `src/render/shaders/probes.wgsl:322` and `src/render/shader_function_tests.rs:2928` each say the bound is cubed, and `probes.wgsl:331` cubes it. All hold. |
| `majercik-2019-ddgi-probe-encoding` | 7096 | confirmed | The paper's PDF, pp. 6, 9, 14, 19 and 25. Every piece of the quote is verbatim on the page the section names. Sites: ADR 0020:3, `src/render/probes.rs:57` and `:81`, `probes.wgsl:241` (side texels and the duplicated gutter, implemented a texel wide); `docs/research/maxime-heckel-articles.md:59`, `docs/research/probe-lookup-and-leaks.md:51`, `docs/research/global-illumination-and-lighting.md:174` and `:176` (what a Probe stores, the Chebyshev test, shading from the Probes in a forward or deferred pass). All hold. |
| `majercik-2021-ddgi-probe-relocation` | 14165 | confirmed | The paper's PDF, pp. 12 to 16. Every piece of the quote is verbatim: §5 on p. 12, Figure 5's caption and the dynamic-geometry sentence on p. 13, the half spacing on p. 14, the cap of five on p. 16. Sites: ADR 0020:3, `docs/research/probe-lookup-and-leaks.md:65`, `probes.wgsl:88` (5 iterations, 0.5 spacings). Each says what the source says; the note's own last sentence on Praxis is L7-G09. |
| `majercik-2021-ddgi-probe-relocation-listing` | 14171 | confirmed | The same PDF, p. 15, Listing 4. The quote is verbatim but for the page header the extraction prints inside it. Sites: ADR 0020:3, `probes.wgsl:95` (the cosine 0.5 is 60°) and `:132`, `src/render/shader_function_tests.rs:3203`. All hold, with the departures the row at `docs/audit/deviations.md:33` records. |
| `nvidia-rtxgi-f33e496-relocation-crossing` | 14238 | confirmed | `ProbeRelocationCS.hlsl` fetched raw at f33e496. The quote is verbatim at L195 to L201. Sites: ADR 0020:3, `probes.wgsl:101`, `src/render/shader_function_tests.rs:3207`: half the gate as the margin past the face, taken as a least move. All hold. |
| `nvidia-rtxgi-f33e496-relocation-front-face-gate` | 14232 | confirmed | The same file and `DDGIVolume.h` fetched raw at f33e496. The quote is verbatim at L202 to L211 and at L151 to L152. Sites: ADR 0020:3, `probes.wgsl:89` and `:135`, `src/render/shader_function_tests.rs:3210`. All hold. |
| `nvidia-rtxgi-f33e496-scroll-trigger` | 14256 | confirmed | `DDGIVolume.cpp` fetched raw at f33e496. The quote is verbatim at L409 to L423; `AbsFloor` in `Math.cpp` truncates toward zero, so a volume scrolls once its anchor is a whole spacing off. Sites: `docs/research/probe-lookup-and-leaks.md:89`, `src/render/probes.rs:40`. Both hold, and neither credits the slide to the SDK. |
| `ward-heckbert-1992-gradient-interpolation` | 14910 | confirmed | The PDF, p. 7, §3.3 and Equation (5). The quote is verbatim. Sites: ADR 0020:3 and `src/render/shaders/probe_trace.wgsl:69`: each value is adjusted by its gradient before it is weighed, as Equation (5) does. Both hold. |
| `ward-heckbert-1992-translational-gradient` | 14904 | confirmed | The PDF, p. 5, §3.2, with Equation (4) on p. 6. The quote is verbatim. Sites: ADR 0020:3, `src/render/probe_update_pass.rs:935`, `probes.wgsl:50`, `src/render/shaders/probe_gradient.wgsl:6`: the nearer hit sets the rate and the radiance difference scales it. All hold, with the spherical form recorded at `docs/audit/deviations.md:56`. |

9 confirmed, 0 wrong, 0 unsupported, 0 stale, 0 dead.

## ADR 0020's options and Consequences, and the lighting notes (reader H)

I read ADR 0020 from line 4 at `25d6e890` in the frozen checkout, the clauses `git diff --word-diff=plain 6fbec51a..25d6e890` shows changed there, and every sentence changed in the four notes of my module. I split them into claims in document order, a changed clause with several figures into one claim a figure. I checked every claim, not every fifth of those that are not load-bearing. In the code I read `ray_scene.wgsl`, `probe_trace.wgsl`, `hit_shading.wgsl`, `shadowed` and the two list builds of `shadow_mask.wgsl`, the state and relocation parts of `probes.wgsl`, the optimizer in `probe_schedule.wgsl`, `contact_pass.rs`, `contact.wgsl`, `contact_term.wgsl`, the lookup box in `probes.rs`, and the Primitive table in `pools.rs` and `mesh.rs`. For figures I read the committed Baselines at the commits named, `bench/budgets.json` over time, `docs/performance.md`, `docs/audit/strategy/2026-12.md`, `docs/audit/m6/sources.md`, the owner's decision of 2026-12-12, and the bodies of the merges named below. I downloaded all 14 sources with `curl` (pinned blobs raw at their commit, PDFs through `pdftotext -layout`, one pull request with `gh api`) to `sources/<key>`. I also opened the Ghost of Yōtei, Overwatch 2 and DDGI 2021 decks and papers behind changed sentences, Godot's `gi.glsl`, and Spartan's shaders at its pinned commit (`sources/spartan-*.hlsl`). I grepped every key over the ADRs, the notes, the audits, `docs/performance.md`, `CONTEXT.md`, `src`, `tests` and `scripts`.

### Claim verdicts

`0020` is ADR 0020; `light-lists`, `probe-lookup`, `gi-and-lighting` and `shadow-ray-cost` are the four notes under `docs/research/`.

| doc:line | claim (quoted, shortened) | load-bearing | verdict | where / evidence |
|---|---|---|---|---|
| 0020:11 | "the one shipped surfel cache read spawns its surfels by atomics", with the quote | yes | confirmed | `halen-hayward-2021-gibs-spawn-and-limits`, PDF p. 27, verbatim. "Shipped" rests on the 2024 deck that `docs/audit/strategy/2026-12.md:221` names, not on the key cited here |
| 0020:11 | "against the rule that the GPU never builds in the order atomics land" | yes | wrong | L7-H02. The rule covers the frame's draw alone (`CLAUDE.md:300`); `shadow_mask.wgsl:417` and `:593` build two lists in the order atomics land |
| 0020:11 | the 2021 deck "names the three defects the Probes have", three quotes | yes | confirmed | PDF p. 42 (size, bleeding) and p. 77 (time to converge), each verbatim; the Probes' three are `0020:24`'s |
| 0020:11 | the old reason, "spawn from a G-buffer that ADR 0019 does not write", no longer holds as worded, S7-09 | yes | confirmed | The old text is verbatim at `6fbec51a`; `docs/audit/strategy/2026-12.md:95`: GIBS spawns from position and normal, which the depth passes write (`0019:17`) |
| 0020:11 | each of the four caches read "holds radiance at ray hits for other rays to read" | yes | wrong | L7-H01, for Spartan's. It holds for id Tech 8's (PDF pp. 18, 21, 22), SHaRC's (L132) and Lumen's World Cache (*How the World Cache Works*) |
| 0020:11 | "none shades a pixel from its own cell" | yes | wrong | L7-H01, for Spartan's. The other three hold |
| 0020:11 | a fifth, by abstract only, claims "reconstruction of smooth per-pixel lighting" | yes | confirmed | `nielsen-2026-gpc-scaling-gi-abstract`, talk 64, verbatim |
| 0020:11 | the old reason against id Tech 8's, quoted | yes | confirmed | Verbatim at `6fbec51a` |
| 0020:18 | the next Cascade makes 90% "in its second update of the room, 1.5 s after" (its "2.1 s at most" is cut) | yes | confirmed | `docs/performance.md:35`: 91 frames, 1.52 s at 60 a second; the unmeasured bound is gone, as the last source check asked |
| 0020:20 | walls thinner than the spacing can leak; with the bound cubed, room A's lamp gives 2,067 lx to its own Probes and 0.024 lx to room B's through 0.1 m without the volumes | yes | confirmed | Body of the merge `cd27f936`: the same three figures, 1.02 lx under the uncubed bound; the check in `src/render/light_grid.rs` bounds the leak at 1/1,024 of room A's change |
| 0020:20 | Ghost of Yōtei classes a point by authored markup, volume geometry as the default, doors and windows painted as a blend, Probes marked by the surfaces they see | yes | confirmed | `wohllaib-2026-yotei-interior-blend`, PDF pp. 40, 41, 42, 47: "Other mark up takes precedent over these volumes, but if none was present, we could default to this"; "So we still had to vertex paint windows and doors" |
| 0020:20 | a per-pixel gather is "held, not rejected, until the RTX 2070 SUPER's figure" | yes | confirmed | The owner's decision of 2026-12-12, item 1, in those words |
| 0020:20 | at least 5.5 ms a ray a pixel on the M4 Pro, 2.2 ms on the RTX 2070 SUPER, at a bare probe ray's price | yes | confirmed | Recomputed: 3,686,400 pixels at 2 ms per 1,331,000 and 3,351,000 rays give 5.54 and 2.20 ms |
| 0020:20 | 23.0 ms and 9.5 ms at the price of the update as built; S7-06 has the inputs | yes | confirmed | `docs/audit/strategy/2026-12.md:140`: 1,634.5 and 676.2 µs for 262,144 rays; recomputed 22.99 and 9.51 ms |
| 0020:21 | one dependency per distinct BLAS since gfx-rs/wgpu 9835, which wgpu 31 carries (amended 2026-12-08) | yes | confirmed | Both keys below; `vendor/wgpu-core/src/command/ray_tracing.rs:238` holds the set |
| 0020:21 | `Queue::submit` fell from 2.5 to 0.05 ms for a build and 1.9 to 0.05 ms for the frame | yes | confirmed | `docs/performance.md`, *A build frame, step by step*, Total: 2,481.1 to 49.5 and 1,949.4 to 45.8 µs |
| 0020:21 | a hit reads its triangle and its Instance's Material override through its slot, and its Bounce colour from that Material or its Primitive's | yes | confirmed | `probe_trace.wgsl:17-28` (`hit_material`) and the reads of `instances`, `meshes` and `materials` in `trace_probe_rays` |
| 0020:21 | the index Arena holds, after LOD 0's indices, each traced Mesh's Primitive table, where a hit finds its Primitive's Material | yes | confirmed | `src/assets/pools.rs:466-473`, `:1413`; `src/assets/mesh.rs:54-57` |
| 0020:21 | the table is there "since 2026-12-10" | yes | wrong | L7-H03. The commit that added it, `60e7a920`, is of 2026-12-11 |
| 0020:23 | the contact term was built 2026-12-12, after the trigger fired on 2026-11-30 | yes | confirmed | `51edeb6f` and `8a946071`, both 2026-12-12; the owner's verdict of 2026-11-30 on the map |
| 0020:23 | XeGTAO's spatial form at one pixel in each 2×2 | yes | confirmed | `src/render/contact_pass.rs:1-8`, `CONTACT_STRIDE` = 2; `contact.wgsl`, `horizon_contact`, no frame index in `pixel_noise` |
| 0020:23 | it scales indirect light within the finest Cascade's spacing | yes | confirmed | `contact_pass.rs`: `CONTACT_REACH_METRES` times `CONTACT_RADIUS_MULTIPLIER` is `CASCADE_SPACINGS_METRES[0]` |
| 0020:24 | the Probes do not promise detail under the finest spacing, a lookup with no leak, or entry without lag | yes | confirmed | The owner's decision of 2026-12-12, item 1 |
| 0020:24 | the sources that shade from probes name each limit as theirs, three quotes | yes | confirmed | Each quote verbatim, see the registry table; Godot's `gi.glsl` at the pinned commit reads its light probes for a pixel. Assassin's Creed Shadows reads its probes at its gather rays' hits, which "shade from probes" covers only loosely |
| 0020:24 | two measures, each threshold set after its measure has first read the engine's frames | yes | confirmed | The same decision, item 1; the measures are `praxis wall-residual` and `src/bench/stability.rs` |
| 0020:26 | a probe ray asks `scene_intersection`, the part `first_intersection` wraps, which also says whether the dynamic TLAS holds the hit | yes | confirmed | `ray_scene.wgsl:21-29`, `:48`; `probe_trace.wgsl:160` |
| 0020:26 | a shadow-mask ray asks for the nearest and then any | yes | confirmed | `shadow_mask.wgsl`, `shadowed`: the flags gain `RAY_FLAG_TERMINATE_ON_FIRST_HIT` after a passed back face |
| 0020:26 | since 2026-11-29 a hit's shadow ray asks for any hit alone | yes | confirmed | `probe_trace.wgsl:130`; `aea18d94`, 2026-11-29 |
| light-lists:7 | Godot's SDFGI and VoxelGI trace "between a voxel and each light of a list, not from a ray's hit" | sample (1) | confirmed | `sdfgi_direct_light.glsl` L313-L404, from the voxel; `voxel_gi.glsl` L297-L331, from the light's end |
| light-lists:8 | 2.4 MB is 1.8% of the `probes` Budget as it then stood | yes | confirmed | 2,359,296 of 134,217,728 bytes (`bench/budgets.json` on 2026-11-28) |
| light-lists:8 | "2.1% of the 110,095,912 bytes it holds since M6's exit" | yes | stale | L7-H04. The Budget is 201,384,552 bytes (`bench/budgets.json:18`) |
| light-lists:67 | Unreal 5.9's world cache "samples one light at each hit with a shadow ray, chosen by energy-based light culling" | sample (2) | confirmed | The snapshot, *How the World Cache Works* |
| light-lists:69 | VoxelGI: 32 lights, each that casts a shadow raymarched between the voxel and the light | sample (3) | confirmed | `gi.h` L222; `voxel_gi.glsl` L297 and L331 |
| light-lists:103 | nothing was measured when written; the counts and the lamp ray's timing are of 2026-11-30 | yes | confirmed | `:110` and `:127` carry that date and those figures |
| light-lists:110 | the 1.30 lamps are in an untracked log, whose re-reading `docs/audit/m6/sources.md` records | yes | confirmed | `docs/audit/m6/sources.md:633`: 1.3026 at 161,041.3 hits a frame |
| probe-lookup:5 | the three shipped lookups with depth moments share a trilinear weight and a Chebyshev test; a normal weight and the crush in the first two; the moved sample point is DDGI 2021's, NVIDIA's, Unity's and Godot's | yes | confirmed | Agrees with the note's own W1 to W5 rows and paragraphs (`:22-27`, `:47-55`) |
| probe-lookup:9 | Overwatch 2's stencil "picks one volume per pixel, for cost"; The Division's classifies by volume; Unity has up to four masks | sample (4) | confirmed | Overwatch deck, PDF pp. 40-41: "Now each pixel will only receive full GI evaluation once", under *Performance*; the registry's quotes for the other two |
| probe-lookup:11 | the lookup was built 2026-11-29 and ADR 0020 gives its figure | yes | confirmed | `b37750c0`, 2026-11-29; `0020:18`, 594 µs |
| probe-lookup:34 | relocation was built "2026-12-12" for a Probe crowded under a table | yes | wrong | L7-H06, the date alone: `4644fc9e` is of 2026-12-13 |
| probe-lookup:36 | L1 row: The Division alone under the stencil | sample (5) | confirmed | As `:9` |
| probe-lookup:65 | relocation "built [...] (2026-12-12)" | yes | wrong | L7-H07, as `:34` |
| probe-lookup:65 | ungated, Listing 4 steps 47 of room A's 48 finest Probes; the gate at 0.3 spacings moves 18 | yes | confirmed | The relocation ticket's table and `docs/audit/deviations.md:33`; `probes.wgsl`, `relocated_offset` |
| probe-lookup:65 | the offset is 9 bits an axis in 256ths of a spacing, in the state word | yes | confirmed | `probes.wgsl:105-124` |
| probe-lookup:65 | "The optimizer reads each ray's own distance, as the 2-spacing clamp the moments take ties every far hit" | yes | wrong | L7-H05. `probe_schedule.wgsl:115-127` clamps at 2 spacings and breaks the tie by direction |
| probe-lookup:73 | Ghost of Yōtei: a pixel by its surface's markup or, where it has none, by interior meshes drawn into a stencil | yes | confirmed | PDF pp. 43, 47 |
| probe-lookup:83 | a point in an oriented box is about 20 ALU operations | yes | confirmed | Recounted: six on each of three axes and two ANDs |
| probe-lookup:89 | a 2 m step changed 1.7% of a still view's pixels by more than 2 steps | yes | confirmed | Body of the merge `25d6e890`: 1.74% |
| probe-lookup:89 | each box but the last's holds until the camera strays 2 spacings along X or Z, then slides at twice its speed; reach 2 spacings shorter | yes | confirmed | `src/render/probes.rs:37-52`, `:209-217`; `probe_update_pass.rs:655` |
| probe-lookup:89 | NVIDIA's SDK scrolls only once its anchor is a spacing off | sample (6) | confirmed | `DDGIVolume.cpp` L409-L425 at `f33e496`: `AbsFloor(translation / probeSpacing)` |
| probe-lookup:97 | there was no lookup to measure when written; built 2026-11-29 | yes | confirmed | As `:11` |
| gi-and-lighting:126 | 0.85 to 0.98 is not the only hysteresis either paper gives; neither times a step change; the later bounces' lag is an inference | sample (7) | confirmed | Agrees with `:246`; the 2019 paper's Figure 12, as the last source check read it |
| gi-and-lighting:126 | 0.891 is in `docs/performance.md`, 0.946 in an untracked log | yes | confirmed | `docs/performance.md:35`; `docs/audit/m6/sources.md:633` |
| gi-and-lighting:132 | Figure 8 times the trace and update at 0.75 to 3.7 ms over four scenes, naming no GPU, probe count or rays per probe | sample (8) | confirmed | DDGI 2021 p. 19, page rendered: 2.05, 3.7, 2.7, 0.75 ms |
| gi-and-lighting:176 | the contact term was built 2026-12-12: spatial-only GTAO, class (a), on indirect light | yes | confirmed | As `0020:23` |
| gi-and-lighting:188 | the section describes `main` at `b4608838` | sample (9) | confirmed | The commit is an ancestor of the frozen one, with the subject and time of the old hash |
| gi-and-lighting:190 | "since 2026-12-12" the static TLAS leaves out Instances small for their distance | yes | wrong | L7-H08, the date alone: `caab8d7d` is of 2026-12-13 |
| gi-and-lighting:244 | the first two cells above were rewritten on 2026-12-08 | sample (10) | confirmed | Both cells carry "(corrected 2026-12-08: ...)" |
| shadow-ray-cost:17 | ray-query tracking is 0.84 of the 1.30 ms of the two checks to turn off, and went off 2026-11-30 | yes | confirmed | The runtime-checks ticket: 0.84 and 0.46 ms; `63a37795`, 2026-11-30 |
| shadow-ray-cost:42 | the probe built `72915fa0`; the Baseline, 12,292.2 µs, was recorded at `b99afda5` | yes | confirmed | Both are the rewritten names of the old hashes, same subject and time; the Baseline committed by `afaad837` reads 12,292.167 at the old name of `b99afda5` |
| shadow-ray-cost:83 | `town` held 255,343 slots, 205,671 since 2026-12-09 | yes | confirmed | `docs/performance.md:773`; the Baseline at `232ed028` (2026-12-09) and at the frozen commit |
| shadow-ray-cost:127 | 3,703.1 and 2,783.3 µs on 2026-11-27, at `0f14a922` | yes | confirmed | The Baselines `3c99c776` committed: 3,703.104 and 2,783.264, recorded at the old name of `0f14a922` |
| shadow-ray-cost:138 | the two checks are 1.30 of all the checks' 1.44 ms, 10.8% of the pass | yes | confirmed | The same ticket: 1.44 of 12.00 ms; 1.30 is 10.8% |

62 claims checked: 52 load-bearing, 10 others, all checked rather than every fifth, 0 opened by a wrong sample. Verdicts: 53 confirmed, 8 wrong, 1 stale.

### Registry verdicts

| key | registry line | verdict | what was opened, what it says, and whether each citing site holds |
|---|---|---|---|
| godot-4.7-docs-sdfgi-caveats | 14952 | confirmed | The live 4.7 page, *SDFGI caveats*: both sentences verbatim. `0020:24` holds. |
| godot-4.7.2-gi-light-limits | 14105 | confirmed | `gi.h` raw at `ed1daf0`: L222 and L565-L566, verbatim. `light-lists:44` and `:69` hold; the two sites in `docs/audit/m6/sources.md` are that audit's record. |
| godot-4.7.2-sdfgi-light-trace | 14117 | confirmed | `sdfgi_direct_light.glsl` raw at `ed1daf0`: L313, L318 and L404-L405, verbatim. `light-lists:7` and `:36` hold. |
| godot-4.7.2-voxel-gi-light-trace | 14123 | confirmed | `voxel_gi.glsl` raw at `ed1daf0`: L297, L318 and L331, verbatim, in `compute_light_at_pos`, the march starting at the light's end. `light-lists:7` and `:69` hold. |
| halen-hayward-2021-gibs-spawn-and-limits | 14946 | confirmed | The PDF, pp. 27, 42 and 77: verbatim. `0020:11` quotes it right; the rule it sets the quote against is L7-H02, not a fault of the entry. |
| leblanc-2025-acshadows-probes-leak-and-vegetation-denoise | 12588 | confirmed | The PDF: the Probe volume slide (PDF p. 36), slide 123 (PDF p. 124) and *Conclusion*, Limitations (PDF p. 133), verbatim. `0020:24` and `vegetation-and-grass.md:88` hold. |
| majercik-2019-ddgi-local-occlusion | 14548 | confirmed | The PDF, p. 13 and Figure 11's caption on p. 18: verbatim. `0020:24` and `contact-occlusion.md:75` hold. |
| nielsen-2026-gpc-scaling-gi-abstract | 14940 | confirmed | The schedule's JSON, talk 64: verbatim. `0020:11` says it is an abstract alone, and holds. |
| nvidia-sharc-4e21b58-cached-radiance-at-hits | 14922 | confirmed | `Integration.md` raw at `4e21b58`, L132: verbatim, "typically excluding the primary hit". `0020:11` holds for it. |
| sousa-2025-idtech8-radiance-cache-gather | 14916 | confirmed | The PDF, pp. 18 and 22: verbatim. `0020:11` holds for it: the irradiance volumes (p. 21) and the final gather (p. 22) both read the cache at a ray's hit. |
| spartan-engine-af61c84-radiance-cache | 14934 | wrong (citing site) | `rendering.md` raw at `af61c84`, L116: url, section and quote right. `0020:11` does not hold: the line quoted says the cache is "fed by filtered screen probes" and serves "rough reflections", and the shaders at that commit read a pixel's own cell (L7-H01). |
| ue-5.9-preview-lumen-world-cache-hit-lookup | 14928 | confirmed | The snapshot of 2026-11-09, opening paragraph and *How the World Cache Works*: verbatim. `0020:11` holds for it. |
| wgpu-31-changelog-tlas-unique-blas | 14892 | confirmed | `CHANGELOG.md` raw at `v31.0.1`, L546, under v31.0.0, Performance, General: verbatim. `0020:21` holds. |
| wgpu-pr-9835 | 3744 | confirmed | The pull request by `gh api`: merged into `trunk` 2026-07-17, the description verbatim. `0020:21`, `acceleration-structures-for-streamed-worlds.md:32`, `docs/performance.md:2080`, `:3169`, `:4370` and `:4462`, and `src/render/bind_groups.rs:110` hold; `docs/audit/m5/sources.md` is that audit's record. |

14 entries: 13 confirmed, 1 wrong (a citing site), 0 unsupported, 0 stale, 0 dead.

## The amendments to the other ADRs, and the other notes' changed sentences (reader B)

I read the changed clauses of ADRs 0001, 0002, 0003, 0007, 0008, 0013, 0014, 0016, 0017, 0019, 0021, 0022, 0024, 0025 and 0027, the `shadow_mask.wgsl` row of `docs/audit/deviations.md`, and the changed sentences of 17 research notes, all in the frozen checkout at `25d6e890` against `6fbec51a`. I split the text into claims in document order. I checked every ADR claim, and every note claim that an amended ADR rests on or that says what Praxis does. The other 29 note claims I numbered in document order and sampled every fifth. No sample was wrong, so none opened its section.

I read the code each clause describes: the frame monitor and its dumps, the IO pool and the Chunk streamer, the slot ranges in prepare, the static TLAS's judgement, the Probe textures and buffers, the shadow mask and culling shaders, the Bench history's quiet rule, and the CI workflow. I dated each "since" and "until" by the commit that changed the code. I read the linked decisions, tickets and PRs with `gh`, and the wgpu 31.0.1 crates in the local cargo registry. I downloaded the sources of my 11 registry entries, and Tabellion and Lamorlette's paper for the deviation row, into `sources/`, compared every quote with its source by script after removing whitespace, and grepped each key's citing sites over `docs`, `src`, `tests`, `scripts` and `CONTEXT.md`. I ran no build, test or bench.

### Claim verdicts

| doc:line | claim (quoted, shortened) | load-bearing | verdict | where / evidence |
|---|---|---|---|---|
| `docs/adr/0001-material-as-id-not-bind-group.md:3` | "Implemented in Phase 6 Step 2 (09d48ee)" | yes | confirmed | `09d48ee6` is on `main`, 2026-07-13, "material-as-ID + finalise mega-buffer mesh storage"; the older hash named the same commit before the history was rewritten |
| `docs/adr/0002-one-mega-buffer-for-vertices-one-for-indices.md:3` | "Implemented in Phase 6 Step 1 (020f952)" | yes | confirmed | `020f9527` is on `main`, 2026-06-23, "mega-buffer mesh storage" |
| `docs/adr/0003-persistent-scene-transform-buffer.md:3` | a freed slot is taken again "up to 8 frames and a build after a judgement of every static Instance has left its Instance out" | yes | confirmed | `src/render/acceleration_structures.rs:216` (`JUDGING_FRAMES`, 8), and `judge_share` in the same file starts a build only as the judgement ends |
| `docs/adr/0003-persistent-scene-transform-buffer.md:3` | "a judgement's changes join the builds others start until its last frame" | yes | confirmed | `judge_share`'s doc comment and its return value, `src/render/acceleration_structures.rs:947-951` |
| `docs/adr/0003-persistent-scene-transform-buffer.md:3` | an unloaded Chunk's range is written Instances with no Mesh, "but a held Chunk's, which holds them already" | yes | confirmed | `free_unloaded`, `src/render/prepare.rs:490-512`: a held range is filtered out unless every range is written again |
| `docs/adr/0003-persistent-scene-transform-buffer.md:3` | a held Chunk's range is "left as it is when the Chunk took it from the free ranges held" | yes | confirmed | `get_or_take_range`, `src/render/prepare.rs:417-440`: `held && range.end <= fresh_from` |
| `docs/adr/0007-wgpu-is-the-permanent-graphics-api.md:10` | "wgpu 31 carries that fix" | yes | confirmed | wgpu's CHANGELOG at v31.0.1, line 546: submit's validation scales with unique BLASes |
| `docs/adr/0007-wgpu-is-the-permanent-graphics-api.md:10` | "since 2026-12-08 the copy is wgpu-core 31.0.1 with one fix of Praxis's own, three lines" | yes | confirmed | I diffed `vendor/wgpu-core` against the crates.io source: three added lines at `src/command/ray_tracing.rs:678-680` and nothing else; `52c5e76a`, 2026-12-08 |
| `docs/adr/0007-wgpu-is-the-permanent-graphics-api.md:10` | "reported upstream as gfx-rs/wgpu [...]" that day | yes | confirmed | The upstream issue opened 2026-12-08, "a command buffer that only builds a TLAS no longer makes that TLAS's BLASes resident" |
| `docs/adr/0007-wgpu-is-the-permanent-graphics-api.md:11` | "A change inside wgpu-hal or naga is this exit [...] and an owner decision" | yes | confirmed | The linked decision, item 6 |
| `docs/adr/0008-stable-image-without-temporal-tricks.md:3` | "image stability and rendering correctness" | yes | confirmed | Wording only; the notes that quote it were changed with it |
| `docs/adr/0008-stable-image-without-temporal-tricks.md:5` | "no stochastic per-pixel term in direct light or in coverage, and a fixed grain is admitted in indirect terms, under a number read on the in-motion measure [...] once it exists" | yes | confirmed | The linked decision, items 1 and 2. The clause carries its date, 2026-12-12; the measure was built the day after (`d9d680c8`), so "once it exists" is now met |
| `docs/adr/0008-stable-image-without-temporal-tricks.md:5` | coverage, "where a dither between levels was rejected (ADR 0027)" | yes | confirmed | ADR 0027:17, "A dither between the levels [...] The owner flew `town` on both and chose rounding" |
| `docs/adr/0008-stable-image-without-temporal-tricks.md:5` | the contact term, "whose grain was kept (ADR 0020; `docs/guides/contact-pass.html`, Why this way)" | yes | confirmed | The guide's "No history" and "Nine slices" paragraphs state the grain left. ADR 0020:23 records the term only and never mentions grain, so the guide carries this claim alone |
| `docs/adr/0013-reference-hardware-and-provisional-budgets.md:3` | the `probes` Budget "moved down to what ships, 110,095,912 bytes on every Reference scene, and the eight to 6,066,007,592" | yes | confirmed | All 13 M4 Pro Baselines at `04d56666` read 110,095,912; the seven others sum to 5,955,911,680 |
| `docs/adr/0013-reference-hardware-and-provisional-budgets.md:3` | the gutters "raised it to 146,796,072, and the eight to 6,102,707,752" | yes | confirmed | The linked decision; `89d95f66`, 2026-12-09; the sum holds |
| `docs/adr/0013-reference-hardware-and-provisional-budgets.md:3` | the gradient "raised it to 201,384,552, and the eight to 6,157,296,232" | yes | confirmed | `bench/budgets.json:18`; `36b72679`, 2026-12-12; the sum holds. The kind itself reads 197,476,972 in today's Baselines, since the Bounce colour buffer had left it |
| `docs/adr/0013-reference-hardware-and-provisional-budgets.md:3` | Bounce colours "from 2026-11-29 [...] until 2026-12-10 [...], since when a hit reads them from the Material table" | yes | wrong | The start (`1178bb24`) and the Material table (`src/assets/material.rs:875`) hold; the end is `60e7a920`, 2026-12-11. L7-B03 |
| `docs/adr/0014-world-positions-are-f64-the-gpu-works-camera-relative.md:21` | "each Probe within half a spacing of its own by a whole number of 256ths of a spacing" | yes | confirmed | `src/render/shaders/probes.wgsl:91`, `:115-124` and `:144-161`. The limit is per axis, which "256ths" implies and the clause does not say; `CONTEXT.md:163` words it the same way |
| `docs/adr/0016-the-main-thread-runs-the-frame.md:17` | "In a dev launch, a thread first cooks the Chunk or Far proxy it takes where its Blob is missing or stale, with the Assets it names" | yes | confirmed | `cook_before_read`, `src/streaming/io.rs:439-456`, called on the IO thread before `decode_chunk` |
| `docs/adr/0016-the-main-thread-runs-the-frame.md:17` | "so the main thread runs no cook" | yes | wrong | `src/state.rs:79-101` and `src/capture/mod.rs:543` cook on the main thread. L7-B05 |
| `docs/adr/0016-the-main-thread-runs-the-frame.md:18` | the monitor "hands what it finds, over a bounded channel that drops and counts a line it has no room for", to the reporter; "no frame writes a line or allocates for one" | yes | confirmed | `src/frame_monitor.rs`: `sync_channel(CHANNEL_LINES)`, `send` counts `dropped`, and the vectors are sized in `new` |
| `docs/adr/0016-the-main-thread-runs-the-frame.md:18` | "no bench or capture creates either" | yes | confirmed | `FrameMonitor::start` is called only at `src/lib.rs:210` |
| `docs/adr/0016-the-main-thread-runs-the-frame.md:18` | "an odd count is a redraw in progress, as Chromium's GPU watchdog is armed while its counter is odd" | yes | confirmed | `redraw_began`, `redraw_ended` and `StallWatch::look` in `src/frame_monitor.rs`; the source holds |
| `docs/adr/0016-the-main-thread-runs-the-frame.md:18` | "A look at least ten times a second that finds one redraw in progress for a second logs a Stall by its phase, as Apple samples a main thread unresponsive for one second" | yes | confirmed | `LOOK_PERIOD` 100 ms and `STALL` 1 s, `src/frame_monitor.rs:63-66`; the source holds |
| `docs/adr/0016-the-main-thread-runs-the-frame.md:18` | "Given a directory, a Late frame's line also has the monitor copy its ring into a dump made before the first frame" | yes | wrong | `src/frame_monitor/dump.rs:14-15` and `:74-77`: none within 10 s of the last dump, and none after 20. L7-B06 |
| `docs/adr/0016-the-main-thread-runs-the-frame.md:18` | the dump is "behind a mutex the main thread only tries"; "the reporter serializes the dump and writes the file" | yes | confirmed | `FrameDumps::fill` uses `try_lock`; `DumpWriter::write` runs from `report` |
| `docs/adr/0016-the-main-thread-runs-the-frame.md:20` | wgpu "refuses to submit work that uses a mapped buffer" | yes | confirmed | wgpu-core 31.0.1, `device/queue.rs` L2289-L2292 |
| `docs/adr/0017-textures-stream-by-mip-geometry-lives-in-fixed-arenas.md:18` | "since 2026-12-10 [...] each traced Mesh's Primitive table after them, 8 bytes a Primitive"; the Bounce colour "until 2026-12-10" | yes | wrong | The table and its size hold (`src/assets/pools.rs:466-475`, `:1409`); the change is `60e7a920`, 2026-12-11. L7-B02 |
| `docs/adr/0017-textures-stream-by-mip-geometry-lives-in-fixed-arenas.md:18` | "201,384,552 bytes, which ADR 0013 records", with its three earlier values and dates | yes | confirmed | As ADR 0013's rows above; commits `04d56666`, `89d95f66` and `36b72679` |
| `docs/adr/0017-textures-stream-by-mip-geometry-lives-in-fixed-arenas.md:18` | the kind holds irradiance, its gradient, depth moments and state, the ray results, the update's own buffers and the Light grid | yes | confirmed | `src/render/probes.rs:243-300`, `src/render/probe_update_pass.rs:198-211`, `src/render/light_grid.rs:55-66` |
| `docs/adr/0017-textures-stream-by-mip-geometry-lives-in-fixed-arenas.md:18` | created only with the `probes` switch on, "which is on as it ships (since 2026-12-03 [...])" | yes | confirmed | `src/render/renderer.rs:202` and `:645`; `d4e60f44`, 2026-12-03 |
| `docs/adr/0017-textures-stream-by-mip-geometry-lives-in-fixed-arenas.md:18` | "72 bytes a slot on Metal" | yes | confirmed | wgpu-hal 31.0.1, `metal/device.rs` L2332-L2367: 48 bytes of transform, four words and an 8-byte resource ID |
| `docs/adr/0017-textures-stream-by-mip-geometry-lives-in-fixed-arenas.md:19` | "A frame's streamed Chunks also place, or start or stop drawing, at most 32,768 Instances"; one alone past it changes alone, and the rest keep what they drew | yes | confirmed | `INSTANCES_STREAMED_PER_FRAME`, `src/streaming/io.rs:792`; `hold_as_streamed` and `place_next` in the same file |
| `docs/adr/0017-textures-stream-by-mip-geometry-lives-in-fixed-arenas.md:19` | "as Sunset Overdrive time-sliced its streamed actors' initialisation" | yes | confirmed | Ruskin, PDF p. 129 |
| `docs/adr/0017-textures-stream-by-mip-geometry-lives-in-fixed-arenas.md:19` | "A frame also loads at most 2 Chunks (3 until 2026-12-03 [...])" | yes | wrong | 2 holds (`src/streaming/io.rs:797`); it became 2 in `a1a04559`, 2026-12-04. L7-B01 |
| `docs/adr/0017-textures-stream-by-mip-geometry-lives-in-fixed-arenas.md:19` | "the Far field then fills in 121 frames at 2, 102 at 3 and 222 at 1" | yes | wrong | 121 and 222 hold; 102 was read on `main` before the Instance cap (`docs/performance.md:33`). L7-B07 |
| `docs/adr/0019-clustered-forward-main-pass-with-4x-msaa.md:9` | the trigger names Metal, Vulkan and DX12, or Vulkan alone as an optional path; the capability is "a preview on DXR, NVIDIA's alone on Vulkan and absent on Metal" | yes | confirmed | The linked decision, item 6; `docs/research/acceleration-structures-for-streamed-worlds.md:28`, row 14 |
| `docs/adr/0019-clustered-forward-main-pass-with-4x-msaa.md:15` | "No count draws: wgpu's Metal backend has none" | yes | confirmed | wgpu-hal 31.0.1, `metal/command.rs` L1723-L1742, both empty |
| `docs/adr/0019-clustered-forward-main-pass-with-4x-msaa.md:15` | a CPU loop "which wgpu 31 keeps for fewer than 512 draws and replaces with indirect command buffers from there" | yes | confirmed | The changelog, and `ICB_MIN_DRAW_COUNT` in wgpu-hal 31.0.1's `metal/icb.rs:34` |
| `docs/adr/0019-clustered-forward-main-pass-with-4x-msaa.md:21` | on the RTX 2070 SUPER "B added 9.5 ms to `town`'s gate and D 0.32 ms", so the rejection is final on both adapters | yes | confirmed | The linked comment: +9,542.5 µs and +317.5 µs at the commits the M4 Pro measured |
| `docs/adr/0021-capability-floor.md:14` | `VERTEX_STORAGE`: "Vulkan, Metal and DX12 report it on every adapter in wgpu-hal 31.0.1" | yes | confirmed | The two entries; for DX12, wgpu-hal 31.0.1 `dx12/adapter.rs:839` still takes the default, which wgpu-types 31.0.1 `limits.rs:1117` sets to all flags |
| `docs/adr/0021-capability-floor.md:14` | compute and indirect execution "in wgpu-hal 31.0.1", Metal's with `INDIRECT_FIRST_INSTANCE` | yes | confirmed | wgpu-hal 31.0.1 `metal/adapter.rs` L1407 and L1564-L1567 read the same field; wgpu-core 31.0.1 `device/resource.rs` L4590 refuses without compute |
| `docs/adr/0022-fixed-64-hz-simulation-with-interpolation.md:24` | "A physics engine chosen in M11" | yes | confirmed | The ladder's decision of 2026-12-08; `README.md:60` |
| `docs/adr/0024-bench-history-is-git-stored-bench-records-keyed-by-engine-source.md:3` | "CI's lavapipe each night on `main`'s head" | yes | confirmed | `.github/workflows/ci.yml:32` and `:432`; `9e95425b`, 2026-12-08 |
| `docs/adr/0024-bench-history-is-git-stored-bench-records-keyed-by-engine-source.md:17` | a record whose p95 alone reached 1.06 joins "when every other scene published with it, at least one, stayed below" | yes | confirmed | `quiet_among`, `src/bench/history.rs:818-840`; `18b77996`, 2026-12-03 |
| `docs/adr/0024-bench-history-is-git-stored-bench-records-keyed-by-engine-source.md:22` | "CI writes it only from its nightly run on `main`, never from a branch" | yes | confirmed | `.github/workflows/ci.yml:426-432` |
| `docs/adr/0025-the-repo-is-public-under-mit.md:19` | a diagram's SVG carries JetBrains Mono under the OFL and Archify's style sheet under Apache-2.0, credited in `ATTRIBUTION.md` | yes | confirmed | The linked decision, item 3; `docs/guides/diagrams/ATTRIBUTION.md`. No SVG is committed yet, so I checked the rule and not a file |
| `docs/adr/0027-coverage-in-the-main-pass-is-a-written-sample-mask.md:3` | "Not yet: M8's masked Materials" | yes | confirmed | The ladder's decision of 2026-12-08 places Materials past glTF's core at M8 |
| `docs/adr/0027-coverage-in-the-main-pass-is-a-written-sample-mask.md:18` | "M8's sorted transparent pass" | yes | confirmed | The same decision places transparency at M8 |
| `docs/audit/deviations.md:28` | the paper moves a ray's origin to its closest hit within an offset and returns the next hit | yes | confirmed | Tabellion and Lamorlette, p. 3: "let this intersection become the new effective ray origin [...] Return the next hit in the hit-list" |
| `docs/audit/deviations.md:28` | the code passes a back face within `LOD_ERROR_MARGIN` times the drawn LOD error, "or, for a Shadow proxy, times the most LOD error the LOD threshold allows where it stands" | yes | confirmed | `src/render/shaders/shadow_mask.wgsl:71` and `:138-147`; `src/render/shaders/culling.wgsl:302` and `:437-472` |
| `docs/research/acceleration-structures-for-streamed-worlds.md:32` | Praxis carried the change "until it took wgpu 31, which has it (2026-12-08)" | yes | confirmed | ADR 0007 rests on it; as its row above |
| `docs/research/living-open-worlds.md:66` | Digital Foundry reads the game as running "physics-driven strand hair on all its characters, every bystander included" | sample (5th) | confirmed | The registry's quote for `linneman-2026-df-gta6-review`: "across all characters too [...] Every bystander features individual hair strands" |
| `docs/research/simulated-vehicles.md:105` | a frame made at most 3 loads, "2 since 2026-12-03" | yes | wrong | `a1a04559`, 2026-12-04. L7-B04 |
| `docs/research/simulation-stepping.md:5` | the ladder was renumbered on 2026-11-05 and 2026-12-08; M7 (gameplay core) is now M11 | sample (10th) | confirmed | Both linked decisions |
| `docs/research/stealthy-blue-noise.md:13` | Praxis's trace "one fixed spiral, as they have since 2026-11-28, kept on 2026-12-02" | yes | confirmed | `src/render/probe_update_pass.rs:852`; `3428236e`, 2026-11-28; the note's own line 46 |
| `docs/research/stealthy-blue-noise.md:14` | the contact term was built 2026-12-12, offset by "XeGTAO's R2 sequence along a Hilbert curve" | yes | confirmed | `src/render/shaders/contact.wgsl:100-102`; `51edeb6f`, 2026-12-12 |
| `docs/research/unity-and-unreal-horizon.md:5` | transparency is M8's, placement rules M9's, Gameplay core M11 and the World editor M13 | sample (15th) | confirmed | The ladder's decision of 2026-12-08, item 1 |
| `docs/research/unity-and-unreal-horizon.md:99` | "the trigger names its backends since" | yes | confirmed | ADR 0019:9 |
| `docs/research/unity-and-unreal-horizon.md:101` | surfels spawn by atomics and show the Probes' three defects; each hash cache read holds radiance at ray hits | yes | confirmed | ADR 0020:11 |
| `docs/research/volumetrics-without-screen-space-history.md:132` | the prototype prices F1 and F2 and no form with screen-space history | yes | confirmed | The linked decision, item 5 |
| `docs/research/wgpu-capability-matrix.md:235` | multi-draws of 512 or more run through indirect command buffers; count draws are still empty | yes | confirmed | ADR 0019 rests on it; as its rows above |
| `docs/research/wgpu-capability-matrix.md:237` | one dependency per distinct BLAS; update builds still rebuild; Praxis carries the residency lines back | yes | confirmed | ADR 0007 rests on it; wgpu-core 31.0.1 `command/ray_tracing.rs:409-410` warns that "only rebuild is implemented" |
| `docs/research/wgpu-capability-matrix.md:238` | `SHADER_EARLY_DEPTH_TEST` on Metal and DX12; both machines report it | sample (20th) | confirmed | The changelog, lines 276 and 284; the RTX reading is on the linked ticket; on Metal the feature needs only MSL 1.2 (wgpu-hal 31.0.1 `metal/adapter.rs:1427-1430`) |
| `docs/research/wgpu-capability-matrix.md:243` | the M4 Pro reports 29, 29, 32 and 32 for the per-stage storage limits | sample (25th) | confirmed | The M4 Pro's limits fixture in `src/gpu/mod.rs`, and `52c5e76a`'s PR body |
| `docs/research/world-design-pre-mortem.md:30 and :65` | ADR 0008 quoted as "image stability and rendering correctness, not mass-market scalability" | yes | confirmed | ADR 0008:3 |
| `docs/research/world-design-pre-mortem.md:61` | the update's ceiling is 2 ms of GPU and the `probes` Budget is of bytes; a cut shows the next Cascade or the ambient for 8 frames | yes | confirmed | ADR 0020:18; 16,384 Probes a Cascade at 2,048 a frame is 8 frames; `src/render/shaders/probe_light.wgsl:3` falls back to the ambient |

68 claims checked: 63 load-bearing, 5 fifth samples, 0 opened by a wrong sample.

### Registry verdicts

| key | registry line | verdict | what was opened, what it says, and whether each citing site holds |
|---|---|---|---|
| `apple-hang-backtrace-at-one-second` | 14596 | confirmed | I opened the page's published JSON. The sentence is verbatim under "Analyze hang reports to determine a course of action". Sites: ADR 0016:18 and `src/frame_monitor.rs:61` hold. |
| `chromium-gpu-watchdog-odd-counter` | 14586 | confirmed | I fetched the pinned file. Both segments are verbatim, at L436 to L438 and L459, inside L433-L462. Sites: ADR 0016:18 and `src/frame_monitor.rs:90` hold, and the code counts as the source does. |
| `ruskin-2015-sunset-overdrive-init-cost` | 5414 | confirmed | I downloaded the PDF. All five segments are verbatim on PDF pp. 127, 129 and 133, and the cost line's pp. 7 and 127 hold. Sites: ADR 0017:19, `docs/research/open-world-streaming-and-io.md:40` and `src/streaming/io.rs:790` hold. |
| `wgpu-30-metal-indirect-loop` | 601 | confirmed | `draw_indexed_indirect` starts at L1608 and `draw_mesh_tasks_indirect` ends at L1649, one native call per draw in each. Sites: ADR 0019:15 and `docs/research/source-audit.md:82` hold. |
| `wgpu-31-changelog-metal-multi-draw-icb` | 14898 | confirmed | Line 285 is under v31.0.0, Added/New Features, Metal, and the quote is verbatim. The entry adds that this is off under `STRICT_WEBGPU_COMPLIANCE`, which the ADR does not need. Site: ADR 0019:15 holds. |
| `wgpu-31-metal-count-draws-empty` | 613 | confirmed | L1723 to L1742 hold both functions, each body only `//TODO`. Site: ADR 0019:15 holds. |
| `wgpu-core-31-compute-required` | 1720 | confirmed | The function starts at L4584 and the check is at L4590; `create_compute_pipeline` calls it at L4536. Site: ADR 0021:14 holds. |
| `wgpu-core-31-submit-mapped-buffer` | 2278 | confirmed | The match is at L2289 to L2292 in `validate_command_buffer`'s "check resource state", and the error text at L742 and L743. Site: ADR 0016:20 holds. |
| `wgpu-hal-31-metal-downlevel-flags` | 1803 | confirmed | L1550 starts from the default, and exactly seven flags are set by L1580, none of the three the section names. Sites: ADR 0021:14 and `src/gpu/mod.rs:656` hold. |
| `wgpu-hal-31-metal-instance-bytes` | 5273 | confirmed | L2332 and L2333 are verbatim, L2367 appends the bytes, and `metal/adapter.rs` L1723-L1726 sizes the record by the same type. Sites: ADR 0017:18 and `src/render/acceleration_structures.rs:121` hold. |
| `wgpu-hal-31-vulkan-downlevel-flags` | 1768 | confirmed | Every segment is verbatim inside L804-L837. Sites: ADR 0021:14 holds; `src/gpu/mod.rs:508` holds for a surface, where the swapchain extension is always present. |

11 entries: 11 confirmed, 0 wrong, 0 unsupported, 0 stale, 0 dead.

## Scope rulings

The verifier's rulings on the questions the readers left open.

- **L7-G09 and L7-H05: one sentence, two Findings.** L7-H05 stays, L7-G09 is killed as its duplicate.
- **L7-G03, L7-B02: two date clauses on one line each.** One Finding is one defect at one location, and the location is the `path:line`, so neither is split. The fix must change both clauses.
- **K: every claim of ADR 0028 checked, not every fifth.** This stands. It is wider than the rubric asks and costs nothing. L7-K05 is a Finding though its claim is not load-bearing.
- **K: the sky note's changed sentences taken as load-bearing.** This stands: each states what Praxis does.
- **K: `DIFFERENCES.md` is a referent, not in scope.** This stands. Its lines are ruled below, under Left items checked.
- **K: the RTX 2070 SUPER's skip figures checked against the linked comment alone.** Accepted. The comment is the tracked record and names its commits, rounds and medians.
- **G: the two unchanged rows of `docs/audit/deviations.md`.** They stay out of the Findings, as their words did not change. Both are false now (see below) and belong in the same fix as L7-G04 to L7-G07.
- **G, H and B: "(amended ...)" tags a day before the merge.** Not defects, by the last source check's ruling: such a tag dates the decision or the writing, and a "since", "until" or "built" dates the code.
- **G: the 47 and 18 of 48 Probes.** Not a Finding. The gate's count rests on the closest front face, which the later 2-spacing limit does not touch, but that limit can change which way the farthest lies, so the 18 may have moved. Nothing shows that it did. The row should date the count when it is next edited.
- **G: "nearly 7 times", found only in a local kit.** Not a Finding: it was measured, so it is not `unsupported`. I did not re-run it. No tracked record holds it, so the next audit cannot reopen it; it should join `docs/performance.md`.
- **H: every claim that is not load-bearing checked.** This stands, as for K.
- **H: Ghost of Yōtei, Overwatch 2, DDGI 2021 and the scroll key opened without a registry verdict.** This stands. The scroll key has reader G's verdict.
- **H: Spartan's shaders read past the page the registry names.** This stands, as the claim is about what the cache does. The registry entry says "documentation only", so an ADR text that rests on the shaders needs an entry for them. The entry itself is right; the `wrong` is its citing site's.
- **H: commit names of the rewritten history.** Accepted. Every new hash I met resolves on `main`.
- **B: ten sentences changed only in a commit hash.** This stands: not claims, and rightly not counted.
- **B: `tabellion-lamorlette-2004-ray-origin-offset`, cited by the deviation row at `:28` and in no reader's list.** The row changed in this scope, but it cited the entry already at `6fbec51a`. I read the paper's §4.3 in reader B's download: the offsetting algorithm (stop at the first hit beyond the offset, take the closest within it as the new origin) and "the offset distance used in this algorithm needs to be bigger than the maximum offset between the coarse and micro-polygon geometric tessellations" are there, so the row's account holds. It is not in the registry counts.
- **B: "no capture shows it" taken as the row's own statement.** Accepted, as checking it needs a capture.
- **Registry count.** The four tables hold 51 entries: K 17, G 9, H 14 and B 11. 50 are `confirmed` and one, Spartan's, is `wrong` in its citing site, which L7-H01 confirms. I took every tenth of the 51 from the first; none of the six is Spartan's.

## Findings

The 29 rows that survive the verifier, in id order; the `placement` column
is the triage's. The verifier's cell gives its verdict, its reason and
whether the Finding is load-bearing after its check. Where that cell gives
an expected text, it replaces the reader's. The evidence blocks follow the
table.

| id | claim | severity | where | evidence | expected | verifier | placement |
|---|---|---|---|---|---|---|---|
| L7-B01 | ADR 0017 dates the drop from 3 to 2 Chunk loads a frame to 2026-12-03, but the code changed on 2026-12-04. | drift; load-bearing (a shipping default's date); misleads whoever matches Bench records to the cap | `docs/adr/0017-textures-stream-by-mip-geometry-lives-in-fixed-arenas.md:19` | "at most 2 Chunks (3 until 2026-12-03 [...])"; block below | "3 until 2026-12-04", the date of `a1a04559` | `confirmed`: `git log -S'LOADS_PER_FRAME: usize = 2' -- src/streaming` gives one commit, `a1a04559`, 2026-12-04 15:18:53 +0100. ADR 0017:19 says "3 until 2026-12-03", the day the pull request opened. Moved because the default itself is stated right. Load-bearing after: no (moved from yes). | fix, in #1443 |
| L7-B02 | ADR 0017 dates the Primitive table's start and the per-Instance Bounce colour's end to 2026-12-10, but the code changed on 2026-12-11. | drift; load-bearing (what the index Arena and the `probes` kind hold); misleads whoever compares memory across those days | `docs/adr/0017-textures-stream-by-mip-geometry-lives-in-fixed-arenas.md:18` | "since 2026-12-10" and "until 2026-12-10"; block below | 2026-12-11 in both clauses, the date of `60e7a920` | `confirmed`: ADR 0017:18 has "since 2026-12-10" for the Primitive table and "until 2026-12-10" for the per-Instance Bounce colours. Both changed in `60e7a920`, 2026-12-11. Moved as L7-B01. Load-bearing after: no (moved from yes). | fix, in #1443 |
| L7-B03 | ADR 0013 dates the end of the Instances' Bounce colours in the `probes` Budget to 2026-12-10, but the code changed on 2026-12-11. | drift; load-bearing (what a Budget covers); misleads as L7-B02 | `docs/adr/0013-reference-hardware-and-provisional-budgets.md:3` | "until 2026-12-10 [...], since when a hit reads them from the Material table"; block under L7-B02 | "until 2026-12-11" | `confirmed`: ADR 0013:3 says the Instances' Bounce colours were in the Budget "until 2026-12-10". The commit is L7-B02's. Moved as L7-B01. Load-bearing after: no (moved from yes). | fix, in #1443 |
| L7-B04 | The simulated-vehicles note dates the 2-load cap to 2026-12-03, but the code changed on 2026-12-04. | drift; load-bearing only as a statement of what Praxis does; misleads a reader of that note | `docs/research/simulated-vehicles.md:105` | "a frame made at most 3 loads (`src/streaming/io.rs`), 2 since 2026-12-03"; block under L7-B01 | "2 since 2026-12-04" | `confirmed`: `docs/research/simulated-vehicles.md:105` says "2 since 2026-12-03". The commit is L7-B01's, and it wrote this sentence too. Moved as L7-B01. Load-bearing after: no (moved from yes). | fix, in #1443 |
| L7-B05 | ADR 0016 says that in a dev launch "the main thread runs no cook", but the main thread cooks the scene's spawned Assets at launch and a capture's Chunks before its frames. | drift; load-bearing (which thread does the work); misleads whoever looks for a slow launch or capture | `docs/adr/0016-the-main-thread-runs-the-frame.md:17` | "so the main thread runs no cook"; block below | The clause limited to Chunks and Far proxies streamed while frames run, naming the launch's spawn and `cook_ahead` as the main thread's | `confirmed`: ADR 0016:17 says "so the main thread runs no cook". `src/lib.rs:217` calls `State::new` on the main thread, which loads the spawned Assets through `CookingLoader` (`src/state.rs:83-100`), and its every load calls `cook_for_spawn` first (`src/cook/launch.rs:247-275`). A capture calls `cook_ahead` (`src/capture/mod.rs:543`), which runs the same cook "now rather than on the IO pool". Both were there when `921db671` wrote the clause. It holds for what the IO pool takes. Expected: "so no Chunk or Far proxy the IO pool takes is cooked on the main thread; the launch cooks the Assets its spawn loads there, and a capture its Chunks and Far proxies before its frames". Load-bearing after: yes. | fix, in #1443 |
| L7-B06 | ADR 0016 says a Late frame's line has the monitor copy its ring into a dump, but no dump is made within 10 s of the last or after the 20th in a run. | drift; load-bearing, small; misleads whoever expects a file for each Late frame line | `docs/adr/0016-the-main-thread-runs-the-frame.md:18` | "Given a directory, a Late frame's line also has the monitor copy its ring into a dump"; block below | The clause with both limits, or a statement that it leaves them out | `confirmed`: `src/frame_monitor/dump.rs:14-15` and `fill` return no dump within 10 s of the last or once 20 are made, before trying the mutex, and the test `dumps_are_ten_seconds_apart_and_stop_at_twenty_with_a_line` pins both. ADR 0016:18 gives the held mutex as the one case with no dump. Small: the clause is about which thread copies and what it waits for, which holds. Expected: add "at most one in 10 s and 20 in a run". Load-bearing after: yes. | fix, in #1443 |
| L7-B07 | ADR 0017 gives 102 frames as the Far field's fill at 3 loads a frame once the Instance cap was in place, but that figure was read on `main` without the cap. | drift; not decisive (2 was chosen on the slowest frame); misleads whoever reads the three figures as one sweep | `docs/adr/0017-textures-stream-by-mip-geometry-lives-in-fixed-arenas.md:19` | "it is 2 since the Instance cap [...], and the Far field then fills in 121 frames at 2, 102 at 3 and 222 at 1"; block below | "121 frames at 2 and 222 at 1, where it filled in 102 at 3 before the cap" | `confirmed`: `docs/performance.md:33` says "With the Instance cap at 32,768 [...] 222 frames at 1 load a frame and 121 at 2, where `main`, at 3, fills in 102", and `:498-520` give 102 on `main`'s rows only. The pull request and the ticket hold no run at 3 with the cap. ADR 0017:19's "then" puts all three after the cap. Expected: "121 frames at 2 and 222 at 1, against 102 at 3 before the cap". Load-bearing after: no. | fix, in #1443 |
| L7-G01 | The gradient did not take the `probes` kind from 146,796,072 to 201,384,552 bytes; those are the Budget's two values, and the kind went from 142,888,488 to 197,476,968. | drift; load-bearing (a figure a Budget rests on); misleads whoever reads the kind's headroom under its Budget, 3,907,580 bytes at the frozen commit and not none | `docs/adr/0020-ray-traced-probe-gi-and-hard-ray-traced-shadows.md:3` | block below | The Budget from 146,796,072 to 201,384,552 bytes, the kind from 142,888,488 to 197,476,968 | `confirmed`: `gpu_memory_bytes_by_kind`'s `probes` reads 142,888,488 at the parent of `36b72679` and 197,476,968 at it, on `house`'s M4 Pro Baseline; `bench/budgets.json` reads 146,796,072 and 201,384,552. All 13 M4 Pro Baselines read one figure, 197,476,972, at the frozen commit, so no scene fills the Budget. `60e7a920` had taken 3,907,584 bytes out of the kind and left the Budget. The growth, 54,588,480 bytes, is right for both. Load-bearing after: yes. | fix, in #1443 |
| L7-G02 | What a Probe holds does depend on the path the camera took, through where the optimizer left it. | drift; load-bearing (the reason the clause gives for the hit's own box); misleads whoever compares captures or Probe readbacks taken along different routes | `docs/adr/0020-ray-traced-probe-gi-and-hard-ray-traced-shadows.md:3` | block below | The clause limited to what it buys: a hit's read does not depend on where the lookup boxes trail, while a moved Probe's resting place still depends on the route | `confirmed`: ADR 0020:3 says "so what a Probe holds does not depend on the path the camera took". `49c6345b` measured that it does: `world` 599 drawn alone differs from the same frame on its recorded route in 3,482 pixels, by up to 7 steps, because a moved Probe rests where the frames before it left it, and `src/capture/mod.rs:229-231` says so. The clause's own sense survives: a hit's box about the camera adds no such dependence, where a lagging one would. Expected: "so the lag of the lookup boxes adds nothing to what a Probe holds; where the optimizer left a moved Probe still depends on the route". Load-bearing after: yes. | fix, in #1443 |
| L7-G03 | A hit read the per-Instance mean of its Mesh's Materials until 2026-12-11, not until 2026-12-10. | drift; not load-bearing; misleads whoever dates a capture or a bisection by the ADR | `docs/adr/0020-ray-traced-probe-gi-and-hard-ray-traced-shadows.md:3` | block below | Both `until` clauses dated 2026-12-11, the day the code changed | `confirmed`: `git log -S'bounce_colours' -- src/render` ends at `60e7a920`, 2026-12-11 09:48:34 +0100. On 2026-12-10 `main` took the area weighting, `e81e6ac2`. Both "until" clauses in the line are a day early. The "(amended 2026-12-10, ...)" tags stay. Load-bearing after: no. | fix, in #1443 |
| L7-G04 | The 0.3-spacing gate does not keep row 585 of `house` within 3/255 in the change that shipped it. | drift; load-bearing (the row's reason for 0.3); misleads whoever judges the gate or the table wall against that bound | `docs/audit/deviations.md:33` | block below | 7.6 of 255 at frame 180 and 4.4 at frame 300, reported only, the owner having taken the crop beside Cycles as the criterion; or the 2.0 dated to the first build | `confirmed`: `docs/audit/deviations.md:33` says the gate "keeps [...] row 585 within 3/255 on `house`". The body of `4644fc9e`, which added the row, gives 7.6 at frame 180 and 4.4 at frame 300 for row 585, "reported only", and the wedge ticket's closing comment of 2026-12-13 repeats them. The 2.0 is the first build's (`9738d5ea`). The ticket's criterion had been changed to the crop beside Cycles on 2026-12-12. Load-bearing after: yes. | fix, in #1443 |
| L7-G05 | The bound on a Probe's change as its Cascade steps is 550 lx, not 200 lx. | drift; load-bearing (the row's reason for stopping at 1.01); misleads whoever retunes the crossing against that test | `docs/audit/deviations.md:33` | block below | The 200 lx named as the test's bound until 2026-12-12, or 550 lx as what it allows | `narrowed`: What stands: the step test allows 550 lx (`src/render/probe_update_pass.rs:1129`, `:1135`), raised from 200 by `36b72679` on 2026-12-12, a day before the row landed. What falls: that the 200 lx is only wrong. It was M6's bound, and today's largest change is 192 lx on the M4 Pro (`:1112`, since `e07bd154`), so the row's "holds within the 200 lx" is true of today's reading, though the test's comment at `4644fc9e` gave 512 lx. It matters because the row's 256 lx at a crossing of 1.00 would pass a 550 lx bound. Expected: "within the 200 lx M6's test allowed; the test allows 550 lx since 2026-12-12, and the largest reads 192 lx since 2026-12-14". Load-bearing after: yes. | fix, in #1443 |
| L7-G06 | A Moving Instance's hit counts in the denominator of the optimizer's back-face share, so it counts toward one side of it. | drift; load-bearing (the row defines the share); misleads whoever changes the count or ports it: Moving Instances about a Probe lower its static share | `docs/audit/deviations.md:33` | block below | It counts among the rays that gave a sample and never as a back face; `probe_state_after`'s own share takes back faces of both kinds | `confirmed`: `src/render/shaders/probe_schedule.wgsl:95-101` adds to `sampled` for every ray that gave a sample before `continue` drops a Moving Instance's hit, and `:134` passes `sampled` and `static_back_faces` to `relocated_offset`, whose test is `4u * back_faces > sampled` (`probes.wgsl:145`). So such a hit is in the share's denominator. `:136` gives `probe_state_after` the back faces of both kinds, so "as `probe_state_after` does" holds for the denominator only. Load-bearing after: yes. | fix, in #1443 |
| L7-G07 | The gradient's deviation row stands outside the table, after the definition of its last column. | drift; not load-bearing; misleads whoever reads the rendered table, which lacks the row | `docs/audit/deviations.md:56` | block below | The row inside the table, which ends at line 45 | `confirmed`: The table runs from `docs/audit/deviations.md:20` to `:45`; the list of its columns ends at `:55`, and the `probe_edge_weight` row is `:56`, straight after it, with no header row. `36b72679` added it there. Load-bearing after: no. | fix, in #1443 |
| L7-G08 | `town` 59's shaded facades read up to 15.6% darker with each Primitive counted once, not up to 15%. | drift; not load-bearing (the history of a replaced form); misleads by half a point | `docs/adr/0020-ray-traced-probe-gi-and-hard-ray-traced-shadows.md:3` | block below | "up to 16% darker" | `confirmed`: From the pull request of `e81e6ac2`, region 960,400: 0.7919 × 1.0113 / 0.9484 = 0.8444, 15.6% darker. The other four, by the same arithmetic, are darker by less. It is derived from the table's three ratios, each to four digits, so its rounding cannot reach 15.0; I found no direct reading of 15%. Expected: "up to 16% darker". Load-bearing after: no. | fix, in #1443 |
| L7-H01 | ADR 0020 says each of the four world-space hash caches read holds radiance at ray hits and none shades a pixel from its own cell, but Spartan's is filled at screen probes on visible surfaces and is read at the pixel's own position. | drift; load-bearing, as it is the reason the option is not taken. It misleads a reader who weighs a cache read per pixel: a shipped form exists, as a fallback. | `docs/adr/0020-ray-traced-probe-gi-and-hard-ray-traced-shadows.md:11` | See below | Except Spartan's from both halves: it is fed by screen probes and reflection bounces, and a pixel its screen probes do not cover reads its own cell, under a temporal filter. Or say three of the four. | `confirmed`: At `af61c84`, `rt_gi_probe_filter.hlsl` L388 writes a cell at a screen probe's own place (`radiance_cache_update_bounced(probe.position, ...)`), on a visible surface and not at a ray's hit. `rt_gi_integrate.hlsl` L231-L236 reads the cache at the pixel's `pos` where the screen probes' confidence is under 1, and blends it in where no near probe serves. `reflections_apply.hlsl` L415 reads it at the pixel for rough reflections with ray-traced GI off. The line the ADR cites says "fed by filtered screen probes and reflection bounces". The pixel's read is a fallback, so the ADR's choice does not fall with it. Expected: "three of the four hold radiance at ray hits for other rays to read, and none of them shades a pixel from its own cell; Spartan's is also fed by its screen probes, and lights a pixel directly only where those do not reach". Load-bearing after: yes. | fix, in #1443 |
| L7-H02 | ADR 0020 rejects surfels against "the rule that the GPU never builds in the order atomics land", but the rule covers the frame's draw alone, and the shadow mask pass builds two lists in that order. | drift; load-bearing, as it is the first reason given against surfels. It misleads whoever surveys them, or writes a pass with an append list. | `docs/adr/0020-ray-traced-probe-gi-and-hard-ray-traced-shadows.md:11` | See below | State the rule as it stands (the frame's draw is built in slot order), and say why a surfel order set by atomics would matter as a draw's does, or drop the reason. | `narrowed`: What stands: no such general rule exists. `CLAUDE.md:300` covers "the frame's draw", ADR 0019:3 appends the compacted index buffer "in slot order", and `shadow_mask.wgsl:417` and `:593` build two lists in the order atomics land, each entry naming its pixel. What falls: that the reason may be void. The rule's ground is that captures would differ run to run, and it carries over by analogy: GIBS takes a surfel's ID from a stack by an atomic decrement (PDF p. 27), so which surfel gets which ID can change between runs. No source or measurement says how far that reaches the image, so it is an inference. Expected: "spawns its surfels by atomics, so which surfel takes which ID can change run to run, as the order of a draw built by atomics would (`CLAUDE.md`), and captures could differ". The other three reasons are untouched. Load-bearing after: yes. | fix, in #1443 |
| L7-H03 | ADR 0020 says the index Arena holds each traced Mesh's Primitive table "since 2026-12-10", but the commit that added it is of 2026-12-11. | drift; not load-bearing. It misleads a reader who dates a behaviour by the ADR. | `docs/adr/0020-ray-traced-probe-gi-and-hard-ray-traced-shadows.md:21` | See below | "since 2026-12-11" | `confirmed`: `git log -S'fn primitive_table' -- src` gives one commit, `60e7a920`, 2026-12-11 09:48:34 +0100. Expected: "since 2026-12-11". Load-bearing after: no. | fix, in #1443 |
| L7-H04 | The light-list note says the `probes` Budget holds 110,095,912 bytes "since M6's exit", but it has held 146,796,072 since 2026-12-09 and 201,384,552 since 2026-12-12. | drift; low, as the grid's share only falls. It misleads a reader who takes the Budget from the note. | `docs/research/light-lists-for-ray-hits.md:8` | See below | Date it ("2.1% of the 110,095,912 bytes it held at M6's exit"), or give today's 1.2% of 201,384,552. | `confirmed`: `bench/budgets.json:18` reads 201,384,552. The 110,095,912 held from `04d56666` (2026-12-07) to `89d95f66` (2026-12-09), so "holds since M6's exit" was true for two days. 2,359,296 bytes are 2.1% of the old figure and 1.2% of today's. No ADR clause repeats the share. Load-bearing after: no. | fix, in #1443 |
| L7-H05 | The lookup note says the relocation optimizer "reads each ray's own distance", but the shader clamps the farthest front face's distance at 2 spacings and breaks the ties by direction. | drift; load-bearing as a statement of what Praxis does. It misleads whoever changes the optimizer or the clamp. | `docs/research/probe-lookup-and-leaks.md:65` | See below | The farthest front face is read within the moments' 2 spacings, a miss at that limit, and of the faces tied there the one least toward the closest is taken, as `docs/audit/deviations.md:33` says. | `confirmed`: `probe_schedule.wgsl:115-127` reads the farthest front face through `min(signed_distance, PROBE_DEPTH_LIMIT_SPACINGS)`, a miss at that limit, and breaks ties by direction; the closest front and back faces are read at each ray's own distance (`:104-112`). So "reads each ray's own distance, as the 2-spacing clamp [...] ties every far hit" is wrong for the one face the clamp matters to. Sentence and code both came in `4644fc9e`. Expected: "The optimizer reads the closest faces at each ray's own distance, and the farthest front face within the moments' 2 spacings, a miss counting as one at that limit; of faces tied there it takes the one least toward the closest". Load-bearing after: yes. | fix, in #1443 |
| L7-H06 | The lookup note's P2 row says relocation was built on 2026-12-12, but it merged on 2026-12-13. | drift; not load-bearing. As L7-H03. | `docs/research/probe-lookup-and-leaks.md:34` | See below | "built it (2026-12-13)" | `confirmed`: `git log -S'fn relocated_offset' -- src` gives one commit, `4644fc9e`, 2026-12-13 10:42:30 +0100. `docs/research/probe-lookup-and-leaks.md:34` says "built it (2026-12-12)". Load-bearing after: no. | fix, in #1443 |
| L7-H07 | The lookup note's P2 paragraph says relocation was built on 2026-12-12, but it merged on 2026-12-13. | drift; not load-bearing. As L7-H03. | `docs/research/probe-lookup-and-leaks.md:65` | As L7-H06 | "built it (2026-12-13)" | `confirmed`: As L7-H06, at `:65`. Load-bearing after: no. | fix, in #1443 |
| L7-H08 | The GI note says the static TLAS leaves out Instances small for their distance "since 2026-12-12", but that merged on 2026-12-13. | drift; not load-bearing. As L7-H03. | `docs/research/global-illumination-and-lighting.md:190` | See below | "since 2026-12-13" | `confirmed`: `caab8d7d`, "Leave small far static Instances out of the static TLAS", is of 2026-12-13 15:32:31 +0100. `docs/research/global-illumination-and-lighting.md:190` says "since 2026-12-12". Load-bearing after: no. | fix, in #1443 |
| L7-K01 | ADR 0028 dates the aerial perspective volume and the lit pass's haze to 2026-12-11, and the commit that added them is of 2026-12-12. | drift; load-bearing (the ADR's status line); misleads whoever looks for the change by date | `docs/adr/0028-the-sky-is-one-atmospheres-tables-rebuilt-each-frame.md:3` | "since 2026-12-11 the sky pass builds the aerial perspective volume"; `6c881ce8` is dated 2026-12-12T12:26:53+01:00 | "since 2026-12-12" | `confirmed`: ADR 0028:3 says "since 2026-12-11 the sky pass builds the aerial perspective volume". `git log -S'aerial_perspective' -- src/render/shaders/main.wgsl` gives one commit, `6c881ce8`, 2026-12-12 12:26:53 +0100. 2026-12-11 is the day its pull request opened and its cost was accepted. Moved because the clause says rightly what the pass does; only the date is wrong. Expected: "since 2026-12-12". Load-bearing after: no (moved from yes). | fix, in #1443 |
| L7-K02 | ADR 0028 dates the aerosols' optical depth of 0.1 to 2026-12-13, and the commit that changed the code is of 2026-12-14. | drift; load-bearing (which air a figure or image was taken under); misleads whoever dates a Golden or a Cycles render | `docs/adr/0028-the-sky-is-one-atmospheres-tables-rebuilt-each-frame.md:58` | "Since 2026-12-13 [...] the aerosols have an optical depth of 0.1"; `e07bd154` is dated 2026-12-14T09:21:48+01:00; 2026-12-13 is the owner's decision | "Since 2026-12-14", the decision's date kept beside the decision | `confirmed`: ADR 0028:58 says "Since 2026-12-13 [...] the aerosols have an optical depth of 0.1". `git log -S'MIE_OPTICAL_DEPTH' -- src/render/sky_pass.rs` gives one commit, `e07bd154`, 2026-12-14 09:21:48 +0100. 2026-12-13 is the owner's decision (09:40Z) and the timing's day. Moved as L7-K01. Expected: "Since 2026-12-14". Load-bearing after: no (moved from yes). | fix, in #1443 |
| L7-K03 | ADR 0023 gives `house`'s sun at the ground as about 107,400 lx, and since the aerosols changed it is about 91,700 lx. | drift; load-bearing (the headroom of the Probes' fp16 store is argued from it); the headroom only grows, so it misleads on the figure and not on the choice | `docs/adr/0023-lights-are-photometric-as-gltf-defines-them.md:13` | "since 2026-12-11 the sunny-day scenes' sun reaches the ground at up to [...] about 107,400 lx"; `tests/house.rs:208` pins 103,159 / 90,224 / 72,649 lx | about 91,700 lx since 2026-12-14, or the old figure closed with an end date; "up to" belongs to `world`, whose sun stands higher | `narrowed`: The figure stands as stale. `tests/house.rs:208` pins 103,159 / 90,224 / 72,649 lx, read from the sky pass, which is 91,705 lx of luminance; `e07bd154` changed that line from 120,799 / 105,642 / 85,128, which is 107,383 lx, and left ADR 0023 alone. The half about "up to" falls: in ADR 0023:13 "up to" governs "the luminous solar constant times the atmosphere's transmittance", and the 107,400 lx is given as `house`'s own value at 36.7°. Expected: "about 91,700 lx of luminance at `house`'s 36.7° since 2026-12-14, about 107,400 lx before". Load-bearing after: yes. | fix, in #1443 |
| L7-K04 | ADR 0028 says the sky's cost is not yet accepted, and the owner accepted it part by part between 2026-12-09 and 2026-12-11. | drift; load-bearing (it leaves the decision's cost open); misleads a reader deciding whether the sky's cost is settled | `docs/adr/0028-the-sky-is-one-atmospheres-tables-rebuilt-each-frame.md:52` | "**The cost is not yet accepted.**"; three recorded acceptances, in the block below | the acceptances with their dates and the figures accepted | `confirmed`: ADR 0028:52 says "**The cost is not yet accepted.**" The owner's acceptances are on the pull requests of `541fbbdf` ("I accept", town +45 µs, world within noise, +305,232 bytes), `fec05de9` (2026-12-10T10:28Z, the stage's +19 and +25 µs) and `6c881ce8` (2026-12-11T22:10Z, town's GPU frame +330 µs, merged at +293). The pull request of `e07bd154` puts no cost to the owner ("Decide: None"), and `f7648de4`'s asks for a look at images only, so the acceptances cover the tables, the light at the ground and the haze. Load-bearing after: yes. | fix, in #1443 |
| L7-K05 | ADR 0028 gives the first merged sky pass 197 µs on `town` and 185 µs on `world`, which were read with the pass at the frame's start, a placement replaced before the merge. | drift; not load-bearing (the skip is judged on later rounds); misleads whoever compares the sky pass over time | `docs/adr/0028-the-sky-is-one-atmospheres-tables-rebuilt-each-frame.md:53` | "which reads 197 µs on `town` and 185 µs on `world`"; the PR's table gives the merged form 209–211 and 190–193 | the merged form's figures, 209–211 µs and 190–193 µs, or the words "at the frame's start" | `narrowed`: The provenance stands: the sentence was written in `19e15fe4`, before `7d43b17f` moved the pass from the frame's start, where the pull request's table reads 197 to 200 and 184 to 192 µs. The figures are not wrong for the merged form. It reads 190.3, 197 to 198 and 209 to 211 µs on `town`, and 185.7, 190 to 193 and 191 to 193 µs on `world`: the Baselines at `541fbbdf`, `main`'s three runs on `fec05de9`'s pull request, and the two runs of the merged form. So 197 lies inside `town`'s spread and 185 is within 1 µs of `world`'s Baseline. Expected: "which reads 190 to 211 µs on `town` and 186 to 193 µs on `world`", or "at the frame's start" beside the two figures. Load-bearing after: no. | fix, in #1443 |
| L7-K06 | ADR 0028 concludes that skipping two tables saves at most 38 µs of sky pass on the RTX 2070 SUPER, and one of the two has marched four times the steps since 2026-12-14. | drift; load-bearing (it is the ground for rebuilding all the tables each frame, against a 50 µs rule); misleads whoever reopens the skip | `docs/adr/0028-the-sky-is-one-atmospheres-tables-rebuilt-each-frame.md:53` | "at most its 38 µs of sky pass on the RTX 2070 SUPER"; `TRANSMITTANCE_SAMPLES` is 64 at `fec05de9` and 256 at `src/render/sky_pass.rs:66` | the conclusion dated to the 64-step table, with the 256-step figure said to be owed on both adapters | `narrowed`: What stands: the skip was timed with a 64-step transmittance stage (`TRANSMITTANCE_SAMPLES` is 64 at `fec05de9`), `e07bd154` made it 256 (`src/render/sky_pass.rs:66`), and that stage is one of the two the skip leaves out, so "at most its 38 µs of sky pass on the RTX 2070 SUPER" is no bound on today's pass. What falls: any figure for today. 38 + 3 × 10.2 = 68.6 µs is arithmetic from the prototype's stage time, no run read it, and the owner's rule is 50 µs of GPU frame, not of pass. The M4 Pro half is not contradicted: its frame moved within noise when the steps were added. Expected: date the conclusion ("timed 2026-12-11 with the 64-step table") and say that the 256-step table's skip has been timed on neither adapter. Load-bearing after: yes. | fix, in #1443 |

### L7-B01

- `src/streaming/io.rs:797` reads `const LOADS_PER_FRAME: usize = 2;`. `git log -S` finds that line first in `a1a04559`, "Spread world's Chunk streaming over frames to stop its hitches", committed 2026-12-04 15:18 +0100.
- The PR opened on 2026-12-03 and merged on 2026-12-04, so the ADR carries the opening date.
- `CLAUDE.md`, Review checklist: a "since" or "until" on behaviour "is dated by the commit that changed the code (`git log -S`), not by the decision or the PR's opening".
- `docs/performance.md:31` and `:33` date the same measurements 2026-12-04.
- The "amended 2026-12-03" stamps on the same line date the text, so I do not count them.

### L7-B02

- `60e7a920`, "Read a Probe ray hit's Bounce colour from its Primitive", committed 2026-12-11 09:48 +0100, removed the per-Instance buffer (`git log -S'bounce_colours' -- src/render`) and added the Primitive table (`src/assets/pools.rs:1407-1425`).
- Its PR opened on 2026-12-10 and merged on 2026-12-11.
- The same commit moved `town`'s M4 Pro `probes` figure from 146,796,072 to 142,888,488 bytes, so a record from 2026-12-10 still holds the buffer.

### L7-B03

The evidence is L7-B02's; the clause is ADR 0013's own.

### L7-B04

The evidence is L7-B01's; the sentence is the note's own.

### L7-B05

- `src/state.rs:79-91`: "A dev launch cooks each Asset it loads that is missing or stale, as it loads it", through a `CookingLoader` that `Simulation::spawned` then loads with on the calling thread.
- `src/capture/mod.rs:543` calls `cook_ahead`, which `src/streaming/io.rs:861-864` describes as running "the dev launch's cook [...] on each Chunk within the hold radius [...] and on each Far proxy within its own, now rather than on the IO pool as each is read".
- `cook_each_chunk`'s doc comment, `src/streaming/io.rs:847-849`, limits the same statement to "each Chunk and Far proxy the IO pool reads".

### L7-B06

- `src/frame_monitor/dump.rs:14-15`: `DUMP_GAP` is 10 seconds and `MAX_DUMPS` is 20.
- `FrameDumps::fill` in the same file returns false when `self.made == MAX_DUMPS || is_early`, before it tries the mutex.
- The clause names one case with no dump, a held mutex, so it reads as the only one.
- `CLAUDE.md`, Review checklist: a clause that restates what a function does "keeps each qualifier its doc comment states [...] or says it leaves it out". Here the qualifiers are constants and a branch, not a doc comment.

### L7-B07

- `docs/performance.md:33`: "With the Instance cap at 32,768, `world`'s Far field fills in 222 frames at 1 load a frame and 121 at 2, where `main`, at 3, fills in 102".
- The table under "`world`'s slowest CPU frames: Chunk streaming piled into one frame" in the same file gives 102 only on `main`'s rows, whose cap was 131,072 and did not count Chunks starting or stopping drawing.
- I found no run at 3 loads with the new cap in that file, the ticket or the PR.

### L7-G01

- `docs/adr/0020-[...].md:3`: "the gradient takes the `probes` kind, and its Budget, from 146,796,072 to 201,384,552 bytes".
- `bench/baselines/apple-m4-pro/house.json`, `gpu_memory_bytes_by_kind`'s `probes`, by commit: 146,796,072 at the parent of `60e7a920`; 142,888,488 at `60e7a920`, which took the per-Instance Bounce colour store out of the kind (3,907,584 bytes, its body says); 142,888,488 at the parent of `36b72679`, the gradient's commit; 197,476,968 at `36b72679`; 197,476,972 at the frozen commit.
- `bench/budgets.json`'s `probes`: 146,796,072 at the parent of `36b72679`, 201,384,552 from it on (`:18`).
- The growth, 54,588,480 bytes, is the same for both, so only the kind's two ends are wrong. The body of `36b72679` makes the same slip.

### L7-G02

- `docs/adr/0020-[...].md:3`: "not from a lagging centre, so what a Probe holds does not depend on the path the camera took".
- `src/capture/mod.rs:229-231`, the doc of `golden_captures`: "since the Chunks a frame requests, and where its moved Probes rest, depend on the route to it".
- The body of `49c6345b`: "Since Probe relocation ([...], 4644fc9e), where a moved Probe rests depends on the frames drawn and held before it. A Probe moved at frame 300 keeps its place at 599 inside the coarsest Cascade". CI's Goldens of `world` failed for it.
- `src/render/shaders/probe_schedule.wgsl:129-137`: the offset is fixed by a Probe's first 5 updates since it entered, and the rays leave from it after (`probe_trace.wgsl:149-158`), so its light is that place's.

### L7-G03

- `docs/adr/0020-[...].md:3`: "(amended 2026-12-10, [...]: until then the Instance's, in a store of 8 bytes an Instance slot, written with the slot)" and "(until 2026-12-10, [...], a hit read a Mesh's, the mean of its Primitives' Materials'".
- `git log` on `src/render/shaders/probe_trace.wgsl`: the change is `60e7a920`, 2026-12-11 09:48 +0100. On 2026-12-10 `main` took the area weighting instead, `e81e6ac2`.
- `CLAUDE.md`, Review checklist: "a "since" or "until" on behaviour, is dated by the commit that changed the code (`git log -S`), not by the decision or the PR's opening".
- ADRs 0013 and 0017 repeat the date in their own amendments, which other readers hold.

### L7-G04

- `docs/audit/deviations.md:33`: "0.3 spacings is a gate past that Probe's closest front face at 0.262 that keeps [...]'s row 585 within 3/255 on `house`".
- The body of `4644fc9e`, the commit that added the row and the gate: "[...]'s rows, reported only (585 / 570): frame 180 7.6 / 8.9, frame 300 4.4 / 3.6".
- The closing comment of the table wedge's ticket gives the same four figures, and says the owner took the 2x crop beside Cycles as its criterion on 2026-12-13.
- The row's figure is the first build's: the message of `9738d5ea`, 2026-12-11, never merged as such, reads "row 585 of frame 180 reads 2.0/255 over its line, from 11.6". That build predates the gradient, the contact term and the farthest face's 2-spacing limit.

### L7-G05

- `docs/audit/deviations.md:33`: "with 1.01 it holds within the 200 lx M6 allows".
- `src/render/probe_update_pass.rs:1129` and `:1135`: `assert!(largest <= 550.0, [...])`, and its doc at `:1106`, "within 550 lx".
- `36b72679`, 2026-12-12, moved both asserts from `200.0` to `550.0`, with the owner's sign-off on its ticket. The row landed the day after, in `4644fc9e`, so the bound was already 550 lx.

### L7-G06

- `docs/audit/deviations.md:33`: "A Moving Instance's hit moves no Probe, as the paper's optimizer considers static geometry only, so it counts toward neither side of the share", and earlier "the code counts static back faces over the rays that gave a sample, as `probe_state_after` does".
- `src/render/shaders/probe_schedule.wgsl:95-110`: `sampled += u32(signed_distance != NO_SAMPLE);` runs for every ray, before `if !hit || (bitcast<u32>(signed_distance) & 1u) != 0u { continue; }` drops a Moving Instance's hit. `static_back_faces` counts after it, `sampled` and `back_faces` before.
- `:134` passes `sampled` and `static_back_faces` to `relocated_offset`, whose test is `4u * back_faces > sampled` (`probes.wgsl:145`). So a Moving Instance's hit is in the denominator.
- `:136` passes `back_faces`, of both kinds, to `probe_state_after`, so that share is not the optimizer's.
- ADR 0020:3 states the share right: "static back faces on over a quarter of those that gave a sample".

### L7-G07

- `docs/audit/deviations.md:20-45` is the table; `:47-55` is the list that defines its columns; `:56` is the row `src/render/probe_update_pass.rs:probe_edge_weight` [...], straight after "dependency version, a measurement crossing a number."
- With no header row above it, Markdown takes the line as the last list item's text, pipes included.
- It has stood there since `36b72679`, which added it.

### L7-G08

- `docs/adr/0020-[...].md:3`: "its shaded facades on `town` 59 read up to 15% darker than when each window was an Instance of its own".
- The body of `e81e6ac2` gives, for the region at 960,400, its base over Cycles 0.7919, the branch over Cycles 0.9484 and the branch over the engine before the windows joined the Mesh 1.0113. The base over that engine is 0.7919 × 1.0113 / 0.9484 = 0.8444, 15.6% darker.
- The other four regions, by the same arithmetic, read 0.8764, 0.8512, 0.9744 and 0.9918. This is derived from the table's ratios, not a reading of its own.

### L7-H01

- The ADR, Considered options, `0020:11`: "each of the four read, [...] and Spartan's [ref:spartan-engine-af61c84-radiance-cache], holds radiance at ray hits for other rays to read, and none shades a pixel from its own cell".
- The source it cites, `docs/rendering.md` L116 at `af61c84`: "a distance-cascaded spatial hash grid fed by filtered screen probes and reflection bounces for infinite multi-bounce diffuse GI and smooth tangent-plane-filtered rough reflections". It does not say that the cache is at ray hits alone, nor that no pixel reads its cell.
- `data/shaders/rt_gi_probe_filter.hlsl` L388 at the same commit writes a cell at the screen probe's own place: `radiance_cache_update_bounced(probe.position, probe.normal, ...)`, so that "all visible 0.25m floor/wall/ceiling cells converge".
- `data/shaders/rt_gi_integrate.hlsl` L231-L236, the pass that writes each pixel's irradiance: where the screen probes' `confidence` is under 1, `radiance_cache_lookup_filtered(pos, sample_n, ...)`, with `pos` the pixel's position.
- `data/shaders/reflections_apply.hlsl` L415: with the ray-traced GI off, a rough pixel's reflection is `radiance_cache_lookup_bounced_smooth(position, normal, ...)`, at the pixel.
- Ray hits read and write it too (`rt_gi_probe_trace.hlsl` L77, L128), so the ADR is half right. `docs/audit/strategy/2026-12.md:207` and `:215` say that the review opened Spartan's documentation only.

### L7-H02

- The ADR, `0020:11`: "spawns its surfels by atomics, [...] against the rule that the GPU never builds in the order atomics land".
- The rule, `CLAUDE.md:300`: "The GPU builds the frame's draw in slot order within each culling phase, never in the order atomics land: on the M4 Pro, which triangles precede others in a draw changes implicit derivatives, so captures would differ run to run". ADR 0019:3 and ADR 0027:10 say the same of the compacted index buffer. No ADR states it for anything but a draw.
- `src/render/shaders/shadow_mask.wgsl:417-418`: `let entry = atomicAdd(&second_surfaces.count, 1u); second_surfaces.entries[entry] = ...`. `:593-594` does the same for `shadow_edges`. Both lists are in the order atomics land, and each entry names its pixel, so the image does not depend on the order.
- `docs/audit/strategy/2026-12.md:95` (S7-09) words the rule as the ADR does, and is where the wording comes from.

### L7-H03

- The ADR, Consequences, `0020:21`: "and after them each traced Mesh's Primitive table, where a hit finds its Primitive's Material (since 2026-12-10, [...])".
- `git log -S'fn primitive_table' -- src` gives one commit, `60e7a920`, 2026-12-11 09:48 +0100, merged 2026-12-11T08:48Z: 2026-12-11 in UTC and in the owner's zone.
- `CLAUDE.md`, Review checklist: a "since" "is dated by the commit that changed the code (`git log -S`), not by the decision or the PR's opening". The tag "(amended 2026-12-10, [...])" earlier in the same clause dates the amendment, and is not a defect.

### L7-H04

- The note, `:8`: "1.8% of the `probes` Budget as it then stood (2.1% of the 110,095,912 bytes it holds since M6's exit)".
- `bench/budgets.json:18`: `"probes": 201384552`. Its history: 110,095,912 from `04d56666` (2026-12-07), 146,796,072 from `89d95f66` (2026-12-09), 201,384,552 from `36b72679` (2026-12-12). `0020:3` gives the last two steps.
- 65,536 cells of 36 bytes are 2,359,296 bytes, 1.2% of today's Budget.

### L7-H05

- The note, P2, `:65`: "The optimizer reads each ray's own distance, as the 2-spacing clamp the moments take ties every far hit."
- `src/render/shaders/probe_schedule.wgsl:115-127`: "A miss, and a front face past PROBE_DEPTH_LIMIT_SPACINGS, lie at that limit, so geometry streamed in farther off moves no Probe; of the faces as far, the farthest is the one that faces the closest least", then `min(signed_distance, PROBE_DEPTH_LIMIT_SPACINGS)`. `probes.wgsl:78-80` sets the limit at 2.0, "the farthest a face its optimizer reads lies".
- `docs/audit/deviations.md:33`: "It reads the farthest front face within the moments' 2 spacings, a miss counting as a face at that limit, and of faces at the limit takes the one least toward the closest".
- The note's sentence and the clamp both came in `4644fc9e`: the sentence describes the ticket's plan, which the code did not keep. The rays' results do hold unclamped distances; the closest faces are read from those.

### L7-H06

- The note, `:34`: "[...] built it (2026-12-12) for a Probe crowded under a table"; `:65` (L7-H07): "[...] built it (2026-12-12) for a new reason".
- `git log -S'fn relocated_offset' -- src` gives one commit, `4644fc9e`, 2026-12-13 10:42 +0100, merged 2026-12-13T09:42Z. The rule is L7-H03's.

### L7-H07

As L7-H06, at `:65`.

### L7-H08

- The note, `:190`: "since 2026-12-12, all but those small for their distance from the camera, ADR 0020".
- The code landed in `caab8d7d`, 2026-12-13 15:32 +0100, merged 2026-12-13T14:32Z. The rule is L7-H03's.

### L7-K01

- `git log -S'aerial_perspective' -- src/render/shaders/main.wgsl` gives one commit, `6c881ce8`, "Haze each surface by the air between it and the camera", authored and committed 2026-12-12T12:26:53+01:00. Its PR merged at 2026-12-12T11:26:53Z.
- 2026-12-11 is when the PR was opened and its cost accepted. `CLAUDE.md`'s review checklist dates a "since" on behaviour "by the commit that changed the code (`git log -S`), not by the decision or the PR's opening".

### L7-K02

- `e07bd154`, "Give the atmosphere's aerosols a clear day's optical depth", replaced `MIE_EXTINCTION_PER_KM: f32 = 4.44e-3` by `MIE_OPTICAL_DEPTH / MIE_SCALE_HEIGHT_KM` and is dated 2026-12-14T09:21:48+01:00.
- The decision comment the clause links is of 2026-12-13T09:40:57Z. The same clause's "(2026-12-13)" beside the 34 to 55 µs is the measurement's date and holds.

### L7-K03

- `tests/house.rs:208`, `sun_lux = [103_159.0, 90_224.0, 72_649.0]`: 0.2126 × 103,159 + 0.7152 × 90,224 + 0.0722 × 72,649 = 91,705 lx.
- My f64 march of the atmosphere at 36.7° gives 107,326 lx with Hillaire's aerosols and 91,619 lx with an optical depth of 0.1.
- `e07bd154` changed `docs/adr/0028` and no line of `docs/adr/0023`. The clause's "since 2026-12-11" is open-ended, so it reads as today's figure.
- `world` is a sunny-day scene too (`src/scenes/mod.rs:618`), its sun at 59.76°: the same march gives 114,749 lx under the old air and 102,849 lx now, both over `house`'s. The clause gives `house`'s figure right after "at up to".

### L7-K04

- 2026-12-09T17:08Z, on the PR of `541fbbdf`: "Owner, in session: 'I accept' — the sky's look and the cost (town +45 µs, world within noise on the M4 Pro; +305,232 bytes of GPU memory)".
- 2026-12-10T10:28Z, on the PR of `fec05de9`: "**The stage's cost** (about +19 µs of `sky_pass` on `town`, +25 µs on `world`, M4 Pro [...]): accepted."
- 2026-12-11T22:10Z, on the PR of `6c881ce8`: "accept town's GPU frame +330 µs (+53 µs sky_pass) [...] All accepted as recommended." It merged at +293 µs.
- The clause goes on: "The PRs that build the sky put its cost on `town` and `world` to the owner". They have, and the Baselines are re-recorded. The Probe miss (`f7648de4`) and the 256 steps (`e07bd154`) list no cost to accept.

### L7-K05

The metrics table of `541fbbdf`'s PR, M4 Pro, `sky_pass` on `town` / `world`:

| Variant | `sky_pass` |
|---|---:|
| Sky pass at the frame's start, 4 runs | 197–200 / 184–192 |
| Sky pass before the lit pass (this PR), 2 runs | 209–211 / 190–193 |

- The sentence with 197 and 185 is already in the branch's commit `19e15fe4`; the next commit, `7d43b17f`, "Record the sky pass just before the lit pass", moved the pass and left the sentence.
- `fec05de9`'s PR timed the merged form again over three runs: 197–198 on `town`, 191–193 on `world`. That fits the 197 and not the 185.
- The merged Baselines (`bench/baselines/apple-m4-pro/` at `541fbbdf`) read 190.3 and 185.7, one run each. Each figure therefore has a reading of the merged form near it, but no table or record I found gives the pair for that form.

### L7-K06

- The skip was timed on 2026-12-11 between `ef94873f` and a probe off it, when the transmittance stage marched 64 steps: `pub const TRANSMITTANCE_SAMPLES: u32 = 64;` at `fec05de9`. `e07bd154` made it 256.
- The transmittance stage is one of the two the skip leaves out. On the M4 Pro the change added 34 to 55 µs to the sky pass (the ADR's own :58), all of it in a stage the skip would save.
- On the RTX 2070 SUPER the prototype read that stage at 10.2 µs for 64 steps. Four times the steps would add about 31 µs and put the skip near 69 µs, over the owner's 50 µs rule for a follow-up. This is arithmetic, not a measurement: the ADR says at :58 that "the RTX 2070 SUPER's figure was not taken".
- The rule is set on the GPU frame, not the pass, and on the M4 Pro the frame moved within its noise, so the choice may well stand. What is stale is the stated bound.
- The figures inside the clause carry their date, 2026-12-11. The conclusion, "the skip saves", does not.

## Registry spot checks

The verifier reopened every tenth of the 51 entries from the first, in the
order the readers' tables list them, each from its url.

| key | reader | verdict | what you opened |
|---|---|---|---|
| `bevy-0.20.1-atmosphere-environment-light` (1st) | K | confirmed | `probe.rs` raw at `a0577b5`: every fragment is verbatim in L296-L327. `mod.rs` L190-L196 runs `atmosphere_environment` in the `Core3d` schedule, so each frame. ADR 0028:47, "as a 128×128 cube map", holds. |
| `hillaire-2020-space-view-ray-march` (11th) | K | confirmed | The PDF from its url. The quote and the cost are verbatim on p. 8. ADR 0028:57, "loses accuracy seen from space", holds. |
| `majercik-2021-ddgi-probe-relocation-listing` (21st) | G | confirmed | The JCGT PDF from its url, p. 15, Listing 4. Every fragment is there; the two parameter lines join a declaration to its comment, which the page sets in two columns. `src/render/shaders/probes.wgsl:95` holds: the listing's `> 0.5` is a cosine of 60°. |
| `halen-hayward-2021-gibs-spawn-and-limits` (31st) | H | confirmed | The PDF from its url. The fragments are verbatim on pp. 27, 42 and 77, the second on p. 41 too. ADR 0020:11 quotes all three right; the rule it sets the first against is L7-H02. |
| `apple-hang-backtrace-at-one-second` (41st) | B | confirmed | The page's published JSON. The sentence is verbatim under "Analyze hang reports to determine a course of action". `src/frame_monitor.rs:61` holds, and `STALL` is one second. |
| `wgpu-hal-31-vulkan-downlevel-flags` (51st) | B | confirmed | `vulkan/adapter.rs` raw at `v31.0.1`, L804-L837: every segment is verbatim, and compute, indirect execution and vertex storage are in the unconditional set. ADR 0021:14 holds. |

None of the six failed.

## Rule candidates

Each candidate is a slip seen by a reader, with the ids of the Findings of
its kind; the verifier marked each `stands` (two or more surviving Findings
of its kind) or `falls`. The milestone's rules ticket decides.

| rule | finding ids | status |
|---|---|---|
| A "since", "until" or "built" on behaviour carries the day of the decision or of the pull request's opening, not of the commit that changed the code. `CLAUDE.md`'s Review checklist has held this rule since the last source check, and eleven more came in after, so more prose will not help: the candidate is a check at the merge that lists each such date the diff adds that is not the merge's own day | L7-K01, L7-K02, L7-G03, L7-H03, L7-H06, L7-H07, L7-H08, L7-B01, L7-B02, L7-B03, L7-B04 | stands, as a check; fix, in #1443 |
| A change to a constant, a default or a Budget leaves standing a figure that was measured or worked out under the old value. The checklist's clause on names a change touches does not name figures | L7-K03, L7-K06, L7-H04 (L7-G05 in part) | stands; fix, in #1443 |
| A figure, or a statement of what the code does, from a branch's earlier build is merged after the build changed: before the merge, each one in the diff's prose is read again on the final tree | L7-G04, L7-G05, L7-H05, L7-K05 | stands; fix, in #1443 |
| A sentence about another engine's code rests on its documentation alone and does not say so | L7-H01 | falls: one Finding |

## Left for a full lane 7

Defects the readers saw outside this audit's scope, in lines it did not
change or in records it does not hold, and one source that has been
published since. None is a Finding. The verifier checked each, so a fix
ticket can take them as they stand.

- `docs/audit/deviations.md:31`: confirmed, stale. Since `25d6e890` the lit pass's box lags for every Cascade but the last along X and Z (`src/render/probes.rs:37-46`), so "whose box moves with the camera" is false of it, though true of a ray's hit. The conclusion holds: along X and Z no box reads farther than 14 spacings from the camera, and the outermost Probes stand at least 15 from it.
- `docs/audit/deviations.md:40`: confirmed, stale. "moving Probes is ruled out while disabling them passes its tests" is false since `4644fc9e`, 2026-12-13, which moves them; `:33` describes the move.
- `docs/audit/strategy/2026-12.md:95`: confirmed. It words the rule as widely as ADR 0020:11 does, and is where that wording comes from. It is a dated review's record, so the fix belongs in the ADR, with L7-H02.
- `docs/research/global-illumination-and-lighting.md:176`: confirmed, stale. ":22 leaves a contact term" was right when `3c7b5e98` wrote it on 2026-11-14; the contact clause is at ADR 0020:23 now, and `:22` is specular's.
- `docs/adr/0023-lights-are-photometric-as-gltf-defines-them.md:3`: confirmed, stale in part. "every Reference scene's lights [...] under a sun of 100,000 lx" is false of `town`, `world` and `house`, whose sun is 133,800 lx above the atmosphere (`src/scenes/mod.rs:780-784`); the same paragraph's amendment says that the sky gives theirs, without the figure. The other scenes still have 100,000 lx.
- `scripts/cycles-reference/DIFFERENCES.md:167-168`: confirmed, stale. The tag still has the Probes' misses as ticketed; `f7648de4` closed that ticket on 2026-12-13.
- `scripts/cycles-reference/DIFFERENCES.md:183-184`: confirmed, stale. A miss reads the sky-view table in its direction since `f7648de4` (`src/render/shaders/probe_trace.wgsl:164`), so "the same from every direction, wherever a Probe's ray misses" is false; "past the last Cascade" still holds. The comparison at `:186-188` needs the same limit.
- `scripts/cycles-reference/DIFFERENCES.md:195`: refuted, no defect. The line says the haze adds one 8-bit step. The two steps the pull request of `e07bd154` gives are the room's whole reading, "the dither's one and the haze" (`tests/house.rs:121-125`).
- `src/environment/mod.rs:5-6`: confirmed, stale. "A Probe's ray that hits nothing takes it as the sky's light" is true only with no sky; with `sky` on, the miss reads the sky-view table (`probe_trace.wgsl:164`), and the comment's sentence on `sky` does not say so.
- `docs/adr/0021-capability-floor.md:14`: no defect. "the M4 Pro reports neither on wgpu 30.0.1" carries its version and was true at it. wgpu-hal 31.0.1 sets the two features on the same conditions (`metal/adapter.rs` L804-L818 and L1413-L1422), so the sentence can move to 31.0.1 when the clause is next edited, once the adapter is read again.
- `docs/adr/0020-ray-traced-probe-gi-and-hard-ray-traced-shadows.md:11`, "a fifth, known by a talk's abstract only": stale now, and not a Finding, as the clause carries its date, 2026-12-12, and tells what had been read. The deck is public (`sources/nielsen-2026-gpc-deck`, 101 PDF pages, the server's file dated 2026-11-30), so it could have been read then. It bears the abstract out: this cache lights pixels directly, with no gather ray at the pixel. Its cells ("patches") are keyed by position and normal, with a few rays from each patch a frame (PDF pp. 23, 77). It does not read the pixel's own cell alone: "letting each pixel search for nearby patches stochastically [...] at quarter resolution" (p. 80), then an À-trous filter at quarter resolution (p. 81), a geometry-aware upsample to full resolution (p. 82), and "At the very last moment, we apply the per-pixel shading normal to evaluate the Spherical Harmonics" (p. 83). Every temporal filter it names is in patch space (pp. 78, 79, 90); the screen-space passes it lists are spatial. It costs 1.034 ms on an RTX 3080 Ti at 2560×1440 (p. 95). Its stated limits are a noise and lag trade-off, patches inside geometry and leaks across planes (p. 91), near the Probes' own. Its patches are allocated by an atomic increment too (p. 32), which bears on L7-H02. Expected: "a fifth, Unity's Surface Cache GI, does light pixels from its cells, from nearby ones searched at quarter resolution, filtered in space and evaluated with the pixel's normal last", with a registry entry for the deck. The clause's reason against the option, that none of the caches read shades a pixel, then no longer covers all five, so the option needs a reason of its own or a survey: the owner's call. Decided at the triage, 2026-12-23: the sentence is corrected, the Probes stay, and a survey is left to M8's charting.

## Killed

- **L7-G09** (`killed`): The optimizer does not read each ray's own distance for the farthest front face: it holds it at the moments' 2 spacings and breaks the ties by direction. The verifier: A duplicate of L7-H05: the same sentence of `docs/research/probe-lookup-and-leaks.md:65`, the same code and the same expected text. L7-H05 stays, as that note is reader H's module. The defect is real; this row's one addition, that the closest faces are read at each ray's own distance, is carried into L7-H05.
