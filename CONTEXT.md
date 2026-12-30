# Praxis

A 3D engine in Rust for large open-world games, built on data shapes that a GPU-driven renderer can consume directly.

## Language

### Scene content

**Renderable**:
An entity that has a Transform and a Mesh Handle, and optionally a Material Handle that overrides the Materials of its Mesh's Primitives. The renderer pulls Renderables; entities never render themselves.
_Avoid_: Drawable, object, model

**Mesh**:
An ordered list of Primitives that are rendered together. Every LOD of its LOD chain is Resident with it; rays trace its LOD 0.
_Avoid_: Model, geometry

**Primitive**:
One contiguous range of a Mesh's vertices and, in each LOD, of its indices.
_Avoid_: Submesh, surface

**Thin Primitive**:
A Primitive declared a tube of a given radius, drawn a pixel wide where it would be narrower. In a Mesh of Thin Primitives alone whose widest tube is 3.125 mm to under 400 mm wide, a Primitive's shadow ends where it would fall between a pixel and half a pixel wide; a narrower tube's shadow ends where its receiver's pixel passes 6.25 mm, and a tube of 400 mm or more, or one in a Mesh with an ordinary Primitive, casts its shadow onto every pixel.
_Avoid_: Wire, strand, thin feature

**LOD**:
One of a Mesh's cooked simplifications; LOD 0 is the source.
_Avoid_: Level, detail level

**LOD chain**:
A Mesh's LODs in order, each coarser than the one before.

**LOD error**:
The simplifier's estimate of how far a LOD strays from LOD 0, in metres: an approximate measure, not a bound.
_Avoid_: LOD distance

**LOD threshold**:
The pixels a LOD error may span on the target for its LOD to be drawn.
_Avoid_: LOD bias, screen-space error

**Material**:
The appearance of a Primitive: PBR factors plus one Layer per Channel.
_Avoid_: Shader, texture set, bind group

**Channel**:
One texture role of a Material: albedo, normal, metallic-roughness, occlusion or emissive. Albedo and emissive are the colour Channels, encoded sRGB; normal, metallic-roughness and occlusion are the data Channels, encoded linear. Each kind has its own sampler.
_Avoid_: Map, slot

**Layer**:
One numbered texture within a Channel: its Texture class and its slice of that class's texture array. Layer 0 of every Channel is a neutral default, so a Material without that Channel has no effect.
_Avoid_: texture index; a slice is half of a Layer, not a Layer

**Texture**:
One Channel's image with its mips. A Layer refers to one Texture.
_Avoid_: Map, image

**Texture class**:
The Textures of one Channel that share a shape (size, mip count and format), held in one texture array whose slice count is fixed when the class opens. A full class's shape opens another class.
_Avoid_: Size class, bucket

**Resident tail**:
The smallest mips of a texture, which stay in GPU memory for as long as the texture is loaded, so a texture whose finer mips are not loaded shows blurred, never missing.
_Avoid_: Mip tail, packed mips

### Resources

**Pool**:
The central store of one kind of resource (Mesh pool, Material pool). It hands out Handles; components never own resources.
_Avoid_: Manager, cache, registry

**Handle**:
A typed index into a Pool and the generation of that index it was handed out in, held by components in place of the resource; once its entry is freed, it finds nothing, even after a later entry takes the index. The GPU sees only the index.
_Avoid_: Pointer, resource ID

**Arena**:
A GPU buffer of fixed capacity, created at startup and never grown, from which a Pool sub-allocates ranges; the Mesh pool's hold vertices, LOD 0's indices, and every LOD's Meshlets with their vertices and triangles.
_Avoid_: Mega-buffer, heap

**Resident**:
Held in GPU memory now: said of streamed data, a Texture's mips and a Mesh's Arena ranges. A Chunk is loaded, not Resident; Instances and lights are neither.
_Avoid_: Loaded (for GPU data), in memory, streamed in

**Material ID**:
The number that identifies a Material to the GPU. A Primitive's Material has one; an Instance carries one only when its Renderable or Placement overrides its Mesh's Materials.
_Avoid_: Material index

### Assets

**Asset**:
A unit the cooker produces and the runtime loads: a Mesh, Material, Texture or Chunk.
_Avoid_: Resource, file

