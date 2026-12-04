//! The experiments as values, and named presets of them.
//!
//! An [`Experiment`] is one run that produces a CSV, parsed from the command line or built by a
//! [`Preset`]. [`run_suite`] runs every step of a preset into a directory, one CSV per step, so the
//! whole campaign is one command and a crashed run can be resumed.

use super::{
    Budget, PctRow, PolicyRow, Table, ValidationRow, pct_sweep, policies, policy_sweep, validate,
};
use crate::{Bug, PolicyChoice, StrategyChoice, model::Config};
use std::{
    fmt::Write as _,
    fs, io,
    path::Path,
    process::Command,
    time::{Duration, Instant},
};

/// One of the report's experiments over every planted bug
#[derive(Debug, Clone, clap::Subcommand)]
pub enum Experiment {
    /// Exact PCT `p_b` against PCT's bound, for every depth up to `--max-depth`, as `r` grows
    PctBound {
        /// Queue sizes to run
        #[arg(long, value_delimiter = ',', default_values_t = [2, 4])]
        queue_sizes: Vec<u16>,

        /// Request counts to run
        #[arg(long, value_delimiter = ',', default_values_t = [1, 2, 3, 4, 5, 6, 7, 8])]
        requests: Vec<u16>,

        #[arg(long, default_value_t = 3)]
        max_depth: usize,
    },

    /// Exact `p_b` under uniform, and under biased and sticky across their parameter
    Policies {
        /// Queue sizes to run
        #[arg(long, value_delimiter = ',', default_values_t = [2, 4])]
        queue_sizes: Vec<u16>,

        /// Request counts to run
        #[arg(long, value_delimiter = ',', default_values_t = [3, 6])]
        requests: Vec<u16>,

        /// Spacing of the biased and sticky parameter, swept over (0, 1)
        #[arg(long, default_value_t = 0.05)]
        step: f64,
    },

    /// Sample seeded runs of every strategy until `--failures` runs expose the bug, and check the
    /// rate and the runs until failure against the exact `p_b`
    Validate {
        /// Queue sizes to run
        #[arg(long, value_delimiter = ',', default_values_t = [2])]
        queue_sizes: Vec<u16>,

        /// Request counts to run
        #[arg(long, value_delimiter = ',', default_values_t = [3])]
        requests: Vec<u16>,

        /// Biased parameters to validate, besides uniform
        #[arg(long, value_delimiter = ',', default_values_t = [0.25, 0.75])]
        biased: Vec<f64>,

        /// Sticky parameters to validate, besides uniform
        #[arg(long, value_delimiter = ',', default_values_t = [0.25, 0.8])]
        sticky: Vec<f64>,

        /// Validate PCT at every depth up to this one
        #[arg(long, default_value_t = 3)]
        max_depth: usize,

        /// Stop each job once this many runs have exposed the bug
        #[arg(long, default_value_t = 100)]
        failures: u64,

        /// Stop each job after this many runs regardless
        #[arg(long, default_value_t = 10_000_000)]
        max_runs: u64,

        /// Runs to try when the exact `p_b` is zero, all of which must pass
        #[arg(long, default_value_t = 100_000)]
        zero_runs: u64,

        /// The first seed of every job
        #[arg(long, default_value_t = 0)]
        seed: u64,
    },
}

impl Experiment {
    /// Runs the experiment over every planted bug
    ///
    /// # Panics
    ///
    /// Panics if a state graph has more than `max_states` states or a cycle.
    pub fn run(&self, max_states: usize) -> Table {
        let bugs: Vec<Bug> = Bug::planted().collect();
        match self {
            Self::PctBound {
                queue_sizes,
                requests,
                max_depth,
            } => Table {
                header: PctRow::HEADER,
                rows: pct_sweep(
                    &bugs,
                    &configs(queue_sizes, requests),
                    *max_depth,
                    max_states,
                )
                .iter()
                .map(PctRow::csv)
                .collect(),
            },

            Self::Policies {
                queue_sizes,
                requests,
                step,
            } => {
                #[expect(
                    clippy::cast_possible_truncation,
                    clippy::cast_sign_loss,
                    reason = "a handful of points in (0, 1)"
                )]
                let n = (1.0 / step).round() as u32;
                // computed from the index, so 0.05 steps print as 0.35 and not 0.35000000000000003
                let params: Vec<f64> = (1..n).map(|i| f64::from(i) / f64::from(n)).collect();
                Table {
                    header: PolicyRow::HEADER,
                    rows: policy_sweep(
                        &bugs,
                        &configs(queue_sizes, requests),
                        &policies(&params),
                        max_states,
                    )
                    .iter()
                    .map(PolicyRow::csv)
                    .collect(),
                }
            }

