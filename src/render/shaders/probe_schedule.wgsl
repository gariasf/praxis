const PROBE_SCHEDULE_BLOCKS: u32 = 256u;
const PROBES_PER_BLOCK: u32 = PROBE_COUNT / PROBE_SCHEDULE_BLOCKS;
const_assert PROBE_COUNT % PROBE_SCHEDULE_BLOCKS == 0u;

// A disabled Probe is traced in one cycle of this many, so within 39 of its Cascade's updates of leaving geometry
// where every ray of that trace gives a sample: a trace that samples fewer leaves it disabled for another 32.
const PROBE_RETEST_CLASSES: u32 = 4u;
// A class alone gives each slot a Probe of its own.
const_assert PROBE_COUNT / PROBE_RETEST_CLASSES >= PROBES_PER_FRAME;

// A filled Probe with fewer updates since it entered goes young first.
const PROBE_YOUNG_UPDATES: u32 = 4u;
const_assert PROBE_YOUNG_UPDATES <= PROBE_RELOCATION_ITERATIONS;

struct BlockCounts {
    first: u32,
    young: u32,
    selected: u32,
    selected_before_next: u32,
    disabled: u32,
    moved: u32,
}

var<workgroup> block_counts: array<BlockCounts, PROBE_SCHEDULE_BLOCKS>;

// The word of a Probe of the Cascade the frame updates. One that has not been updated since it entered the
// Cascade is empty and unmoved, whatever the last one stored there.
fn probe_word_at(probe_index: u32) -> u32 {
    let cascade = probe_update.updated_cascade;
    let probe = probe_stored_at(probe_at(probe_index), probe_cascades[cascade].scroll);
    let filled = probe_filled(probe, probe_cascades[cascade].filled_first, probe_cascades[cascade].filled_end);
    return select(0u, probe_states[probe_index], filled);
}

fn probe_state(probe_index: u32) -> u32 {
    return probe_state_of(probe_word_at(probe_index));
}

fn is_selected(probe_index: u32) -> bool {
    return probe_state(probe_index) != PROBE_DISABLED
        || probe_index % PROBE_RETEST_CLASSES == probe_update.cycle % PROBE_RETEST_CLASSES;
}

// With entering first, a Probe not filled takes a slot before the selected ones.
fn goes_first(probe_index: u32) -> bool {
    if probe_update.entering_first == 0u {
        return false;
    }
    let cascade = probe_update.updated_cascade;
    let probe = probe_stored_at(probe_at(probe_index), probe_cascades[cascade].scroll);
    return !probe_filled(probe, probe_cascades[cascade].filled_first, probe_cascades[cascade].filled_end);
}

// With young first, a filled Probe of few updates takes a slot after those that go first.
fn goes_young(probe_index: u32) -> bool {
    if probe_update.young_first == 0u {
        return false;
    }
    let word = probe_word_at(probe_index);
    let state = probe_state_of(word);
    return (state == PROBE_FILLING || state == PROBE_FILLED) && probe_iterations_of(word) < PROBE_YOUNG_UPDATES;
}

