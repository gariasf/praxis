//! `praxis history import`: the Baselines committed to `main`, each a
//! Bench record of the commit that changed it, those before the Bench
//! history existed imported and those since marked as re-recorded
//! (ADR 0024).

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use anyhow::Context;

use super::{
    BenchRecord, ON_SERIES, Publication, RELEASE_BUILD, Run, TAGGED, Worktree,
    committed_unix_seconds, fetch_main, push, tags,
};
use crate::bench::Spread;
use crate::bench::provenance::{QUIET_P95_OVER_MEDIAN, git, harness_version_at, source_hash};

/// Where `main` keeps its Baselines.
const BASELINES_DIRECTORY: &str = "bench/baselines";

/// The commit that started publishing Bench records: every Baseline
/// committed up to it is imported, every bench since has published its
/// own, and a Baseline committed since is re-recorded.
const HISTORY_STARTED: &str = "f53bd916";

/// The commits on `main` before `HISTORY_STARTED` that changed what a
/// metric means, oldest first, and what changed. Each starts the Harness
/// version after the one before it, so a Baseline committed before the
/// first was measured under version 1.
const HARNESS_BREAKS: [(&str, &str); 9] = [
    (
        "c0ef6e23",
        "gpu_main_pass_microseconds spans the culling pass's start to the main pass's end",
    ),
    (
        "75a1aeba",
        "the GPU stats readback ring's own CPU time, allocations and memory join the metrics",
    ),
    (
        "6faa0dd3",
        "gpu_frame_microseconds is the dynamic TLAS build plus the span of the frame's passes",
    ),
    (
        "0eff3ad7",
        "gpu_frame_microseconds spans its passes' earliest start to their latest end",
    ),
    (
        "d87c96ad",
        "the dynamic TLAS build counts from the end of the frame before's last pass",
    ),
    (
        "86987dd8",
        "gpu_memory_bytes leaves out the GPU stats readback",
    ),
    (
        "5ab7a0f3",
        "the bench spin-waits on hardware adapters, so CPU times are at full clock",
    ),
    (
        "977eb744",
        "a render pass's time counts from the end of the passes before it",
    ),
    (
        "6c6c129a",
        "the depth passes count only from the passes they wait on",
    ),
];

/// What an imported record's provenance names as its source.
pub(super) const IMPORTED_SOURCE: &str = "baseline-commit";

/// What the provenance of a record of a Baseline re-recorded after
/// `HISTORY_STARTED` names as its source.
pub(super) const RERECORDED_SOURCE: &str = "baseline-rerecorded";

/// Whether a record's provenance `source` names a Baseline, imported or
/// re-recorded.
pub(super) fn is_baseline_source(source: &str) -> bool {
    [IMPORTED_SOURCE, RERECORDED_SOURCE].contains(&source)
}

/// Imports every Baseline file each commit on the remote's `main` changed
/// into its `bench-history` branch, those after `HISTORY_STARTED` marked as
/// re-recorded, and gives the records a bench published before the import
/// their era's Harness version. Each import replaces the records an earlier
/// one wrote, so they carry the tags today's rules give them; a second
/// import under the same rules changes nothing.
pub fn import_baselines(repository: &Path) -> anyhow::Result<Publication> {
    import_up_to(
        repository,
        HISTORY_STARTED,
        &HARNESS_BREAKS.map(|(commit, _)| commit),
    )
}

/// Imports the Baselines committed up to `history_started`, with the
/// Harness version raised at each of `breaks`, and those `main` committed
/// since as re-recorded.
pub(super) fn import_up_to(
    repository: &Path,
    history_started: &str,
    breaks: &[&str],
) -> anyhow::Result<Publication> {
    let root = git(repository, &["rev-parse", "--show-toplevel"], None)?;
    let repository = Path::new(&root);
    let main = fetch_main(repository)?;
    let records = baseline_records(repository, history_started, &main, breaks)?;
    // The version of the method in force when the history started, which
    // records published before the import name 1.
    let started_harness_version = breaks.len() as u32 + 1;
    let message = format!("Import {} Baselines committed to main", records.len());
    push(repository, &message, |worktree| {
        let restamped = worktree.restamp(started_harness_version)?;
        worktree.remove_imported()?;
        Ok(Publication {
            restamped,
            ..worktree.apply(&records)?
        })
    })
}

