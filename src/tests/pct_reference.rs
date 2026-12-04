//! PCT exactly as written in Burckhardt et al. (ASPLOS 2010), Figure 7, as a reference to compare
//! the harness's [`Pct`] against.

use crate::{
    Bug, Pct, Simulation, Strategy, TaskId,
    analytical::{pct_probability, run_length},
    model::INVARIANTS,
};

/// A task's slot in `p`, kept local so the reference shares as little as possible with the harness
const fn slot(t: TaskId) -> usize {
    match t {
        TaskId::Driver => 0,
        TaskId::Device => 1,
    }
}

/// `RandS(n, k, d)`, line for line:
///
/// ```text
/// for all t: p[t] <- d + pi(t) - 1
/// while en(S) != {} do
///     t <- element of en(S) such that p[t] maximal
///     S <- S t
///     for all i in {1, ..., d - 1} do
///         if length(S) = k_i then p[t] = d - i
/// ```
///
/// [`Strategy::choose`] is asked before each step, so the check after step `length(S)` is done at
/// the start of the next call, on the thread that ran last.
struct Paper {
    p: [usize; TaskId::COUNT],
    /// `k_1, ..., k_{d-1}`, in label order, each in `1..=k`
    k: Vec<usize>,
    d: usize,
    last: Option<TaskId>,
}

impl Strategy for Paper {
    fn choose(&mut self, step: usize, enabled: &[TaskId]) -> TaskId {
        // `step` steps have been taken, so length(S) = step
        if let Some(t) = self.last {
            for (i, &k_i) in self.k.iter().enumerate() {
                if step == k_i {
                    self.p[slot(t)] = self.d - (i + 1);
                }
            }
        }
        let t = *enabled
            .iter()
            .max_by_key(|t| self.p[slot(**t)])
            .expect("enabled is never empty");
        self.last = Some(t);
        t
    }
}

/// Every labelled tuple `(k_1, ..., k_{d-1})` in `{1, ..., k}^(d-1)`, written out independently of
/// the harness's enumeration
fn tuples(points: usize, k: usize) -> Vec<Vec<usize>> {
    (0..points).fold(vec![vec![]], |acc, _| {
        acc.into_iter()
            .flat_map(|prefix| {
                (1..=k).map(move |x| {
                    let mut t = prefix.clone();
                    t.push(x);
                    t
                })
            })
            .collect()
    })
}

/// For every bug, small configurations and depths 1 to 3, and every random choice PCT can make, the
/// harness's [`Pct`] and the paper's algorithm schedule identically. Since both enumerate the same
/// choices, the exact PCT `p_b` is the paper's.
#[test]
fn harness_pct_schedules_exactly_like_the_paper() {
    let mut checked = 0u64;
    for bug in std::iter::once(Bug::None).chain(Bug::planted()) {
        for (q, r) in [(1, 1), (2, 2)] {
            let sim = Simulation::virtqueue(q, r, bug);
            let k = run_length(&sim, INVARIANTS, 1_000_000).unwrap();
            for d in 1..=3 {
                for p in [[d + 1, d], [d, d + 1]] {
                    for points in tuples(d - 1, k) {
                        let mut paper = Paper {
                            p,
                            k: points.clone(),
                            d,
                            last: None,
                        };
                        let mut ours = Pct::new(p, points.clone(), d);
                        let expected = sim.clone().run(&mut paper, INVARIANTS, k);
                        let got = sim.clone().run(&mut ours, INVARIANTS, k);
                        assert_eq!(
                            got.trace, expected.trace,
                            "bug {bug} q={q} r={r} d={d} priorities {p:?} change points {points:?}"
                        );
                        checked += 1;
                    }
                }
            }
        }
    }
    assert!(checked > 10_000, "only {checked} schedules compared");
}

/// The exact enumeration counts each of the `n! k^(d-1)` choices once: computing `p_b` by
/// running the paper's algorithm over [`tuples`] gives the same number
#[test]
fn exact_pct_matches_the_paper_enumerated_independently() {
    for bug in Bug::planted() {
        let sim = Simulation::virtqueue(2, 2, bug);
        let k = run_length(&sim, INVARIANTS, 1_000_000).unwrap();
        for d in 1..=3 {
            let mut hits = 0u32;
            let mut total = 0u32;
            for p in [[d + 1, d], [d, d + 1]] {
                for points in tuples(d - 1, k) {
                    let mut paper = Paper {
                        p,
                        k: points,
                        d,
                        last: None,
                    };
                    let status = sim.clone().run(&mut paper, INVARIANTS, k).status;
                    hits += u32::from(bug.exposed_by(&status));
                    total += 1;
                }
            }
            let reference = f64::from(hits) / f64::from(total);
            let ours = pct_probability(&sim, INVARIANTS, d, k, |s| bug.exposed_by(s));
            assert!(
                (ours - reference).abs() < 1e-12,
                "bug {bug} d={d}: harness {ours}, paper {reference}"
            );
        }
    }
}
