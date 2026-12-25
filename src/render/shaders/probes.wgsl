// Where a Cascade stands; the Probes filled, short of `filled_end`; the lowest Probe's grid
// point, from the camera; and the box the lookup reads, in Probe indices.
struct ProbeCascade {
    anchor: vec3<i32>,
    spacing_metres: f32,
    offset: vec3<f32>,
    scroll: vec3<u32>,
    filled_first: vec3<u32>,
    filled_end: vec3<u32>,
    first_from_camera: vec3<f32>,
    lookup_first: vec3<f32>,
    lookup_last: vec3<f32>,
}

struct ProbeUpdateUniform {
    updated_cascade: u32,
    cycle: u32,
}

// The state index of the Probe each slot of a frame's update traces, and of the one each Cascade's next
// slots start at.
struct ProbeSchedule {
    slots: array<u32, PROBES_PER_FRAME>,
    next_probes: array<u32, CASCADE_COUNT>,
}

struct ProbeUpdateCounts {
    hits_off_their_triangle: atomic<u32>,
    probes_disabled: u32,
    light_grid_lights_overflowed: atomic<u32>,
    hit_lights_overflowed: atomic<u32>,
    probes_moved: u32,
}

// The texels of a Probe's irradiance map, gutters left out.
const PROBE_IRRADIANCE_TEXELS: u32 = PROBE_IRRADIANCE_SIDE_TEXELS * PROBE_IRRADIANCE_SIDE_TEXELS;

// The border two neighbouring rays' cells share on the sphere: the middle of its arc, its length in radians,
// the unit direction across it from the first ray's cell to the second's, and the two rays, the first in the
// low 16 bits.
struct ProbeRayEdge {
    midpoint: vec3<f32>,
    length: f32,
    across: vec3<f32>,
    rays: u32,
}

// What an edge's border carries across it per spacing the Probe moves, per unit of its weight in a texel's
// gradient: each border moves at the rate the nearer of its two rays' hits sets, and the cell it moves into takes
// the other's radiance over its length [ref:ward-heckbert-1992-translational-gradient]. `first` and `second` are
// what the edge's rays found, their distances read as the moments hold them; a ray that found no sample carries none.
fn probe_edge_term(first: vec4<f32>, second: vec4<f32>, length: f32) -> vec3<f32> {
    if first.w == NO_SAMPLE || second.w == NO_SAMPLE {
        return vec3<f32>(0.0);
    }
    let nearer = clamp(min(abs(first.w), abs(second.w)), 1e-3, PROBE_DEPTH_LIMIT_SPACINGS);
    return (first.rgb - second.rgb) * (length / nearer);
}

// How many spacings a point `from_first` spacings from its cage's first Probe, as the lookup reads it `bias` off
// it, lies past the cage's `corner` along `normal`.
fn probe_carry_steps(from_first: vec3<f32>, bias: vec3<f32>, corner: u32, normal: vec3<f32>) -> f32 {
    return dot(from_first - bias - vec3<f32>(probe_cage_corner(corner)), normal);
}

// A Probe's light `held`, carried `steps` spacings along its direction by its translational `gradient`, never
// below none.
fn probe_light_carried(held: vec3<f32>, gradient: vec3<f32>, steps: f32) -> vec3<f32> {
    return max(held + steps * gradient, vec3<f32>(0.0));
}

const PROBE_EMPTY: u32 = 0u;
// The first update that sampled its every ray.
const PROBE_FILLING: u32 = 1u;
const PROBE_FILLED: u32 = 2u;
const PROBE_DISABLED: u32 = 3u;

// Past a Cascade cell's diagonal, the farthest a point a Probe lights lies from it, in spacings as every
// distance a Probe's moments hold, and the farthest a face its optimizer reads lies.
const PROBE_DEPTH_LIMIT_SPACINGS: f32 = 2.0;

// The distance a ray's result holds when its ray meets nothing, and when its hit gives no sample; a hit's is its
// own, in spacings, negative off a back face, and odd in its lowest bit off a Moving Instance.
const PROBE_MISS: f32 = 1e30;
const NO_SAMPLE: f32 = 2e30;

