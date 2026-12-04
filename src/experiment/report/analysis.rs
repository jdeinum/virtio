//! Reads the raw CSVs [`fn@crate::experiment::validate`] wrote and computes the statistics, without
//! running the model.
//!
//! For each row:
//!
//! - the observed rate against the exact `p_b`, with a Wilson interval and a z score, and
//! - a chi square test of the runs until each failure against the geometric distribution with mean
//!   `1 / p_b`, which is what independent seeds predict.
//!
//! With dozens of rows, about 5% of the chi square tests reject at 0.05 by chance alone, so each
//! p-value also gets a Holm adjustment over the whole file, which controls the chance of even one
//! false rejection.

use super::stats::{ChiSquare, geometric_fit, wilson};
use crate::experiment::{Table, ValidationRow};
use anyhow::{Context, Result, bail, ensure};
use std::{fmt::Write as _, fs, path::Path};

/// The significance level of the summary
const ALPHA: f64 = 0.05;

/// The leading columns that identify a row, copied through unchanged
const KEY_COLUMNS: usize = 7;

/// One raw validation row read back
#[derive(Debug, Clone, PartialEq)]
struct Record {
    /// `bug,number,queue_size,requests,strategy,param,k`, as written
    key: String,
    exact: f64,
    runs: u64,
    failures: u64,
    other: u64,
    gaps: Vec<u64>,
}

impl Record {
    fn parse(line: &str) -> Result<Self> {
        let fields: Vec<&str> = line.split(',').collect();
        let columns = ValidationRow::HEADER.split(',').count();
        ensure!(
            fields.len() == columns,
            "expected {columns} columns, found {}",
            fields.len()
        );
        let int = |i: usize| -> Result<u64> {
            fields[i]
                .parse()
                .with_context(|| format!("column {} is not a count: {:?}", i + 1, fields[i]))
        };
        let gaps = fields[columns - 1]
            .split_whitespace()
            .map(|g| g.parse().with_context(|| format!("bad gap {g:?}")))
            .collect::<Result<Vec<u64>>>()?;
        let record = Self {
            key: fields[..KEY_COLUMNS].join(","),
            exact: fields[KEY_COLUMNS]
                .parse()
                .with_context(|| format!("exact is not a number: {:?}", fields[KEY_COLUMNS]))?,
            runs: int(9)?,
            failures: int(10)?,
            other: int(11)?,
            gaps,
        };
        ensure!(
            record.gaps.len() as u64 == record.failures,
            "{} gaps for {} failures",
            record.gaps.len(),
            record.failures
        );
        Ok(record)
    }

    #[expect(clippy::cast_precision_loss, reason = "counts are far below 2^52")]
    fn rate(&self) -> f64 {
        self.failures as f64 / self.runs as f64
    }

    /// How many standard errors the observed rate is from the exact one, if the exact one is
    /// strictly between 0 and 1
    #[expect(clippy::cast_precision_loss, reason = "counts are far below 2^52")]
    fn z(&self) -> Option<f64> {
        let se = (self.exact * (1.0 - self.exact) / self.runs as f64).sqrt();
        (se > 0.0).then(|| (self.rate() - self.exact) / se)
    }

    #[expect(clippy::cast_precision_loss, reason = "counts are far below 2^52")]
    fn mean_gap(&self) -> Option<f64> {
        (!self.gaps.is_empty())
            .then(|| self.gaps.iter().sum::<u64>() as f64 / self.gaps.len() as f64)
    }
}

/// One analysed row
struct Analysed {
    record: Record,
    ci: (f64, f64),
    fit: Option<ChiSquare>,
    /// The Holm adjusted chi square p-value
    holm: Option<f64>,
}

impl Analysed {
    const HEADER: &'static str = "bug,number,queue_size,requests,strategy,param,k,exact,runs,\
        failures,other,rate,ci_low,ci_high,exact_in_ci,z,mean_gap,expected_gap,chi2,chi2_df,\
        chi2_p,chi2_p_holm";

    fn in_ci(&self) -> bool {
        self.ci.0 <= self.record.exact && self.record.exact <= self.ci.1
    }

    fn csv(&self) -> String {
        let r = &self.record;
        let opt =
            |v: Option<f64>, digits: usize| v.map_or_else(String::new, |v| format!("{v:.digits$}"));
        format!(
            "{},{:.9e},{},{},{},{:.9e},{:.9e},{:.9e},{},{},{},{},{},{},{},{}",
            r.key,
            r.exact,
            r.runs,
            r.failures,
            r.other,
            r.rate(),
            self.ci.0,
            self.ci.1,
            self.in_ci(),
            opt(r.z(), 4),
            opt(r.mean_gap(), 3),
            opt((r.exact > 0.0).then(|| 1.0 / r.exact), 3),
            opt(self.fit.map(|f| f.statistic), 4),
            self.fit.map_or_else(String::new, |f| f.df.to_string()),
            opt(self.fit.map(|f| f.p_value), 6),
            opt(self.holm, 6),
        )
    }
}