**Asset ID**:
The stable name of an Asset, derived from its source file's GUID, or a procedural Reference scene's name. It survives moving and editing the source, except an edit that renames the Asset inside it, gives another item its name, or moves it while its name is missing or shared (the glTF index then names it).
_Avoid_: Asset path, GUID (the GUID names a source file)

**Blob**:
One cooked Asset's bytes, named by their content hash.
_Avoid_: Package, cooked file

**Cook key**:
The hash of everything that determines a Blob: what it cooks from, dependencies, settings and cooker versions. A changed Cook key means the Asset is cooked again.
_Avoid_: Cache key, version

**Cooked cache**:
The store of Blobs plus the index from Asset ID to Blob. Disposable: it can always be rebuilt from sources.
_Avoid_: Build output, derived data

**Placement**:
One Mesh Asset positioned inside a Chunk, with the Material that overrides its Mesh's, if any.
_Avoid_: Spawn, instance (an Instance is a Placement's data on the GPU)

### Frame

**Instance**:
One Renderable's or Placement's data on the GPU: its World transform, as an Anchor plus an f32 offset, its Mesh, and the Material ID that overrides its Mesh's Materials, if any, in a slot of the Instance buffer that the Renderable keeps while it is one and draws the same Mesh, or in its Chunk's range of slots while the Chunk is loaded. A freed slot waits, with no Mesh, until the static TLAS that rays trace no longer names it.
_Avoid_: Object

**Moving Instance**:
An Instance whose entity the fixed schedule moves, so the entity carries its previous World transform. It is rewritten each frame and rebuilt into the dynamic TLAS; every other Instance is static.
_Avoid_: Dynamic Instance, movable

**Ray scene**:
What a ray is traced against: the static TLAS and the dynamic TLAS in one frame whose origin is the corner of the static TLAS's Anchor, so a ray composed once is traced against both.
_Avoid_: Shadow ray scene, TLAS pair

**Bend**:
The GPU's stand-in for skinning until M11: each frame a compute pass rewrites a Renderable's own Mesh, the bent Mesh, from a rest Mesh of the same vertices, its middle curved into an arc by a curvature the fixed schedule sets each Tick.
_Avoid_: Deformation, skinning

**Shadow proxy**:
A Mesh that rays trace and no pass draws, standing in for part of a Renderable whose own BLAS would not hold the shape it is drawn in, such as a bent figure's bone.
_Avoid_: Collider, impostor

**Frame data**:
The per-frame collection of changed Instances, lights, camera and the Meshes the GPU bends that the renderer consumes in place of reading the ECS World. It lists no draws: the GPU culls Instances and builds its own.
_Avoid_: Scene data, render state

**Froxel**:
A cell of the view frustum, bounded in screen space and depth, that holds the list of lights reaching it.
_Avoid_: Cluster, light cluster, tile

**Shadow mask**:
A bit per light at each pixel, set where that light is hidden from the surface the pixel's nearest sample shows, by the surface itself where its interpolated normal turns from that light or by what its shadow ray finds, in the order the lit pass sums the pixel's lights, up to 59 of them. Where the pixel's other samples show another surface, a second set of bits holds the farthest one's, and each fragment reads the set of the surface it shades. Where the bit of one of the first seven directional lights at the nearest surface differs from a 4-neighbour's, a shadow edge, or where the nearest sample turns from that light while another of the surface's samples faces it, that light is traced again from each other sample that shows the surface, and the fragment shades it by the share of its samples that see it. Where the nearest sample turns from a point light that another of the surface's samples faces, the surface's bit is that sample's ray's verdict. A compute pass traces it from the depth target and the Surface normals; the lit pass reads it.
_Avoid_: Shadow map, shadow buffer, visibility buffer

**Surface normals**:
Two normals per sample of the depth target, its triangle's own and the one interpolated over the triangle, which the depth passes write with shadow rays on and the shadow mask and contact passes read. Where they disagree near a light's terminator, the triangle can turn from a light the interpolated normal faces.
_Avoid_: G-buffer, normal buffer

**Contact term**:
The share of indirect light that reaches a pixel's nearest surface past geometry within the finest Cascade's spacing, found each frame from the depth target and the Surface normals (Temporal class a), by which the lit pass scales indirect light; direct light keeps its traced shadows. It darkens what the Probes, spaced wider, cannot: under a ball, at a wall's foot.
_Avoid_: SSAO, ambient occlusion buffer

**Near rays**:
Two rays from one pixel of each 8 × 8, a tile, 3 spacings long of the Cascades that light the pixel, which find each frame (Temporal class a) what light the pixel has once nearby surfaces hide some of the Probes' and send some back: a share of the Probes' light there, from 0 to 2, averaged over the 8 × 8 tiles about each that lie on its surface. What a ray hits is lit by the directional lights and the Probes, not by point lights. The `near_rays` Render switch turns them on; Praxis ships with it off, and no pass reads the share.
_Avoid_: RTAO, RTGI, near field

**Meshlet**:
A small group of one Primitive's triangles in one LOD, bounded in vertex and triangle count, that the GPU draws as a unit; culling tests the Instance's Mesh bounds, not the Meshlet's (ADR 0019).
_Avoid_: Cluster, chunk

**Temporal class**:
How a lighting term reaches its value over time: (a) complete each frame; (b) converging over frames in a world-space or probe-space cache, so it lags a change without smearing on screen; (c) reusing screen-space history (reprojection, temporal denoising).
_Avoid_: Temporal stability, temporal tier

**Probe**:
A point of a Cascade that holds the indirect light arriving there from every direction, that light's translational gradient (how it changes as the Probe moves along each direction) and how far the surfaces around it lie, refreshed from rays over frames (Temporal class b). It stands at the middle of its cell of the Cascade's grid, or, where its first updates since it entered found it inside static geometry or crowded by a front face, within half a spacing of it, where those updates moved it. One whose own rays put it inside geometry is disabled: it lights nothing, and the Probe update passes it over but to find that it has left.
_Avoid_: Light probe, irradiance volume, GI probe; a patch that measures is not a probe in code or docs

**Cascade**:
One camera-centred grid of Probes at one spacing. It follows the camera in whole spacings, and a Probe keeps its place in the Game world for as long as the Cascade holds it. Cascades nest, each coarser and wider than the one inside it: a point takes the finest that holds it, whose light gives way to the next one's near its edge and where its Cage has no usable Probe, and past the last the sky's.
_Avoid_: Clipmap level, volume, shadow cascade

**Filled Probe**:
A Probe that has stood at its place in its Cascade through the Cascade's last 8 updates, which between them reach every Probe not disabled. None of the 8 may come before rays trace the first static build or, after a Fast travel, the hold's last Chunk; a frozen Probe update's count, though they reach no Probe. The filled Probes are a box within the Cascade; one outside it is taken as empty and on its grid point, whatever its storage holds. A Cascade is filled once a Cage of its Probes is. Not the state `PROBE_FILLED`, which a Probe reaches by its own updates and a disabled one lacks.
_Avoid_: Valid probe, converged probe

**Cage**:
The eight Probes of a Cascade around a shaded point or a ray's hit: the lit pass, the Near rays and the Probe update blend the light of those usable there, not disabled and of the point's own belonging or, near an Opening, of the one past it, by weights that sum to one, and the next Cascade gives the share of a belonging none of them is of. At a ray's hit each Probe's light is first carried to the hit along its normal by its translational gradient.
_Avoid_: Cell, neighbourhood

**Probe update**:
A frame's work that traces rays from a share of one Cascade's Probes, shades their hits and blends the result into what those Probes hold. Frozen, once every Cascade is filled, a frame does none of that work but counts the update as done, so the Cascades follow the camera as they would.
_Avoid_: GI pass, relight

**Bounce colour**:
The one diffuse colour (the base colour less its metal's share, so none of a metal's) and emissive of a Material, which a ray's hit reads for the Primitive it hit, or for the Material its Instance's Renderable or Placement overrides the Mesh's with; a Shadow proxy's is that of the Renderable it stands for.
_Avoid_: Albedo, average material

**Light grid**:
World-space cells around the camera, two spacings of a Cascade wide, each listing the point lights that reach it but those kept out of the Probe update, read at a ray's hit as a fragment reads its Froxel.
_Avoid_: World Froxels, light clusters

**Interior volume**:
Authored oriented boxes under one identity that mark one interior of a Game world. A point inside it takes indirect light only from Probes inside it, and a point outside every Interior volume only from Probes outside them all, but for a band at an Opening. A point's belonging is the Interior volume whose boxes hold it, the one of lowest identity where several do, or none.
_Avoid_: Room, portal, light blocker

**Opening**:
An authored rectangle on a face of an Interior volume's boxes, as at a doorway or a window, where its belonging meets the one past it, another volume's or none. Within its reach a point takes a share of the Probes past it, half at the rectangle and none at the reach; one that is shut reaches nowhere.
_Avoid_: Portal, hole

**Input latency**:
The time from the engine receiving an input event to the present of the first frame that shows the state consuming that event at full blend weight. Time the event spent in the OS before the engine received it, and time in the display queue after present, are not counted.
_Avoid_: Input lag, motion-to-photon

**Tick**:
One fixed step of the simulation, 1/64 s; rendered frames draw a blend of the two newest Ticks.
_Avoid_: Physics frame, fixed update, step (unqualified)

### Worlds

**ECS World**:
The container of entities, components and resources. A code concept, never the playable space.
_Avoid_: World (unqualified), registry

**Game world**:
The playable space, divided into Chunks.
_Avoid_: Level, map, world (unqualified)

**Chunk**:
A fixed-size vertical column of the Game world, addressed by integer coordinates, that loads and unloads as a unit with its Placements and lights. A Placement belongs to the Chunk that holds its pivot, so its Mesh may reach past the Chunk's edge.
_Avoid_: Cell, tile, sector

**Load radius**:
The horizontal distance from the camera within which Chunks are loaded.
_Avoid_: Streaming radius, active area, grid size

**Late Chunk**:
A Chunk the camera came within the Load radius of before it was loaded: before its Placements were placed, which a streamed load does once the BLASes of the Meshes it brings are built and compacted.
_Avoid_: Pop-in, streaming miss

**Far proxy**:
A Mesh cooked per Chunk, drawn in place of the Chunk's Placements while the Chunk is within the View distance and not drawn, outside the Load radius or a Late Chunk within it: the Chunk's static Placements merged, with a Material baked for it and the Chunk's ground tiles (ADR 0026). LOD stays a Mesh's, a Far proxy's included: its LOD 0 is the merge as cooked, within a pixel of the Placements at the Load radius.
_Avoid_: HLOD (the technique's name, for research notes), impostor, group proxy, Shadow proxy (traced, never drawn)

**Far field**:
The band between the Load radius and the View distance, where Far proxies are drawn.
_Avoid_: Distant terrain, background, horizon

**Late Far proxy**:
A Far proxy that is not Resident while its Chunk is in the Far field: counted once, when its Chunk comes within the View distance before it has loaded, that is, before it was placed, which a streamed load does once its Mesh's BLAS is built and compacted.
_Avoid_: Missing proxy, far pop-in

**Late mip**:
A mip of a Texture that a frame's drawn Chunks or Renderables need, by its priority from where the camera is, and that is not yet Resident: it shows as blur from a coarser mip, never as a hole.
_Avoid_: Missing mip, texture pop

**Fast travel**:
A teleport of the camera. The Chunk streamer holds until every Chunk within the Load radius has loaded, the camera path pauses until then, and the hold is timed from the jump. With the Probes on, the hold's end resets them, as the jump replaced their surroundings, and the path pauses on while they fill: until rays trace the hold's last Chunk and the lookup reads every Cascade. That fill is timed from the hold's end, and no frame after a Fast travel is drawn with a Cascade unfilled. Its Far field's fill, from the hold's end until every Far proxy within the View distance is Resident, is timed too. None of its Chunks is a Late Chunk, and none of the Far proxies that fill the Far field after it is a Late Far proxy.
_Avoid_: Warp, jump

**View distance**:
How far from the camera the Game world is drawn: 2 km at target scale (ADR 0013), never less than the Load radius.
_Avoid_: Draw distance, far plane (depth has none, ADR 0015), LOD distance

**World position**:
A position in a Game world, in metres from its origin. Positions relative to the camera, a Chunk or a parent entity derive from it.
_Avoid_: Global position, absolute position

**World transform**:
Where an entity sits in a Game world: its Transform composed with every ancestor's, in f64. Derived from the hierarchy, never authored.
_Avoid_: Global transform, absolute transform

**Anchor**:
The integer coordinates of the 64 m grid cell that holds a World position. The GPU receives the position as its Anchor plus an f32 offset from the cell's corner, never as one f32 position.
_Avoid_: Origin

**Scene**:
A serialisable set of entities and their hierarchy that loads into the ECS World. Not the whole Game world.
_Avoid_: Level, prefab

**Simulation**:
A Scene's ECS World with the schedules that advance it: one run each frame, one each Tick. Prepare reads it; it holds nothing of the GPU.

### Verification

**Reference scene**:
A Scene paired with a fixed camera path and injected time, so that every run produces the same frames. Used for Goldens and Baselines.
_Avoid_: Test scene, benchmark

**Motion path**:
A camera path through a Reference scene at eye height along a street at driving speed, then held still, whose frame-to-frame change `praxis stability` scores against a reference render: three times the size in motion, the Probes converged once held.
_Avoid_: Flight path, camera track

**Golden**:
A committed image that a Reference scene must reproduce within tolerance.
_Avoid_: Snapshot, screenshot

**Look target**:
The frame, stated in words, that a milestone's images are judged against for appearance, as Cycles judges them for correctness: with the frames that show it and the published figures that bound it. The owner signs off against it.
_Avoid_: Reference image, mood board

**Settled frame**:
A frame rendered only after every load it requested is Resident and placed, so streaming cannot change what it shows. With the Probes on, one whose image a capture reads back is also held, drawn again with nothing moving, until every Cascade has had a fixed count of updates, so the frames drawn before it cannot either. Captures and Goldens render them, and the bench its frames up to the end of the counter frames, which wait for the loads alone; a window never waits for one.
_Avoid_: Blocking load, sync mode

**Render switches**:
The variants a Renderer is created with and keeps: whether Instances are culled, whether lights are culled into Froxels or all reach every pixel, whether shadow rays are traced, whether the contact pass finds the Contact term with them (`contact_term`, what a bench prices the term against), whether that pass first traces the Near rays (`near_rays`), whether a pass counts each lit pixel's point lights, the form the `crowd` scene's deforming meshes take in the TLAS, whether Textures hold back the mips finer than their Resident tails (residency), whether a frame waits for the static TLAS's worker, as captures do, the LOD every Instance draws where one is forced, rather than the one selected for it, whether the Cascades of Probes are created and updated and light the lit pass (`probes`), whether their update goes on once every Cascade is filled or stops there, frozen, the Probes keeping what they hold while their Cascades follow the camera (`probe_update`, what a bench prices the update against), whether the lit pass draws a sphere at each Probe of the finest lit by what the Probe holds, a disabled one's magenta (the probe view, `probe_view`), and which Buffer view, if any, a pass draws over the target, the indirect view having the lit pass write the Probes' light alone. Their defaults are what ships; scene content such as ambient and background is not a switch.
_Avoid_: Render settings, config, options, debug flags

**Buffer view**:
One of a frame's buffers drawn over the target as an image, in one fixed mapping to colour, in place of the frame's display colour: the depth target or the Surface normals at each pixel's nearest sample, a level of the depth pyramid, the point lights each pixel's Froxel lists, one light's bit of the Shadow mask, the HDR target without the tone curve, or the light the Probes alone leave on a white surface before the contact term (the indirect view). A capture asks for one by name; nothing draws one as Praxis ships.
_Avoid_: Debug view, visualisation, G-buffer view; a wgpu texture view is a `TextureView`, and glTF's `bufferView` is a range of a glTF buffer

**Frame stats**:
What one frame cost, measured by the engine itself: CPU time per system and stage, GPU time per pass, of the dynamic TLAS's build and of the BLAS refit, the GPU frame total (that build, counted from the end of the frame before's last pass, which hides the rest of it, plus, for each submission of the frame's passes, the span from the earliest start of its passes to their latest end), ADR 0019's gate (from the start of culling phase one to the latest end of the passes up to the lit pass), the lit pass's wait (from the latest end of the passes before it, culling phase one's onward, to its start), draw calls, Instances and triangles drawn, Instances the draw had no room for, the Instance slots in use, Instances written, Renderables and Placements refused, lights the light buffer had no room for, lights the Froxel lists had no room for and lights the shadow mask had no bit for, the lit pixels and the point lights their Froxels list and whose range reaches them (where counted), static Instances left out of the static TLAS, as it is full or as small for their distance from the camera, and Moving Instances left out of the dynamic TLAS, the static TLAS worker's time on a build the frame submitted and, in a frame that binds one, the frames its earliest change waited to be traced, bends the bend pass had no room for, the Interior volumes held and those refused, the Probes of each Cascade the Probe update traced from, its rays, its hits whose fetched triangle misses their point, the Probes disabled and those moved off their grid points in the Cascade it updated, and the lights that the Light grid's cells and its hits had no room for, the frames a Settled frame's hold for the Probes has lasted, bytes uploaded, heap allocations and of them the dynamic TLAS build's, GPU memory, Arena bytes in use, the streaming counters (Late Chunks and Late Far proxies, late mips, Chunks loaded, unloaded and not loaded, bytes read, pool entries freed, and Meshes, Materials and Textures refused) and a Fast travel's hold, Far field fill and Probes' fill, the frames drawn with unfilled Probes after one, dropped time and the readbacks of GPU stats it skipped.
_Avoid_: Metrics, telemetry

**Timed pass**:
A span of a frame's GPU work that the GPU timestamps at its start and end for Frame stats: a compute or render pass, a span that markers bound (the dynamic TLAS's build, the BLAS refit), or one from a compute pass's start to a later render pass's end (the Probe update). The set and its order are fixed; a frame that does not run one reads it as taking no time, and a bench lists only those its Render switches can run.
_Avoid_: GPU pass (unqualified), timer, query