// The optimizer's iterations, the farthest it moves a Probe along any axis, in spacings, and the nearest a front
// face must lie for it to move one that sees no back face [ref:majercik-2021-ddgi-probe-relocation]
// [ref:nvidia-rtxgi-f33e496-relocation-front-face-gate].
const PROBE_RELOCATION_ITERATIONS: u32 = 5u;
const PROBE_OFFSET_LIMIT_SPACINGS: f32 = 0.5;
const PROBE_RELOCATION_FRONT_FACE_SPACINGS: f32 = 0.3;

// The farthest one step toward the farthest front face moves a Probe, in spacings, and the cosine of the least
// angle between the closest and farthest front faces that lets it step: 60° [ref:majercik-2021-ddgi-probe-relocation-listing].
const PROBE_RELOCATION_STEP_SPACINGS: f32 = 0.2;
const PROBE_RELOCATION_SPREAD_COSINE: f32 = 0.5;

// A crossing moves a Probe along the closest back face's direction by twice its distance less the fewest
// PROBE_CROSSING_SCALE_STEP, from one up to before PROBE_CROSSING_STEP_END, that keep it within the offset limit,
// and by half PROBE_RELOCATION_FRONT_FACE_SPACINGS at least [ref:nvidia-rtxgi-f33e496-relocation-crossing].
const PROBE_CROSSING_SCALE_STEP: f32 = 0.01;
const PROBE_CROSSING_STEP_END: u32 = 100u;

// A Probe's word: its state in bits 0-1, the optimizer's iterations in 2-4, and its offset from its grid point
// along X, Y and Z in 5-13, 14-22 and 23-31, each in 256ths of a spacing, two's complement.
fn probe_state_of(word: u32) -> u32 {
    return word & 3u;
}

fn probe_iterations_of(word: u32) -> u32 {
    return (word >> 2u) & 7u;
}

fn probe_moved_by(word: u32) -> vec3<f32> {
    let fields = vec3<u32>(word << 18u, word << 9u, word) >> vec3<u32>(23u);
    let signed = bitcast<vec3<i32>>(fields << vec3<u32>(23u)) >> vec3<u32>(23u);
    return vec3<f32>(signed) / 256.0;
}

fn probe_word(state: u32, iterations: u32, moved: vec3<f32>) -> u32 {
    let fields = bitcast<vec3<u32>>(vec3<i32>(round(moved * 256.0))) & vec3<u32>(0x1ffu);
    return state | (iterations << 2u) | (fields.x << 5u) | (fields.y << 14u) | (fields.z << 23u);
}

// The nearest or farthest face of a kind a Probe's rays met: its direction, and its distance in spacings.
struct ProbeFace {
    direction: vec3<f32>,
    distance: f32,
}

// One iteration of DDGI 2021's optimizer, Listing 4 [ref:majercik-2021-ddgi-probe-relocation-listing], from `moved`, in
// spacings, and what its rays met of static geometry: past a quarter of `sampled` on back faces, through the
// closest; else, with a front face nearer than PROBE_RELOCATION_FRONT_FACE_SPACINGS
// [ref:nvidia-rtxgi-f33e496-relocation-front-face-gate], toward the farthest, unless it lies the closest's way.
fn relocated_offset(
    moved: vec3<f32>,
    sampled: u32,
    back_faces: u32,
    closest_back: ProbeFace,
    closest_front: ProbeFace,
    farthest_front: ProbeFace
) -> vec3<f32> {
    let limit = vec3<f32>(PROBE_OFFSET_LIMIT_SPACINGS);
    if 4u * back_faces > sampled {
        for (var step = 1u; step < PROBE_CROSSING_STEP_END; step++) {
            let scale = 2.0 - f32(step) * PROBE_CROSSING_SCALE_STEP;
            let crossing = max(closest_back.distance * scale, 0.5 * PROBE_RELOCATION_FRONT_FACE_SPACINGS);
            let candidate = moved + closest_back.direction * crossing;
            if all(abs(candidate) < limit) {
                return candidate;
            }
        }
        return moved;
    }
    let crowded = closest_front.distance < PROBE_RELOCATION_FRONT_FACE_SPACINGS;
    if crowded && dot(farthest_front.direction, closest_front.direction) <= PROBE_RELOCATION_SPREAD_COSINE {
        let candidate = moved + farthest_front.direction * min(PROBE_RELOCATION_STEP_SPACINGS, farthest_front.distance);
        if all(abs(candidate) < limit) {
            return candidate;
        }
    }
    return moved;
}