/// Holm's step-down adjustment: sort the `m` p-values ascending, multiply the `i`-th (from 0) by
/// `m - i`, and make the results non-decreasing. Rejecting every adjusted p-value below `α` keeps
/// the chance of any false rejection at most `α`. `None`s are not tests and stay `None`.
fn holm(p_values: &[Option<f64>]) -> Vec<Option<f64>> {
    let mut order: Vec<usize> = (0..p_values.len())
        .filter(|&i| p_values[i].is_some())
        .collect();
    order.sort_by(|&a, &b| {
        p_values[a]
            .partial_cmp(&p_values[b])
            .expect("p-values are not NaN")
    });
    let m = order.len();
    let mut adjusted = vec![None; p_values.len()];
    let mut running = 0.0_f64;
    for (rank, &i) in order.iter().enumerate() {
        #[expect(clippy::cast_precision_loss, reason = "a few hundred tests")]
        let scaled = ((m - rank) as f64 * p_values[i].unwrap_or(1.0)).min(1.0);
        running = running.max(scaled);
        adjusted[i] = Some(running);
    }
    adjusted
}

/// The statistics for one raw validation CSV, and a readable summary of them
fn analyse(csv: &str) -> Result<(Table, String)> {
    let mut lines = csv.lines();
    let header = lines.next().unwrap_or_default();
    if header != ValidationRow::HEADER {
        bail!(
            "not a raw validation CSV (it may predate `experiment report`; rerun the validate step)"
        );
    }
    let records = lines
        .enumerate()
        .filter(|(_, line)| !line.is_empty())
        .map(|(i, line)| Record::parse(line).with_context(|| format!("line {}", i + 2)))
        .collect::<Result<Vec<_>>>()?;

    let fits: Vec<Option<ChiSquare>> = records
        .iter()
        .map(|r| geometric_fit(&r.gaps, r.exact))
        .collect();
    let adjusted = holm(
        &fits
            .iter()
            .map(|f| f.map(|f| f.p_value))
            .collect::<Vec<_>>(),
    );
    let rows: Vec<Analysed> = records
        .into_iter()
        .zip(fits)
        .zip(adjusted)
        .map(|((record, fit), holm)| Analysed {
            ci: wilson(record.failures, record.runs),
            record,
            fit,
            holm,
        })
        .collect();

    Ok((
        Table {
            header: Analysed::HEADER,
            rows: rows.iter().map(Analysed::csv).collect(),
        },
        summary(&rows),
    ))
}

fn summary(rows: &[Analysed]) -> String {
    let (zero, positive): (Vec<&Analysed>, Vec<&Analysed>) =
        rows.iter().partition(|a| a.record.exact == 0.0);
    let count = |f: &dyn Fn(&Analysed) -> bool| positive.iter().filter(|a| f(a)).count();
    let tested = count(&|a| a.fit.is_some());

    let mut out = String::new();
    let _ = writeln!(out, "rows:                {}", rows.len());
    let _ = writeln!(
        out,
        "exact in 95% CI:     {}/{} (about 95% expected by chance)",
        count(&|a| a.in_ci()),
        positive.len()
    );
    let _ = writeln!(
        out,
        "|z| > 1.96:          {}/{}",
        count(&|a| a.record.z().is_some_and(|z| z.abs() > 1.96)),
        positive.len()
    );
    let _ = writeln!(
        out,
        "chi2 p < {ALPHA}:       {}/{tested} (about 5% expected by chance)",
        count(&|a| a.fit.is_some_and(|f| f.p_value < ALPHA))
    );
    let _ = writeln!(
        out,
        "chi2 Holm p < {ALPHA}:  {}/{tested}",
        count(&|a| a.holm.is_some_and(|p| p < ALPHA))
    );
    let _ = writeln!(
        out,
        "zero p_b rows:       {} with no failures out of {}",
        zero.iter().filter(|a| a.record.failures == 0).count(),
        zero.len()
    );
    let _ = writeln!(
        out,
        "rows with `other`:   {}",
        rows.iter().filter(|a| a.record.other > 0).count()
    );

    // rows that need a closer look, by name
    for a in rows {
        let r = &a.record;
        let mut flags = Vec::new();
        if r.exact > 0.0 && !a.in_ci() {
            flags.push("exact outside CI".to_owned());
        }
        if a.holm.is_some_and(|p| p < ALPHA) {
            flags.push("gaps not geometric (Holm)".to_owned());
        }
        if r.exact == 0.0 && r.failures > 0 {
            flags.push(format!("{} failures with exact p_b = 0", r.failures));
        }
        if r.other > 0 {
            flags.push(format!("{} unexpected outcomes", r.other));
        }
        if !flags.is_empty() {
            let _ = writeln!(out, "  {}: {}", r.key, flags.join(", "));
        }
    }
    out
}