/// A commit that changed Baselines.
struct BaselineCommit<'commit> {
    commit: &'commit str,
    source_hash: String,
    committed_unix_seconds: u64,
    harness_version: u32,
    /// `IMPORTED_SOURCE` or `RERECORDED_SOURCE`.
    source: &'static str,
}

/// A record per Baseline file per commit on `main`'s first-parent line that
/// added or changed it, newest first, as `apply` meets them: of two Baselines
/// of one source, one on a Series holds its key against a tagged one;
/// otherwise the later keeps it unless the earlier's GPU frame spread is lower
/// and neither is lavapipe's. Up to `history_started` each is imported with the
/// Harness version `breaks` give its commit; after it, re-recorded with
/// the version its commit defined. A file only renamed, or with no timing
/// it held nor its Harness version changed, was not measured again.
fn baseline_records(
    repository: &Path,
    history_started: &str,
    main: &str,
    breaks: &[&str],
) -> anyhow::Result<Vec<BenchRecord>> {
    let breaks = breaks
        .iter()
        .map(|commit| {
            git(
                repository,
                &["rev-parse", "--verify", &format!("{commit}^{{commit}}")],
                None,
            )
        })
        .collect::<anyhow::Result<BTreeSet<_>>>()?;
    let commits = git(
        repository,
        &["rev-list", "--reverse", "--first-parent", history_started],
        None,
    )?;
    let changed_baselines = git(
        repository,
        &[
            "log",
            "--first-parent",
            "--format=%H",
            history_started,
            "--",
            BASELINES_DIRECTORY,
        ],
        None,
    )?;
    let changed_baselines: BTreeSet<_> = changed_baselines.lines().collect();
    let mut harness_version = 1;
    let mut records = Vec::new();
    for commit in commits.lines() {
        if breaks.contains(commit) {
            harness_version += 1;
        }
        if !changed_baselines.contains(commit) {
            continue;
        }
        records.extend(commit_records(
            repository,
            commit,
            harness_version,
            IMPORTED_SOURCE,
        )?);
    }
    anyhow::ensure!(
        harness_version as usize == breaks.len() + 1,
        "a Harness version break is not on the first-parent line before {history_started}"
    );
    let rerecorded = git(
        repository,
        &[
            "log",
            "--first-parent",
            "--reverse",
            "--format=%H",
            &format!("{history_started}..{main}"),
            "--",
            BASELINES_DIRECTORY,
        ],
        None,
    )?;
    for commit in rerecorded.lines() {
        // Version 1 named the method in force until the import numbered the
        // eras before it, as `restamp` reads it.
        let harness_version = match harness_version_at(repository, commit)? {
            1 => breaks.len() as u32 + 1,
            version => version,
        };
        records.extend(commit_records(
            repository,
            commit,
            harness_version,
            RERECORDED_SOURCE,
        )?);
    }
    records.reverse();
    Ok(records)
}

/// A record per Baseline file `commit` added or changed, measured under
/// `harness_version`, its provenance naming `source`.
fn commit_records(
    repository: &Path,
    commit: &str,
    harness_version: u32,
    source: &'static str,
) -> anyhow::Result<Vec<BenchRecord>> {
    let baseline_commit = BaselineCommit {
        commit,
        source_hash: source_hash(repository, commit)?,
        committed_unix_seconds: committed_unix_seconds(repository, commit)?,
        harness_version,
        source,
    };
    let mut records = Vec::new();
    let paths = git(
        repository,
        &[
            "diff-tree",
            "-r",
            "--no-commit-id",
            "--name-only",
            "--find-renames=100%",
            "--diff-filter=AM",
            commit,
            "--",
            BASELINES_DIRECTORY,
        ],
        None,
    )?;
    for path in paths.lines().filter(|path| path.ends_with(".json")) {
        let json = git(repository, &["show", &format!("{commit}:{path}")], None)?;
        let earlier = git(repository, &["show", &format!("{commit}^:{path}")], None).ok();
        if let Some(earlier) = earlier
            && !remeasured(&earlier, &json)
                .with_context(|| format!("comparing {path} at {commit} with its parent's"))?
        {
            tracing::info!(
                path,
                commit,
                "Baseline not imported: its timings and Harness version are its parent's"
            );
            continue;
        }
        records.push(
            imported(&baseline_commit, path, &json)
                .with_context(|| format!("importing {path} at {commit}"))?,
        );
    }
    Ok(records)
}

