//! Every planted bug must be reachable, and must show itself the way the report says it does.
//! Bugs that are not planted yet are skipped, see [`Bug::is_planted`].

use crate::{
    Bug, Observed, Simulation, Uniform,
    analytical::{enumerate, pct_probability, run_length},
    model::INVARIANTS,
};

/// Small, but with room for the driver to publish while the device is mid-batch
const CONFIGS: [(u16, u16); 3] = [(2, 2), (2, 3), (4, 3)];

/// The planted bugs that reach a terminal state, so an exact analysis can see them
fn terminating_bugs() -> impl Iterator<Item = Bug> {
    Bug::planted().filter(|bug| !matches!(bug.observed(), None | Some(Observed::Livelock)))
}

#[test]
fn every_planted_bug_is_reachable_under_uniform() {
    for bug in terminating_bugs() {
        let reachable = CONFIGS.into_iter().any(|(q, r)| {
            let graph = enumerate(
                Simulation::virtqueue(q, r, bug),
                INVARIANTS,
                &Uniform,
                1_000_000,
            )
            .unwrap();
            graph.absorption_probability(|_, s| bug.exposed_by(s)) > 0.0
        });
        assert!(reachable, "bug {bug} is never exposed");
    }
}

#[test]
fn every_planted_bug_is_found_by_pct_at_its_estimated_depth() {
    for bug in terminating_bugs() {
        let depth = bug.estimated_depth().unwrap();
        let (q, r) = (2, 3);
        let sim = Simulation::virtqueue(q, r, bug);
        let k = run_length(&sim, INVARIANTS, 1_000_000).unwrap();
        let p = pct_probability(&sim, INVARIANTS, depth, k, |s| bug.exposed_by(s));
        assert!(p > 0.0, "bug {bug}: PCT depth {depth} never exposes it");
    }
}