// Gives the frame's slots to the selected Probes of the Cascade it updates in index order, from the Probe
// after the last slot's of the frame that updated that Cascade before.
@compute @workgroup_size(PROBE_SCHEDULE_BLOCKS)
fn schedule_probes(@builtin(local_invocation_index) block: u32) {
    let cascade = probe_update.updated_cascade;
    let first_probe = cascade * PROBE_COUNT + block * PROBES_PER_BLOCK;
    let end_probe = first_probe + PROBES_PER_BLOCK;
    var counts = BlockCounts(0u, 0u, 0u, 0u, 0u, 0u);
    for (var probe_index = first_probe; probe_index < end_probe; probe_index++) {
        let first = goes_first(probe_index);
        let young = !first && goes_young(probe_index);
        let selected = is_selected(probe_index) && !first && !young;
        counts.first += u32(first);
        counts.young += u32(young);
        counts.selected += u32(selected);
        counts.selected_before_next += u32(selected && probe_index < probe_schedule.next_probes[cascade]);
        counts.disabled += u32(probe_state(probe_index) == PROBE_DISABLED);
        counts.moved += u32(any(probe_moved_by(probe_word_at(probe_index)) != vec3<f32>(0.0)));
    }
    block_counts[block] = counts;
    workgroupBarrier();
    storageBarrier();

    var selected_before_block = 0u;
    var first_before_block = 0u;
    var young_before_block = 0u;
    var total = BlockCounts(0u, 0u, 0u, 0u, 0u, 0u);
    for (var other = 0u; other < PROBE_SCHEDULE_BLOCKS; other++) {
        selected_before_block += select(0u, block_counts[other].selected, other < block);
        first_before_block += select(0u, block_counts[other].first, other < block);
        young_before_block += select(0u, block_counts[other].young, other < block);
        total.first += block_counts[other].first;
        total.young += block_counts[other].young;
        total.selected += block_counts[other].selected;
        total.selected_before_next += block_counts[other].selected_before_next;
        total.disabled += block_counts[other].disabled;
        total.moved += block_counts[other].moved;
    }
    var rank = selected_before_block;
    var first_rank = first_before_block;
    var young_rank = total.first + young_before_block;
    for (var probe_index = first_probe; probe_index < end_probe; probe_index++) {
        if goes_first(probe_index) {
            if first_rank < PROBES_PER_FRAME {
                probe_schedule.slots[first_rank] = probe_index;
            }
            first_rank++;
            continue;
        }
        if goes_young(probe_index) {
            if young_rank < PROBES_PER_FRAME {
                probe_schedule.slots[young_rank] = probe_index;
            }
            young_rank++;
            continue;
        }
        if !is_selected(probe_index) {
            continue;
        }
        let slot = total.first + total.young + (rank + total.selected - total.selected_before_next) % total.selected;
        rank++;
        if slot < PROBES_PER_FRAME {
            probe_schedule.slots[slot] = probe_index;
        }
        if slot == PROBES_PER_FRAME - 1u {
            probe_schedule.next_probes[cascade] = probe_index + 1u;
        }
    }
    if block == 0u {
        probe_update_counts.probes_disabled = total.disabled;
        probe_update_counts.probes_moved = total.moved;
    }
}

// Until it has had PROBE_RELOCATION_ITERATIONS, each update of a Probe moves it as its rays' static hits say.
@compute @workgroup_size(PROBE_TRACE_WORKGROUP_SIZE)
fn classify_probes(@builtin(global_invocation_id) invocation: vec3<u32>) {
    let slot = invocation.x;
    var sampled = 0u;
    var back_faces = 0u;
    var static_back_faces = 0u;
    var closest_back = ProbeFace(vec3<f32>(0.0), PROBE_MISS);
    var closest_front = ProbeFace(vec3<f32>(0.0), PROBE_MISS);
    for (var ray = 0u; ray < PROBE_RAYS; ray++) {
        let signed_distance = probe_rays[slot * PROBE_RAYS + ray].w;
        let hit = abs(signed_distance) < PROBE_MISS;
        sampled += u32(signed_distance != NO_SAMPLE);
        back_faces += u32(signed_distance < 0.0);
        if !hit || (bitcast<u32>(signed_distance) & 1u) != 0u {
            continue;
        }
        let face = ProbeFace(probe_ray_directions[ray].xyz, abs(signed_distance));
        if signed_distance < 0.0 {
            static_back_faces++;
            if face.distance < closest_back.distance {
                closest_back = face;
            }
            continue;
        }
        if face.distance < closest_front.distance {
            closest_front = face;
        }
    }
    // A miss, and a front face past PROBE_DEPTH_LIMIT_SPACINGS, lie at that limit, so geometry streamed in farther
    // off moves no Probe; of the faces as far, the farthest is the one that faces the closest least.
    var farthest_front = ProbeFace(vec3<f32>(0.0), 0.0);
    for (var ray = 0u; ray < PROBE_RAYS; ray++) {
        let signed_distance = probe_rays[slot * PROBE_RAYS + ray].w;
        let face = ProbeFace(probe_ray_directions[ray].xyz, min(signed_distance, PROBE_DEPTH_LIMIT_SPACINGS));
        let dynamic = signed_distance < PROBE_MISS && (bitcast<u32>(signed_distance) & 1u) != 0u;
        let farther = face.distance > farthest_front.distance
            || (face.distance == farthest_front.distance
                && dot(face.direction - farthest_front.direction, closest_front.direction) < 0.0);
        if signed_distance >= 0.0 && signed_distance != NO_SAMPLE && !dynamic && farther {
            farthest_front = face;
        }
    }
    let probe_index = probe_schedule.slots[slot];
    let word = probe_word_at(probe_index);
    let iterations = probe_iterations_of(word);
    var moved = probe_moved_by(word);
    if iterations < PROBE_RELOCATION_ITERATIONS {
        moved = relocated_offset(moved, sampled, static_back_faces, closest_back, closest_front, farthest_front);
    }
    let state = probe_state_after(probe_state_of(word), sampled, back_faces);
    probe_states[probe_index] = probe_word(state, min(iterations + 1u, PROBE_RELOCATION_ITERATIONS), moved);
}