/// Whether the Baseline `current` measured again what `earlier`, the same
/// file in the commit before, held: whether a timing `earlier` held (a
/// field ending `_microseconds`) or its Harness version differs or is gone.
/// Counters alone changing, or fields added, measured nothing again.
pub(super) fn remeasured(earlier: &str, current: &str) -> anyhow::Result<bool> {
    let earlier: serde_json::Map<String, serde_json::Value> = serde_json::from_str(earlier)?;
    let current: serde_json::Map<String, serde_json::Value> = serde_json::from_str(current)?;
    let harness_version = |baseline: &serde_json::Map<String, serde_json::Value>| {
        baseline
            .get("provenance")
            .and_then(|provenance| provenance.get("harness_version"))
            .cloned()
    };
    let retimed = earlier
        .iter()
        .filter(|(key, _)| key.ends_with("_microseconds"))
        .any(|(key, value)| current.get(key) != Some(value));
    let earlier_version = harness_version(&earlier);
    let version_changed = earlier_version.is_some() && harness_version(&current) != earlier_version;
    Ok(retimed || version_changed)
}

/// What the import reads from every Baseline, whichever bench wrote it.
#[derive(serde::Deserialize)]
struct Baseline {
    scene: String,
    adapter: String,
    /// Absent before Baselines were keyed by backend.
    backend: Option<String>,
    profile: String,
    width: u32,
    height: u32,
    measured_frames: u32,
    /// Absent before the bench timed the whole frame.
    gpu_frame_microseconds: Option<Spread>,
    #[serde(default)]
    provenance: BaselineProvenance,
}

/// What the import reads of a Baseline's own provenance, each field absent
/// before results carried it.
#[derive(Default, serde::Deserialize)]
struct BaselineProvenance {
    gpu_frame_p95_over_neighbours: Option<f64>,
    #[serde(default)]
    dirty: bool,
    quiet: Option<bool>,
    scene_content_hash: Option<String>,
}

/// An imported record's provenance: the Baseline and the commit it came
/// from, and the Harness version then.
#[derive(serde::Serialize)]
struct ImportedProvenance<'baseline> {
    source: &'static str,
    baseline: &'baseline str,
    commit: &'baseline str,
    source_hash: &'baseline str,
    harness_version: u32,
    gpu_frame_p95_over_median: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    gpu_frame_p95_over_neighbours: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    scene_content_hash: Option<&'baseline str>,
}

/// The Baseline `json` that `commit` committed at `path`, as a Bench
/// record of that commit's source: the file as it was, with the backend it
/// ran on and an imported provenance. A Baseline is tagged dirty or not
/// quiet where its own provenance stamps it so, and not quiet where its own
/// GPU frame spread reached the threshold: against each frame's neighbours
/// where the Baseline recorded that, else against the run's median. One
/// that holds no stamps counts as clean and quiet but for its spread.
fn imported(commit: &BaselineCommit, path: &str, json: &str) -> anyhow::Result<BenchRecord> {
    let baseline: Baseline = serde_json::from_str(json)?;
    let serde_json::Value::Object(mut file) = serde_json::from_str(json)? else {
        anyhow::bail!("a Baseline is a JSON object");
    };
    if baseline.backend.is_none() {
        file.insert(
            "backend".to_owned(),
            backend_before_keyed(&baseline.adapter)?.into(),
        );
    }
    let p95_over_median = baseline
        .gpu_frame_microseconds
        .filter(|spread| spread.median > 0.0)
        .map(|spread| spread.p95 / spread.median);
    let provenance = &baseline.provenance;
    file.insert(
        "provenance".to_owned(),
        serde_json::to_value(ImportedProvenance {
            source: commit.source,
            baseline: path,
            commit: commit.commit,
            source_hash: &commit.source_hash,
            harness_version: commit.harness_version,
            gpu_frame_p95_over_median: p95_over_median,
            gpu_frame_p95_over_neighbours: provenance.gpu_frame_p95_over_neighbours,
            scene_content_hash: provenance.scene_content_hash.as_deref(),
        })?,
    );
    let quiet = provenance.quiet != Some(false)
        && provenance
            .gpu_frame_p95_over_neighbours
            .or(p95_over_median)
            .is_none_or(|ratio| ratio < QUIET_P95_OVER_MEDIAN);
    BenchRecord::new(
        file,
        &baseline.scene,
        &commit.source_hash,
        commit.committed_unix_seconds,
        tags(
            provenance.dirty,
            true,
            Some(Run {
                scene: &baseline.scene,
                adapter: &baseline.adapter,
                profile: &baseline.profile,
                quiet,
                width: baseline.width,
                height: baseline.height,
                measured_frames: baseline.measured_frames,
            }),
        ),
        p95_over_median,
    )
}

