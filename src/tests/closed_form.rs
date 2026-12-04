//! Exact `p_b` checked against closed forms derived by hand, independent of the solver.
//!
//! Bug 4 ([`Bug::KickLostOnActivate`]) is exposed exactly when the driver's first five steps
//! (write the descriptor, write the ring entry, write `avail.idx`, read `avail_event`, kick) all
//! happen before the device's first step, its `Clear`. None of the five block, so the device stays
//! enabled throughout. If the device went first, it would clear an empty slot, wait, and be woken
//! by the kick. So, whatever the queue size and request count:
//!
//! - Uniform: each of the five picks is the driver with probability 1/2, giving `(1/2)^5`.
//! - Biased(p): the same with `p`, giving `p^5`.
//! - Sticky(s): the first pick has no last task and is uniform, then the driver stays four times,
//!   giving `s^4 / 2`.
//! - PCT at depth d with run length k: the driver needs the higher priority (1/2), and none of the
//!   `d - 1` change points, each uniform over `1..=k`, may equal 1 to 4. A change point `k_i` in
//!   that range demotes the driver right after its `k_i`-th step, below the device, which then
//!   clears before the kick. `k_i = 5` demotes it only after the kick, which is harmless. With the
//!   device on top, it clears at step 0 and no change point can undo that. This gives
//!   `((k - 4) / k)^(d - 1) / 2`.

use crate::{
    Biased, Bug, Device, Driver, Policy, Simulation, Sticky, Uniform,
    analytical::{enumerate, pct_probability, run_length},
    model::INVARIANTS,
};

const BUG: Bug = Bug::KickLostOnActivate;

/// The closed forms do not depend on the configuration, so check several
const CONFIGS: [(u16, u16); 4] = [(1, 1), (2, 3), (4, 2), (4, 5)];

/// Exact `p_b` agrees with the closed form to rounding
const TOLERANCE: f64 = 1e-12;

fn simulation(q: u16, r: u16) -> Simulation<Driver, Device> {
    Simulation::virtqueue(q, r, BUG)
}

fn exact(q: u16, r: u16, policy: &impl Policy) -> f64 {
    enumerate(simulation(q, r), INVARIANTS, policy, 1_000_000)
        .unwrap()
        .absorption_probability(|_, s| BUG.exposed_by(s))
}

/// `((k - 4) / k)^(d - 1) / 2`: the driver on top, and no change point on steps 1 to 4
#[expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    reason = "small numbers"
)]
fn pct_closed_form(k: usize, depth: usize) -> f64 {
    ((k - 4) as f64 / k as f64).powi(depth as i32 - 1) / 2.0
}

fn assert_close(actual: f64, expected: f64, what: &str) {
    assert!(
        (actual - expected).abs() < TOLERANCE,
        "{what}: exact {actual}, closed form {expected}"
    );
}

#[test]
fn uniform_is_one_in_thirty_two() {
    for (q, r) in CONFIGS {
        assert_close(exact(q, r, &Uniform), 1.0 / 32.0, &format!("q={q} r={r}"));
    }
}

#[test]
fn biased_is_p_to_the_fifth() {
    for (q, r) in CONFIGS {
        for driver in [0.1, 0.25, 0.5, 0.75, 0.9] {
            assert_close(
                exact(q, r, &Biased { driver }),
                driver.powi(5),
                &format!("q={q} r={r} p={driver}"),
            );
        }
    }
}

#[test]
fn sticky_is_half_s_to_the_fourth() {
    for (q, r) in CONFIGS {
        for stay in [0.1, 0.25, 0.5, 0.75, 0.9] {
            assert_close(
                exact(q, r, &Sticky { stay }),
                stay.powi(4) / 2.0,
                &format!("q={q} r={r} s={stay}"),
            );
        }
    }
}

#[test]
fn pct_matches_the_change_point_count() {
    for (q, r) in CONFIGS {
        let sim = simulation(q, r);
        let k = run_length(&sim, INVARIANTS, 1_000_000).unwrap();
        for depth in 1..=4 {
            let p = pct_probability(&sim, INVARIANTS, depth, k, |s| BUG.exposed_by(s));
            let expected = pct_closed_form(k, depth);
            assert_close(p, expected, &format!("q={q} r={r} k={k} d={depth}"));
        }
    }
}