// A disabled Probe's mean depth toward every direction.
const DISABLED_PROBE_DEPTH: f32 = -1.0;

// Over a quarter of its sampled rays on back faces put a Probe inside geometry
// [ref:majercik-2021-ddgi-back-face-share] [ref:majercik-2021-ddgi-probe-off-state].
fn probe_state_after(state: u32, sampled: u32, back_faces: u32) -> u32 {
    if 4u * back_faces > sampled {
        return PROBE_DISABLED;
    }
    if state == PROBE_FILLING || state == PROBE_FILLED {
        return PROBE_FILLED;
    }
    return select(state, PROBE_FILLING, sampled == PROBE_RAYS);
}

// Where its Cascade's layer stores the Probe of state `index`, along X, up the levels and along Z.
fn probe_at(index: u32) -> vec3<u32> {
    return vec3<u32>(
        index % PROBE_COUNTS.x,
        index / (PROBE_COUNTS.x * PROBE_COUNTS.z) % PROBE_COUNTS.y,
        index / PROBE_COUNTS.x % PROBE_COUNTS.z
    );
}

// The direction at the centre of `texel`: +Z at the map's centre, -Z at its corners.
fn probe_map_direction(texel: vec2<u32>, side: u32) -> vec3<f32> {
    return octahedral_decode((vec2<f32>(texel) + 0.5) / f32(side) * 2.0 - 1.0);
}

// Where `probe`, its index along X, up the levels and along Z, stands from its Cascade's centre, in spacings.
fn probe_offset(probe: vec3<u32>) -> vec3<f32> {
    return vec3<f32>(probe) - 0.5 * vec3<f32>(PROBE_COUNTS - 1u);
}

// Where the textures store `probe`, which a step of its Cascade does not move: its cell of the Game world's
// grid, wrapped at the Cascade's counts [ref:majercik-2021-ddgi-tracking-window]. `scroll` is where they
// store the lowest Probe.
fn stored_probe(probe: vec3<u32>, scroll: vec3<u32>) -> vec3<u32> {
    return (probe + scroll) % PROBE_COUNTS;
}

fn probe_stored_at(stored: vec3<u32>, scroll: vec3<u32>) -> vec3<u32> {
    return (stored + PROBE_COUNTS - scroll) % PROBE_COUNTS;
}

// The state index of the Probe `cascade` stores at `stored`, which `probe_at` inverts.
fn probe_index_of(cascade: u32, stored: vec3<u32>) -> u32 {
    return cascade * PROBE_COUNT + (stored.y * PROBE_COUNTS.z + stored.z) * PROBE_COUNTS.x + stored.x;
}

// Whether `probe` has been updated since it entered, `filled_end` being one past the last such along each axis.
fn probe_filled(probe: vec3<u32>, filled_first: vec3<u32>, filled_end: vec3<u32>) -> bool {
    return all(probe >= filled_first) && all(probe < filled_end);
}

// What `stored`, the word in `probe`'s storage, says of it: one that has not been updated since it entered the
// Cascade is empty and unmoved, whatever the last one stored there.
fn probe_word_if_filled(stored: u32, probe: vec3<u32>, filled_first: vec3<u32>, filled_end: vec3<u32>) -> u32 {
    return select(0u, stored, probe_filled(probe, filled_first, filled_end));
}

// In maps: X then levels across, Z then levels down.
fn probe_map_place(stored: vec3<u32>) -> vec2<u32> {
    return vec2<u32>(
        stored.y % PROBE_MAP_LEVELS_ACROSS * PROBE_COUNTS.x + stored.x,
        stored.y / PROBE_MAP_LEVELS_ACROSS * PROBE_COUNTS.z + stored.z
    );
}

