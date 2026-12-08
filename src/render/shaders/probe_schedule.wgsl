const PROBE_SCHEDULE_BLOCKS: u32 = 256u;
const PROBES_PER_BLOCK: u32 = PROBE_COUNT / PROBE_SCHEDULE_BLOCKS;
const_assert PROBE_COUNT % PROBE_SCHEDULE_BLOCKS == 0u;

// A disabled Probe is traced in one cycle of this many, so within 39 of its Cascade's updates of leaving geometry
// where every ray of that trace gives a sample: a trace that samples fewer leaves it disabled for another 32.
const PROBE_RETEST_CLASSES: u32 = 4u;
// A class alone gives each slot a Probe of its own.
const_assert PROBE_COUNT / PROBE_RETEST_CLASSES >= PROBES_PER_FRAME;

struct BlockCounts {
    selected: u32,
    selected_before_next: u32,
    disabled: u32,
}

var<workgroup> block_counts: array<BlockCounts, PROBE_SCHEDULE_BLOCKS>;

// The state of a Probe of the Cascade the frame updates. One that has not been updated since it entered the
// Cascade is empty, whatever the last one stored there.
fn probe_state(probe_index: u32) -> u32 {
    let cascade = probe_update.updated_cascade;
    let probe = probe_stored_at(probe_at(probe_index), probe_cascades[cascade].scroll);
    let filled = probe_filled(probe, probe_cascades[cascade].filled_first, probe_cascades[cascade].filled_end);
    return select(PROBE_EMPTY, probe_states[probe_index], filled);
}

fn is_selected(probe_index: u32) -> bool {
    return probe_state(probe_index) != PROBE_DISABLED
        || probe_index % PROBE_RETEST_CLASSES == probe_update.cycle % PROBE_RETEST_CLASSES;
}

// Gives the frame's slots to the selected Probes of the Cascade it updates in index order, from the Probe
// after the last slot's of the frame that updated that Cascade before.
@compute @workgroup_size(PROBE_SCHEDULE_BLOCKS)
fn schedule_probes(@builtin(local_invocation_index) block: u32) {
    let cascade = probe_update.updated_cascade;
    let first_probe = cascade * PROBE_COUNT + block * PROBES_PER_BLOCK;
    let end_probe = first_probe + PROBES_PER_BLOCK;
    var counts = BlockCounts(0u, 0u, 0u);
    for (var probe_index = first_probe; probe_index < end_probe; probe_index++) {
        let selected = is_selected(probe_index);
        counts.selected += u32(selected);
        counts.selected_before_next += u32(selected && probe_index < probe_schedule.next_probes[cascade]);
        counts.disabled += u32(probe_state(probe_index) == PROBE_DISABLED);
    }
    block_counts[block] = counts;
    workgroupBarrier();
    storageBarrier();

    var selected_before_block = 0u;
    var total = BlockCounts(0u, 0u, 0u);
    for (var other = 0u; other < PROBE_SCHEDULE_BLOCKS; other++) {
        selected_before_block += select(0u, block_counts[other].selected, other < block);
        total.selected += block_counts[other].selected;
        total.selected_before_next += block_counts[other].selected_before_next;
        total.disabled += block_counts[other].disabled;
    }
    var rank = selected_before_block;
    for (var probe_index = first_probe; probe_index < end_probe; probe_index++) {
        if !is_selected(probe_index) {
            continue;
        }
        let slot = (rank + total.selected - total.selected_before_next) % total.selected;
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
    }
}

@compute @workgroup_size(PROBE_TRACE_WORKGROUP_SIZE)
fn classify_probes(@builtin(global_invocation_id) invocation: vec3<u32>) {
    let slot = invocation.x;
    var sampled = 0u;
    var back_faces = 0u;
    for (var ray = 0u; ray < PROBE_RAYS; ray++) {
        let signed_distance = probe_rays[slot * PROBE_RAYS + ray].w;
        sampled += u32(signed_distance != NO_SAMPLE);
        back_faces += u32(signed_distance < 0.0);
    }
    let probe_index = probe_schedule.slots[slot];
    probe_states[probe_index] = probe_state_after(probe_state(probe_index), sampled, back_faces);
}
