//! `praxis preflight`: a session's starting state, one line per check, so
//! the session reads it rather than working it out. A check that would make
//! `scripts/verify.sh` fail is a `FAIL`, with the command that fixes it.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::Path;
use std::process::Command;

use crate::bench::BASELINE_DIRECTORY;
use crate::capture::{GOLDEN_DIRECTORY, golden_key};
use crate::scenes::ReferenceScene;

/// GPU utilisation, in percent, above which a bench's times would be
/// someone else's.
pub(crate) const BUSY_GPU_PERCENT: u32 = 10;

/// The one-minute load average above which a bench's CPU times would be
/// someone else's: on the M4 Pro, under a higher load, the light scenes' CPU
/// frame lines failed against their Baselines while their GPU frames held
/// (measured: `docs/performance.md`, Measurements behind the code).
pub(crate) const BUSY_LOAD_AVERAGE: f64 = 2.0;

/// A process's CPU use, in percent of one core, at or above which a bench's
/// CPU times would be someone else's, whatever the load average says.
pub(crate) const BUSY_PROCESS_PERCENT: f64 = 50.0;

/// Names listed per line before the rest are counted.
const LISTED_NAMES: usize = 4;

/// What ends the name of a scene's LOD 0 Golden, `<golden>-lod-0.png`, which
/// the Goldens test writes beside a Golden that LOD selection changes.
const LOD_0_GOLDEN_SUFFIX: &str = "-lod-0";

/// The machines whose results the repository records or compares against.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Machine {
    /// The Apple M4 Pro on Metal: ADR 0013's reference, on which the
    /// Budgets are judged.
    M4Pro,
    /// Mesa's lavapipe on Vulkan, as CI's jobs run it.
    Lavapipe,
    /// The owner's NVIDIA RTX 2070 SUPER, whose results are compared with
    /// the M4 Pro's but judge no Budget.
    RtxComparison,
    Unknown,
}

impl Machine {
    /// Which machine an adapter is, from what it reports of itself.
    pub fn classify(name: &str, backend: wgpu::Backend, device_type: wgpu::DeviceType) -> Self {
        match (backend, device_type) {
            (wgpu::Backend::Metal, _) if name == "Apple M4 Pro" => Self::M4Pro,
            (wgpu::Backend::Vulkan, wgpu::DeviceType::Cpu) if name.starts_with("llvmpipe") => {
                Self::Lavapipe
            }
            (_, wgpu::DeviceType::DiscreteGpu) if name == "NVIDIA GeForce RTX 2070 SUPER" => {
                Self::RtxComparison
            }
            _ => Self::Unknown,
        }
    }

    fn description(self) -> &'static str {
        match self {
            Self::M4Pro => "the M4 Pro, the reference machine",
            Self::Lavapipe => "lavapipe, as on CI",
            Self::RtxComparison => "the RTX comparison adapter",
            Self::Unknown => "no known machine",
        }
    }
}

/// Whether a check passed, and whether its result blocks `verify`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Verdict {
    Ok,
    /// Information, such as work in flight, that passes or fails nothing.
    Note,
    /// Worth acting on before a bench, but `verify` still passes.
    Warn,
    /// `scripts/verify.sh` fails until it is fixed.
    Fail,
}

/// One line of the preflight: what was checked and what was found.
#[derive(Debug)]
pub struct Check {
    pub name: &'static str,
    pub verdict: Verdict,
    pub detail: String,
}

impl Check {
    fn new(name: &'static str, verdict: Verdict, detail: impl Into<String>) -> Self {
        Self {
            name,
            verdict,
            detail: detail.into(),
        }
    }
}

impl fmt::Display for Check {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        let verdict = match self.verdict {
            Verdict::Ok => "ok",
            Verdict::Note => "note",
            Verdict::Warn => "warn",
            Verdict::Fail => "FAIL",
        };
        write!(formatter, "{verdict:<5} {:<9} {}", self.name, self.detail)
    }
}

/// Every check, run from the repository root.
pub fn run() -> Vec<Check> {
    let mut checks = vec![gpu_load()];
    checks.extend(cpu_load());
    checks.push(other_processes());
    checks.extend(power());
    checks.extend(display());
    match pollster::block_on(crate::gpu::adapter_info()) {
        Ok(info) => {
            let machine = Machine::classify(&info.name, info.backend, info.device_type);
            checks.push(Check::new(
                "adapter",
                Verdict::Ok,
                format!(
                    "{}, {}, {} {}: {}",
                    info.name,
                    info.backend.to_str(),
                    info.driver,
                    info.driver_info,
                    machine.description()
                ),
            ));
            checks.push(goldens(
                &golden_key(info.backend, info.device_type),
                machine,
            ));
            checks.push(baselines(&info.name, info.backend, machine));
        }
        Err(error) => checks.push(Check::new(
            "adapter",
            Verdict::Fail,
            format!("{error:#}; `praxis capabilities` diagnoses it"),
        )),
    }
    checks.push(assets());
    checks.extend(work_in_flight());
    checks
}

