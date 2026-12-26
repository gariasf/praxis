# Known differences from the Cycles reference

What praxis does not do yet, or does on purpose, and how each shows beside
its Cycles render, so that neither an audit nor a review reads it as a
defect. Anything else a Cycles difference image shows is a finding. Each
item carries its tag: `deliberate until <trigger>`, or `ticketed` with its
ticket once the triage opens a fix. This is the image half of the engine's
Deviations; the rest, where the code should not match the literature and
why, is `docs/audit/deviations.md`.

Each crop is praxis | Cycles | difference, cut by `compare.py crop` from a
gallery (`scripts/gallery.sh` with `PRAXIS_BLENDER` set), at 2x unless its
caption names another scale. The
difference is praxis's capture dimmed to a quarter, red where praxis is
brighter and blue where Cycles is, at four times the channel that differs
most. A difference of an 8-bit step or so everywhere is praxis's dither, which the Cycles image does not carry,
and fine speckle in Cycles' brightest highlights is its sampling noise.

The Probes light every scene, and Cycles renders each with light bouncing
off its diffuse lobes and not its glossy ones, so a reflection of another
surface is black in Cycles.

## Indirect light as an ideal diffuse response

Tag: `deliberate until ADR 0020's glossy reflections land`.

praxis's indirect light, the Probes' and past the last Cascade the sky's,
reflects E/π times the base colour from every surface, an
ideal Lambertian surface's response, standing for the whole BRDF's. Cycles
integrates the BSDF itself over its world, uniform or the sky, and single-scatter GGX
loses light to masking that grows with roughness and towards grazing, while
Fresnel moves light between the diffuse and specular lobes. Shows as praxis
a few 8-bit steps brighter wherever only indirect light lights a surface, most
on rough metals and towards rims (`pbr-sweep`, `orrery`, `shadows`).

The response has no specular lobe either: Cycles reflects a uniform world
off every surface, most at grazing angles, where praxis's indirect light adds
nothing. Shows as Cycles the brighter one, the opposite sign to the rough
metals above: in a band inside the silhouette of a smooth metal
(`pbr-sweep`). The sky is the volume's light, which reaches a glossy lobe only
through a glossy bounce, so with the gallery's off Cycles reflects none of it: a smooth
steel sphere 5 m before `town` 59's camera reads under 0.0005 linear in its
middle, and 0.09 to 0.15 with one glossy bounce. On a rough dielectric the reflection is faint
and colourless, so it shows in the channels a base colour leaves dark:
about two 8-bit steps on the shaded half of `orrery`'s large sphere, and up
to five on `uv-grid`'s saturated cells, each of which carries an even tint.
Eight of those cells fit Cycles' colour as praxis's scaled by 0.98 to 1.02
plus one white light, each within an 8-bit step, which leaves the Texture's
BC compression under a step. `texture-wall`'s flat cells, of roughness 1 and
seen from above, stay within two steps of Cycles'.

![A metal of roughness 0.9: praxis brighter where only the ambient reaches it](differences/ambient-response.png)

![Town's windows at frame 59, seen along their walls: Cycles' glass reflects its world](differences/ambient-glass.png)

