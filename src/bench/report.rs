//! The markdown tables PRs and `docs/performance.md` quote from bench
//! results, so no figure is retyped by hand.

use std::fmt::Write;

use crate::render::acceleration_structures::DYNAMIC_TLAS_BUILD;
use crate::stats::GpuMemoryKind;

use super::{
    BudgetMetric, BudgetRule, Budgets, Counter, Measurements, Spread, Statistic, Traversal,
    compared_counters, compares_counter_frames, ensure_comparable,
};

/// `current`'s times and counters, its aliasing among them when it was
/// measured, as markdown tables, each against its `baseline`, when there is
/// one, and the Budgets. Times compare only with a Baseline of as many
/// frames on the same adapter, whatever its backend, though `compare` also
/// requires the backend, each pass with the Baseline's pass of its name; both
/// culling phases' per-slot stages show their guard in the Budget column; counters compare
/// as `compare` reads them. A run whose measured frames streamed also shows
/// what they streamed: Late Chunks, Late Far proxies, late mips, Chunks loaded, the Fast
/// travel's hold, the frames until traced and the longest wait on BLAS
/// compaction, or none. A run with the Probes on also shows its GPU frame
/// with their update frozen and the difference of the two medians, the
/// update's cost. A Baseline of another scene, profile, size or counter
/// frames is refused.
pub fn report(
    current: &Measurements,
    baseline: Option<&Measurements>,
    budgets: &Budgets,
) -> anyhow::Result<String> {
    if let Some(baseline) = baseline {
        ensure_comparable(current, baseline)?;
    }
    let times_baseline = baseline.filter(|baseline| {
        (&baseline.adapter, baseline.measured_frames) == (&current.adapter, current.measured_frames)
    });
    let mut report = format!(
        "**{}** on {}, {}, {}x{}, {} measured frames",
        current.scene,
        current.adapter,
        current.profile,
        current.width,
        current.height,
        current.measured_frames
    );
    if let Some(baseline) = baseline {
        if times_baseline.is_none() {
            write!(
                report,
                "; its Baseline measured {} frames on {}, so times compare with none",
                baseline.measured_frames, baseline.adapter
            )?;
        }
        if compares_counter_frames(current, baseline) {
            write!(
                report,
                "; counters of frames {:?}",
                current.counter_frames.frames
            )?;
        }
    }

    report.push_str(
        "\n\n| Time, µs | Median | p95 | p99 | Maximum | Baseline median | Baseline p95 | Δ median | Ratio | Budget |\n\
         |---|---:|---:|---:|---:|---:|---:|---:|---:|---:|\n",
    );
    let frame_times = [
        (
            "CPU frame",
            current.cpu_frame_microseconds,
            times_baseline.map(|baseline| baseline.cpu_frame_microseconds),
            Some(BudgetMetric::CpuFrame),
        ),
        (
            "Dynamic TLAS, CPU",
            current.dynamic_tlas_cpu_microseconds,
            times_baseline.map(|baseline| baseline.dynamic_tlas_cpu_microseconds),
            Some(BudgetMetric::DynamicTlasCpu),
        ),
        (
            "GPU frame",
            current.gpu_frame_microseconds,
            times_baseline.map(|baseline| baseline.gpu_frame_microseconds),
            Some(BudgetMetric::GpuFrame),
        ),
        (
            "Gate, rays off",
            current.gate_microseconds,
            times_baseline.map(|baseline| baseline.gate_microseconds),
            Some(BudgetMetric::Gate),
        ),
        (
            "Shadow-ray time",
            current.shadow_ray_microseconds,
            times_baseline.map(|baseline| baseline.shadow_ray_microseconds),
            None,
        ),
    ];
    let contact_term = current.contact_term_microseconds.map(|time| {
        let baseline_time = times_baseline.and_then(|baseline| baseline.contact_term_microseconds);
        ("Contact term".to_owned(), time, baseline_time, None)
    });
    let culling_per_slot = current.culling_per_slot_microseconds.map(|time| {
        let baseline_time =
            times_baseline.and_then(|baseline| baseline.culling_per_slot_microseconds);
        (
            "Culling, per-slot stages".to_owned(),
            time,
            baseline_time,
            Some(BudgetMetric::CullingPerSlot),
        )
    });
    let pass_times = current.gpu_pass_microseconds.iter().map(|(pass, &time)| {
        let baseline_time = times_baseline
            .and_then(|baseline| baseline.gpu_pass_microseconds.get(pass))
            .copied();
        let metric = (pass == DYNAMIC_TLAS_BUILD).then_some(BudgetMetric::DynamicTlasGpu);
        (format!("`{pass}`"), time, baseline_time, metric)
    });
    let blas_compaction = current.blas_compaction_microseconds.map(|time| {
        let baseline_time =
            times_baseline.and_then(|baseline| baseline.blas_compaction_microseconds);
        ("BLAS compaction".to_owned(), time, baseline_time, None)
    });
    let times = frame_times
        .map(|(name, time, baseline_time, metric)| (name.to_owned(), time, baseline_time, metric))
        .into_iter()
        .chain(contact_term)
        .chain(culling_per_slot)
        .chain(blas_compaction)
        .chain(pass_times);
    let mut clauses = Vec::new();
    for (name, time, baseline_time, metric) in times {
        let compared = match baseline_time {
            Some(Spread { median, p95, .. }) => [
                grouped(median, 1),
                grouped(p95, 1),
                signed(time.median - median, 1),
                ratio(time.median, median),
            ],
            None => std::array::from_fn(|_| "—".to_owned()),
        };
        let [baseline_median, baseline_p95, delta, ratio_text] = compared;
        let [p99, maximum] = [time.p99, time.maximum]
            .map(|value| value.map_or("—".to_owned(), |value| grouped(value, 1)));
        let rules = || BudgetRule::all().filter(|rule| Some(rule.metric) == metric);
        let median_rule = rules().find(|rule| rule.statistic == Statistic::Median);
        writeln!(
            report,
            "| {name} | {} | {} | {p99} | {maximum} | {baseline_median} | {baseline_p95} | {delta} | {ratio_text} | {} |",
            grouped(time.median, 1),
            grouped(time.p95, 1),
            median_rule.map_or("—".to_owned(), |rule| grouped(rule.bound(budgets), 1))
        )?;
        let Some(median_rule) = median_rule else {
            continue;
        };
        let (maximums, others): (Vec<_>, Vec<_>) =
            rules().partition(|rule| rule.statistic == Statistic::Maximum);
        let statistics: Vec<_> = others.iter().map(|rule| rule.statistic.name()).collect();
        let mut clause = format!("{name} at its {}", listed(&statistics));
        for rule in maximums {
            let bound = grouped(rule.bound(budgets), 1);
            write!(clause, " (its maximum answers to {bound} µs)")?;
        }
        if median_rule.is_guard() {
            clause.push_str(", as a guard");
        }
        clauses.push(clause);
    }

    writeln!(report, "\nThe Budget column bounds {}.", clauses.join("; "))?;

    if let Some(wait) = current.lit_pass_wait_microseconds {
        report.push_str(
            "\n| Gate, rays off, µs | Median | p95 |\n\
             |---|---:|---:|\n",
        );
        let passes = current
            .gate_pass_microseconds
            .iter()
            .map(|(pass, &time)| (format!("`{pass}`"), time));
        let lines = passes.chain([("Lit pass's wait".to_owned(), wait)]);
        let mut sum = 0.0;
        for (name, time) in lines {
            sum += time.median;
            writeln!(
                report,
                "| {name} | {} | {} |",
                grouped(time.median, 1),
                grouped(time.p95, 1)
            )?;
        }
        let gate = current.gate_microseconds;
        writeln!(report, "| Their medians' sum | {} | — |", grouped(sum, 1))?;
        writeln!(
            report,
            "| Gate | {} | {} |",
            grouped(gate.median, 1),
            grouped(gate.p95, 1)
        )?;
    }

    if let Some(frozen) = current.frozen_probes_gpu_frame_microseconds {
        let updating = current.gpu_frame_microseconds;
        report.push_str(
            "\n| Probe update, µs | Median | p95 |\n\
             |---|---:|---:|\n",
        );
        for (name, time) in [("updating", updating), ("frozen", frozen)] {
            writeln!(
                report,
                "| GPU frame, {name} | {} | {} |",
                grouped(time.median, 1),
                grouped(time.p95, 1)
            )?;
        }
        writeln!(
            report,
            "| Their medians' difference | {} | — |",
            signed(updating.median - frozen.median, 1)
        )?;
    }

    report.push_str(
        "\n| Counter | Value | Baseline | Δ | Ratio | Budget |\n\
         |---|---:|---:|---:|---:|---:|\n",
    );
    let (counters, baseline_counters) = match baseline {
        Some(baseline) => {
            let (counters, baseline_counters) = compared_counters(current, baseline);
            (counters, Some(baseline_counters))
        }
        None => (current.counters, None),
    };
    let baseline_values = baseline_counters.map_or([None; Counter::COUNT], |baseline_counters| {
        Counter::ALL.map(|counter| Some(baseline_counters[counter]))
    });
    let baseline_aliasing = baseline.and_then(|baseline| baseline.aliasing);
    let aliasing = current.aliasing.iter().flat_map(|aliasing| {
        let baseline_values = baseline_aliasing.map_or([None; 2], |baseline_aliasing| {
            baseline_aliasing.named().map(|(_, value)| Some(value))
        });
        aliasing.named().into_iter().zip(baseline_values)
    });
    let rows = (Counter::ALL.into_iter())
        .map(|counter| (counter.name(), counters[counter]))
        .zip(baseline_values);
    for ((counter, value), baseline_value) in rows.chain(aliasing) {
        let value = value as f64;
        let [baseline_value, delta, ratio_text] = match baseline_value {
            Some(baseline_value) => {
                let baseline_value = baseline_value as f64;
                [
                    grouped(baseline_value, 0),
                    signed(value - baseline_value, 0),
                    ratio(value, baseline_value),
                ]
            }
            None => std::array::from_fn(|_| "—".to_owned()),
        };
        let budget = BudgetRule::all()
            .find(|rule| rule.metric.name() == counter)
            .map_or("—".to_owned(), |rule| grouped(rule.bound(budgets), 0));
        writeln!(
            report,
            "| `{counter}` | {} | {baseline_value} | {delta} | {ratio_text} | {budget} |",
            grouped(value, 0)
        )?;
    }

    let streamed = &current.counters;
    if streamed.streamed() {
        report.push_str(
            "\n| Streamed, measured frames | Value |\n\
             |---|---:|\n",
        );
        let (hold, fill) = (current.fast_travel_hold, current.far_field_fill);
        let rows = [
            ("Late Chunks", Some(streamed[Counter::LateChunks] as f64), 0),
            (
                "Late Far proxies",
                Some(streamed[Counter::LateFarProxies] as f64),
                0,
            ),
            ("Late mips", Some(streamed[Counter::LateMips] as f64), 0),
            (
                "Chunks loaded",
                Some(streamed[Counter::ChunksLoaded] as f64),
                0,
            ),
            (
                "Fast-travel hold, ms",
                hold.map(|hold| hold.milliseconds),
                1,
            ),
            (
                "Fast-travel hold, frames",
                hold.map(|hold| f64::from(hold.frames)),
                0,
            ),
            ("Far-field fill, ms", fill.map(|fill| fill.milliseconds), 1),
            (
                "Far-field fill, frames",
                fill.map(|fill| f64::from(fill.frames)),
                0,
            ),
            (
                "Frames until traced, most",
                current.frames_until_traced.map(f64::from),
                0,
            ),
        ];
        for (name, value, decimals) in rows {
            let value = value.map_or("—".to_owned(), |value| grouped(value, decimals));
            writeln!(report, "| {name} | {value} |")?;
        }
        let compaction = (current.blas_compaction_microseconds)
            .and_then(|waits| waits.maximum)
            .map_or("none".to_owned(), |most| grouped(most, 1));
        writeln!(report, "| BLAS compaction, most µs | {compaction} |")?;
    }
    Ok(report)
}