/// The file stems with `extension` in each subdirectory of `root`, by the
/// subdirectory's name. An absent `root` has none.
fn stems_by_directory(root: &Path, extension: &str) -> BTreeMap<String, BTreeSet<String>> {
    let mut stems = BTreeMap::new();
    let Ok(directories) = std::fs::read_dir(root) else {
        return stems;
    };
    for directory in directories.flatten() {
        let Ok(files) = std::fs::read_dir(directory.path()) else {
            continue;
        };
        let names = files
            .flatten()
            .map(|file| file.path())
            .filter(|path| path.extension().is_some_and(|found| found == extension))
            .filter_map(|path| Some(path.file_stem()?.to_str()?.to_owned()))
            .collect();
        stems.insert(directory.file_name().to_string_lossy().into_owned(), names);
    }
    stems
}

/// What `key`'s directory lacks of `expected` and of what any directory
/// holds: a scene with a Golden or Baseline on one adapter is checked on
/// every adapter. A LOD 0 Golden is not looked for elsewhere: an adapter
/// holds one only where LOD selection changes its own image, and its
/// absence there means LOD 0 matches the Golden.
fn missing(
    stems_by_directory: &BTreeMap<String, BTreeSet<String>>,
    key: &str,
    expected: &[&str],
) -> Vec<String> {
    let empty = BTreeSet::new();
    let present = stems_by_directory.get(key).unwrap_or(&empty);
    let expected: BTreeSet<&str> = (stems_by_directory.values().flatten())
        .map(String::as_str)
        .filter(|stem| !stem.ends_with(LOD_0_GOLDEN_SUFFIX))
        .chain(expected.iter().copied())
        .collect();
    expected
        .into_iter()
        .filter(|stem| !present.contains(*stem))
        .map(str::to_owned)
        .collect()
}

fn goldens(key: &str, machine: Machine) -> Check {
    let directory = format!("{GOLDEN_DIRECTORY}/{key}");
    let stems = stems_by_directory(Path::new(GOLDEN_DIRECTORY), "png");
    let absent = missing(&stems, key, &[]);
    if absent.is_empty() {
        return Check::new(
            "goldens",
            Verdict::Ok,
            format!("{directory}: {}", stems.get(key).map_or(0, BTreeSet::len)),
        );
    }
    let fix = match machine {
        Machine::Lavapipe => "`scripts/lavapipe-files.sh` copies them from CI",
        _ => {
            "record them with `PRAXIS_UPDATE_GOLDENS=1 cargo test --test goldens` for the owner to judge"
        }
    };
    Check::new(
        "goldens",
        Verdict::Fail,
        format!("{directory} lacks {}; {fix}", listed(&absent)),
    )
}

fn baselines(adapter: &str, backend: wgpu::Backend, machine: Machine) -> Check {
    let key = crate::bench::baseline_directory(adapter, backend.to_str())
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let directory = format!("{BASELINE_DIRECTORY}/{key}");
    let stems = stems_by_directory(Path::new(BASELINE_DIRECTORY), "json");
    let absent = missing(&stems, &key, &ReferenceScene::ALL.map(ReferenceScene::name));
    if absent.is_empty() {
        return Check::new(
            "baselines",
            Verdict::Ok,
            format!("{directory}: {}", stems.get(&key).map_or(0, BTreeSet::len)),
        );
    }
    // With no scene named, bench records every scene whose assets are present.
    let scenes = if absent.len() <= LISTED_NAMES {
        format!(" {}", absent.join(" "))
    } else {
        String::new()
    };
    let fix = match machine {
        // CI fetches no helmet, so benches none.
        Machine::Lavapipe if absent.iter().any(|scene| scene == "helmet") => format!(
            "`scripts/lavapipe-files.sh` copies them from CI, and `praxis bench {directory} helmet`"
        ),
        Machine::Lavapipe => "`scripts/lavapipe-files.sh` copies them from CI".to_owned(),
        _ => format!("on a quiet machine, `praxis bench {directory}{scenes}`"),
    };
    Check::new(
        "baselines",
        Verdict::Fail,
        format!("{directory} lacks {}; {fix}", listed(&absent)),
    )
}

