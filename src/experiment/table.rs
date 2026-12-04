//! The CSV every experiment writes

/// An experiment's output: a CSV header and one line per row
#[derive(Debug, Clone)]
pub struct Table {
    pub header: &'static str,
    pub rows: Vec<String>,
}

impl Table {
    /// The whole table as CSV, with a trailing newline
    pub fn csv(&self) -> String {
        let mut out = String::with_capacity(self.rows.iter().map(|r| r.len() + 1).sum());
        out.push_str(self.header);
        out.push('\n');
        for row in &self.rows {
            out.push_str(row);
            out.push('\n');
        }
        out
    }
}