/// Analyses every raw validation CSV in `dir` and returns the summaries.
///
/// Each `<name>.csv` gets `<dir>/report/<name>.csv` with the statistics and
/// `<dir>/report/<name>.txt` with its summary. Other CSVs (the exact experiments) have nothing to
/// analyse and are skipped.
///
/// # Errors
///
/// Returns an error if `dir` cannot be read, a validation CSV is malformed, no validation CSV is
/// found, or a report cannot be written.
pub fn report(dir: &Path) -> Result<String> {
    let mut csvs: Vec<_> = fs::read_dir(dir)
        .with_context(|| format!("reading {}", dir.display()))?
        .filter_map(|entry| entry.ok().map(|e| e.path()))
        .filter(|path| path.extension().is_some_and(|e| e == "csv"))
        .collect();
    csvs.sort();

    let out_dir = dir.join("report");
    let mut summaries = String::new();
    for path in csvs {
        let csv =
            fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
        let header = csv.lines().next().unwrap_or_default();
        // validation CSVs are recognised by their leading columns, so an old format one is an
        // error rather than silently skipped
        if !header.starts_with("bug,number,queue_size,requests,strategy,") {
            continue;
        }
        let (table, summary) = analyse(&csv).with_context(|| format!("{}", path.display()))?;
        let stem = path
            .file_stem()
            .map_or_else(|| "validate".into(), |s| s.to_string_lossy().into_owned());
        fs::create_dir_all(&out_dir)?;
        fs::write(out_dir.join(format!("{stem}.csv")), table.csv())?;
        fs::write(out_dir.join(format!("{stem}.txt")), &summary)?;
        let _ = writeln!(summaries, "== {} ==\n{summary}", path.display());
    }
    ensure!(
        !summaries.is_empty(),
        "no validation CSV in {}",
        dir.display()
    );
    let _ = writeln!(summaries, "wrote {}", out_dir.display());
    Ok(summaries)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Bug, PolicyChoice, StrategyChoice, model::Config};

    fn row(exact: f64, gaps: Vec<u64>, runs: u64) -> ValidationRow {
        ValidationRow {
            bug: Bug::LoadLoadRing,
            config: Config {
                queue_size: 2,
                requests: 3,
            },
            sampler: StrategyChoice::Policy(PolicyChoice::Uniform),
            k: 60,
            exact,
            seed: 0,
            runs,
            failures: gaps.len() as u64,
            other: 0,
            gaps,
        }
    }

    #[test]
    fn records_round_trip_through_the_csv() {
        let written = row(1.0 / 3.0, vec![3, 1, 5], 10);
        let read = Record::parse(&written.csv()).unwrap();
        assert_eq!(read.key, "load-load-ring,3,2,3,uniform,0.5,60");
        assert_eq!(read.exact.to_bits(), (1.0_f64 / 3.0).to_bits());
        assert_eq!((read.runs, read.failures, read.other), (10, 3, 0));
        assert_eq!(read.gaps, vec![3, 1, 5]);
    }

    #[test]
    fn no_failures_leave_the_gaps_empty() {
        let read = Record::parse(&row(0.0, vec![], 100).csv()).unwrap();
        assert_eq!(read.gaps, Vec::<u64>::new());
        assert!(read.z().is_none());
    }

    #[test]
    fn mismatched_gap_count_is_rejected() {
        let mut bad = row(0.5, vec![1, 2], 3);
        bad.failures = 3;
        assert!(Record::parse(&bad.csv()).is_err());
    }

    #[test]
    fn holm_matches_a_hand_computation() {
        // sorted 0.01, 0.02, 0.04 scaled by 3, 2, 1: 0.03, 0.04, 0.04
        let adjusted = holm(&[Some(0.04), None, Some(0.01), Some(0.02)]);
        let expected = [Some(0.04), None, Some(0.03), Some(0.04)];
        for (a, e) in adjusted.iter().zip(expected) {
            match (a, e) {
                (Some(a), Some(e)) => assert!((a - e).abs() < 1e-12, "{a} vs {e}"),
                (None, None) => {}
                _ => panic!("{adjusted:?}"),
            }
        }
    }

    #[test]
    fn holm_is_monotone_and_capped_at_one() {
        let adjusted = holm(&[Some(0.9), Some(0.5)]);
        assert_eq!(adjusted, vec![Some(1.0), Some(1.0)]);
    }

    #[test]
    fn old_format_is_refused() {
        let old =
            "bug,number,queue_size,requests,strategy,param,k,exact,runs,failures,other,rate\n";
        assert!(analyse(old).is_err());
    }
}
