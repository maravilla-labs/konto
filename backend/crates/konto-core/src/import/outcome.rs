use std::collections::BTreeMap;

/// What happened to every row of an import file.
#[derive(Debug, Default)]
pub struct ImportOutcome {
    pub total: i32,
    pub imported: i32,
    pub errors: i32,
    skipped: BTreeMap<String, Vec<String>>,
    notes: Vec<String>,
    error_lines: Vec<String>,
}

impl ImportOutcome {
    pub fn new(total: usize) -> Self {
        Self { total: total as i32, ..Default::default() }
    }

    /// Something the user should know that is not about a refused row.
    pub fn note(&mut self, text: impl Into<String>) {
        self.notes.push(text.into());
    }

    /// The row was left out on purpose. Rows with the same reason are listed together.
    pub fn skip(&mut self, reason: &str, row: impl Into<String>) {
        self.skipped.entry(reason.to_string()).or_default().push(row.into());
    }

    pub fn error(&mut self, text: impl Into<String>) {
        self.errors += 1;
        self.error_lines.push(text.into());
    }

    pub fn into_log(self) -> Vec<String> {
        let mut log = self.error_lines;
        log.extend(self.notes);
        for (reason, rows) in self.skipped {
            log.push(format!("{} skipped, {reason}: {}", rows.len(), rows.join(", ")));
        }
        log
    }
}