// The first texel of the map of the Probe stored at `stored`, `side` texels wide inside a gutter one wide.
fn probe_map_origin(stored: vec3<u32>, side: u32) -> vec2<u32> {
    return probe_map_place(stored) * (side + 2u) + 1u;
}

// The texel of a Cascade's texture where the map of the Probe stored at `stored` holds the light from
// `direction`, a unit vector.
fn probe_texel_facing(stored: vec3<u32>, direction: vec3<f32>, side: u32) -> vec2<u32> {
    let map_texel = min(vec2<u32>((octahedral_encode(direction) + 1.0) * 0.5 * f32(side)), vec2<u32>(side - 1u));
    return probe_map_origin(stored, side) + map_texel;
}

// A tap past the map's edge reads its gutter [ref:majercik-2019-ddgi-probe-encoding].
fn probe_map_coordinates(stored: vec3<u32>, direction: vec3<f32>, side: u32) -> vec2<f32> {
    let in_map = (octahedral_encode(direction) + 1.0) * 0.5 * f32(side);
    let texture_size = vec2<f32>(PROBE_MAP_GRID * (side + 2u));
    return (vec2<f32>(probe_map_origin(stored, side)) + in_map) / texture_size;
}

// The texel of a map `side` wide that `texel`, one past an edge at most, duplicates: the one the fold mirrors.
fn probe_map_folded(texel: vec2<i32>, side: i32) -> vec2<i32> {
    let last = side - 1;
    let across_column = vec2<i32>(clamp(texel.x, 0, last), last - texel.y);
    let column_folded = select(texel, across_column, texel.x < 0 || texel.x > last);
    let across_row = vec2<i32>(last - column_folded.x, clamp(column_folded.y, 0, last));
    return select(column_folded, across_row, column_folded.y < 0 || column_folded.y > last);
}

// DDGI 2021's self-shadow bias, eq. (2) [ref:majercik-2021-ddgi-self-shadow-bias], in spacings.
fn probe_sample_bias(normal: vec3<f32>, view_direction: vec3<f32>) -> vec3<f32> {
    return (normal * 0.2 + view_direction * 0.8) * (0.75 * 0.3);
}

// `from_first` is in spacings from `first`, the cage's Probe below the point on every axis; `share` is how
// much of the light there the cage's Cascade gives where its Probes have it all.
struct ProbeCage {
    first: vec3<u32>,
    from_first: vec3<f32>,
    share: f32,
}

// The cage about `grid`, in Probe indices, of a Cascade the lookup reads from `lookup_first` to `lookup_last`.
fn probe_cage(grid: vec3<f32>, lookup_first: vec3<f32>, lookup_last: vec3<f32>) -> ProbeCage {
    let first = clamp(floor(grid), vec3<f32>(0.0), vec3<f32>(PROBE_COUNTS - 2u));
    let inside = min(grid - lookup_first, lookup_last - grid);
    let share = saturate(min(inside.x, min(inside.y, inside.z)) / CASCADE_FADE_SPACINGS);
    return ProbeCage(vec3<u32>(first), grid - first, share);
}

// What a cage's usable Probes light a point with, and the share of the point's light they have.
struct CageLight {
    illuminance: vec3<f32>,
    usable_share: f32,
}

// The light of the Cascades read so far, finest first, and how much of a point's the coarser ones and the light
// past them, which a cage with no usable Probe hands nothing, are left to give.
struct CascadeBlend {
    illuminance: vec3<f32>,
    remaining: f32,
    outside_share: f32,
}

// `blend` with the light of the next Cascade, which gives, of its `share` of what the finer ones leave
// [ref:majercik-2021-ddgi-volume-blending], what its Probes have, and passes on the rest.
fn blend_cascade(blend: CascadeBlend, share: f32, light: CageLight) -> CascadeBlend {
    let given = share * light.usable_share;
    return CascadeBlend(
        blend.illuminance + blend.remaining * given * light.illuminance,
        blend.remaining * (1.0 - given),
        blend.outside_share * (1.0 - share)
    );
}

