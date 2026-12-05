//! The command line: argument parsing, and the commands that print to the terminal.

use crate::{
    Bug, Device, Driver, Outcome, Pct, PolicyChoice, RunStatus, Simulation, StrategyChoice,
    analytical::{enumerate, pct_probability, run_length},
    experiment::{self, Experiment, Preset},
    model::{Config, INVARIANTS},
};
use clap::{Args, Parser, Subcommand};
use std::{collections::BTreeMap, path::PathBuf};

type Sim = Simulation<Driver, Device>;
type Status = RunStatus<Driver, Device>;

/// Seeded schedules and exact bug probabilities for a single split virtqueue
#[derive(Debug, Parser)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Run one seeded schedule
    Run {
        #[command(subcommand)]
        strategy: StrategyArg,
    },

    /// Run many seeds and count how each run ended
    Sweep {
        #[command(subcommand)]
        strategy: StrategyArg,

        /// Number of seeds, starting from `--seed`
        #[arg(long, default_value_t = 10_000)]
        runs: u64,
    },

    /// Compute exact outcome probabilities under a policy and under PCT
    Analyze {
        #[command(flatten)]
        target: Target,

        #[command(subcommand)]
        policy: Option<PolicyChoice>,

        /// Compute exact PCT for every depth up to this one
        #[arg(long, default_value_t = 3)]
        max_depth: usize,

        /// Give up if more states than this are reachable
        #[arg(long, default_value_t = 5_000_000)]
        max_states: usize,
    },

    /// Run the report's experiments over every planted bug: one experiment printed as CSV, or a
    /// whole suite
    Experiment {
        #[command(subcommand)]
        experiment: ExperimentCmd,

        /// Give up if more states than this are reachable. Defaults to the preset's limit for a
        /// suite, and to 5,000,000 otherwise.
        #[arg(long, global = true)]
        max_states: Option<usize>,

        /// Jobs to run at once. Defaults to every core; lower it if the state graphs do not fit
        /// in memory together.
        #[arg(long, global = true)]
        jobs: Option<usize>,
    },
}

#[derive(Debug, Clone, Subcommand)]
enum ExperimentCmd {
    #[command(flatten)]
    One(Experiment),

    /// Run every step of a preset into a directory, one CSV per step. Steps whose CSV already
    /// exists are skipped, so an interrupted suite can be resumed by running it again.
    Suite {
        #[arg(value_enum)]
        preset: Preset,

        /// Directory for the CSVs and `manifest.txt`. Defaults to `results/<preset>`.
        #[arg(long)]
        out: Option<PathBuf>,

        /// Rerun steps whose CSV already exists
        #[arg(long)]
        force: bool,
    },

    /// Compute the statistics for the validation CSVs in a results directory, writing them to
    /// `<dir>/report/` and printing a summary. Reads only the CSVs; nothing is sampled again.
    Report {
        /// A results directory, e.g. `results/quick`
        dir: PathBuf,
    },
}

/// The queue being simulated, and the bug planted in it
#[derive(Debug, Clone, Copy, Args)]
struct Target {
    #[command(flatten)]
    config: Config,

    /// The bug planted in the device, `none` for the correct protocol
    #[arg(long, value_enum, default_value_t = Bug::None)]
    bug: Bug,
}

impl Target {
    fn simulation(self) -> Sim {
        self.config.simulation(self.bug)
    }

    /// Exits if the bug is not planted yet, since it would silently run the correct protocol
    fn check(self) {
        if !self.bug.is_planted() {
            eprintln!("bug {} is not planted yet", self.bug);
            std::process::exit(2);
        }
    }
}

/// Options every strategy takes
#[derive(Debug, Clone, Copy, Args)]
struct Common {
    #[command(flatten)]
    target: Target,

    /// Seed for the strategy's random choices
    #[arg(long, default_value_t = rand::random(), hide_default_value = true)]
    seed: u64,

    /// Give up after this many steps
    #[arg(long, default_value_t = 10_000)]
    max_steps: usize,
}