**Baseline**:
The recorded measurements of a Reference scene on one adapter and backend: the reference machine, where Budgets are judged against it; CI's lavapipe, where only its counters are judged; or the RTX 2070 SUPER, the hardware floor benched for comparison, on Vulkan and on DX12. A commit re-measures one when it changes a timing the Baseline held or its Harness version, and only that starts a line on its Series or covers a Regression; a commit that re-records its counters alone, as `praxis history rerecord` does, does neither.
_Avoid_: Benchmark result

**Cycles Baseline**:
The recorded distance of an exported Reference scene's capture from its Cycles render at a named commit, in two figures: the mean 8-bit difference of their display colours and the RMSE of their display-linear light, with the frame, resolution and Blender version that made them. The gallery with `PRAXIS_BLENDER` fails a scene whose run exceeds either figure by its tolerance; each scene has its own, as its known differences differ.
_Avoid_: Image threshold, reference error

**Wall residual**:
The largest distance, in 8-bit steps, between the indirect view of a named region of a flat wall in shade and the quadratic fitted along each of its rows, over every row and colour channel: what the Probes leave on a wall that should read smooth, a blotch, a wedge or a Cascade step. `praxis wall-residual` prints it for each wall region, a frame and rectangle of a Reference scene.
_Avoid_: Row reading, flatness, smoothness