/// The fetched files, which a launch downloads when its scene's are absent,
/// and the Cooked cache, which a launch fills with what it loads.
#[cfg(feature = "cook")]
fn assets() -> Check {
    let (absent, fetched) =
        match crate::cook::absent_fetched(Path::new(crate::cook::ASSETS_DIRECTORY)) {
            Ok(found) => found,
            Err(error) => {
                return Check::new(
                    "assets",
                    Verdict::Fail,
                    format!("{error:#}; restore or repair `assets/manifest.json`"),
                );
            }
        };
    if !absent.is_empty() {
        return Check::new(
            "assets",
            Verdict::Warn,
            format!(
                "{} of {fetched} fetched files absent, so verify's launches download them: run `praxis fetch`",
                absent.len()
            ),
        );
    }
    let index = Path::new(crate::cooked::COOKED_CACHE_DIRECTORY).join("index");
    let cooked = std::fs::read_dir(index).map_or(0, |entries| entries.count());
    if cooked == 0 {
        return Check::new(
            "assets",
            Verdict::Warn,
            format!(
                "{fetched} fetched; Cooked cache empty, so each launch cooks what it loads: run `praxis cook`"
            ),
        );
    }
    Check::new(
        "assets",
        Verdict::Ok,
        format!("{fetched} fetched; {cooked} Assets cooked"),
    )
}

#[cfg(not(feature = "cook"))]
fn assets() -> Check {
    Check::new("assets", Verdict::Note, "not checked: built without `cook`")
}

