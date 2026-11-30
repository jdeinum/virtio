use clap::{Args, Parser, Subcommand};
use harness::{
    Pct, PctBuilder, RandomWalk, SimMem, Simulation,
    invariant::Invariant,
    model::{Device, Driver, Layout},
};

/// Runs one seeded schedule of a single split virtqueue
#[derive(Debug, Parser)]
struct Cli {
    /// How the scheduler picks the next task
    #[command(subcommand)]
    strategy: Strategy,
}

#[derive(Debug, Subcommand)]
enum Strategy {
    /// Uniformly random
    Random {
        #[command(flatten)]
        common: Common,
    },

    /// Probabilistic concurrency testing
    Pct {
        #[command(flatten)]
        common: Common,

        /// Number of priority change points
        #[arg(long, default_value_t = 2)]
        depth: usize,
    },
}

/// Options every strategy takes
#[derive(Debug, Args)]
struct Common {
    /// Seed for the strategy's random choices
    #[arg(long, default_value_t = rand::random(), hide_default_value = true)]
    seed: u64,

    /// Give up after this many steps
    #[arg(long, default_value_t = 10_000)]
    max_steps: usize,

    /// Number of descriptors in the virtqueue
    #[arg(long, default_value_t = 4)]
    queue_size: u16,

    /// Buffers the driver sends before halting
    #[arg(long, default_value_t = 8)]
    requests: u16,
}

fn main() {
    let cli = Cli::parse();

    let outcome = match cli.strategy {
        Strategy::Random { common } => {
            let layout = Layout::new(0, common.queue_size);

            // TODO: Fill in the invariants
            let invariants: &[&dyn Invariant<Driver, Device>] = &[];

            let simulation: Simulation<Driver, Device> = Simulation::new(
                SimMem::new(layout.end()),
                Driver::new(layout, common.requests),
                Device::new(layout, common.requests),
            );
            simulation.run(
                &mut RandomWalk::new(common.seed),
                invariants,
                common.max_steps,
                common.seed,
            )
        }

        Strategy::Pct { common, depth } => {
            let layout = Layout::new(0, common.queue_size);

            // TODO: Fill in the invariants
            let invariants: &[&dyn Invariant<Driver, Device>] = &[];

            let simulation: Simulation<Driver, Device> = Simulation::new(
                SimMem::new(layout.end()),
                Driver::new(layout, common.requests),
                Device::new(layout, common.requests),
            );

            let pct_builder = PctBuilder::new(common.seed, depth, common.max_steps);

            simulation.run(
                &mut Pct::from(pct_builder),
                invariants,
                common.max_steps,
                common.seed,
            )
        }
    };

    println!("seed: {:?}", outcome.seed);
    println!("status: {:?}", outcome.status);
    println!("steps:  {}", outcome.trace.len());
    println!("trace:  {:?}", outcome.trace);
}
