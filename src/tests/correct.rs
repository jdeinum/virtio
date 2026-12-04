//! The correct protocol must never fail, under any schedule. Checked exactly by enumerating every
//! reachable state, and by sampling seeds through the same strategies a campaign uses.

use crate::{
    Bug, Device, Driver, Pct, Policy, RunStatus, Sampled, Simulation, Sticky, Uniform,
    analytical::{enumerate, pct_probability, run_length},
    model::INVARIANTS,
};

type Sim = Simulation<Driver, Device>;

/// Small enough to enumerate quickly, and covering a full queue, wrap around and q < r
const CONFIGS: [(u16, u16); 7] = [(1, 1), (1, 3), (2, 1), (2, 2), (2, 4), (4, 3), (4, 5)];

fn simulation(queue_size: u16, requests: u16) -> Sim {
    Simulation::virtqueue(queue_size, requests, Bug::None)
}

/// Every terminal state reachable under `policy` is a clean finish
fn every_terminal_is_done(policy: &impl Policy) {
    for (q, r) in CONFIGS {
        let graph = enumerate(simulation(q, r), INVARIANTS, policy, 1_000_000).unwrap();
        for (world, status) in graph.states.iter().zip(&graph.status) {
            assert!(
                !status.is_terminal() || *status == RunStatus::Done,
                "q={q} r={r}: reachable {status:?} in {world:?}"
            );
        }
        let p = graph.absorption_probability(|_, s| *s == RunStatus::Done);
        assert!((p - 1.0).abs() < 1e-9, "q={q} r={r}: P(done) = {p}");
        assert!(graph.longest_run().is_some(), "q={q} r={r}: cycle");
    }
}

#[test]
fn uniform_always_finishes() {
    every_terminal_is_done(&Uniform);
}

#[test]
fn sticky_always_finishes() {
    every_terminal_is_done(&Sticky { stay: 0.9 });
}

#[test]
fn exact_pct_always_finishes() {
    for (q, r) in [(2, 2), (2, 3)] {
        let sim = simulation(q, r);
        let k = run_length(&sim, INVARIANTS, 1_000_000).unwrap();
        for depth in 1..=3 {
            let p = pct_probability(&sim, INVARIANTS, depth, k, |s| *s == RunStatus::Done);
            assert!(
                (p - 1.0).abs() < 1e-12,
                "q={q} r={r} d={depth}: P(done) = {p}"
            );
        }
    }
}

#[test]
fn seed_sweep_always_finishes() {
    let (q, r) = (4, 8);
    for seed in 0..500 {
        for status in [
            simulation(q, r)
                .run(&mut Sampled::new(Uniform, seed), INVARIANTS, 10_000)
                .status,
            simulation(q, r)
                .run(
                    &mut Sampled::new(Sticky { stay: 0.95 }, seed),
                    INVARIANTS,
                    10_000,
                )
                .status,
            simulation(q, r)
                .run(&mut Pct::sample(seed, 3, 150), INVARIANTS, 10_000)
                .status,
        ] {
            assert_eq!(status, RunStatus::Done, "seed {seed}");
        }
    }
}