/// The output of `program` with `arguments`, when it runs and succeeds.
fn output(program: &str, arguments: &[&str]) -> Option<String> {
    let output = Command::new(program).args(arguments).output().ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

/// The busiest GPU's utilisation in percent, when `nvidia-smi` or `ioreg`
/// reports it.
pub(crate) fn gpu_load_percent() -> Option<u32> {
    if cfg!(target_os = "macos") {
        output(
            "ioreg",
            &["-r", "-d", "1", "-w", "0", "-c", "IOAccelerator"],
        )
        .and_then(|report| parse_ioreg_utilization(&report))
    } else {
        output(
            "nvidia-smi",
            &[
                "--query-gpu=utilization.gpu",
                "--format=csv,noheader,nounits",
            ],
        )
        .and_then(|report| parse_nvidia_smi_utilization(&report))
    }
}

fn gpu_load() -> Check {
    match gpu_load_percent() {
        Some(percent) if percent > BUSY_GPU_PERCENT => Check::new(
            "gpu load",
            Verdict::Warn,
            format!("{percent}%: bench only once it is quiet"),
        ),
        Some(percent) => Check::new("gpu load", Verdict::Ok, format!("{percent}%")),
        None => Check::new(
            "gpu load",
            Verdict::Note,
            "unknown: no nvidia-smi or ioreg reading",
        ),
    }
}

/// The busiest GPU's utilisation from `nvidia-smi
/// --query-gpu=utilization.gpu --format=csv,noheader,nounits`: one
/// percentage per line, one line per GPU.
fn parse_nvidia_smi_utilization(report: &str) -> Option<u32> {
    report
        .lines()
        .filter_map(|line| line.trim().parse().ok())
        .max()
}

/// The busiest GPU's utilisation from `ioreg -r -d 1 -w 0 -c IOAccelerator`,
/// whose performance statistics hold `"Device Utilization %"=<percent>`.
fn parse_ioreg_utilization(report: &str) -> Option<u32> {
    const KEY: &str = "\"Device Utilization %\"=";
    report
        .match_indices(KEY)
        .filter_map(|(start, _)| {
            let value = &report[start + KEY.len()..];
            let digits = value
                .find(|character: char| !character.is_ascii_digit())
                .unwrap_or(value.len());
            value[..digits].parse().ok()
        })
        .max()
}

/// The one-minute load average where the OS keeps one: `sysctl -n
/// vm.loadavg` on macOS, `/proc/loadavg` on Linux; none on Windows.
pub(crate) fn one_minute_load_average() -> Option<f64> {
    if cfg!(target_os = "macos") {
        output("sysctl", &["-n", "vm.loadavg"]).and_then(|report| parse_load_average(&report))
    } else if cfg!(target_os = "linux") {
        std::fs::read_to_string("/proc/loadavg")
            .ok()
            .and_then(|report| parse_load_average(&report))
    } else {
        None
    }
}

/// On macOS and Linux, whether other work loads the CPU, which spoils a
/// bench's CPU times though not its GPU times.
fn cpu_load() -> Option<Check> {
    cfg!(any(target_os = "macos", target_os = "linux"))
        .then(|| load_check(one_minute_load_average()))
}

/// The CPU load check from a one-minute load average.
fn load_check(load_average: Option<f64>) -> Check {
    match load_average {
        Some(load) if load > BUSY_LOAD_AVERAGE => Check::new(
            "cpu load",
            Verdict::Warn,
            format!(
                "{load:.2} over the last minute: bench only once it is under {BUSY_LOAD_AVERAGE}"
            ),
        ),
        Some(load) => Check::new("cpu load", Verdict::Ok, format!("{load:.2}")),
        None => Check::new("cpu load", Verdict::Note, "unknown: no load average"),
    }
}

/// The one-minute load average, the first of the three that `sysctl -n
/// vm.loadavg` prints as `{ 1.23 0.98 0.87 }` and `/proc/loadavg` as
/// `1.23 0.98 0.87 2/345 6789`.
fn parse_load_average(report: &str) -> Option<f64> {
    report
        .trim_start()
        .trim_start_matches('{')
        .split_whitespace()
        .next()?
        .parse()
        .ok()
}

/// The power and display checks that warn: what spoils a bench's times on
/// this machine besides GPU load and other or busy processes.
pub(crate) fn machine_warnings() -> Vec<String> {
    power()
        .into_iter()
        .chain(display())
        .filter(|check| check.verdict == Verdict::Warn)
        .map(|check| format!("{}: {}", check.name, check.detail))
        .collect()
}

/// On a Mac, whether it runs on its battery, which slows the GPU and spoils
/// a bench's times.
fn power() -> Option<Check> {
    cfg!(target_os = "macos").then(|| power_check(output("pmset", &["-g", "batt"]).as_deref()))
}

/// The power check from `pmset -g batt`, whose first line names the source
/// it draws from: `Now drawing from 'Battery Power'` or `'AC Power'`.
fn power_check(report: Option<&str>) -> Check {
    let source = report.and_then(|report| {
        let (_, rest) = report.split_once("drawing from '")?;
        Some(rest.split_once('\'')?.0)
    });
    match source {
        Some("Battery Power") => Check::new(
            "power",
            Verdict::Warn,
            "on battery: bench only on the charger",
        ),
        Some(source) => Check::new("power", Verdict::Ok, source),
        None => Check::new("power", Verdict::Note, "unknown: no pmset reading"),
    }
}

/// On Windows, whether a full-screen application, such as a game, holds the
/// display, which may load the GPU between readings.
fn display() -> Option<Check> {
    // SHQueryUserNotificationState through PowerShell, which needs neither a
    // dependency nor unsafe code. The argument holds no double quote, which
    // Windows' argument quoting would escape, so the C# string literal's
    // quotes are `[char]34`; a failed call prints nothing.
    const NOTIFICATION_STATE_QUERY: &str = "$quote = [char]34; \
         $signature = '[DllImport(' + $quote + 'shell32.dll' + $quote + ')] public static extern int SHQueryUserNotificationState(out int state);'; \
         Add-Type -Namespace Praxis -Name Shell -MemberDefinition $signature; \
         $state = 0; if ([Praxis.Shell]::SHQueryUserNotificationState([ref]$state) -eq 0) { $state }";
    cfg!(windows).then(|| {
        display_check(
            output(
                "powershell",
                &[
                    "-NoProfile",
                    "-NonInteractive",
                    "-Command",
                    NOTIFICATION_STATE_QUERY,
                ],
            )
            .as_deref(),
        )
    })
}

/// The display check from a `QUERY_USER_NOTIFICATION_STATE` value: 2 is a
/// full-screen application and 3 an exclusive full-screen Direct3D one
/// [ref:microsoft-query-user-notification-state].
fn display_check(state: Option<&str>) -> Check {
    match state.and_then(|state| state.trim().parse::<u32>().ok()) {
        Some(2 | 3) => Check::new(
            "display",
            Verdict::Warn,
            "a full-screen application or presentation settings hold it: bench only once they end",
        ),
        Some(1..=7) => Check::new("display", Verdict::Ok, "no full-screen application"),
        _ => Check::new(
            "display",
            Verdict::Note,
            "unknown: no notification state reading",
        ),
    }
}

/// Each other process running a praxis binary, as `name id`, when the
/// process listing runs.
pub(crate) fn other_praxis_processes() -> Option<Vec<String>> {
    let processes = if cfg!(windows) {
        output("tasklist", &["/FO", "CSV", "/NH"]).map(|listing| parse_tasklist(&listing))
    } else {
        output("ps", &["-A", "-o", "pid=,comm="]).map(|listing| parse_ps(&listing))
    }?;
    let others = praxis_processes(&processes, std::process::id(), &binary_names());
    Some(
        others
            .iter()
            .map(|(id, name)| format!("{name} {id}"))
            .collect(),
    )
}

/// Each process other than this one and praxis's binaries at or over
/// `BUSY_PROCESS_PERCENT` of a core, as `name id at percent%`, when the
/// process listing gives CPU shares; none on Windows, whose `tasklist` gives
/// none. macOS's `ps` averages a share over the last minute, Linux's over the
/// process's lifetime, so there a process that just turned busy reads low.
pub(crate) fn busy_processes() -> Option<Vec<String>> {
    if cfg!(windows) {
        return None;
    }
    let listing = output("ps", &["-A", "-o", "pid=,%cpu=,comm="])?;
    Some(busy_outside_praxis(
        &parse_ps_with_cpu(&listing),
        std::process::id(),
        &binary_names(),
    ))
}

fn other_processes() -> Check {
    processes_check(other_praxis_processes(), busy_processes())
}

/// The processes check from the other praxis processes and the busy ones.
fn processes_check(praxis: Option<Vec<String>>, busy: Option<Vec<String>>) -> Check {
    let found: Vec<String> = praxis.iter().chain(&busy).flatten().cloned().collect();
    if !found.is_empty() {
        return Check::new(
            "processes",
            Verdict::Warn,
            format!("{}: bench only once they end", listed(&found)),
        );
    }
    match (praxis, busy) {
        (Some(_), Some(_)) => Check::new(
            "processes",
            Verdict::Ok,
            format!("no other praxis process, none other at {BUSY_PROCESS_PERCENT}% of a core"),
        ),
        (Some(_), None) => Check::new(
            "processes",
            Verdict::Note,
            "no other praxis process; CPU shares unknown",
        ),
        (None, _) => Check::new("processes", Verdict::Note, "unknown: no process listing"),
    }
}

/// Process IDs and image names from `tasklist /FO CSV /NH`.
fn parse_tasklist(listing: &str) -> Vec<(u32, String)> {
    listing
        .lines()
        .filter_map(|line| {
            let mut fields = line.split("\",\"");
            let name = fields.next()?.trim_start_matches('"');
            let id = fields.next()?.parse().ok()?;
            Some((id, name.to_owned()))
        })
        .collect()
}

/// Process IDs and command names from `ps -A -o pid=,comm=`.
fn parse_ps(listing: &str) -> Vec<(u32, String)> {
    listing
        .lines()
        .filter_map(|line| {
            let (id, command) = line.trim_start().split_once(char::is_whitespace)?;
            Some((id.parse().ok()?, command.trim().to_owned()))
        })
        .collect()
}

/// Process IDs, CPU shares in percent of a core and command names from
/// `ps -A -o pid=,%cpu=,comm=`, whose shares take the locale's decimal
/// separator.
fn parse_ps_with_cpu(listing: &str) -> Vec<(u32, f64, String)> {
    listing
        .lines()
        .filter_map(|line| {
            let (id, rest) = line.trim_start().split_once(char::is_whitespace)?;
            let (percent, command) = rest.trim_start().split_once(char::is_whitespace)?;
            Some((
                id.parse().ok()?,
                percent.replace(',', ".").parse().ok()?,
                command.trim().to_owned(),
            ))
        })
        .collect()
}

/// Each of `processes` other than `own_id` at or over `BUSY_PROCESS_PERCENT`
/// that runs none of `binary_names`, as `name id at percent%`.
fn busy_outside_praxis(
    processes: &[(u32, f64, String)],
    own_id: u32,
    binary_names: &[String],
) -> Vec<String> {
    processes
        .iter()
        .filter(|(id, percent, name)| {
            *id != own_id
                && *percent >= BUSY_PROCESS_PERCENT
                && !is_praxis_binary(name, binary_names)
        })
        .map(|(id, percent, name)| format!("{name} {id} at {percent:.0}%"))
        .collect()
}

/// The names of praxis's binaries: `praxis` itself, and each integration
/// test's, which Cargo names after its file in `tests/`.
fn binary_names() -> Vec<String> {
    let tests = std::fs::read_dir("tests").into_iter().flatten().flatten();
    let test_names = tests
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "rs"))
        .filter_map(|path| Some(path.file_stem()?.to_str()?.to_owned()));
    std::iter::once("praxis".to_owned())
        .chain(test_names)
        .collect()
}