**Bench record**:
One bench run's measurements of one Reference scene, with where and when it ran: the source it measured, the adapter, backend and driver, the harness version, and whether the machine was quiet. A Baseline is a Bench record chosen to judge changes against. CI also publishes a release build's record beside lavapipe's: the binary's size and the build's wall time.
_Avoid_: Benchmark result, sample, data point

**Counter**:
A count a bench run takes from Frame stats over the frames it counts, held to its Baseline rather than to a Budget, by its rule: the median frame's, as most repeat exactly on every run; the most of any frame, for a refusal or a failed Chunk load, since one in any frame is a defect; or the total, for a streaming event. A comparison judges it, or only reports it, as it does the late mips, whose count moves with when the IO pool's reads land, the TLAS build's allocations, which the heap allocations already hold, the Probes updated and their rays, the Probe update's fixed size, which the Renderer's tests pin, and the static Instances left out as small for their distance, the static TLAS's choice by its rule, which its tests pin.
_Avoid_: Metric (unqualified), statistic

**Hitch**:
A measured frame of a bench run whose CPU frame, or whose GPU frame, took over twice the run's median of it. A Bench record counts each kind; neither count is judged.
_Avoid_: Stutter, spike, slow frame

**Late frame**:
A frame the window presented whose interval, since the present before its own, was over two refresh periods of the display and over 1.5 times the median interval of those of the last 128 frames presented since startup or the last interruption. The window judges it once its GPU stats are read back or were skipped, a few frames later, and logs one line of it a second at most: what bound it (the GPU, the CPU, both, the present or unknown) and the systems, stages and passes that most exceeded their own medians. Frames after startup, a resize or reconfigure, a move to a display of another refresh rate, or an occluded or minimised window are not judged, and while Sustained lateness lasts a frame is none unless its interval is also over 1.5 times the median of the last two seconds' frames, once those are ten or more.
_Avoid_: Hitch (the bench's, over twice its run's median), jank, missed frame

