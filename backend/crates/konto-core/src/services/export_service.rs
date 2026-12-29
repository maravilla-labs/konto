use std::borrow::Cow;

use csv::{ReaderBuilder, Writer};
use konto_common::error::AppError;

pub struct ExportService;

impl ExportService {
    /// Text that a spreadsheet would run as a formula gets a leading apostrophe:
    /// names and bank messages come from outside. Numbers stay numbers.
    pub fn to_csv<T: serde::Serialize>(records: &[T]) -> Result<Vec<u8>, AppError> {
        let internal = |e: String| AppError::Internal(e);
        let mut raw = Writer::from_writer(vec![]);
        for record in records {
            raw.serialize(record).map_err(|e| internal(e.to_string()))?;
        }
        let raw = raw.into_inner().map_err(|e| internal(e.to_string()))?;

        let mut safe = Writer::from_writer(vec![]);
        for row in ReaderBuilder::new().has_headers(false).from_reader(raw.as_slice()).records() {
            let row = row.map_err(|e| internal(e.to_string()))?;
            safe.write_record(row.iter().map(|cell| without_formula(cell).into_owned()))
                .map_err(|e| internal(e.to_string()))?;
        }
        safe.into_inner().map_err(|e| internal(e.to_string()))
    }
}

fn without_formula(cell: &str) -> Cow<'_, str> {
    let risky = cell.starts_with(['=', '+', '-', '@', '\t', '\r']);
    if risky && cell.parse::<rust_decimal::Decimal>().is_err() {
        Cow::Owned(format!("'{cell}"))
    } else {
        Cow::Borrowed(cell)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn formulas_become_text_and_numbers_stay() {
        let rows = [("=1+1", "-12.50"), ("@x, \"y\"", "+41 61"), ("AG", "-")];
        let csv = String::from_utf8(ExportService::to_csv(&rows).unwrap()).unwrap();
        assert_eq!(csv, "'=1+1,-12.50\n\"'@x, \"\"y\"\"\",'+41 61\nAG,'-\n");
    }
}