/// The processes other than `own_id` that run one of `binary_names`, as
/// built (`praxis`) or as Cargo's test harness (`goldens-<16 hex digits>`).
fn praxis_processes(
    processes: &[(u32, String)],
    own_id: u32,
    binary_names: &[String],
) -> Vec<(u32, String)> {
    processes
        .iter()
        .filter(|(id, name)| *id != own_id && is_praxis_binary(name, binary_names))
        .cloned()
        .collect()
}

/// Whether the command `name` runs one of `binary_names`, as built
/// (`praxis`) or as Cargo's test harness (`goldens-<16 hex digits>`).
fn is_praxis_binary(name: &str, binary_names: &[String]) -> bool {
    let is_hash =
        |hash: &str| hash.len() == 16 && hash.bytes().all(|byte| byte.is_ascii_hexdigit());
    let file_name = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let stem = file_name.strip_suffix(".exe").unwrap_or(file_name);
    binary_names.iter().any(|binary| {
        stem == binary
            || stem
                .strip_prefix(binary.as_str())
                .and_then(|rest| rest.strip_prefix('-'))
                .is_some_and(is_hash)
    })
}

/// The open PRs and the live milestone's assigned tickets, through `gh`.
fn work_in_flight() -> Vec<Check> {
    let skipped = |name| Check::new(name, Verdict::Note, "skipped: `gh` absent or signed out");
    let Some(pulls) = gh_json(&[
        "pr",
        "list",
        "--state",
        "open",
        "--json",
        "number,headRefName,isDraft",
        "--limit",
        "200",
    ]) else {
        return vec![skipped("prs"), skipped("tickets")];
    };
    let pulls: Vec<_> = pulls
        .iter()
        .filter_map(|pull| {
            let draft = if pull["isDraft"].as_bool()? {
                " (draft)"
            } else {
                ""
            };
            Some(format!(
                "#{} {}{draft}",
                pull["number"].as_u64()?,
                pull["headRefName"].as_str()?
            ))
        })
        .collect();
    let pulls = if pulls.is_empty() {
        "none open".to_owned()
    } else {
        pulls.join(", ")
    };
    vec![Check::new("prs", Verdict::Note, pulls), assigned_tickets()]
}