![Orrery's large sphere at its shaded rim, at 4x: Cycles two steps brighter in the red and green its blue cells leave dark](differences/ambient-rough-dielectric.png)

![Uv-grid's flat cells: Cycles brighter in each cell's dark channels](differences/ambient-flat-cells.png)

## Probe light, smooth and without a specular bounce

Tag: `deliberate until ADR 0020's Probes are superseded`.

Indirect light is the Probes', and a point blends the eight
around it, a metre apart on the finest Cascade. A surface therefore takes the
light found up to half a metre from it, not its own. Shows where a surface
meets another. On room B's window wall at frame 1320, lit by the sun patch's
bounce alone, Cycles' light falls by 38% from about 1.8 m above the floor to
about 0.3 m, while praxis's rises by 35%, from 0.30 EV over Cycles' to
1.41 EV over it (mean exposed luminance in bands of 80 rows, x 1520 to 1920
at 2560×1440). At columns 1700 to 1740, praxis is 1.38 EV over Cycles at
0.3 m (praxis's figures at 89d95f66; at fd8203cd, under the export's
atmosphere, 1.02 EV there and 1.01 EV over x 1520 to 1920). Cycles' own
irradiance half a metre into the room,
where the Probes stand, is twice the wall's, which is 0.99 EV of that gap.
The other 0.39 EV is light the lowest Probes hold beyond Cycles' at their
place, which the wall takes from its Probe: the finest Cascade's Probe at
(1.5, 0.5, 1.5) from the house's centre, read back, holds 0.334 (exposed)
in the texel nearest the direction the wall reads, 13° off −z, which the
wall blends with the texels the octahedron's fold puts beside it.
Along −z it holds 0.324 against the 0.258 of a white Lambertian card 10 cm
wide that Cycles renders at its place (0.250 at x 1.45, where the figures
above take it), 0.33 EV over; the Probe at
(2.5, 0.5, 1.5) holds 0.376 against 0.281, 0.42 EV over, and the one at
(0.5, 0.5, 1.5), in a crate, was disabled when these Probes were read, on
2026-12-03; since 2026-12-13 it moves out of the crate and samples. It is no leak: with the
window's Opening, which blends the yard's Probes into room B's beside it,
taken away, none of the 35 Probes read in room B moves by 2%. Two things
add it.

The sun's first bounce, the light of the few sunlit surfaces, is Cycles'
on average but not in the fixed set of 128 rays every Probe traces.
Averaged over 16 sets turned at random, with the sun the only light, the
first bounce at (1.5, 0.5, 1.5) is 0.167 against Cycles' 0.164, where the
fixed set holds 0.193. With all the light, the fixed set reads room B's
Probes from 0.29 EV under to 0.27 EV over the turned sets' mean: 0.12 EV
over at (1.5, 0.5, 1.5) and 0.27 EV over at (2.5, 0.5, 1.5). A set turned
each update would average that away, and flickers at the Probes'
hysteresis (`docs/performance.md`, Measurements behind the code).

The later bounces return what Cycles' do, within 0.2 EV: with the sun the
only light, at x 1.5 and 2.5, z 1.5, at the three heights the Probes stand
at, the turned sets' mean holds from 0.03 EV under to 0.19 EV over Cycles'
past the first bounce, 0.04 EV over on the mean, where its first bounce is
within 0.16 EV of Cycles'. The most is at (2.5, 2.5, 1.5), near the window,
where the gradient's 128 cells read a near, wide source's rim nearer than
it is. Cycles' sun was set to praxis's light at the ground
(`CARD_SUN_RGB=0.902405,0.788923,0.635391` for `house`'s frame 1320), before
the export's atmosphere (below); the figures are not measured again under
it. A ray's hit takes the Probes' light carried to it by each Probe's
translational gradient (since 2026-12-12, #1383). Before, it took their
light as it stood, found up to half a metre from the hit, as on the wall
above, and more than its own where surfaces meet: the same mean held 0.30
to 0.51 EV over Cycles', and with all the light room B's Probes read from
0.10 to 0.59 EV over Cycles on the turned
sets' mean, 0.29 EV over on the mean of 21 places, and most where later
bounces carry all the light: 0.59 EV at (3.5, 0.5, 1.5), 9 cm from the
ball, where no sunlit surface is in view. With the finest Cascade's
spacing halved, its Probes read 0.20 EV over on the mean of 30 places of
their own. Cycles' surfaces made ideally Lambertian, as a Probe's hits
are, move neither mean by 0.02 EV.

Over a metre above the floor, where the gallery reads the sun patch's
bounce, praxis stays within 0.5 EV.

The lit pass takes each Probe's light as it stands, not carried to the
fragment by its gradient as a ray's hit takes it (#1408). Carried, room B's
window wall reads 0.06 EV over Cycles at 0.3 m (fd8203cd, columns 1700 to
1740), but `house`'s table wall at frame 180, which the held light puts
0.08 EV over Cycles, reads 0.39 EV over, and its Wall residual rises from
9.0 to 12.7 steps.

The Probes' light is reflected as the ambient's is, E/π times the base
colour, so no surface reflects another's light specularly. Cycles renders
every scene with its glossy bounces off, so this does not show beside it; with
them on, the shadow the freestanding wall casts on the yard at frame 750,
seen at a grazing angle, reads 0.56 EV under Cycles, and 0.08 EV under it
with them off.

A smooth metal takes the Probes' light the same way, as a matte patch, where
Cycles, its glossy bounces off, reflects the uniform world alone, black where a
neighbour hides it. The smoothest metal helmet of `helmet`'s lower row, on
its side towards its neighbour, reads a mean of 25.5 (8-bit) in a 30 × 40 box
at (670, 1095), against 38 under the constant ambient and Cycles' 14.

![Room B's window wall at frame 1320, at 1x: praxis's light rises towards the floor, Cycles' falls](differences/probe-light-wall-foot.png)

![Helmet's smoothest metal beside its sunlit neighbour: praxis's matte patch, Cycles' black reflection](differences/probe-light-smooth-metal.png)

## Sky light past the last Cascade

Tag: `deliberate until ADR 0020's far field is superseded`.

Past the last Cascade, 336 m from the camera along X and Z and 144 m along
Y, a surface takes the sky light alone: the scene's ambient illuminance, or
under the sky its illuminance on level ground, at full strength, darkened
only by a Material's occlusion texture, whatever hides the sky from it.
Cycles' sky is blocked by what lies between. Shows on `town` from its orbit,
260 m over the town and 480 m from its middle, where every surface lies past
the last Cascade and the frames read within an 8-bit step of their captures
under the sky light alone: a street's shaded pavement and the feet of its
walls brighter than Cycles'.

![Town from its orbit at frame 900: praxis brighter in the shaded street](differences/far-field-sky-light.png)

## The sky against Cycles' atmosphere

Tag: `deliberate until ADR 0028 is superseded`.

`town`, `world` and `house` stand under ADR 0028's atmosphere. Cycles renders
it as a volume of the same medium between the sun, at its illuminance above
the atmosphere, and an exact sphere of the planet, whose top is the ground
under the camera, so every path takes the light the medium leaves it. praxis
reads tables of the same medium instead, and they differ from it by
construction:

- **Multiple scattering.** praxis's sky takes the second and later orders
  from Hillaire's table, as if each scattered the same in every direction;
  Cycles traces each order through its phase functions.
- **The sun at the ground.** praxis lights every surface by the sun as it
  reaches a metre above the ground. Cycles' sun reaches each surface through
  the air above it, so a roof or a hilltop takes a little more.
- **The sky light past the last Cascade.** There praxis's sky light is the
  sky's illuminance on level ground, the same from every direction (see
  above); nearer, a Probe's ray that misses reads the sky in its own
  direction. Cycles' sky is brighter toward the horizon and the sun, and
  below the horizon is the planet's ground or the scene's own. So past the
  last Cascade a surface facing the sun's side of the sky reads darker in
  praxis than in Cycles, and one facing away reads brighter.
- **Aerial perspective.** Both dim each surface and add the light the air
  between it and the camera scatters toward it. praxis reads that from a
  volume of 32 × 32 texels across the view by 32 slices of distance out to
  32 km, and dims every channel by the same mean transmittance. Its air takes
  the sun wherever the planet does not shade it, so a building's shadow
  leaves the air in front of it lit, and the air inside a shut room hazes
  its walls as open air would: in `house`'s dark room A, by one 8-bit step. Cycles traces the medium along each ray,
  dims each channel by its own transmittance, and shades the air with the
  scene.
- **The sun's disc.** praxis draws it. Cycles' sun is a point, so its
  shadows stay as hard as praxis's, and the camera sees no disc.
- **The ground beneath the sky.** praxis's tables bounce light into the sky
  off a planet of the atmosphere's ground albedo, 0.3, everywhere. Cycles'
  does the same from the planet, but the scene's own ground lies over it
  near the camera, with its own albedo. Over `world`'s green ground Cycles'
  sky at frame 59 loses 31 to 40% of its red, 28 to 35% of its blue and 8 to
  10% of its green to that, so it reads teal where praxis's stays blue.

Until 2026-12-26 the reference's own sky was wrong: Cycles gave Rayleigh's
and Mie's phase functions one colour, which left the light its air scatters
once 23% too dark in red and 29% too bright in blue 1.5° above the sun, and
the open sky of `town` 59, which looks away from the sun, 30% too bright in red
and 6% too dark in blue. This page's other figures read under the atmosphere
were taken before. The correction moves no region the gallery judges by more than
0.05 EV.

## Highlights widened by specular antialiasing and Toksvig

Tag: `deliberate until shading takes more than one sample per pixel`.

praxis widens roughness for the shading normal's change across a pixel
(Tokuyoshi and Kaplanyan's specular antialiasing) and, in a normal
Texture's mips, for the normals each texel averages (Toksvig), so
highlights spread wider and dimmer than Cycles', which resolves them by
supersampling. Shows as a red ring around each highlight on smooth metals
(`pbr-sweep`, `helmet`, `normal-tangent`), and on `minification`'s bumpy
floor as a broad sheen where Cycles keeps a narrow streak: its whole floor
is brighter in praxis, more so with distance, the source of its large mean
difference.

Nearer than the mirror point of `minification`'s raking light, that sheen
dims and then brightens into a second highlight at the frame's centre,
where Cycles' streak falls steadily: down the frame's middle 80 columns praxis reads 219 near row 640
of 1440, 247 near row 720 and 198 near row 752 (mean of RGB, 8-bit), against
Cycles' 249, 243 and 235. The data Channels' 4x anisotropic filtering reads
finer mips there than Toksvig widened the roughness for; a capture with the
data Channels at 1x falls steadily from the mirror point.

![A metal of roughness 0.1: praxis's highlights wider](differences/widened-highlights.png)

![Minification's floor at its light's reflection: praxis's sheen against Cycles' streak](differences/toksvig-sheen.png)

![Minification's floor at the frame's centre: praxis's second highlight under Cycles' streak](differences/anisotropic-second-highlight.png)

## 4x MSAA against supersampling

Tag: `deliberate until ADR 0019's 4x MSAA is superseded`.

praxis resolves edges from four samples per pixel; Cycles averages
hundreds. Shows as one-pixel lines along silhouettes, and along wires and
other geometry thinner than a pixel, whose coverage four samples quantise.

A line that slants slowly across the pixel rows holds each split of its
covered samples for a run of pixels, then steps to the next. Shows as
darker dashes along a wire against the sky, about a pixel and a half wide
(`town` frame 300): runs where one row holds all four samples, between
lighter runs where two rows share them. Its darkest row steps from 14 to 54
(mean of RGB, 8-bit) in one pixel, where Cycles' ramps between 17 and 58
over about twenty.

![Town's wires and window edges](differences/msaa-edges.png)

![A wire against the sky at town's frame 300, at 6x: praxis's dashes where Cycles grades](differences/msaa-coverage-dashes.png)

## A point light's shadow edge at one ray per surface

Tag: `deliberate until ADR 0020's one shadow ray per point light is superseded`.

praxis traces one hard shadow ray per pixel toward each point light, and a
second where the pixel's samples show another surface, so the light reaches
all of a surface's samples in a pixel or none. Only the first seven
directional lights get more: at a shadow's edge, a ray from each other
sample (ADR 0020). Cycles averages hundreds of samples. Shows as a point
light's shadow edge stepping by whole pixels where Cycles grades it
(`shadows`, `pbr-sweep`, `normal-tangent`'s tiles); the sun's edge in the
same frame is graded as Cycles' is.

![Shadows' point light's shadow edge, at 6x: praxis steps by whole pixels](differences/point-light-shadow-edge.png)

![The sun's shadow edge in the same frame, at 6x: graded in both](differences/sun-shadow-edge.png)

## A Thin Primitive shaded at its kept samples

Tag: `deliberate until ADR 0027's widening of Thin Primitives is superseded`.

A Thin Primitive narrower than a pixel draws a pixel wide and keeps its true
width's share of the four samples, to the nearest quarter (ADR 0027). Each
kept sample takes the radiance of the triangle of the widened tube that
covers it, shaded at the pixel's centre. A tube a quarter of a pixel wide
keeps one sample, the pixel's top one, so its whole share is one face.
Cycles averages the true sliver: the lit face, the faces turned away, and the
tube's shadow on the surface behind it, which praxis ends at that width. As a
tube slants across the sample's row, the point that covers the sample moves
from one face to the next, so its line brightens and darkens along its
length, steps where the triangle that covers the sample changes, and can lie
a row below the line Cycles draws. Shows on `town`'s roof railings in the
sun: at frame 900 a top rail a quarter of a pixel wide reaches 95 (mean of
RGB, 8-bit) against the roof's 78, where Cycles holds 64 on the row it
draws the rail in.
At twenty times the size, where the rail is five pixels wide, its sunlit
face agrees with Cycles' within seven 8-bit steps all along, and its faces
turned from the sun were brighter by the constant ambient, which reached them
whatever hid the sky, before the Probes lit every scene.

![Town's top rail at frame 900, at 8x: praxis's line brightens where its one kept sample meets the sunlit face](differences/thin-primitive-kept-samples.png)

## Back faces of a double-sided Material

Tag: `deliberate until double-sided Materials land`.

praxis culls every triangle seen from behind, and a cooked Material does not
carry glTF's `doubleSided`; Cycles draws a surface from both sides. Shows
where a Material that sets it covers an open surface seen from behind:
`normal-tangent`'s "Front" label is two quads 2 cm apart, one facing forward
and one back, with no face joining them, and the camera, above the label,
sees the back quad's top over the front quad's. Cycles draws that strip,
three pixel rows tall along the label's whole top (x 1112 to 1447, y 1221 to
1223 at 2560×1440), where praxis shows the sky. With back faces drawn, those
1,008 pixels are all of the scene's image that changes.

![Normal-tangent's Front label, its top left corner: Cycles draws the back quad's top, praxis the sky](differences/double-sided-back-faces.png)

## A coarser LOD against the source Mesh

Tag: `deliberate until ADR 0019's LOD selection is superseded`.

praxis draws, of each Instance, the coarsest LOD whose LOD error is under
the LOD threshold, a pixel; `praxis export-scene` writes each Mesh's source,
its LOD 0, so that is what Cycles renders. Shows on Instances small on
screen, as lines along the silhouette and along a pattern's edges, heavier
than 4x MSAA alone leaves on an Instance that draws LOD 0 (`orrery`'s three
small spheres).

![Orrery's three small spheres, drawn past LOD 0](differences/lod-outlines.png)

## Far proxies against the Chunks' own Meshes

Tag: `deliberate until ADR 0026's Far proxies are superseded`.

Past the Load radius praxis draws and traces each Chunk's Far proxy, its
Placements merged and simplified to within a pixel at the Load radius, under
a Material baked for it; `praxis export-scene world` writes what stands in
the Chunks within the View distance, each building whole with its windows,
each Placement's own Mesh and Material at LOD 0, so Cycles renders and traces
those. Shows past the Load radius as a line along
each roof's edge, Cycles brighter above it and praxis below, where the
proxy's roof sits a pixel off the Placements' (`world`). The shadows Far
proxies cast and take match the Placements' at the gallery's frames. praxis
keeps a Far proxy Resident, and draws it, out to a Chunk's edge past the View
distance; there Cycles draws only the ground, which both draw past the View
distance.

![World's far settlement: a line along each roof's edge](differences/far-proxy-roofs.png)

## BC compression and mips against source images

Tag: `deliberate until ADR 0018's cooked BC formats are superseded`.

praxis samples BC-compressed Textures through mips filtered ahead of time;
Cycles samples the source images, before BC, mips or Toksvig, at each of its
samples. Shows where a Texture is minified, as differences in contrast and
in the moiré of fine patterns (`minification`, `texture-wall`, `uv-grid`).

![Minification's distant checker](differences/mips-and-compression.png)

