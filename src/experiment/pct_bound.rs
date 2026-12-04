//! Exact PCT `p_b` against PCT's bound

use super::parallel_map;
use crate::{
    Bug, Pct, Uniform,
    analytical::{enumerate, pct_probability},
    model::{Config, INVARIANTS},
};

/// Exact PCT `p_b` for one bug, configuration and depth
#[derive(Debug, Clone)]
pub struct PctRow {
    pub bug: Bug,
    pub config: Config,
    pub states: usize,
    pub k: usize,
    pub depth: usize,
    pub p_b: f64,
    pub bound: f64,
    /// The smallest swept depth with a non-zero `p_b` for this bug and configuration, i.e. the
    /// bug's measured depth. `None` if no swept depth exposes it.
    pub min_depth: Option<usize>,
}

impl PctRow {
    pub const HEADER: &'static str =
        "bug,number,queue_size,requests,states,k,depth,p_b,bound,ratio,estimated_depth,min_depth";

    pub fn csv(&self) -> String {
        let ratio = if self.p_b > 0.0 {
            self.p_b / self.bound
        } else {
            0.0
        };
        let opt = |d: Option<usize>| d.map_or_else(String::new, |d| d.to_string());
        format!(
            "{},{},{},{},{},{},{},{:.9e},{:.9e},{:.6},{},{}",
            self.bug.name(),
            self.bug.number().unwrap_or(0),
            self.config.queue_size,
            self.config.requests,
            self.states,
            self.k,
            self.depth,
            self.p_b,
            self.bound,
            ratio,
            opt(self.bug.estimated_depth()),
            opt(self.min_depth),
        )
    }
}

/// For every bug and configuration, exact PCT `p_b` at depths `1..=max_depth`, with `k` the
/// longest run in that bug's state graph
///
/// # Panics
///
/// Panics if a state graph has more than `max_states` states or a cycle.
pub fn pct_sweep(
    bugs: &[Bug],
    configs: &[Config],
    max_depth: usize,
    max_states: usize,
) -> Vec<PctRow> {
    let jobs: Vec<(Bug, Config)> = bugs
        .iter()
        .flat_map(|&bug| configs.iter().map(move |&config| (bug, config)))
        .collect();

    // the state graph for k, once per bug and configuration
    let graphs = parallel_map(jobs, |(bug, config)| {
        // enumerated here instead of with `run_length` because the row also reports the state count
        let graph = enumerate(config.simulation(bug), INVARIANTS, &Uniform, max_states)
            .unwrap_or_else(|e| panic!("bug {bug}, {config:?}: {e}"));
        let k = graph
            .longest_run()
            .unwrap_or_else(|| panic!("bug {bug}, {config:?}: cycle in the state graph"));
        (bug, config, graph.states.len(), k)
    });

    // one job per depth, so the slow deep ones are spread across cores
    let jobs: Vec<_> = graphs
        .into_iter()
        .flat_map(|(bug, config, states, k)| {
            (1..=max_depth).map(move |depth| (bug, config, states, k, depth))
        })
        .collect();
    let mut rows = parallel_map(jobs, |(bug, config, states, k, depth)| {
        let sim = config.simulation(bug);
        let p_b = pct_probability(&sim, INVARIANTS, depth, k, |s| bug.exposed_by(s));
        PctRow {
            bug,
            config,
            states,
            k,
            depth,
            p_b,
            bound: Pct::bound(k, depth),
            min_depth: None,
        }
    });
    fill_min_depth(&mut rows);
    rows
}

/// Sets every row's `min_depth` from the rows sharing its bug and configuration
fn fill_min_depth(rows: &mut [PctRow]) {
    let min_depths: Vec<Option<usize>> = rows
        .iter()
        .map(|row| {
            rows.iter()
                .filter(|r| r.bug == row.bug && r.config == row.config && r.p_b > 0.0)
                .map(|r| r.depth)
                .min()
        })
        .collect();
    for (row, min_depth) in rows.iter_mut().zip(min_depths) {
        row.min_depth = min_depth;
    }
}
