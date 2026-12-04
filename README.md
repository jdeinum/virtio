# Virtqueue DST Harness

A deterministic simulation testing (DST) harness for one virtio split
virtqueue. It computes the **exact** probability `p_b` that one seeded run of a
scheduling strategy exposes a planted concurrency bug, and checks it against
real seeded runs.

## The Idea

Concurrency testing tools run a program under a controlled, seeded scheduler and
hope a bad interleaving turns up. How many runs a bug needs is usually unknown.
The only guarantees are worst case bounds like PCT's, which hold for any
program.

For a small enough system you can do better. If the scheduler only looks at
which tasks can run (and which ran last), a run is a Markov chain over global
states, and `p_b` is an absorption probability you can solve for exactly. With
that ground truth, this harness answers two questions:

1. **How loose is the PCT bound** `1 / (n k^(d-1))` on real bug shapes, as the
   run length `k` grows?
2. **Why do some scheduling policies** find a given bug faster than others?

### How it works

- **The model.** A driver and a device share a simulated split ring built from
  the [VIRTIO spec](https://docs.oasis-open.org/virtio/virtio/v1.1/csprd01/virtio-v1.1-csprd01.html),
  including event index notification suppression (`used_event` and
  `avail_event`), where real lost wakeup bugs live.
- **One access per step.** Each side is a sans-IO state machine in the style of
  [CHESS](https://dl.acm.org/doi/10.5555/1855741.1855760): it says what it wants
  to do next, and the engine performs it. Every shared memory access is exactly
  one scheduling point. Memory is sequentially consistent, so a missing barrier
  is planted as the reordering it allows.
- **Global states are values.** Because the tasks are plain state machines, the
  whole system can be cloned, hashed and merged. That lets the harness enumerate
  every reachable state and solve the chain backwards in one pass.
- **Same code both ways.** The exact analysis and the seeded runs use the same
  step function and the same policy distributions, so they can't disagree.

### Scheduling strategies

| strategy | what it does |
|---|---|
| uniform (`random`) | each runnable task with equal probability |
| biased(`p`) | the driver with probability `p`, as if one side ran faster |
| sticky(`s`) | keep running the last task with probability `s` (geometric run lengths) |
| PCT(`d`) | [Burckhardt et al.](https://dl.acm.org/doi/10.1145/1736020.1736040), exactly as Figure 7 of the paper |

PCT isn't Markovian in the global state, but its randomness is finite: `n!`
priority orders times `k^(d-1)` change points. The harness runs every
combination to get its exact `p_b`.

### Planted bugs

Each bug is the smallest change that reproduces a real fix. At most one is
active per run.

| # | name | from | shows up as |
|---|---|---|---|
| 1 | `store-load-avail-event` | Cloud Hypervisor `72b73615` | deadlock |
| 2 | `arm-from-fresh-idx` | rust-vmm `vm-virtio` `6be66cd` | deadlock |
| 3 | `load-load-ring` | Firecracker `1782e9ce` | stale read |
| 4 | `kick-lost-on-activate` | Firecracker `0899ee51`, rust-vmm `vhost` `8c00b88` | deadlock |
| 5 | `drain-no-advance` | rust-vmm `vhost-device` `842abb0` | livelock (not planted yet) |

Bug 5 makes the state graph cyclic, which needs its own treatment, so it's left
for later. `--bug none` runs the correct protocol, which must never fail under
any schedule.

## Usage

You need Rust 1.99.1 or newer and, optionally,
[`just`](https://github.com/casey/just). Run `just` to list the recipes.

```sh
just build     # release build
just test      # all tests
just check     # fmt, clippy and tests, as before a commit
```

Every command below also works as `cargo run --release -- <command>`, or
`just harness <command>`.

### Explore one configuration

A configuration is a queue size (`--queue-size`, default 2), a request count
(`--requests`, default 3), and a bug (`--bug`, default `none`).

**Exact probabilities** for every outcome, under a policy (uniform by default)
and under PCT at each depth:

```sh
just analyze --bug kick-lost-on-activate --max-depth 2
```

```text
bug:             4 (kick-lost-on-activate)
estimated depth: 1
states:          2706
longest run (k): 61
expected steps:  46.964

policy:
  exposed (p_b)                            0.031250
  ...
pct depth 2 (bound for a depth 2 bug: 8.197e-3):
  exposed (p_b)                            0.467213
```

Pick a different policy with a subcommand, e.g. `just analyze --bug
load-load-ring sticky --stay 0.8`.

**One seeded run**, with its full schedule:

```sh
just harness run random --bug kick-lost-on-activate --seed 3
just harness run pct --bug load-load-ring --depth 2 --seed 7
```

**Many seeds**, counting how each run ended. Over enough seeds, the exposed
rate approaches the exact `p_b` from `analyze`:

```sh
just harness sweep --runs 10000 random --bug kick-lost-on-activate
```

Strategies for `run` and `sweep` are `random`, `biased --driver <p>`,
`sticky --stay <s>` and `pct --depth <d>`. Use `--help` on any command for
every option.

### Run the experiments

The experiments run over every planted bug and write CSVs:

| experiment | what it measures |
|---|---|
| `pct-bound` | exact PCT `p_b` against the bound, for each depth, as `r` (and so `k`) grows |
| `policies` | exact `p_b` and expected steps across uniform, biased and sticky parameters |
| `validate` | seeded runs of every strategy until enough failures, next to the exact `p_b` |
| `report` | statistics for `validate`: Wilson intervals, z scores, a chi square test of runs until failure against the geometric prediction |

Run one and print its CSV:

```sh
just experiment pct-bound --requests 2,3 --max-depth 3
```

Or run a whole preset into `results/<preset>/`, with one CSV and a manifest
(commit, parameters, time taken) per step:

```sh
just quick      # laptop sized, a few minutes, into results/quick
just report     # statistics for results/quick, into results/quick/report
just full       # the full campaign, into results/full
```

A suite skips any step whose CSV already exists, so an interrupted run picks up
where it stopped. Pass `--force` to rerun steps.

> **Memory.** The full preset enumerates graphs of up to about 6.5M states and
> needs about 32 GB plus 1 GB per job. Lower the job count with
> `just full <jobs>` if graphs don't fit in memory together.

## License

MIT
