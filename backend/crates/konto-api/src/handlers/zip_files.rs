//! Several PDFs in one download.

use std::collections::HashSet;
use std::io::{Cursor, Write};

use konto_common::error::AppError;
use zip::write::SimpleFileOptions;
use zip::ZipWriter;

/// One `<prefix>-<name>.pdf` per file. Two people of the same name get two files.
pub fn zip_of(files: &[(String, Vec<u8>)], prefix: &str) -> Result<Vec<u8>, AppError> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let mut taken = HashSet::new();
    for (name, pdf) in files {
        let mut filename = format!("{prefix}-{name}.pdf");
        let mut number = 1;
        while !taken.insert(filename.clone()) {
            number += 1;
            filename = format!("{prefix}-{name}-{number}.pdf");
        }
        zip.start_file(filename, options)
            .map_err(|e| AppError::Internal(format!("ZIP error: {e}")))?;
        zip.write_all(pdf)
            .map_err(|e| AppError::Internal(format!("ZIP write error: {e}")))?;
    }
    let result = zip
        .finish()
        .map_err(|e| AppError::Internal(format!("ZIP finish error: {e}")))?;
    Ok(result.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_people_of_one_name_both_get_a_file() {
        let files = [("Muster".to_string(), vec![1]), ("Muster".to_string(), vec![2])];
        let bytes = zip_of(&files, "payslip").unwrap();
        let archive = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
        let mut names: Vec<_> = archive.file_names().collect();
        names.sort_unstable();
        assert_eq!(names, ["payslip-Muster-2.pdf", "payslip-Muster.pdf"]);
    }
}