fn assigned_tickets() -> Check {
    let milestones = gh_json(&["api", "repos/{owner}/{repo}/milestones"]).unwrap_or_default();
    let titles: Vec<_> = milestones
        .iter()
        .filter_map(|milestone| milestone["title"].as_str())
        .collect();
    let Some(live) = live_milestone(&titles) else {
        return Check::new(
            "tickets",
            Verdict::Note,
            "no open milestone named M<n> or M<n>.<m>",
        );
    };
    let issues = gh_json(&[
        "issue",
        "list",
        "--milestone",
        live,
        "--state",
        "open",
        "--limit",
        "200",
        "--json",
        "number,assignees",
    ])
    .unwrap_or_default();
    let mut assigned: Vec<_> = issues
        .iter()
        .filter(|issue| {
            issue["assignees"]
                .as_array()
                .is_some_and(|assignees| !assignees.is_empty())
        })
        .filter_map(|issue| issue["number"].as_u64())
        .collect();
    assigned.sort_unstable();
    let assigned: Vec<_> = assigned.iter().map(|number| format!("#{number}")).collect();
    let assigned = if assigned.is_empty() {
        "none".to_owned()
    } else {
        assigned.join(", ")
    };
    Check::new(
        "tickets",
        Verdict::Note,
        format!("{live} assigned: {assigned}"),
    )
}

fn gh_json(arguments: &[&str]) -> Option<Vec<serde_json::Value>> {
    serde_json::from_str(&output("gh", arguments)?).ok()
}

/// The live milestone: the open one with the lowest number in its `M<n>` or
/// `M<n>.<m>` title, `M3.5` falling between `M3` and `M4` and before `M3.10`.
fn live_milestone<'title>(titles: &[&'title str]) -> Option<&'title str> {
    titles
        .iter()
        .filter_map(|&title| {
            let number = title.strip_prefix('M')?;
            let (major, minor) = number.split_once('.').unwrap_or((number, "0"));
            Some((
                (major.parse::<u32>().ok()?, minor.parse::<u32>().ok()?),
                title,
            ))
        })
        .min()
        .map(|(_, title)| title)
}

