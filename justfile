# Command runner for the virtio DST harness. Run `just` to list the recipes.

harness := "cargo run --release -q --"

# list the recipes
default:
    @just --list

# build the harness in release mode
build:
    cargo build --release

# run every test
test:
    cargo test --release

# check formatting and run clippy
lint:
    cargo fmt --check
    cargo clippy --all-targets --release

# format the code
fmt:
    cargo fmt

# lint and test, as before a commit
check: lint test

# run any harness subcommand, e.g. `just harness sweep --runs 1000 random --bug load-load-ring`
harness *args:
    {{ harness }} {{ args }}

# exact outcome probabilities for one configuration, e.g. `just analyze --bug arm-from-fresh-idx`
analyze *args:
    {{ harness }} analyze {{ args }}

# one experiment as CSV on stdout, e.g. `just experiment pct-bound --requests 2,3`
experiment *args:
    {{ harness }} experiment {{ args }}

# statistics for a results directory's validation CSVs, into <dir>/report (no sampling)
report dir="results/quick":
    {{ harness }} experiment report {{ dir }}

# the laptop sized suite into results/quick (a couple of minutes); pass --force to rerun steps
quick *args:
    {{ harness }} experiment suite quick {{ args }}

# the full campaign into results/full. Peak memory is about 32 GB plus 1 GB per job.
full jobs=num_cpus() *args:
    {{ harness }} experiment --jobs {{ jobs }} suite full {{ args }}