            Self::Validate {
                queue_sizes,
                requests,
                biased,
                sticky,
                max_depth,
                failures,
                max_runs,
                zero_runs,
                seed,
            } => {
                let samplers: Vec<StrategyChoice> = std::iter::once(PolicyChoice::Uniform)
                    .chain(biased.iter().map(|&driver| PolicyChoice::Biased { driver }))
                    .chain(sticky.iter().map(|&stay| PolicyChoice::Sticky { stay }))
                    .map(StrategyChoice::Policy)
                    .chain((1..=*max_depth).map(|depth| StrategyChoice::Pct { depth }))
                    .collect();
                let budget = Budget {
                    failures: *failures,
                    max_runs: *max_runs,
                    zero_runs: *zero_runs,
                    seed: *seed,
                };
                Table {
                    header: ValidationRow::HEADER,
                    rows: validate(
                        &bugs,
                        &configs(queue_sizes, requests),
                        &samplers,
                        budget,
                        max_states,
                    )
                    .iter()
                    .map(ValidationRow::csv)
                    .collect(),
                }
            }
        }
    }
}

/// A named set of experiments
#[derive(Debug, Clone, Copy, clap::ValueEnum)]
pub enum Preset {
    /// Small enough for a laptop: a couple of minutes and a few GB
    Quick,

    /// The report's full campaign: r up to 14, PCT depth 4, 1000 failures per validation. Needs
    /// about 32 GB, see `--jobs`.
    Full,
}

impl Preset {
    /// The state limit the preset needs. The full preset's largest graph (q = 4, r = 12) has about
    /// 6.5M states.
    pub const fn max_states(self) -> usize {
        match self {
            Self::Quick => 5_000_000,
            Self::Full => 20_000_000,
        }
    }

    /// The steps of the preset, each named after the CSV it writes
    pub fn steps(self) -> Vec<(&'static str, Experiment)> {
        match self {
            Self::Quick => vec![
                (
                    "pct_bound",
                    Experiment::PctBound {
                        queue_sizes: vec![2, 4],
                        requests: (1..=8).collect(),
                        max_depth: 3,
                    },
                ),
                (
                    "policies",
                    Experiment::Policies {
                        queue_sizes: vec![2, 4],
                        requests: vec![3, 6],
                        step: 0.05,
                    },
                ),
                (
                    "validate",
                    validation(vec![2], vec![3], 3, 100, 10_000_000, 100_000),
                ),
            ],

            // q = 2's state graph grows more slowly, so r can go higher than for q = 4
            Self::Full => vec![
                (
                    "pct_bound_q2",
                    Experiment::PctBound {
                        queue_sizes: vec![2],
                        requests: (1..=14).collect(),
                        max_depth: 4,
                    },
                ),
                (
                    "pct_bound_q4",
                    Experiment::PctBound {
                        queue_sizes: vec![4],
                        requests: (1..=12).collect(),
                        max_depth: 4,
                    },
                ),
                (
                    "policies",
                    Experiment::Policies {
                        queue_sizes: vec![2, 4],
                        requests: vec![3, 6, 9],
                        step: 0.05,
                    },
                ),
                // 1000 failures narrows each interval to about +-6%
                (
                    "validate",
                    validation(vec![2, 4], vec![3, 6], 4, 1_000, 200_000_000, 1_000_000),
                ),
            ],
        }
    }
}