/// `value` to `decimals` places, its whole part in groups of three digits
/// (`4,208.6`), and a minus sign only when a digit it shows is nonzero.
pub(crate) fn grouped(value: f64, decimals: usize) -> String {
    let digits = format!("{:.decimals$}", value.abs());
    let (whole, fraction) = digits.split_at(digits.find('.').unwrap_or(digits.len()));
    let mut text = String::new();
    if value < 0.0 && digits.bytes().any(|digit| matches!(digit, b'1'..=b'9')) {
        text.push('-');
    }
    for (index, digit) in whole.chars().enumerate() {
        if index > 0 && (whole.len() - index) % 3 == 0 {
            text.push(',');
        }
        text.push(digit);
    }
    text + fraction
}

fn listed(words: &[&str]) -> String {
    match words.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        _ => words.concat(),
    }
}

/// `grouped`, with a plus sign unless it shows a minus.
fn signed(value: f64, decimals: usize) -> String {
    let text = grouped(value, decimals);
    if text.starts_with('-') {
        text
    } else {
        format!("+{text}")
    }
}

/// `current` over `baseline` to three places, or a dash over a Baseline at
/// or below zero, where a ratio means nothing.
fn ratio(current: f64, baseline: f64) -> String {
    if baseline <= 0.0 {
        "—".to_owned()
    } else {
        format!("{:.3}", current / baseline)
    }
}