**Sustained lateness**:
A stretch of the window's frames whose median interval, over the frames presented in the last two seconds, at least ten of them, was over 1.05 refresh periods of the display. The window logs a line as it starts, with that median and, as a Late frame's line does, the bound and causes of the frame that started it, its times held to the median, and another with how long it lasted once the median has stayed at or under 1.02 refresh periods for five seconds. The two seconds count from startup or the last interruption, so one long frame alone, or the frames before an interruption, start none.
_Avoid_: Low frame rate, Late frame (one frame, against the frames around it)

**Stall**:
A redraw of the window still in progress a second after the frame monitor's reporter first saw it, which it names by the phase the redraw is in: acquire, update, render or present. The reporter logs a warning then, an error at five seconds, and as the redraw ends a line with its length and the time each phase took: three lines at most, whatever its length. It looks at least ten times a second, so a redraw that begins and ends between two looks is none, and time between redraws is none. It only logs; nothing is aborted.
_Avoid_: Hang, freeze, watchdog (which aborts), Late frame (judged once presented)

**Bench history**:
Every Bench record kept, from sessions, CI and the machines' own runs, including those kept off a Series.
_Avoid_: Metrics database, telemetry

**Series**:
The Bench records of one Reference scene on one adapter and backend, taken on `main`'s source by a quiet machine (lavapipe's, which read no GPU time, from any machine), in source order. Quiet means preflight warned of nothing at the bench's start, the scene's GPU frames held steady, each against the frames around it since 2026-11-11, or, since 2026-12-03, every other scene published with it, at least one, held steady while it did not, and, since 2026-11-08, no process outside praxis held half a core or more at the scene's start or end. Each record holds every metric its bench measured. A chart draws one metric of it, and its Suspects are judged one timing at a time.
_Avoid_: Trend, timeline