fn blend_outside(blend: CascadeBlend, outside: vec3<f32>) -> vec3<f32> {
    return blend.illuminance + blend.outside_share * outside;
}

fn probe_cage_corner(corner: u32) -> vec3<u32> {
    return vec3<u32>(corner & 1u, (corner >> 1u) & 1u, corner >> 2u);
}

// Chebyshev's one-tailed bound [ref:lauritzen-2007-vsm-chebyshev]; fp16 moments can leave σ² below 0.
fn probe_visibility(distance: f32, moments: vec2<f32>) -> f32 {
    let variance = max(moments.y - moments.x * moments.x, 0.0);
    let gap = distance - moments.x;
    return select(variance / max(variance + gap * gap, 1e-30), 1.0, gap <= 0.0);
}

// [ref:leblanc-conte-2025-acs-probe-weights]
const PROBE_CRUSH_THRESHOLD: f32 = 0.2;

// Snowdrop's weight [ref:kuenlin-2024-snowdrop-probe-sampling] with the bound cubed
// [ref:majercik-2019-ddgi-chebyshev-contrast], and none from a disabled Probe: trilinear about the grid point, the
// rest toward the Probe where `moved` puts it [ref:nvidia-rtxgi-f33e496-relocated-probe-sampling].
fn probe_weight(corner: u32, from_first: vec3<f32>, normal: vec3<f32>, moments: vec2<f32>, moved: vec3<f32>) -> f32 {
    let to_grid_point = vec3<f32>(probe_cage_corner(corner)) - from_first;
    let axis_weights = 1.0 - abs(to_grid_point);
    let trilinear = saturate(axis_weights.x * axis_weights.y * axis_weights.z) + 1e-5;
    let to_probe = to_grid_point + moved;
    let wrap = saturate((dot(to_probe, normal) + 1.0) * 0.5);
    let bound = probe_visibility(length(to_probe), moments);
    let visibility = bound * bound * bound;
    let seen = max(wrap * wrap * visibility, 1e-6);
    let crushed = select(
        seen,
        seen * seen * seen / (PROBE_CRUSH_THRESHOLD * PROBE_CRUSH_THRESHOLD),
        seen < PROBE_CRUSH_THRESHOLD
    );
    return select(crushed * trilinear, 0.0, moments.x < 0.0);
}

fn probe_blend(
    from_first: vec3<f32>,
    normal: vec3<f32>,
    moments: array<vec2<f32>, 8>,
    shares: array<f32, 8>,
    irradiance: array<vec3<f32>, 8>,
    moved: array<vec3<f32>, 8>
) -> vec3<f32> {
    let weights = array<f32, 8>(
        shares[0] * probe_weight(0u, from_first, normal, moments[0], moved[0]),
        shares[1] * probe_weight(1u, from_first, normal, moments[1], moved[1]),
        shares[2] * probe_weight(2u, from_first, normal, moments[2], moved[2]),
        shares[3] * probe_weight(3u, from_first, normal, moments[3], moved[3]),
        shares[4] * probe_weight(4u, from_first, normal, moments[4], moved[4]),
        shares[5] * probe_weight(5u, from_first, normal, moments[5], moved[5]),
        shares[6] * probe_weight(6u, from_first, normal, moments[6], moved[6]),
        shares[7] * probe_weight(7u, from_first, normal, moments[7], moved[7])
    );
    let weighted = weights[0] * irradiance[0] + weights[1] * irradiance[1] + weights[2] * irradiance[2]
        + weights[3] * irradiance[3] + weights[4] * irradiance[4] + weights[5] * irradiance[5]
        + weights[6] * irradiance[6] + weights[7] * irradiance[7];
    let weight_sum = weights[0] + weights[1] + weights[2] + weights[3] + weights[4] + weights[5]
        + weights[6] + weights[7];
    // The smallest weight times the smallest share, 2⁻²⁴, is 1.5e-29, so only a cage of no weight, which lights
    // nothing, meets the bound.
    return weighted / max(weight_sum, 1e-30);
}