/// The Traversal as markdown tables, each kind of GPU memory's peak beside
/// its checked-in Budget, for the PR or milestone they are pasted on.
impl std::fmt::Display for Traversal {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        writeln!(
            formatter,
            "**world** traversal, {} frames: a side, the diagonal and a Fast travel at 50 m/s\n",
            self.frames
        )?;
        writeln!(formatter, "| Traversal | Value |\n|---|---:|")?;
        let (cpu, gpu) = (self.cpu_frame_microseconds, self.gpu_frame_microseconds);
        let (hold, fill) = (self.fast_travel_hold, self.far_field_fill);
        let rows = [
            ("CPU frame p99, µs", cpu.p99, 1),
            ("CPU frame maximum, µs", cpu.maximum, 1),
            ("GPU frame p99, µs", gpu.p99, 1),
            ("GPU frame maximum, µs", gpu.maximum, 1),
            ("Late Chunks", Some(self.late_chunks as f64), 0),
            ("Late Far proxies", Some(self.late_far_proxies as f64), 0),
            ("Late mips", Some(self.late_mips as f64), 0),
            (
                "Peak GPU memory, bytes",
                Some(self.peak_gpu_memory_bytes as f64),
                0,
            ),
            ("Meshes refused", Some(self.meshes_refused as f64), 0),
            ("Materials refused", Some(self.materials_refused as f64), 0),
            ("Textures refused", Some(self.textures_refused as f64), 0),
            (
                "Renderables refused, most in a frame",
                Some(self.renderables_refused as f64),
                0,
            ),
            (
                "Lights refused, most in a frame",
                Some(self.lights_refused as f64),
                0,
            ),
            ("Chunks not loaded", Some(self.chunks_not_loaded as f64), 0),
            (
                "Fast-travel hold, ms",
                hold.map(|hold| hold.milliseconds),
                1,
            ),
            (
                "Fast-travel hold, frames",
                hold.map(|hold| f64::from(hold.frames)),
                0,
            ),
            ("Far-field fill, ms", fill.map(|fill| fill.milliseconds), 1),
            (
                "Far-field fill, frames",
                fill.map(|fill| f64::from(fill.frames)),
                0,
            ),
            (
                "Probes' fill, ms",
                self.probes_fill.map(|fill| fill.milliseconds),
                1,
            ),
            (
                "Probes' fill, frames",
                self.probes_fill.map(|fill| f64::from(fill.frames)),
                0,
            ),
            (
                "Frames drawn with unfilled Probes",
                Some(self.frames_drawn_with_unfilled_probes as f64),
                0,
            ),
            (
                "Frames until traced, most",
                self.frames_until_traced.map(f64::from),
                0,
            ),
        ];
        for (name, value, decimals) in rows {
            let value = value.map_or("—".to_owned(), |value| grouped(value, decimals));
            writeln!(formatter, "| {name} | {value} |")?;
        }
        writeln!(
            formatter,
            "\n| GPU memory kind | Peak, bytes | Budget, bytes |\n|---|---:|---:|"
        )?;
        let budgets = Budgets::checked_in().gpu_memory_bytes_by_kind;
        for (kind, peak) in GpuMemoryKind::ALL
            .into_iter()
            .zip(self.peak_gpu_memory_bytes_by_kind)
        {
            let budget = budgets.of(kind);
            writeln!(
                formatter,
                "| {} | {} | {} |",
                kind.name(),
                grouped(peak as f64, 0),
                grouped(budget as f64, 0)
            )?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::bench::{Aliasing, CounterFrames, Counters, FastTravelSpan, Spread};
    use crate::stats::GpuMemoryBudgets;

    fn current_counters() -> Counters {
        Counters::from_iter([
            (Counter::DrawCalls, 4),
            (Counter::InstancesDrawn, 11),
            (Counter::TrianglesDrawn, 256_938),
            (Counter::UploadedBytes, 384),
            (Counter::GpuMemoryBytes, 536_471_449),
            (Counter::ArenaBytesInUse, 844_804),
            (Counter::HeapAllocations, 326),
            (Counter::ShadowMaskLightsOverflowed, 3),
            (Counter::InstanceSlotsInUse, 11),
        ])
    }

    const BUDGETS: Budgets = Budgets {
        cpu_frame_microseconds: 6000.0,
        gpu_frame_microseconds: 12000.0,
        gate_microseconds: 6000.0,
        dynamic_tlas_cpu_microseconds: 1100.0,
        dynamic_tlas_gpu_microseconds: 1000.0,
        culling_per_slot_microseconds: 1000.0,
        maximum_frame_microseconds: 16_667.0,
        gpu_memory_bytes: 8_000_000_000,
        gpu_memory_bytes_by_kind: GpuMemoryBudgets::each(1 << 30),
    };

    fn spread(median: f64, p95: f64) -> Spread {
        Spread {
            median,
            p95,
            p99: None,
            maximum: None,
        }
    }

    fn tailed(median: f64, p95: f64, p99: f64, maximum: f64) -> Spread {
        Spread {
            p99: Some(p99),
            maximum: Some(maximum),
            ..spread(median, p95)
        }
    }

    fn measurements(
        cpu: Spread,
        gpu: Spread,
        gate: Spread,
        passes: [(&str, Spread); 3],
        counters: Counters,
    ) -> Measurements {
        Measurements {
            scene: "helmet".to_owned(),
            adapter: "Apple M4 Pro".to_owned(),
            backend: "metal".to_owned(),
            profile: "release".to_owned(),
            width: 2560,
            height: 1440,
            measured_frames: 1800,
            cpu_frame_microseconds: cpu,
            dynamic_tlas_cpu_microseconds: spread(0.0, 0.1),
            gpu_frame_microseconds: gpu,
            gate_microseconds: gate,
            shadow_ray_microseconds: spread(-3.2, 40.5),
            contact_term_microseconds: Some(spread(610.0, 640.0)),
            frozen_probes_gpu_frame_microseconds: None,
            lit_pass_wait_microseconds: None,
            gate_pass_microseconds: BTreeMap::new(),
            culling_per_slot_microseconds: None,
            cpu_time_microseconds: BTreeMap::new(),
            cpu_frame_hitches: None,
            gpu_frame_hitches: None,
            gpu_memory_bytes_by_kind: BTreeMap::new(),
            gpu_pass_microseconds: passes
                .into_iter()
                .map(|(pass, time)| (pass.to_owned(), time))
                .collect(),
            counters,
            counter_frames: CounterFrames {
                frames: 8..72,
                counters,
            },
            fast_travel_hold: None,
            far_field_fill: None,
            frames_until_traced: None,
            blas_compaction_microseconds: None,
            aliasing: None,
            provenance: None,
        }
    }

    /// With the gate's lines, which its Baseline, recorded before results
    /// carried them, lacks.
    fn current() -> Measurements {
        Measurements {
            lit_pass_wait_microseconds: Some(spread(1204.5, 1391.0)),
            culling_per_slot_microseconds: Some(tailed(41.2, 44.0, 47.5, 96.3)),
            gate_pass_microseconds: [
                ("culling_phase_one_slots", spread(170.1, 175.0)),
                ("lit_pass", spread(1575.4, 1600.2)),
            ]
            .into_iter()
            .map(|(pass, time)| (pass.to_owned(), time))
            .collect(),
            ..measurements(
                tailed(190.0, 262.3, 301.9, 1250.0),
                tailed(4208.6, 5204.5, 5390.2, 17_001.5),
                tailed(2950.0, 3010.4, 3044.0, 3521.7),
                [
                    ("culling_phase_one_slots", spread(166.3, 169.8)),
                    ("dynamic_tlas_build", spread(48.7, 462.9)),
                    ("lit_pass", spread(755.8, 768.1)),
                ],
                current_counters(),
            )
        }
    }

    fn baseline() -> Measurements {
        measurements(
            spread(200.0, 250.0),
            spread(4000.0, 5000.0),
            spread(3000.0, 3100.0),
            [
                ("culling_phase_one_slots", spread(160.0, 170.0)),
                ("dynamic_tlas_build", spread(50.0, 400.0)),
                ("lit_pass", spread(800.0, 810.0)),
            ],
            {
                let mut counters = current_counters();
                counters[Counter::GpuMemoryBytes] = 536_000_000;
                counters[Counter::HeapAllocations] = 300;
                counters
            },
        )
    }

    #[test]
    fn a_run_renders_against_its_baseline_and_the_budgets() {
        let report = report(&current(), Some(&baseline()), &BUDGETS).expect("comparable");
        assert_eq!(
            report,
            "\
**helmet** on Apple M4 Pro, release, 2560x1440, 1800 measured frames

| Time, µs | Median | p95 | p99 | Maximum | Baseline median | Baseline p95 | Δ median | Ratio | Budget |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| CPU frame | 190.0 | 262.3 | 301.9 | 1,250.0 | 200.0 | 250.0 | -10.0 | 0.950 | 6,000.0 |
| Dynamic TLAS, CPU | 0.0 | 0.1 | — | — | 0.0 | 0.1 | +0.0 | — | 1,100.0 |
| GPU frame | 4,208.6 | 5,204.5 | 5,390.2 | 17,001.5 | 4,000.0 | 5,000.0 | +208.6 | 1.052 | 12,000.0 |
| Gate, rays off | 2,950.0 | 3,010.4 | 3,044.0 | 3,521.7 | 3,000.0 | 3,100.0 | -50.0 | 0.983 | 6,000.0 |
| Shadow-ray time | -3.2 | 40.5 | — | — | -3.2 | 40.5 | +0.0 | — | — |
| Contact term | 610.0 | 640.0 | — | — | 610.0 | 640.0 | +0.0 | 1.000 | — |
| Culling, per-slot stages | 41.2 | 44.0 | 47.5 | 96.3 | — | — | — | — | 1,000.0 |
| `culling_phase_one_slots` | 166.3 | 169.8 | — | — | 160.0 | 170.0 | +6.3 | 1.039 | — |
| `dynamic_tlas_build` | 48.7 | 462.9 | — | — | 50.0 | 400.0 | -1.3 | 0.974 | 1,000.0 |
| `lit_pass` | 755.8 | 768.1 | — | — | 800.0 | 810.0 | -44.2 | 0.945 | — |

The Budget column bounds CPU frame at its median, p95 and p99 (its maximum answers to 16,667.0 µs); Dynamic TLAS, CPU at its median; GPU frame at its median and p99 (its maximum answers to 16,667.0 µs); Gate, rays off at its median and p99; Culling, per-slot stages at its median, as a guard; `dynamic_tlas_build` at its median.

| Gate, rays off, µs | Median | p95 |
|---|---:|---:|
| `culling_phase_one_slots` | 170.1 | 175.0 |
| `lit_pass` | 1,575.4 | 1,600.2 |
| Lit pass's wait | 1,204.5 | 1,391.0 |
| Their medians' sum | 2,950.0 | — |
| Gate | 2,950.0 | 3,010.4 |

| Counter | Value | Baseline | Δ | Ratio | Budget |
|---|---:|---:|---:|---:|---:|
| `draw_calls` | 4 | 4 | +0 | 1.000 | — |
| `instances_drawn` | 11 | 11 | +0 | 1.000 | — |
| `triangles_drawn` | 256,938 | 256,938 | +0 | 1.000 | — |
| `instances_overflowed` | 0 | 0 | +0 | — | — |
| `uploaded_bytes` | 384 | 384 | +0 | 1.000 | — |
| `gpu_memory_bytes` | 536,471,449 | 536,000,000 | +471,449 | 1.001 | 8,000,000,000 |
| `arena_bytes_in_use` | 844,804 | 844,804 | +0 | 1.000 | — |
| `heap_allocations` | 326 | 300 | +26 | 1.087 | — |
| `renderables_refused` | 0 | 0 | +0 | — | — |
| `lights_overflowed` | 0 | 0 | +0 | — | — |
| `static_instances_left_out` | 0 | 0 | +0 | — | — |
| `moving_instances_left_out` | 0 | 0 | +0 | — | — |
| `bends_left_out` | 0 | 0 | +0 | — | — |
| `froxel_lights_overflowed` | 0 | 0 | +0 | — | — |
| `shadow_mask_lights_overflowed` | 3 | 3 | +0 | 1.000 | — |
| `late_chunks` | 0 | 0 | +0 | — | — |
| `late_far_proxies` | 0 | 0 | +0 | — | — |
| `chunks_loaded` | 0 | 0 | +0 | — | — |
| `chunks_unloaded` | 0 | 0 | +0 | — | — |
| `bytes_read` | 0 | 0 | +0 | — | — |
| `pool_entries_freed` | 0 | 0 | +0 | — | — |
| `late_mips` | 0 | 0 | +0 | — | — |
| `tlas_build_allocations` | 0 | 0 | +0 | — | — |
| `instance_slots_in_use` | 11 | 11 | +0 | 1.000 | — |
| `meshes_refused` | 0 | 0 | +0 | — | — |
| `materials_refused` | 0 | 0 | +0 | — | — |
| `textures_refused` | 0 | 0 | +0 | — | — |
| `chunks_not_loaded` | 0 | 0 | +0 | — | — |
| `probes_updated` | 0 | 0 | +0 | — | — |
| `probe_rays_traced` | 0 | 0 | +0 | — | — |
| `probe_hit_lights_overflowed` | 0 | 0 | +0 | — | — |
| `small_static_instances_left_out` | 0 | 0 | +0 | — | — |
"
        );
    }

    /// The rows of `report` that start with `name`'s cell, and its first line.
    fn lines<'a>(report: &'a str, names: &[&str]) -> Vec<&'a str> {
        let rows = report.lines().filter(|line| {
            names
                .iter()
                .any(|name| line.starts_with(&format!("| {name} |")))
        });
        report.lines().take(1).chain(rows).collect()
    }

    #[test]
    fn a_shorter_run_compares_its_counter_frames_and_no_times() {
        let mut shorter = current();
        shorter.measured_frames = 64;
        shorter.counters[Counter::HeapAllocations] = 999;
        shorter.counter_frames.counters[Counter::HeapAllocations] = 310;
        let report = report(&shorter, Some(&baseline()), &BUDGETS).expect("comparable");
        assert_eq!(
            lines(&report, &["CPU frame", "`lit_pass`", "`heap_allocations`"]),
            [
                "**helmet** on Apple M4 Pro, release, 2560x1440, 64 measured frames; its Baseline \
                 measured 1800 frames on Apple M4 Pro, so times compare with none; counters of \
                 frames 8..72",
                "| CPU frame | 190.0 | 262.3 | 301.9 | 1,250.0 | — | — | — | — | 6,000.0 |",
                "| `lit_pass` | 755.8 | 768.1 | — | — | — | — | — | — | — |",
                "| `lit_pass` | 1,575.4 | 1,600.2 |",
                "| `heap_allocations` | 310 | 300 | +10 | 1.033 | — |",
            ]
        );
    }

    #[test]
    fn a_streamed_run_shows_what_it_streamed_and_compares_its_counter_frames() {
        let mut streamed = current();
        streamed.counters[Counter::ChunksLoaded] = 120;
        streamed.counters[Counter::LateMips] = 1234;
        streamed.counters[Counter::LateFarProxies] = 2;
        streamed.counter_frames.counters[Counter::HeapAllocations] = 310;
        streamed.fast_travel_hold = Some(FastTravelSpan {
            milliseconds: 412.34,
            frames: 25,
        });
        streamed.far_field_fill = Some(FastTravelSpan {
            milliseconds: 1_234.56,
            frames: 74,
        });
        streamed.frames_until_traced = Some(3);
        streamed.blas_compaction_microseconds = Some(tailed(850.0, 1900.0, 2400.0, 3100.0));
        let mut baseline_streamed = baseline();
        baseline_streamed.counters[Counter::ChunksLoaded] = 118;
        let report = report(&streamed, Some(&baseline_streamed), &BUDGETS).expect("comparable");
        let names = [
            "BLAS compaction",
            "`heap_allocations`",
            "Late Chunks",
            "Late Far proxies",
            "Late mips",
            "Chunks loaded",
            "Fast-travel hold, ms",
            "Fast-travel hold, frames",
            "Far-field fill, ms",
            "Far-field fill, frames",
            "Frames until traced, most",
            "BLAS compaction, most µs",
        ];
        assert_eq!(
            lines(&report, &names),
            [
                "**helmet** on Apple M4 Pro, release, 2560x1440, 1800 measured frames; counters \
                 of frames 8..72",
                "| BLAS compaction | 850.0 | 1,900.0 | 2,400.0 | 3,100.0 | — | — | — | — | — |",
                "| `heap_allocations` | 310 | 300 | +10 | 1.033 | — |",
                "| Late Chunks | 0 |",
                "| Late Far proxies | 2 |",
                "| Late mips | 1,234 |",
                "| Chunks loaded | 120 |",
                "| Fast-travel hold, ms | 412.3 |",
                "| Fast-travel hold, frames | 25 |",
                "| Far-field fill, ms | 1,234.6 |",
                "| Far-field fill, frames | 74 |",
                "| Frames until traced, most | 3 |",
                "| BLAS compaction, most µs | 3,100.0 |",
            ]
        );
        streamed.blas_compaction_microseconds = None;
        let report = super::report(&streamed, None, &BUDGETS).expect("no Baseline to refuse");
        assert!(report.contains("| BLAS compaction, most µs | none |"));
        let still = super::report(&current(), Some(&baseline()), &BUDGETS).expect("comparable");
        assert!(!still.contains("Late Chunks"));
    }

    #[test]
    fn a_run_without_a_baseline_shows_only_its_own_figures_and_the_budgets() {
        let report = report(&current(), None, &BUDGETS).expect("no Baseline to refuse");
        assert_eq!(
            lines(&report, &["GPU frame", "`gpu_memory_bytes`"]),
            [
                "**helmet** on Apple M4 Pro, release, 2560x1440, 1800 measured frames",
                "| GPU frame | 4,208.6 | 5,204.5 | 5,390.2 | 17,001.5 | — | — | — | — | 12,000.0 |",
                "| `gpu_memory_bytes` | 536,471,449 | — | — | — | 8,000,000,000 |",
            ]
        );
    }

    /// The aliasing counters follow the others, against the Baseline's when
    /// it has them.
    #[test]
    fn aliasing_shows_beside_the_counters() {
        let mut current = current();
        current.aliasing = Some(Aliasing {
            aliasing_rmse: 21_500,
            aliasing_p99: 150_000,
        });
        let mut baseline = baseline();
        baseline.aliasing = Some(Aliasing {
            aliasing_rmse: 20_000,
            aliasing_p99: 150_000,
        });
        let names = ["`heap_allocations`", "`aliasing_rmse`", "`aliasing_p99`"];
        let report = report(&current, Some(&baseline), &BUDGETS).expect("comparable");
        assert_eq!(
            lines(&report, &names)[1..],
            [
                "| `heap_allocations` | 326 | 300 | +26 | 1.087 | — |",
                "| `aliasing_rmse` | 21,500 | 20,000 | +1,500 | 1.075 | — |",
                "| `aliasing_p99` | 150,000 | 150,000 | +0 | 1.000 | — |",
            ]
        );
        baseline.aliasing = None;
        let report = super::report(&current, Some(&baseline), &BUDGETS).expect("comparable");
        assert_eq!(
            lines(&report, &names[1..])[1..],
            [
                "| `aliasing_rmse` | 21,500 | — | — | — | — |",
                "| `aliasing_p99` | 150,000 | — | — | — | — |",
            ]
        );
    }

    #[test]
    fn a_run_with_the_probes_shows_their_update_as_the_frame_it_adds() {
        let mut probes = current();
        probes.frozen_probes_gpu_frame_microseconds = Some(spread(2_708.2, 3_100.0));
        let report = report(&probes, None, &BUDGETS).expect("no Baseline to refuse");
        let names = [
            "GPU frame, updating",
            "GPU frame, frozen",
            "Their medians' difference",
        ];
        assert_eq!(
            lines(&report, &names)[1..],
            [
                "| GPU frame, updating | 4,208.6 | 5,204.5 |",
                "| GPU frame, frozen | 2,708.2 | 3,100.0 |",
                "| Their medians' difference | +1,500.4 | — |",
            ]
        );
        let without = super::report(&current(), None, &BUDGETS).expect("no Baseline to refuse");
        assert!(!without.contains("Probe update"));
    }

    #[test]
    fn a_baseline_of_another_size_is_refused() {
        let mut smaller = baseline();
        smaller.width /= 2;
        assert!(report(&current(), Some(&smaller), &BUDGETS).is_err());
    }
}