**Harness version**:
A number that names what the bench's metrics mean. It rises whenever a change alters how a metric is measured, so that two Bench records compare only when they share it.
_Avoid_: Schema version, bench version

**Experiment**:
Bench records taken from a branch under a name, kept beside the Series and compared with them, never part of one.
_Avoid_: Branch run, trial

**Suspect**:
A Bench record on a Series whose CPU or GPU frame median sits outside the median of the 3 to 8 records before it on its line, ± the larger of 4 median absolute deviations and 3% for the CPU frame, 1.25% for the GPU frame, unless it only continues a Suspect among those 8, on the same side and within that Suspect's tolerance of its median. Only the records since the last Harness version, scene content, imported or re-measured Baseline, or commit a Verdict pinned judge it. A Suspect is a candidate, not a Regression: the sweep confirms or clears it.
_Avoid_: Alert, outlier, anomaly

**Verdict**:
What the sweep found of one slower Suspect, kept on `bench-history`: held when a night's interleaved re-bench of it and the record before it still shows half its shift and its timing's 3% or 1.25%, else cleared. A held one is bisected along `main`'s first-parent commits until it pins the commit that changed the median, which then starts its Series' line.
_Avoid_: Confirmation, bisect result; the code's other `Verdict`s are compare's (warn or fail of one metric) and preflight's (ok, note, warn or fail of one check); the shadow mask's verdict (`directional_verdicts`, `sample_verdicts`) is a light's hidden bit at a sample, the Shadow mask entry's word, not this one

