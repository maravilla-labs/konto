//! Checks of what is entered for an employee.

use konto_common::error::AppError;
use rust_decimal::Decimal;

use super::language::normalize_language;

/// Nothing: not mentioned. An empty text: not given.
pub(super) fn known_sex(sex: Option<String>) -> Result<Option<Option<String>>, AppError> {
    match sex.as_deref() {
        None => Ok(None),
        Some("") => Ok(Some(None)),
        Some("female" | "male") => Ok(Some(sex)),
        Some(_) => Err(AppError::Validation("Sex must be female, male or empty".into())),
    }
}

/// Nothing: not mentioned. An empty text: that of the company.
pub(super) fn known_language(language: Option<String>) -> Result<Option<Option<String>>, AppError> {
    match language.as_deref() {
        None => Ok(None),
        Some("") => Ok(Some(None)),
        given => normalize_language(given)
            .map(|known| Some(Some(known)))
            .ok_or_else(|| AppError::Validation("Language must be de, en, fr, it or empty".into())),
    }
}

/// Validate Swiss AHV number format: 756.XXXX.XXXX.XX
pub(super) fn validate_ahv(ahv: &str) -> Result<(), AppError> {
    let stripped: String = ahv.chars().filter(|c| c.is_ascii_digit()).collect();
    if stripped.len() != 13 || !stripped.starts_with("756") {
        return Err(AppError::BadRequest(
            "Invalid AHV number. Expected format: 756.XXXX.XXXX.XX".into(),
        ));
    }
    Ok(())
}

/// A rate of 0 means the same as none: the pension fund insurance ends.
pub(super) fn known_bvg_rate(rate: Option<Decimal>) -> Result<Option<Decimal>, AppError> {
    match rate {
        Some(r) if r < Decimal::ZERO || r > Decimal::from(100) => {
            Err(AppError::Validation("The pension fund rate must be between 0 and 100".into()))
        }
        rate => Ok(rate.filter(|r| !r.is_zero())),
    }
}
