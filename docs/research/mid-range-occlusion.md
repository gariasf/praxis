# Occlusion from 1 m to a few metres: state of the art

Researched 2026-12-25 for ticket #1472 (parent #1470), after M7's closing gallery read occluded places up to 3.72 EV over Cycles. It surveys how to darken indirect light where the occluder stands farther than the contact term reaches (1 m) and nearer than the Probes resolve, above ADR 0020's Probes and under ADRs 0008, 0013 and 0019. It changes no engine code and ends in options without choosing one: #1473 prices them, and the owner chooses.

**Summary.** Three options are worth a prototype: a contact term whose reach follows the Cascade that lights the pixel (A), short rays that bring back the light of what they hit and read the Probes where they hit nothing (B), and 1 m Probes farther from the camera or 0.5 m Probes near it (C). None is shown to fit the 1 ms cap yet, and no one of them answers every patch.

- **The rule to replace.** `docs/research/contact-occlusion.md` bounds the reach under the finest Probe spacing, 1 m. The two shipped games read here that trace a ray per pixel above probe Cascades bound it by the spacing of the Cascade that lights the pixel instead, at twice that spacing. `town` 59's four shaded patches are lit by the 3 m Cascade, so there the term stops 2 m short of what its own rule allows.
- **Darkening alone is wrong in a room.** Within 4 m of room B's floor stands nearly everything that lights it. A term that only multiplies takes 4.2 EV from a floor that reads 0.9 EV over. Past 1 m a term has to return the occluder's light, or stay well under the geometry's answer.
- **Rays are scarce.** 1 ms buys the M4 Pro about 0.7 million short rays on `town`, under one for each pixel the contact term computes. A ray term fits only on a coarser grid, and only through the contact term's own filter, as a second one costs the cap by itself.
- **Finer Probes answer the tree wall.** A 1 m cage there sees the sky as the wall does; the 3 m cage that lights it, and a 2 m one, see twice as much. The cost is memory, of which the Probes' Budget has 2% left, and a slower round of updates, more than GPU time.
- **Two patches are not this range's.** The street's facade is shadowed by buildings 16 to 60 m away (#1475), and most of room B's excess is not explained by what this note measures (#1462).

Sources: SIGGRAPH 2005, 2013 and 2020 (papers and a talk), the SIGGRAPH Advances courses of 2022 and 2025, GDC 2012 and 2024 with speaker notes, HPG 2012 and 2013, The Visual Computer (2012), I3D 2017, arXiv (2023, 2026), Ray Tracing Gems (2019), CRYENGINE's documentation and Quilez's articles, beside sources earlier notes had already entered in the registry. Each claim relied on is in `docs/references.toml`; every quote of an entry this note adds was matched by script against a saved copy of its source on 2026-12-25, and the cells of two cost tables (Hoang and Low, Gautron) by eye. No source's code was opened beyond the listing on Quilez's page. Figures of this repo name their adapter; those derived here are marked arithmetic.

Boundaries, ruled out by the ticket: anything that keeps screen-space history, listed under *What history would buy* and sized no further; choosing; building.

Terms: **reach**, **visibility** and **contact term** as in `docs/research/contact-occlusion.md`. **V(r)** is the share of the cosine-weighted hemisphere with no surface nearer than r metres. An **EV of darkening** from a to b metres is log2(V(b)/V(a)): what a term that only multiplies would take off if it were exact.

## What occludes each patch

Measured for this note by a CPU ray cast in Blender on the scenes exported for Cycles: 64 points a patch, 256 cosine-weighted rays a point, 60 m long, alpha-tested triangles opaque. The last three columns repeat the cast from the 8 Probes around each point, weighted as the lookup weighs them (trilinear × wrap², none for a Probe the point does not see), and give how much more sky they see than the point does. They count visibility only: no bounced light, relocation or depth moments. Two runs differ by up to 0.2 EV in those columns. Scripts and logs: `pending-artifacts/1472/` on the M4 Pro.

| Patch (#1471) | Reads, EV over Cycles | Lit by Cascade | V(1) | V(2) | V(3) | V(4) | V(8) | V(16) | V(60) | Darkening 1 → 2 / 3 / 4 m, EV | Sky its cage sees over the point's, EV | Same, 1 m cage | Same, 0.5 m cage |
|---|---:|---|---:|---:|---:|---:|---:|---:|---:|---|---:|---:|---:|
| `town` 59, wall beside the tree | +1.07 | 3 m | 0.50 | 0.40 | 0.35 | 0.33 | 0.29 | 0.25 | 0.10 | −0.32 / −0.50 / −0.60 | +1.12 | −0.06 | −0.16 |
| `town` 59, inner corner | +0.56 | 3 m | 0.99 | 0.65 | 0.59 | 0.55 | 0.45 | 0.35 | 0.20 | −0.61 / −0.75 / −0.85 | +0.08 | +0.07 | +0.01 |
| `town` 59, open wall in shade | +0.32 | 3 m | 1.00 | 0.97 | 0.84 | 0.75 | 0.59 | 0.48 | 0.21 | −0.04 / −0.24 / −0.40 | −0.20 | +0.03 | +0.03 |
| `town` 59, shaded wall, ochre | +0.23 | 3 m | 0.95 | 0.95 | 0.92 | 0.91 | 0.89 | 0.71 | 0.31 | −0.01 / −0.05 / −0.07 | +0.08 | +0.09 | +0.09 |
| `town` 300, ground under a car | +3.72 | 1 m | 0.08 | 0.05 | 0.05 | 0.04 | 0.03 | 0.02 | 0.01 | −0.58 / −0.69 / −0.79 | no Probe sees it | no Probe sees it | under the point's |
| `town` 500, street's shaded facade | +0.92 | 8 to 24 m, fading | 0.84 | 0.80 | 0.78 | 0.77 | 0.76 | 0.67 | 0.30 | −0.07 / −0.10 / −0.11 | +0.32 (8 m), +0.71 (24 m) | −0.56 | +0.01 |
| `house` 1320, left wall, upper | +0.83 | 1 m | 0.92 | 0.59 | 0.39 | 0.25 | 0.04 | 0.03 | 0.03 | −0.64 / −1.25 / −1.90 | +1.00 | as left | +0.42 |
| `house` 1320, left wall by the corner | +1.70 | 1 m | 0.62 | 0.46 | 0.32 | 0.22 | 0.03 | 0.03 | 0.03 | −0.43 / −0.97 / −1.51 | +0.82 | as left | +0.44 |
| `house` 1320, wall above the box | +0.88 | 1 m | 0.49 | 0.40 | 0.28 | 0.20 | 0 | 0 | 0 | −0.32 / −0.81 / −1.28 | no sky | as left | no sky |
| `house` 1320, wall right of the box | +1.07 | 1 m | 0.42 | 0.35 | 0.27 | 0.19 | 0 | 0 | 0 | −0.25 / −0.65 / −1.14 | no sky | as left | no sky |
| `house` 1320, floor, left | +0.90 | 1 m | 0.95 | 0.75 | 0.33 | 0.05 | 0.03 | 0.03 | 0.03 | −0.34 / −1.51 / −4.22 | 0.00 | as left | −0.06 |
| `house` 1320, floor, middle | +1.05 | 1 m | 0.95 | 0.69 | 0.32 | 0.05 | 0.02 | 0.02 | 0.02 | −0.46 / −1.58 / −4.33 | +0.37 | as left | +0.30 |
| `house` 1320, `room-b-sun-bounce` | +0.29 | 1 m | 0.94 | 0.60 | 0.35 | 0.21 | 0 | 0 | 0 | −0.66 / −1.44 / −2.20 | no sky | as left | no sky |

The two sunlit walls of `town` 59 read +0.07 and +0.05 and were not cast: an option must only leave them alone. What the table shows:

- **The tree wall is a Probe problem first.** The 3 m Probes stand clear of the foliage. A 2 m cage is no better (+0.97 EV); a 1 m cage agrees with the wall. The patch stands 19.7 m from the camera along Z, and the 1 m Cascade is read out to between 10 and 14 m, by where its lagging centre is (`LOOKUP_REACH_SPACINGS`).
- **The car is within the contact term's reach already.** Half a metre up, a third of the hemisphere is left, and at 1 m a twelfth. The depth buffer holds the car's side and not its underside, which would explain why the term finds so little. Given a 4 m reach it read −0.57 EV (#1470), as if the car's visible side were a solid block.
- **The box's Probes hardly count.** For the two walls by the box the usable weight of the 1 m cage is about 0.05 of a full cage's, against 0.2 to 0.3 elsewhere: most of its Probes stand behind the box or the wall.
- **The room is not short of geometry.** At the floor, the 1 m cage sees what the floor sees at every distance within a few hundredths, and the floor still reads 0.9 to 1.05 EV over.

## Comparison

Published cost is the source's, on its hardware; "none" means it publishes none. "None read" under code means it exists and was not opened.

| Technique | Buys | Brings; cannot see | Kept from darkening twice by | Published cost | Maturity | Class | Fit | Reference code |
|---|---|---|---|---|---|---|---|---|
| H1 Reach by the lighting Cascade, horizon or bitmask | The gap where a coarse Cascade lights the pixel | Off-screen and hidden occluders; fringes at silhouettes | The reach itself | None separate | Shipped for rays (AC Shadows, Snowdrop), not found for a depth term | a | `contact.wgsl` with a reach per pixel | None read |
| H2 Several scales, one term | A long reach without losing the near one | Shimmer from coarse levels, which its authors filter over frames | The maximum over scales | 6.4 ms, GeForce 460M, 512×512 | Paper (2012) | a without that filter | A second, coarser horizon dispatch | None read |
| H3 Far field by line sweeps | Any reach at one cost, no noise | As H1; banding | Horizons handed over from the near field | 4.62 ms, Radeon 7970, 1280×720 | Paper (2013) | a | Scans across the screen: new kernels | BSD, not read |
| H4 Near-field light through a bent cone | Colour and light of near surfaces | Needs lit colour before the lit pass | A mask between near and far fields | Not separate | Technical report (2023) | c as published | No lit colour exists before the lit pass | None read |
| R1 Bounded rays, Probes at their end | Every occluder the TLAS holds, with its light | Noise; the BLAS's detail | Each ray is lit once: by its hit, or by the Probes | 3.27 ms, Xbox Series X, 1440p | Shipped: Snowdrop; AC Shadows alike | c as shipped; a on a coarse grid | Compute, both TLASes, the Probe update's hit shading | None read |
| R2 Spatial reuse and filters for R1 | Fewer rays for the same noise | Blocks where neighbours differ; blur | As R1 | 0.18 to 0.38 ms a ray a pixel, RTX 3080, 1080p; about 4 ms for a spatial filter | Papers (2013, 2026); shipped demos | a | A filter over depth, normal and hit distance | None read |
| R3 Rays kept in a world-space hash | Many rays a cell over time, no reprojection | Lag; first frame 4 to 12 times the rest; cells' edges | As R1 | 1.6 to 2.5 ms moving, 8.3 to 30.5 ms first frame, Quadro RTX 8000, 1080p | Talk (2020); the form ships in id Tech 8 | b | A new cache beside the Probes | None read |
| P1 More of the finest Probes | Occlusion and bounce at the Probes' own quality | Memory; a longer round | Nothing to guard | None separate | Shipped spacings: 0.6 m (Glacier), 2 m (AC Shadows, Snowdrop) | b | `CASCADE_SPACINGS_METRES`, `PROBE_COUNTS`, the Budget | Praxis |
| P2 Probes placed by need | Density only where surfaces are | Seams between densities; a structure to search | As P1 | 13.2 ms, RTX 3080 Laptop (Split RC) | Shipped (GIBS, Yōtei); paper (2026) | b | Outside ADR 0020's grids | None read |
| D1 Probe depth as directional occlusion | A test of the hemisphere with no ray | What no Probe of the cage sees; 13° texels | A ratio: the point's visibility over the cage's | 13 ms, GeForce 1080, 1080p, tracing in 1024² Probes | Paper (2017), for finer Probes | b | 8 reads a direction | None read |
| O1 Sphere, capsule and box proxies | Under a car, exact and with no noise | Only what has a proxy | Bounded by the proxy's own range | 0.29 ms a character, Radeon 7870, 1080p | Shipped (Unreal) | a | Authored per Instance | Quilez, MIT |
| O2 Occlusion field per object | Cars and furniture at a texture read | Rigid only; overlaps multiply | Artist strength | 0.3 to 1 ms, PS3, 20 to 100 objects | Shipped: Infamous 2 | a | ADR 0020 cooks no lighting term | None |
| O3 Height map from above | Large occluders outdoors, off screen | Undersides, interiors | None: switched off by volumes | None | Shipped: CRYENGINE | a | A depth pass from above | None read |

## From depth

**H1, a reach that follows the lighting Cascade.** Assassin's Creed Shadows traces each pixel's ray to "cascade probe range * 2", so that "The farther the position is from the camera, the farther the ray will be cast" [ref:leblanc-conte-2025-acs-rays-to-the-probe-range], and scales the light by the hit's distance over the grid's spacing, since a shorter distance "means some micro-visibility was missed during probe evaluation" [ref:leblanc-conte-2025-acs-occlusion-layers]. Applied to the horizon search it asks for no new pass: 1 m where the 1 m Cascade lights the pixel, 3 m where the 3 m one does, blended across the fade as the lookup blends. On screen it costs little more than it sounds, as each Cascade starts farther away: 3 m at 12 m covers the 434 pixels that 1 m covers at 4 m (arithmetic, 2560×1440). A depth chain keeps the samples cheap at any reach; Scalable Ambient Obscurance samples "a large 1.5 m radius" in the time its predecessor took for 0.1 m [ref:mcguire-2012-scalable-ambient-obscurance]. Two faults grow with the reach. A silhouette's depth is read as a wall of any thickness, which darkens the background beside it: the fringes. The visibility bitmask answers with a constant thickness [ref:therrien-2023-visibility-bitmask], too thin for a building and too thick for a leaf [ref:therrien-2023-visibility-bitmask-thickness]. And occluders leave the screen as the camera turns.

**H2, several scales.** Hoang and Low compute occlusion at each level of a chain with a small kernel and combine the levels by "the maximum value across all hemispheres", nested ones, so a near occluder and a far one are not added; they report that a wide radius alone loses the small shadows. Coarse levels shimmer, "solved with an optional temporal filtering pass" [ref:hoang-low-2012-multi-resolution-ao], which ADR 0008 rules out here. For Praxis: the present dispatch for 1 m, and a second at one pixel in each 4×4 for the rest, joined before the filter.

**H3, a far field by sweeps.** Timonen scans the depth buffer along fixed directions so that the effect "may span the entire screen" at a constant time, and has a near-field term run first and hand over its horizons [ref:timonen-2013-far-field-ao]. It gives the reach without the undersampling, not the thickness or the hidden surfaces, and it costs more than the cap on its own hardware.

**H4, near-field light through a bent cone.** GI-1.0 adds screen-space light "where the high-frequency information is missing", masking the far field by a cone about the bent normal, as wide as the occlusion leaves [ref:boisse-2023-gi-1.0-near-and-far]. The far light is then read along the open directions and not darkened in all of them. As published it runs one slice a frame and accumulates over frames, class (c). The near light has a second obstacle here: it needs the near surfaces' lit colour, which the lit pass has not drawn yet. Without it, all a depth term can put back is GTAO's fit from the pixel's own albedo, as the contact term does today. The bent normal carries over by itself: the lookup would read the Probes along it.

## Rays

**R1, bounded rays with the Probes at their end.** Arikan et al. split the light at a surface into a near and a far field, "the reflections and occlusions due to nearby geometry" and the power "coming from distant surfaces", each approximated alone [ref:arikan-2005-near-and-far-fields]. Snowdrop ships it over probes: one cosine-weighted ray a pixel at a quarter of the resolution, bounded at twice the spacing, "if the ray starts in the finest cascade, the ray range will be 2x2m=4m"; a miss reads "the probe cache using the ray direction as sampling direction", a hit is lit [ref:kuenlin-2024-snowdrop-rays-to-twice-the-spacing]. Nothing is darkened twice, since no light is multiplied: a direction is lit by its hit or by the Probes, never both, and a room's walls give back their light. It sees under the car. Three things stand between it and Praxis. Both games denoise what they trace, which is 47 to 60% of Snowdrop's cost. A Probe holds irradiance, so a miss reads a hemisphere's average for one direction. And the ray meets the BLAS's geometry, with foliage opaque.

**R2, spatial reuse and filters.** Jin et al. share the hit points of neighbouring pixels' occlusion rays instead of their results: eight-pixel reuse cuts the error to 0.54 of plain rays' at an equal 2 ms, and "can introduce block-like artifacts" where neighbours differ; the temporal part of the filter they compare with is off [ref:jin-2026-occlusion-point-reuse]. Mehta et al. derive the filter's width from the distance to what reflects, and reach "5−8× reduced sampling rates", from 63 rays a pixel [ref:mehta-2013-axis-aligned-indirect]; Epic's denoiser takes that footprint, which "avoids over blurring details in the indirect lighting" near contacts [ref:liu-2019-hit-distance-footprint]. Occluders from 1 m out allow a wide filter; the contact term keeps the near ones. ADR 0008 admits a fixed grain in indirect terms, under a number read in motion.

**R3, rays kept in world space.** Gautron hashes position, normal and a level of detail into cells that each gather up to 1,000 rays over frames, four levels at once so a new cell borrows from a coarser one; nothing is reprojected, so it is class (b) [ref:gautron-2020-hashed-ray-traced-ao]. id Tech 8 hashes its radiance cache so [ref:sousa-2025-idtech8-radiance-cache-gather]. It would let a few rays a frame converge where the camera rests. It lags behind a moving occluder unless cells are dropped, which returns to the first frame's cost; cells claimed by atomics must not make two captures differ; and it is a second world-space cache beside the Probes, with their three defects (`docs/research/unity-and-unreal-horizon.md`).

## Probes

**P1, more of the finest Probes.** DDGI 2019 shows the indirect shadow approach the reference as the grid's resolution rises, "without the overdarkened look of SSAO" [ref:majercik-2019-ddgi-local-occlusion]. IO Interactive's finest spacing is 0.6 m [ref:mueller-2026-glacier-ddgi]; Assassin's Creed Shadows names finer probes as what it lacks, "too expensive with uniform probe distribution in the cascades" [ref:leblanc-conte-2025-acs-finer-probes-too-expensive]. Two forms: a fifth Cascade at 0.5 m, read out to 5 to 7 m, or a wider 1 m Cascade. The first serves room B and a car at the camera's feet; the second serves the tree wall. Neither needs a guard, and both improve the bounced light with the occlusion. The contact term's reach follows the finest spacing by its constant, so at 0.5 m it would halve near the camera.

**P2, Probes placed by need.** Split Radiance Cascades keeps sparse probes keyed by position, 13.2 ms for a single frame [ref:freeman-2026-split-rc-single-frame], and still leaks for geometry under its base spacing [ref:freeman-2026-split-rc-limits]; GIBS spawns surfels from the screen by atomics [ref:halen-hayward-2021-gibs-spawn-and-limits]; Ghost of Yōtei interpolates in an octree and has to blend at each change of node size [ref:wohllaib-2026-yotei-octree-blend]. Each replaces ADR 0020's grids. Relocation, Praxis's nearest form, moves a Probe at most half a spacing: it cannot put a 3 m Probe under a tree.

**D1, the Probes' depth read as occlusion.** The lookup asks each Probe whether it sees the shaded point. The same moments could be asked about points a few metres along several directions from it, giving the share the cage calls open. McGuire et al. march full rays through their light field probes this way, with 1024² texels a Probe and 13 ms on a GeForce 1080 [ref:mcguire-2017-light-field-probes-trace]; Praxis's 16² texels span about 13°, 0.9 m at 4 m (arithmetic). The cast says how much there is to read. Counting an end 3 m away as open when any Probe of the cage sees it, with exact depths, gives 0.36 and 0.34 on the room's floors, against a true 0.33 and 0.32; at the tree wall it gives 0.73 against 0.35, in the corner 0.95 against 0.59, right of the box 0.54 against 0.27. It works where the Probes already do. As a guard it is worth more: the same reads give the cage's own visibility at the reach, and a term divided by it removes only what the Probes missed. No published use of either was found.

## Proxies and height maps

**O1, spheres, capsules and boxes.** Unreal's capsules and the sphere's closed form are in `docs/research/contact-occlusion.md` (A1). A box has one too: a sum over its 12 edges of an arc cosine and a dot product, more where the box crosses the horizon [ref:quilez-box-occlusion]. A car is a box raised off the ground. Bounds that include the wheels come down to the ground, and the shaded point falls inside them: the proxy is authored. A crown of leaves is no box, and furniture would be a list of them.

**O2, a field per object.** Infamous 2 stored around cars and street furniture a small volume of occlusion cones, a car's 32×16×8, to fill "a gap between baked AO and SSAO", drew each as a light, and blended them by multiplying, with nothing done about overlaps [ref:reed-2012-infamous-2-ao-fields]. It is the one shipped answer to exactly this range. It is also a cooked lighting term, which ADR 0020 rules out.

**O3, a height map from above.** CRYENGINE evaluates "an extremely efficient, yet highly approximate large scale ambient occlusion solution for outdoor environments" from a height map of the scene, and has volumes switch it off inside buildings [ref:cryengine-height-map-ao]. A height map makes every roof a column to the ground: under a car it is right by accident, and beneath a balcony or a tree wrong.

## What history would buy

For ADR 0008's reopening, listed and not sized. Every form below is class (c).

- **R1 as shipped**: one ray a pixel at a quarter of the resolution, or one in four pixels, resolved over frames, with full detail and hits lit (Snowdrop, Assassin's Creed Shadows).
- **Screen-space probes**, placed on what the camera sees, denser at detail, reused from frame to frame: Lumen's at one in 16×16 pixels with "Contact AO, which is making up for some shadowing detail that we lost by downsampling" [ref:wright-2022-lumen-contact-ao], and GI-1.0.
- **Rotated horizon samples**: GTAO's six rotations, six times the directions for the same cost [ref:jimenez-2016-gtao-sampling].
- **Near light from the screen** (H4): the last frame's lit colour as the occluder's, which a forward lit pass cannot give within the frame.
- **H2's temporal filter**, against the coarse levels' shimmer.

## Cost

The cap is 1 ms of GPU frame over M7's exit on `town` and `world`, on the M4 Pro, shared with #1475: 25,651.7 and 13,394.1 µs. No option below has been timed. A cost that rejects one needs the M4 Pro and the RTX 2070 SUPER from one engine source (ADR 0013), which #1473 takes.

- **The contact term today** (`bench/baselines/`, M7's exit; `town` / `world` / `house`): 3.31 / 2.31 / 2.76 ms on the M4 Pro, 1.12 / 1.14 / 1.32 ms on the RTX 2070 SUPER (Vulkan).
- **Its parts**, at a 0.5 m nominal reach, from the prototype ([#1279](https://github.com/gariasf/praxis/issues/1279#issuecomment-7501418608); M4 Pro, `town` / `house`): depth chain and horizons 1.44 / 1.76 ms, the filter 1.03 / 0.96 ms. So a second filter to full resolution spends the cap, and a mid-range term must join the contact term's texture before its filter.
- **Rays.** The same prototype's 16 rays of 1 m at one pixel in 2×2, filter included: 19.78 / 13.04 ms on the M4 Pro, 5.13 / 3.89 ms on the RTX 2070 SUPER. That is 0.75 and 1.13 million rays a millisecond, and 2.9 and 3.8 (arithmetic). Rays of 3 m should cost more, by an unmeasured factor.
- **Rays that return light.** A Probe ray, its hit shaded and its sun ray traced, costs 1.50 ns on `town` on the M4 Pro (`docs/research/light-lists-for-ray-hits.md`): 0.67 million a millisecond, 2.9 for each 4×4 block of pixels or 11.6 for each 8×8 tile (arithmetic).
- **Probes.** The Probes' memory is 197.5 MB of a 201.4 MB Budget for 65,536 Probes, 3,013 bytes each (arithmetic). Their update is a fixed 2,048 Probes a frame, so more Probes lengthen the round and not the frame.

## Options (no recommendation)

Each option gives its guard against darkening twice, what it does for each patch and its expected cost. Room B's readings are taken as they are; #1462 may lower them first.

- **A. The contact term, its reach set by the lighting Cascade** (H1; H2 if one scale loses the near shadows). *Worth a prototype.*
  - *Guard:* the reach is the spacing of the Cascade that lights the pixel, 1, 3, 8 or 24 m, or twice it as shipped; D1's ratio if the fringe of one Cascade shows against the next.
  - *Patches:* at one spacing, `town` 59 can lose up to 0.50 EV at the tree wall, which leaves it at +0.57, just short; 0.75 in the corner; 0.24 on the open wall; 0.05 on the ochre. The 4 m reach measured in #1470 got +0.56 and +0.39 for the first two. The car stays (1 m Cascade), and needs a thickness, not a reach. The street can lose up to 0.32 EV at 16 m, to +0.60. Room B stays at one spacing; at two it can lose 0.25 to 0.66 EV, which is enough for the upper left wall alone and takes `room-b-sun-bounce` to −0.37. The sunlit walls must be watched for fringes.
  - *Cost:* the samples are the same, so on both adapters near nothing for the longer reach itself, the depth chain's cache misses unmeasured. A second scale at one pixel in 4×4 is a quarter of the present horizons: up to 0.36 / 0.44 ms on the M4 Pro (`town` / `house`, arithmetic), and under the 0.33 ms that a quarter of the whole term is on the RTX 2070 SUPER.
- **B. Short rays on a coarse grid that return light** (R1, filtered by R2). *Worth a prototype.*
  - *Guard:* none needed for a ray, lit by its hit or by the Probes where it ends. The contact term counts the same occluders within 1 m: either the rays start at its reach, or they start at the surface and take its place.
  - *Patches:* it sees under the car at any distance, if its rays start at the surface. It serves the tree wall and the corner at a 3 m reach, with the leaves opaque as in the cast. In room B it returns the walls' light, so it cannot black out the floor, and it corrects the walls by the box, whose cage is mostly unusable. The street needs 16 m rays. The sunlit walls keep their light.
  - *Cost:* the cap is the ray count. On the M4 Pro 1 ms is about 3 rays for each 4×4 block or 12 for each 8×8 tile on `town`, before the interpolation back to pixels; on the RTX 2070 SUPER about 2.5 times that (3.35 million Probe rays in 2 ms against 1.33 million, ADR 0020). Twelve rays leave a standard deviation of 0.14 at half visibility, 0.05 after a 3×3 filter of tiles (arithmetic). Colour needs a texture of its own beside the contact term's.
- **C. More 1 m Probes, or 0.5 m Probes near the camera** (P1). *Worth a prototype.*
  - *Guard:* none needed; the contact term's reach stays at or under the finest spacing.
  - *Patches:* a 1 m Cascade out to 20 m brings the tree wall's sky to the wall's own, about 1 EV less than now, and changes the corner, the open wall and the ochre by under 0.25 EV. A 0.5 m Cascade gives the walls by the box a usable cage, takes 0.4 to 0.6 EV of sky from room B's left wall, and holds the ground under a car within about 5 m; the car of `town` 300 stands 7 m away, at its edge. The room's floors, `room-b-sun-bounce` and the street gain nothing. The sunlit walls were not cast.
  - *Cost:* memory first. The wider Cascade is 56 × 16 × 56 Probes to light the tree wall in full wherever the camera stands in its lag: 102 MB more, and a round of 49 frames instead of 32. A fifth Cascade is 49 MB more and a round of 40 (arithmetic, before settled Probes are skipped). Both raise the `probes` Budget, an owner decision, and slow convergence against ADR 0020's 0.5 s. GPU time is the update's fixed count, which at M7's exit adds 2.60 ms to `town` and 2.80 to `world` on the M4 Pro, 1.17 and 1.29 on the RTX 2070 SUPER (the frame less the frame with frozen Probes), and should stay so; one more Cascade to fade through in the lookup is unmeasured on both.
- **D. The Probes' depth as the term** (D1).
  - *Guard:* a ratio of two readings of the same Probes.
  - *Patches:* at 3 m, within 0.03 of the true visibility on the room's floors, `room-b-sun-bounce` and the open wall, which already agree with their Probes; 0.11 to 0.27 too open on the room's four wall patches; blind at the tree wall, the corner, the car and the street. The ochre and the sunlit walls need nothing from it.
  - *Cost:* 16 directions are 128 depth reads, 16 times the lookup's 8; at one pixel in 2×2, 4 times. Unmeasured on either adapter. It is worth more as A's guard, at a tile's rate.
- **E. Proxies for cars and furniture** (O1; O2 with an amendment to ADR 0020).
  - *Guard:* the proxy's range ends at the Cascade's spacing, and the contact term skips what a proxy covers.
  - *Patches:* the car, exactly, and the box if it is given a proxy. Nothing for any other patch.
  - *Cost:* a few tens of operations a pixel for each proxy a tile lists, unmeasured on either adapter; the nearest published figure is Unreal's 0.29 ms, on a Radeon 7870. Authoring is the larger cost: a proxy for each Mesh.
- **F. No new term.** #1462, #1475 and #1455 go first, and the patches are read again. The tree wall and the car keep their excess, as none of the three brings either a nearer Probe or an occluder.

What each would amend: A, ADR 0020's contact clause, which ties the reach to the finest spacing; B, that clause and the list of passes that trace; C, the Cascades and the `probes` Budget; E, nothing with O1 alone.

A and C meet at the tree wall from two sides, and B and E at the car. A with B's rays only where the depth buffer cannot answer is the shape Snowdrop ships, its screen-space march first and the TLAS after.

## Not verified

- Assassin's Creed III's and IV's top-down world occlusion (GDC 2013): the slides were not found; O3 rests on CRYENGINE's page alone.
- Lumen's SIGGRAPH 2021 deck, whose screen-space tracing is said to stop at its probes' spacing: its host refused the download. The 2022 deck is cited instead.
- Bavoil and Sainz's dual-resolution occlusion (SIGGRAPH 2009), which H2's authors compare with, and The Last of Us's analytic occluders (SIGGRAPH 2013): no working copy was found.
- Whether a denser Cascade meets the 0.5 s of convergence, and what a 3 m ray costs against a 1 m one: both are #1473's to measure.