/// `names` joined, the first `LISTED_NAMES` of them, then a count of the rest.
fn listed(names: &[String]) -> String {
    let shown = names[..names.len().min(LISTED_NAMES)].join(", ");
    match names.len().saturating_sub(LISTED_NAMES) {
        0 => shown,
        rest => format!("{shown} and {rest} more"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adapters_classify_as_the_machines_the_repository_records() {
        use wgpu::{Backend, DeviceType};
        let cases = [
            (
                "Apple M4 Pro",
                Backend::Metal,
                DeviceType::IntegratedGpu,
                Machine::M4Pro,
            ),
            (
                "Apple M4 Max",
                Backend::Metal,
                DeviceType::IntegratedGpu,
                Machine::Unknown,
            ),
            (
                "llvmpipe (LLVM 20.1.2, 256 bits)",
                Backend::Vulkan,
                DeviceType::Cpu,
                Machine::Lavapipe,
            ),
            (
                "NVIDIA GeForce RTX 2070 SUPER",
                Backend::Vulkan,
                DeviceType::DiscreteGpu,
                Machine::RtxComparison,
            ),
            (
                "NVIDIA GeForce RTX 2070 SUPER",
                Backend::Dx12,
                DeviceType::DiscreteGpu,
                Machine::RtxComparison,
            ),
            (
                "Microsoft Basic Render Driver",
                Backend::Dx12,
                DeviceType::Cpu,
                Machine::Unknown,
            ),
        ];
        for (name, backend, device_type, machine) in cases {
            assert_eq!(
                Machine::classify(name, backend, device_type),
                machine,
                "{name} on {backend:?}"
            );
        }
    }

    fn directories(entries: &[(&str, &[&str])]) -> BTreeMap<String, BTreeSet<String>> {
        entries
            .iter()
            .map(|(key, stems)| {
                let stems = stems.iter().map(|&stem| stem.to_owned()).collect();
                ((*key).to_owned(), stems)
            })
            .collect()
    }

    #[test]
    fn missing_lists_what_any_other_directory_holds() {
        let stems = directories(&[
            ("metal", &["helmet", "town"]),
            ("vulkan-cpu", &["town", "crowd"]),
        ]);
        assert_eq!(missing(&stems, "metal", &[]), ["crowd"]);
        assert_eq!(missing(&stems, "vulkan-cpu", &[]), ["helmet"]);
        assert_eq!(missing(&stems, "vulkan", &[]), ["crowd", "helmet", "town"]);
        assert!(missing(&directories(&[("metal", &["town"])]), "metal", &[]).is_empty());
    }

    #[test]
    fn missing_lists_an_expected_stem_no_directory_holds() {
        let stems = directories(&[("metal", &["town"]), ("vulkan-cpu", &["town"])]);
        assert_eq!(missing(&stems, "metal", &["town", "world"]), ["world"]);
        assert_eq!(missing(&BTreeMap::new(), "metal", &["town"]), ["town"]);
    }

    #[test]
    fn missing_looks_for_no_lod_0_golden_another_directory_holds() {
        let stems = directories(&[
            ("metal", &["shadows"]),
            ("vulkan-cpu", &["shadows", "shadows-lod-0"]),
        ]);
        assert!(missing(&stems, "metal", &[]).is_empty());
        assert_eq!(missing(&stems, "vulkan", &[]), ["shadows"]);
    }

    #[test]
    fn the_repositorys_goldens_and_baselines_are_complete_for_their_adapters() {
        let goldens = stems_by_directory(Path::new(GOLDEN_DIRECTORY), "png");
        assert!(missing(&goldens, "metal", &[]).is_empty());
        assert!(!missing(&goldens, "no-such-backend", &[]).is_empty());
        let baselines = stems_by_directory(Path::new(BASELINE_DIRECTORY), "json");
        let scenes = ReferenceScene::ALL.map(ReferenceScene::name);
        assert!(missing(&baselines, "apple-m4-pro", &scenes).is_empty());
    }

    #[test]
    fn utilisation_is_the_busiest_gpus() {
        assert_eq!(parse_nvidia_smi_utilization("7\n43\n"), Some(43));
        assert_eq!(parse_nvidia_smi_utilization("[N/A]\n"), None);
        let ioreg = r#"| "PerformanceStatistics" = {"In use system memory"=123,"Device Utilization %"=27,"Renderer Utilization %"=25}"#;
        assert_eq!(parse_ioreg_utilization(ioreg), Some(27));
        assert_eq!(parse_ioreg_utilization("no statistics"), None);
    }

    #[test]
    fn a_load_average_over_2_warns_and_names_it() {
        assert_eq!(parse_load_average("{ 2.50 1.98 1.71 }\n"), Some(2.5));
        assert_eq!(
            parse_load_average("1.00 0.58 0.59 1/389 12345\n"),
            Some(1.0)
        );
        assert_eq!(parse_load_average(""), None);
        let busy = load_check(Some(2.5));
        assert_eq!(busy.verdict, Verdict::Warn);
        assert!(busy.detail.contains("2.50"), "{}", busy.detail);
        assert_eq!(load_check(Some(1.0)).verdict, Verdict::Ok);
        assert_eq!(load_check(None).verdict, Verdict::Note);
    }

    #[test]
    fn a_mac_on_battery_and_a_full_screen_application_warn() {
        let battery = "Now drawing from 'Battery Power'\n -InternalBattery-0 (id=23199843)\t82%; discharging; 11:13 remaining present: true\n";
        let charger = "Now drawing from 'AC Power'\n -InternalBattery-0 (id=23199843)\t100%; charged; 0:00 remaining present: true\n";
        assert_eq!(power_check(Some(battery)).verdict, Verdict::Warn);
        assert_eq!(power_check(Some(charger)).verdict, Verdict::Ok);
        assert_eq!(power_check(Some("no source")).verdict, Verdict::Note);
        assert_eq!(power_check(None).verdict, Verdict::Note);
        // QUERY_USER_NOTIFICATION_STATE: 2 a full-screen application, 3 an
        // exclusive full-screen Direct3D one, 1 a locked machine, 5 none.
        assert_eq!(display_check(Some("2\r\n")).verdict, Verdict::Warn);
        assert_eq!(display_check(Some("3\r\n")).verdict, Verdict::Warn);
        assert_eq!(display_check(Some("1\r\n")).verdict, Verdict::Ok);
        assert_eq!(display_check(Some("5\r\n")).verdict, Verdict::Ok);
        assert_eq!(display_check(Some("")).verdict, Verdict::Note);
        assert_eq!(display_check(Some("0\r\n")).verdict, Verdict::Note);
        assert_eq!(display_check(None).verdict, Verdict::Note);
    }

    #[test]
    fn praxis_processes_come_from_either_listing_without_this_one() {
        let binaries = ["praxis".to_owned(), "goldens".to_owned()];
        let tasklist = "\"praxis.exe\",\"4120\",\"Console\",\"1\",\"9.436 K\"\n\
                        \"praxis-0a1b2c3d4e5f6789.exe\",\"77\",\"Console\",\"1\",\"8 K\"\n\
                        \"goldens-7ecf3aef1db514ba.exe\",\"79\",\"Console\",\"1\",\"8 K\"\n\
                        \"praxis-launcher.exe\",\"80\",\"Console\",\"1\",\"8 K\"\n\
                        \"praxisd.exe\",\"78\",\"Console\",\"1\",\"8 K\"\n\
                        \"cargo.exe\",\"90\",\"Console\",\"1\",\"8 K\"";
        assert_eq!(
            praxis_processes(&parse_tasklist(tasklist), 4120, &binaries),
            [
                (77, "praxis-0a1b2c3d4e5f6789.exe".to_owned()),
                (79, "goldens-7ecf3aef1db514ba.exe".to_owned()),
            ]
        );
        let ps = "  412 /Users/owner/praxis/target/release/praxis\n 9001 /bin/zsh\n";
        assert_eq!(
            praxis_processes(&parse_ps(ps), 1, &binaries),
            [(412, "/Users/owner/praxis/target/release/praxis".to_owned())]
        );
    }

    #[test]
    fn a_process_outside_praxis_at_half_a_core_or_more_is_busy_whatever_the_locale() {
        let binaries = ["praxis".to_owned(), "goldens".to_owned()];
        let listing = "  412 357.0 /Users/owner/praxis/target/release/praxis\n\
                       77 120,4 /Library/Daemon Agent/agentd\n\
                       78  50.0 /usr/bin/indexer\n\
                       79  49.9 /bin/zsh\n\
                       80 99.0 goldens-7ecf3aef1db514ba\n\
                       81 100.0 target/release/praxis-before\n";
        let busy = busy_outside_praxis(&parse_ps_with_cpu(listing), 81, &binaries);
        assert_eq!(
            busy,
            [
                "/Library/Daemon Agent/agentd 77 at 120%",
                "/usr/bin/indexer 78 at 50%"
            ]
        );
        let check = processes_check(Some(Vec::new()), Some(busy));
        assert_eq!(check.verdict, Verdict::Warn);
        assert!(check.detail.contains("agentd 77"), "{}", check.detail);
        assert_eq!(
            processes_check(Some(vec!["praxis 9".to_owned()]), None).verdict,
            Verdict::Warn
        );
        assert_eq!(
            processes_check(Some(Vec::new()), Some(Vec::new())).verdict,
            Verdict::Ok
        );
        assert_eq!(
            processes_check(Some(Vec::new()), None).verdict,
            Verdict::Note
        );
        assert_eq!(processes_check(None, None).verdict, Verdict::Note);
    }

    #[test]
    fn the_live_milestone_is_the_lowest_numbered_open_one() {
        assert_eq!(live_milestone(&["M10", "M3", "Backlog", "M4"]), Some("M3"));
        assert_eq!(live_milestone(&["M4", "M3.5"]), Some("M3.5"));
        assert_eq!(live_milestone(&["M3.10", "M4", "M3.9"]), Some("M3.9"));
        assert_eq!(live_milestone(&["M4", "M3.x", "M3."]), Some("M4"));
        assert_eq!(live_milestone(&["Backlog"]), None);
    }

    #[test]
    fn long_lists_count_what_they_leave_out() {
        let names: Vec<_> = (1..=6).map(|number| format!("#{number}")).collect();
        assert_eq!(listed(&names[..2]), "#1, #2");
        assert_eq!(listed(&names), "#1, #2, #3, #4 and 2 more");
    }
}