**Night**:
One run of the sweep, nightly on the M4 Pro: the re-bench and bisect of at most one Suspect, each run in a directory of its own under the Night's, then `main`'s scenes that lack a record on a Series there.
_Avoid_: sweep run, job

**Regression**:
A commit a Verdict pinned that no re-measured Baseline of its scene covers. The sweep opens one `needs-triage` issue for it per scene, naming every judged timing the commit made slower there, and records the issue on the Verdict.
_Avoid_: Slowdown, perf bug

**Budget**:
A numeric limit on one metric of a Reference scene that a change must not regress: CPU frame ms, GPU frame ms and ADR 0019's gate, each at its median and p99 (the CPU frame at its p95 too), the longest CPU and GPU frame, the dynamic TLAS's CPU and GPU ms, and GPU memory; one on Input latency is planned, once it is measured. The GPU memory Budget splits into one Budget per kind of GPU memory, such as the geometry Arenas, the texture pool and staging, each capping what that kind may hold, and the pools' capacities, the Instance slots, the light buffer's and the static TLAS's derive from them at device creation, each its share of its kind's Budget at its real bytes per entry, but the Material table's entries for Far proxies' Materials, a fixed count (ADRs 0013, 0017). Counters such as draw calls, bytes uploaded and the lights the light buffer had no room for are held to their Baselines instead. Beside the Budgets, ADR 0013 keeps one guard, on the median time of both culling phases' per-slot stages: `praxis compare` fails a scene past it as past a Budget, and passing it reopens a decision rather than breaching a limit. Budgets are judged on the reference machine, the M4 Pro, which gates regressions and stands in for target hardware the owner does not own yet; a verdict that rejects a technique for its cost, or decides a reopen trigger, is final only with the figure on the RTX 2070 SUPER too, from one engine source (ADR 0013).
_Avoid_: Target, threshold