/// A strategy and its parameters, as the `run` and `sweep` commands take them
#[derive(Debug, Clone, Copy, Subcommand)]
enum StrategyArg {
    /// Uniformly random
    Random {
        #[command(flatten)]
        common: Common,
    },

    /// The driver with probability `driver` when both can run
    Biased {
        #[command(flatten)]
        common: Common,

        #[arg(long)]
        driver: f64,
    },

    /// Keep running the last task with probability `stay` when both can run
    Sticky {
        #[command(flatten)]
        common: Common,

        #[arg(long)]
        stay: f64,
    },

    /// Probabilistic concurrency testing
    Pct {
        #[command(flatten)]
        common: Common,

        /// The bug depth to target: one more than the number of priority change points
        #[arg(long, default_value_t = 2)]
        depth: usize,

        /// PCT's `k`, the run length change points are drawn from. Defaults to the longest run,
        /// found by enumerating the state graph.
        #[arg(long)]
        k: Option<usize>,
    },
}

impl StrategyArg {
    const fn common(&self) -> Common {
        match self {
            Self::Random { common }
            | Self::Biased { common, .. }
            | Self::Sticky { common, .. }
            | Self::Pct { common, .. } => *common,
        }
    }

    /// The strategy without the options every strategy shares
    const fn choice(&self) -> StrategyChoice {
        match *self {
            Self::Random { .. } => StrategyChoice::Policy(PolicyChoice::Uniform),
            Self::Biased { driver, .. } => StrategyChoice::Policy(PolicyChoice::Biased { driver }),
            Self::Sticky { stay, .. } => StrategyChoice::Policy(PolicyChoice::Sticky { stay }),
            Self::Pct { depth, .. } => StrategyChoice::Pct { depth },
        }
    }

    /// Runs one schedule with the given seed
    fn run(&self, seed: u64, k: usize) -> Outcome<Driver, Device> {
        let common = self.common();
        common.target.simulation().run(
            &mut *self.choice().strategy(seed, k),
            INVARIANTS,
            common.max_steps,
        )
    }

    /// PCT's `k`: given, or else the longest run in the state graph. The other strategies don't use
    /// it.
    fn k(&self) -> usize {
        match *self {
            Self::Pct { k: Some(k), .. } => k,
            Self::Pct { common, .. } => {
                run_length(&common.target.simulation(), INVARIANTS, 5_000_000).unwrap_or_else(|e| {
                    eprintln!("cannot find k ({e}); pass --k");
                    std::process::exit(1);
                })
            }
            _ => 0,
        }
    }
}

/// Parses the command line and runs the command
pub fn run() {
    let command = Cli::parse().command;
    match &command {
        Command::Run { strategy } | Command::Sweep { strategy, .. } => {
            strategy.common().target.check();
        }
        Command::Analyze { target, .. } => target.check(),
        Command::Experiment { .. } => {}
    }

    match command {
        Command::Run { strategy } => {
            let seed = strategy.common().seed;
            let outcome = strategy.run(seed, strategy.k());
            println!("bug:    {}", strategy.common().target.bug);
            println!("seed:   {seed}");
            println!("status: {:?}", outcome.status);
            println!("steps:  {}", outcome.trace.len());
            println!("trace:  {:?}", outcome.trace);
        }

        Command::Sweep { strategy, runs } => {
            let k = strategy.k();
            let start = strategy.common().seed;
            let bug = strategy.common().target.bug;
            let mut counts: BTreeMap<String, u64> = BTreeMap::new();
            let mut exposed = 0u64;
            for seed in start..start + runs {
                let outcome = strategy.run(seed, k);
                exposed += u64::from(bug.exposed_by(&outcome.status));
                *counts.entry(describe(&outcome.status)).or_default() += 1;
            }
            println!("bug: {bug}");
            #[expect(clippy::cast_precision_loss, reason = "counts are small")]
            let rate = exposed as f64 / runs as f64;
            println!("{:<40} {exposed:>10} {rate:.6}", "exposed");
            println!();
            for (status, count) in counts {
                #[expect(clippy::cast_precision_loss, reason = "counts are small")]
                let rate = count as f64 / runs as f64;
                println!("{status:<40} {count:>10} {rate:.6}");
            }
        }

        Command::Analyze {
            target,
            policy,
            max_depth,
            max_states,
        } => analyze(
            target,
            policy.unwrap_or(PolicyChoice::Uniform),
            max_depth,
            max_states,
        ),

        Command::Experiment {
            experiment,
            max_states,
            jobs,
        } => {
            if let Some(jobs) = jobs {
                experiment::set_jobs(jobs);
            }
            match experiment {
                ExperimentCmd::One(experiment) => {
                    let max_states = max_states.unwrap_or(5_000_000);
                    print!("{}", experiment.run(max_states).csv());
                }
                ExperimentCmd::Suite { preset, out, force } => {
                    let max_states = max_states.unwrap_or_else(|| preset.max_states());
                    let out = out.unwrap_or_else(|| {
                        PathBuf::from("results").join(format!("{preset:?}").to_lowercase())
                    });
                    if let Err(e) = experiment::run_suite(preset, &out, force, max_states) {
                        eprintln!("suite failed writing to {}: {e}", out.display());
                        std::process::exit(1);
                    }
                }
                ExperimentCmd::Report { dir } => match experiment::report(&dir) {
                    Ok(summary) => print!("{summary}"),
                    Err(e) => {
                        eprintln!("report failed: {e:#}");
                        std::process::exit(1);
                    }
                },
            }
        }
    }
}

