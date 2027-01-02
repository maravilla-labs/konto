use konto_common::error::AppError;

use super::qr_bill::{letters_to_digits, mod97};

/// IBAN as it has to be stored and sent: no blanks, upper case.
pub fn normalize_iban(iban: &str) -> String {
    iban.chars().filter(|c| !c.is_whitespace()).collect::<String>().to_uppercase()
}

/// Checks a normalized IBAN: structure, check digits and, for CH/LI, the length.
pub fn is_valid_iban(iban: &str) -> bool {
    let b = iban.as_bytes();
    let length = match iban.get(..2) {
        Some("CH" | "LI") => 21..=21,
        _ => 15..=34,
    };
    length.contains(&b.len())
        && b[..2].iter().all(u8::is_ascii_uppercase)
        && b[2..4].iter().all(u8::is_ascii_digit)
        && b[4..].iter().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
        && mod97(&letters_to_digits(&format!("{}{}", &iban[4..], &iban[..4]))) == 1
}

/// `None` for a blank entry, an error for anything that is not an IBAN.
pub fn parse_optional_iban(iban: &str) -> Result<Option<String>, AppError> {
    let iban = normalize_iban(iban);
    if iban.is_empty() {
        Ok(None)
    } else if is_valid_iban(&iban) {
        Ok(Some(iban))
    } else {
        Err(AppError::Refused { code: "iban_invalid", message: format!("{iban} is not a valid IBAN") })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_structure_and_check_digits() {
        assert!(is_valid_iban(&normalize_iban("ch93 0076 2011 6238 5295 7")));
        assert!(is_valid_iban("DE89370400440532013000"));
        for bad in ["", "CH", "CH9300762011623852958", "CH93 0076 2011 6238 5295 7", "9300762011623852957CH", "ÄH9300762011623852957"] {
            assert!(!is_valid_iban(bad), "{bad}");
        }
    }
}