**Capability floor**:
The GPU features and limits the engine requires to start. An adapter below it is refused with every gap named; nothing in it has a fallback.
_Avoid_: Minimum spec, requirements, baseline

**Consolidation milestone**:
A milestone on the ladder that implements no ADR: it audits what landed on `main` since the last Consolidation milestone's Frozen commit, along the Audit lanes the decision that opens it names, gives every ADR's clauses a verdict against that code, fixes or places every Finding, and closes by its exit criteria like any other milestone. `M3.5` is the first: it audited everything on `main`, along all eight lanes.
_Avoid_: Cleanup milestone, hardening, tech-debt sprint

**Frozen commit**:
The one commit of `main` an audit reads. Every Finding's `where` is a line at it, so a fix that lands while the audit runs moves none.
_Avoid_: Snapshot, baseline commit (a Baseline is a bench record)

**Audit lane**:
One axis of a Consolidation milestone's audit, with its own brief: what it checks, the kind of evidence a Finding must carry, its tolerance, its default Severity class and how it splits by module. Read-only readers file its Findings, an adversarial verifier reopens each one, and its report lands at `docs/audit/<milestone>/<lane>.md`.
_Avoid_: Audit area, workstream, track (a track runs beside the ladder)

**Finding**:
One defect at one location, filed by an Audit lane's reader in eight fields: id (`<lane>-<n>`), claim (one falsifiable sentence), severity (a Severity class plus the magnitude in its unit), where (`path:line` at the frozen commit, a doc heading, or scene, frame and pixel box), evidence (in the lane's kind), expected (what the source, ADR, spec story, Budget or convention says), verifier (confirmed, narrowed or killed, with one reason) and placement (fix, fog or wontfix). The reader fills the first six, the verifier the seventh, the triage the eighth; a killed Finding stays on record so the next audit does not re-find it.
_Avoid_: Issue (a ticket), observation, note; the code's other `Finding` is compare's: one metric past its Baseline or Budget

**Severity class**:
Which of five ranked kinds a Finding is: image (a defect a viewer sees at native resolution), budget (a Budget or gate breached), correctness (code disagrees with its ADR, spec story or source, with no visible defect), drift (a doc, comment, rule or reference says what the code does not) or health (over-engineering, vestigial code, naming, module depth). The triage ranks by class, then by magnitude within the class; there is no score.
_Avoid_: Priority, score, P0

**Deviation**:
A place where the code should not match the literature, recorded in `docs/audit/deviations.md` with its source key, why, and the trigger that revisits it; `scripts/cycles-reference/DIFFERENCES.md` holds the image half. Never a code comment or a `docs/references.toml` field. A reader who finds the code matching an entry files no Finding; one who finds an entry wrong files a Finding against the entry.
_Avoid_: Known issue, exception, hack