/// A validation step with the default strategies
fn validation(
    queue_sizes: Vec<u16>,
    requests: Vec<u16>,
    max_depth: usize,
    failures: u64,
    max_runs: u64,
    zero_runs: u64,
) -> Experiment {
    Experiment::Validate {
        queue_sizes,
        requests,
        biased: vec![0.25, 0.75],
        sticky: vec![0.25, 0.8],
        max_depth,
        failures,
        max_runs,
        zero_runs,
        seed: 0,
    }
}

/// Runs every step of `preset` into `out`: `<step>.csv`, and `<step>.manifest.txt` recording how
/// it was produced (commit, limits, parameters, time taken).
///
/// A step whose CSV already exists is skipped unless `force`, so an interrupted suite picks up
/// where it stopped, and its manifest is left alone, so it still describes that CSV. Each CSV is
/// written to a `.partial` file first and renamed once complete, so a crash never leaves a
/// truncated CSV that would be skipped next time.
///
/// # Errors
///
/// Returns any error from creating `out` or writing to it.
///
/// # Panics
///
/// Panics if a state graph has more than `max_states` states or a cycle.
pub fn run_suite(preset: Preset, out: &Path, force: bool, max_states: usize) -> io::Result<()> {
    fs::create_dir_all(out)?;
    let steps = preset.steps();
    let commit = git_commit();

    let suite = Instant::now();
    for (i, (name, experiment)) in steps.iter().enumerate() {
        let csv = out.join(format!("{name}.csv"));
        let progress = format!("[{}/{}] {name}", i + 1, steps.len());

        if !force && fs::metadata(&csv).is_ok_and(|m| m.len() > 0) {
            eprintln!("{progress}: skipped, {} exists", csv.display());
            continue;
        }

        eprintln!("{progress}: running");
        let start = Instant::now();
        let table = experiment.run(max_states);
        let took = start.elapsed();

        let partial = out.join(format!("{name}.csv.partial"));
        fs::write(&partial, table.csv())?;
        fs::rename(&partial, &csv)?;

        let mut manifest = String::new();
        let _ = writeln!(manifest, "preset:     {preset:?}");
        let _ = writeln!(manifest, "commit:     {commit}");
        let _ = writeln!(manifest, "max_states: {max_states}");
        let _ = writeln!(manifest, "jobs:       {}", super::worker_count());
        let _ = writeln!(manifest, "rows:       {}", table.rows.len());
        let _ = writeln!(manifest, "took:       {}", human(took));
        let _ = writeln!(manifest, "experiment: {experiment:?}");
        fs::write(out.join(format!("{name}.manifest.txt")), manifest)?;

        eprintln!(
            "{progress}: {} rows in {}, wrote {}",
            table.rows.len(),
            human(took),
            csv.display()
        );
    }
    eprintln!("suite done in {}", human(suite.elapsed()));
    Ok(())
}

/// The commit the binary was run from, marked dirty if the tree has changes. Best effort: the suite
/// still runs outside a git checkout.
fn git_commit() -> String {
    let git = |args: &[&str]| {
        Command::new("git")
            .args(args)
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
    };
    git(&["rev-parse", "HEAD"]).map_or_else(
        || "unknown".to_owned(),
        |commit| {
            let dirty = git(&["status", "--porcelain"]).is_some_and(|s| !s.is_empty());
            if dirty {
                format!("{commit}-dirty")
            } else {
                commit
            }
        },
    )
}

fn human(d: Duration) -> String {
    let s = d.as_secs();
    match s {
        0..60 => format!("{:.1}s", d.as_secs_f64()),
        60..3600 => format!("{}m{:02}s", s / 60, s % 60),
        _ => format!("{}h{:02}m", s / 3600, s / 60 % 60),
    }
}

fn configs(queue_sizes: &[u16], requests: &[u16]) -> Vec<Config> {
    queue_sizes
        .iter()
        .flat_map(|&queue_size| {
            requests.iter().map(move |&requests| Config {
                queue_size,
                requests,
            })
        })
        .collect()
}