/// A status as a stable label, so a sweep and an analysis can be compared line by line
fn describe(status: &Status) -> String {
    match status {
        RunStatus::Violation(violation) => format!("violation: {violation}"),
        other => format!("{other:?}").to_lowercase(),
    }
}

fn analyze(target: Target, policy: PolicyChoice, max_depth: usize, max_states: usize) {
    let graph = match enumerate(
        target.simulation(),
        INVARIANTS,
        &*policy.policy(),
        max_states,
    ) {
        Ok(graph) => graph,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    };
    let k = graph.longest_run().expect("runs are bounded");

    let bug = target.bug;
    println!("bug:             {bug}");
    if let Some(d) = bug.estimated_depth() {
        println!("estimated depth: {d}");
    }
    println!("states:          {}", graph.states.len());
    println!("longest run (k): {k}");

    // every distinct terminal outcome, and its exact probability under the policy
    let mut outcomes: BTreeMap<String, Status> = BTreeMap::new();
    for status in graph.status.iter().filter(|s| s.is_terminal()) {
        outcomes
            .entry(describe(status))
            .or_insert_with(|| status.clone());
    }

    let label = match policy {
        PolicyChoice::Uniform => policy.name().to_string(),
        PolicyChoice::Biased { driver } => format!("{}, driver = {driver}", policy.name()),
        PolicyChoice::Sticky { stay } => format!("{}, stay = {stay}", policy.name()),
    };
    println!("\npolicy ({label}):");
    let p_b = graph.absorption_probability(|_, s| bug.exposed_by(s));
    if let Some(expected) = graph.expected_steps() {
        println!("  {:<40} {expected:.3}", "expected steps");
        if p_b > 0.0 {
            println!("  {:<40} {:.3}", "expected steps per exposure", expected / p_b);
        }
    }
    println!("  {:<40} {p_b:.6}", "exposed (p_b)");
    for (label, status) in &outcomes {
        let p = graph.absorption_probability(|_, s| s == status);
        println!("  {label:<40} {p:.6}");
    }

    let initial = target.simulation();
    for depth in 1..=max_depth {
        let bound = Pct::bound(k, depth);
        println!("\npct depth {depth} (bound for a depth {depth} bug: {bound:.3e}):");
        let p_b = pct_probability(&initial, INVARIANTS, depth, k, |s| bug.exposed_by(s));
        println!("  {:<40} {p_b:.6}", "exposed (p_b)");
        for (label, status) in &outcomes {
            let p = pct_probability(&initial, INVARIANTS, depth, k, |s| s == status);
            println!("  {label:<40} {p:.6}");
        }
    }
}