/// The backend a Baseline that names none ran on: until the RTX 2070
/// SUPER joined, the M4 Pro benched on Metal and CI's lavapipe on Vulkan.
fn backend_before_keyed(adapter: &str) -> anyhow::Result<&'static str> {
    if adapter.starts_with("Apple") {
        Ok("metal")
    } else if adapter.starts_with("llvmpipe") {
        Ok("vulkan")
    } else {
        anyhow::bail!("no backend known for {adapter}'s Baseline")
    }
}

impl Worktree<'_> {
    /// Gives every record a bench published at Harness version 1 the
    /// Harness version `version`: before the import numbered the eras before it,
    /// version 1 named the method in force. Returns how many it changed;
    /// the `apply` that follows rebuilds every Series. A release build's
    /// record, which no Harness measured, keeps what it holds.
    fn restamp(&self, version: u32) -> anyhow::Result<usize> {
        let mut restamped = 0;
        for (path, mut file) in self.measured_records()? {
            let provenance = file
                .get_mut("provenance")
                .and_then(serde_json::Value::as_object_mut)
                .with_context(|| format!("{} has provenance", path.display()))?;
            if provenance.contains_key("source")
                || provenance.get("harness_version") != Some(&1.into())
            {
                continue;
            }
            provenance.insert("harness_version".to_owned(), version.into());
            std::fs::write(&path, serde_json::to_string_pretty(&file)? + "\n")?;
            restamped += 1;
        }
        Ok(restamped)
    }

    /// Removes every record an earlier import wrote, on a Series or tagged,
    /// so the `apply` that follows writes each again with today's tags and
    /// places.
    fn remove_imported(&self) -> anyhow::Result<()> {
        for (path, file) in self.measured_records()? {
            if file["provenance"]["source"]
                .as_str()
                .is_some_and(is_baseline_source)
            {
                std::fs::remove_file(&path)
                    .with_context(|| format!("removing {}", path.display()))?;
            }
        }
        Ok(())
    }

    /// Every record on a Series or tagged but a release build's, which no
    /// Harness measured, with its path in the worktree.
    fn measured_records(&self) -> anyhow::Result<Vec<(PathBuf, serde_json::Value)>> {
        let listing = git(
            &self.directory,
            &["ls-files", "--", ON_SERIES, TAGGED],
            None,
        )?;
        listing
            .lines()
            .map(Path::new)
            .filter(|relative_path| {
                !relative_path
                    .parent()
                    .is_some_and(|directory| directory.ends_with(RELEASE_BUILD))
            })
            .map(|relative_path| {
                let path = self.directory.join(relative_path);
                let file = serde_json::from_slice(&std::fs::read(&path)?)
                    .with_context(|| format!("parsing {}", relative_path.display()))?;
                Ok((path, file))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::super::{SeriesRow, StoredRecord};
    use super::*;
    use crate::bench::Counter;
    use crate::bench::provenance::HARNESS_VERSION;

    /// pbr-sweep's first Baseline, as `880f43f4` committed it.
    const FIRST_BASELINE: &str = r#"{
  "scene": "pbr-sweep",
  "adapter": "Apple M4 Pro",
  "profile": "release",
  "width": 2560,
  "height": 1440,
  "measured_frames": 1800,
  "cpu_frame_microseconds": {
    "median": 33.041,
    "p95": 73.292
  },
  "gpu_main_pass_microseconds": {
    "median": 198.875,
    "p95": 211.209
  },
  "draw_calls": 10,
  "uploaded_bytes": 1712,
  "gpu_memory_bytes": 687168016,
  "heap_allocations": 83
}"#;

    /// town's Baseline as this checkout holds it: its measured frames draw
    /// far more than its counter frames.
    const TOWN_BASELINE: &str = include_str!("../../../bench/baselines/apple-m4-pro/town.json");

    /// pbr-sweep's Baseline as this checkout holds it.
    const CURRENT_BASELINE: &str =
        include_str!("../../../bench/baselines/apple-m4-pro/pbr-sweep.json");

    fn commit(harness_version: u32) -> BaselineCommit<'static> {
        BaselineCommit {
            commit: "880f43f4",
            source_hash: "4b825dc6".to_owned(),
            committed_unix_seconds: 1_791_871_200,
            harness_version,
            source: IMPORTED_SOURCE,
        }
    }

    /// `record`'s file as the branch would store it, read back.
    fn stored(record: &BenchRecord) -> StoredRecord {
        serde_json::from_value(serde_json::Value::Object(record.file.clone())).unwrap()
    }

    #[test]
    fn a_first_era_baseline_becomes_a_record_of_its_commit_with_what_it_measured() {
        let record =
            imported(&commit(1), "bench/baselines/pbr-sweep.json", FIRST_BASELINE).unwrap();
        assert_eq!(
            record.path(ON_SERIES),
            Path::new("records/apple-m4-pro-metal/pbr-sweep/4b825dc6.json")
        );
        assert!(record.tags.is_empty(), "{:?}", record.tags);
        assert_eq!(record.p95_over_median, None);
        assert_eq!(record.file["backend"], "metal");
        assert_eq!(record.file["gpu_main_pass_microseconds"]["median"], 198.875);
        let stored = stored(&record);
        assert_eq!(
            (
                stored.provenance.source.as_deref(),
                stored.provenance.commit.as_str(),
                stored.provenance.harness_version,
                stored.committed_unix_seconds,
            ),
            (Some(IMPORTED_SOURCE), "880f43f4", 1, 1_791_871_200)
        );
        let row = serde_json::to_value(SeriesRow::of(&stored)).unwrap();
        assert_eq!(row["cpu_frame_microseconds"]["median"], 33.041);
        // The GPU frame under its first name, which measured the same span.
        assert_eq!(row["gpu_frame_microseconds"]["median"], 198.875);
        assert_eq!(row["measured_frames"], 1800);
        assert_eq!(
            row["measured_counters"],
            serde_json::json!({
                "draw_calls": 10,
                "uploaded_bytes": 1712,
                "gpu_memory_bytes": 687168016,
                "heap_allocations": 83,
            })
        );
        for metric in [
            "gate_microseconds",
            "shadow_ray_microseconds",
            "contact_term_microseconds",
            "scene_content_hash",
            "aliasing_rmse",
        ] {
            assert!(row[metric].is_null(), "{metric}: {row}");
        }
        assert!(row.get("draw_calls").is_none(), "{row}");
    }

    #[test]
    fn a_current_baseline_becomes_a_record_with_every_metric_and_its_spread() {
        let record = imported(
            &commit(HARNESS_BREAKS.len() as u32 + 1),
            "bench/baselines/apple-m4-pro/pbr-sweep.json",
            CURRENT_BASELINE,
        )
        .unwrap();
        let baseline: crate::bench::Measurements = serde_json::from_str(CURRENT_BASELINE).unwrap();
        let spread = baseline.gpu_frame_microseconds;
        assert_eq!(record.p95_over_median, Some(spread.p95 / spread.median));
        assert_eq!(record.adapter_key, "apple-m4-pro-metal");
        let row = serde_json::to_value(SeriesRow::of(&stored(&record))).unwrap();
        for metric in [
            "cpu_frame_microseconds",
            "dynamic_tlas_cpu_microseconds",
            "gpu_frame_microseconds",
            "gate_microseconds",
            "shadow_ray_microseconds",
            "contact_term_microseconds",
            "aliasing_rmse",
            "draw_calls",
            "heap_allocations",
        ] {
            assert!(!row[metric].is_null(), "{metric}: {row}");
        }
        assert_eq!(
            row["harness_version"],
            HARNESS_BREAKS.len() as u64 + 1,
            "{row}"
        );
        assert_eq!(
            row["scene_content_hash"],
            baseline.provenance.unwrap().scene_content_hash,
            "{row}"
        );
    }

    #[test]
    fn a_row_holds_the_measured_frames_counters_beside_the_counter_frames() {
        let record = imported(
            &commit(HARNESS_BREAKS.len() as u32 + 1),
            "bench/baselines/apple-m4-pro/town.json",
            TOWN_BASELINE,
        )
        .unwrap();
        let baseline: crate::bench::Measurements = serde_json::from_str(TOWN_BASELINE).unwrap();
        let (measured, counted) = (baseline.counters, baseline.counter_frames.counters);
        assert!(measured[Counter::InstancesDrawn] > counted[Counter::InstancesDrawn] * 10);
        let row = serde_json::to_value(SeriesRow::of(&stored(&record))).unwrap();
        assert_eq!(
            row["instances_drawn"],
            counted[Counter::InstancesDrawn],
            "{row}"
        );
        assert_eq!(
            row["triangles_drawn"],
            counted[Counter::TrianglesDrawn],
            "{row}"
        );
        assert_eq!(row["measured_frames"], 1800, "{row}");
        let measured_row = &row["measured_counters"];
        assert_eq!(
            measured_row["instances_drawn"],
            measured[Counter::InstancesDrawn]
        );
        assert_eq!(
            measured_row["triangles_drawn"],
            measured[Counter::TrianglesDrawn]
        );
        let baseline_json: serde_json::Value = serde_json::from_str(TOWN_BASELINE).unwrap();
        let carried = Counter::ALL
            .iter()
            .filter(|counter| baseline_json.get(counter.name()).is_some())
            .count();
        assert_eq!(measured_row.as_object().unwrap().len(), carried, "{row}");
    }

    #[test]
    fn a_lavapipe_baseline_runs_on_vulkan_and_a_noisy_one_is_tagged() {
        let lavapipe = FIRST_BASELINE
            .replace("Apple M4 Pro", "llvmpipe (LLVM 20.1.2, 256 bits)")
            .replace("2560", "640")
            .replace("1440", "360")
            .replace("1800", "256");
        let record = imported(
            &commit(1),
            "bench/baselines/llvmpipe/pbr-sweep.json",
            &lavapipe,
        )
        .unwrap();
        assert_eq!(record.adapter_key, "llvmpipe-llvm-20-1-2-256-bits-vulkan");
        assert_eq!(
            record.tags,
            ["640x360 over 256 frames, not CI's configuration"]
        );
        let noisy = FIRST_BASELINE.replace(
            "\"draw_calls\"",
            "\"gpu_frame_microseconds\": { \"median\": 100.0, \"p95\": 110.0 },\n  \"draw_calls\"",
        );
        let record = imported(&commit(1), "bench/baselines/pbr-sweep.json", &noisy).unwrap();
        assert_eq!(record.tags, ["machine not quiet"]);
        let unknown = FIRST_BASELINE.replace("Apple M4 Pro", "Some GPU");
        assert!(imported(&commit(1), "bench/baselines/pbr-sweep.json", &unknown).is_err());
    }

    #[test]
    fn a_lavapipe_baseline_in_ci_configuration_joins_its_series_however_noisy() {
        let ci_configuration = crate::bench::Configuration::CI_COUNTERS;
        let lavapipe = FIRST_BASELINE
            .replace("Apple M4 Pro", "llvmpipe (LLVM 20.1.2, 256 bits)")
            .replace(
                "\"width\": 2560",
                &format!("\"width\": {}", ci_configuration.width),
            )
            .replace(
                "\"height\": 1440",
                &format!("\"height\": {}", ci_configuration.height),
            )
            .replace(
                "\"measured_frames\": 1800",
                &format!("\"measured_frames\": {}", ci_configuration.measured_frames),
            )
            .replace(
                "\"draw_calls\"",
                "\"gpu_frame_microseconds\": { \"median\": 100.0, \"p95\": 110.0 },\n  \"draw_calls\"",
            );
        let record = imported(&commit(1), "bench/baselines/llvmpipe/town.json", &lavapipe).unwrap();
        assert_eq!(record.p95_over_median, Some(1.1));
        assert!(record.tags.is_empty(), "{:?}", record.tags);
    }

    #[test]
    fn a_baseline_that_recorded_its_frames_against_their_neighbours_is_judged_by_that() {
        let drifting = |provenance: &str| {
            FIRST_BASELINE.replace(
                "\"draw_calls\"",
                &format!(
                    "\"gpu_frame_microseconds\": {{ \"median\": 100.0, \"p95\": 114.0 }},\n  \
                     {provenance}\"draw_calls\""
                ),
            )
        };
        let tags = |baseline: &str| {
            imported(
                &commit(1),
                "bench/baselines/apple-m4-pro/pbr-sweep.json",
                baseline,
            )
            .unwrap()
            .tags
        };
        let none: [&str; 0] = [];
        assert_eq!(
            tags(&drifting(
                "\"provenance\": { \"gpu_frame_p95_over_neighbours\": 1.04 },\n  "
            )),
            none
        );
        assert_eq!(
            tags(&drifting(
                "\"provenance\": { \"gpu_frame_p95_over_neighbours\": 1.07 },\n  "
            )),
            ["machine not quiet"]
        );
        assert_eq!(tags(&drifting("")), ["machine not quiet"]);
    }

    #[test]
    fn a_rerecorded_baseline_keeps_its_dirty_and_quiet_stamps_and_its_scene_content_hash() {
        let stamped = FIRST_BASELINE
            .replace("gpu_main_pass_microseconds", "gpu_frame_microseconds")
            .replace(
                "\"draw_calls\"",
                "\"provenance\": { \"dirty\": true, \"quiet\": false, \
                 \"scene_content_hash\": \"6cf4cbac\", \"gpu_frame_p95_over_neighbours\": 1.01 },\n  \
                 \"draw_calls\"",
            );
        let rerecorded = BaselineCommit {
            source: RERECORDED_SOURCE,
            ..commit(HARNESS_BREAKS.len() as u32 + 1)
        };
        let record = imported(
            &rerecorded,
            "bench/baselines/apple-m4-pro/pbr-sweep.json",
            &stamped,
        )
        .unwrap();
        assert_eq!(record.tags, ["dirty tree", "machine not quiet"]);
        assert_eq!(
            stored(&record).provenance.scene_content_hash.as_deref(),
            Some("6cf4cbac")
        );
    }

    #[test]
    fn only_a_baseline_whose_held_values_changed_was_measured_again() {
        let earlier = r#"{"scene": "helmet", "cpu_frame_microseconds": {"median": 30.0}}"#;
        let with_backend = r#"{"scene": "helmet", "backend": "metal", "cpu_frame_microseconds": {"median": 30.0}}"#;
        let remeasured_baseline =
            r#"{"scene": "helmet", "cpu_frame_microseconds": {"median": 31.0}}"#;
        let renamed_metric = r#"{"scene": "helmet", "gpu_frame_microseconds": {"median": 30.0}}"#;
        assert!(!remeasured(earlier, with_backend).unwrap());
        assert!(remeasured(earlier, remeasured_baseline).unwrap());
        assert!(remeasured(earlier, renamed_metric).unwrap());
    }

    #[test]
    fn a_baseline_whose_counters_alone_changed_was_not_measured_again() {
        let earlier = r#"{"scene": "town", "gpu_pass_microseconds": {"lit_pass": {"median": 3.0}}, "gpu_memory_bytes": 8, "counter_frames": {"heap_allocations": 2}, "provenance": {"commit": "a", "harness_version": 11}}"#;
        let counters_changed = r#"{"scene": "town", "gpu_pass_microseconds": {"lit_pass": {"median": 3.0}}, "gpu_memory_bytes": 9, "counter_frames": {"heap_allocations": 3}, "provenance": {"commit": "b", "harness_version": 11}}"#;
        let pass_retimed = r#"{"scene": "town", "gpu_pass_microseconds": {"lit_pass": {"median": 3.5}}, "gpu_memory_bytes": 8, "counter_frames": {"heap_allocations": 2}, "provenance": {"commit": "a", "harness_version": 11}}"#;
        let harness_raised = r#"{"scene": "town", "gpu_pass_microseconds": {"lit_pass": {"median": 3.0}}, "gpu_memory_bytes": 8, "counter_frames": {"heap_allocations": 2}, "provenance": {"commit": "a", "harness_version": 12}}"#;
        assert!(!remeasured(earlier, counters_changed).unwrap());
        assert!(remeasured(earlier, pass_retimed).unwrap());
        assert!(remeasured(earlier, harness_raised).unwrap());
    }

    #[test]
    fn the_live_harness_version_is_no_older_than_the_last_imported_era() {
        assert!(HARNESS_VERSION as usize > HARNESS_BREAKS.len());
    }
}
