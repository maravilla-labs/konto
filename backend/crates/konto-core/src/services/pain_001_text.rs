//! Character sets of the Swiss Payment Standards 2026, chapters 3.1 and 3.2.

use std::collections::HashSet;

/// Text in the permitted characters: common typographic ones are replaced, others
/// become `?`, line breaks and repeated blanks one blank. Cut to `max` characters.
pub fn sps_text(text: &str, max: usize) -> String {
    let clean: String = text
        .chars()
        .map(|c| match c {
            '\u{2018}' | '\u{2019}' | '\u{201a}' => '\'',
            '\u{201c}' | '\u{201d}' | '\u{201e}' => '"',
            '\u{2010}'..='\u{2015}' => '-',
            c if c.is_whitespace() => ' ',
            ' '..='~' | '\u{a1}'..='\u{ac}' | '\u{ae}'..='\u{17f}' => c,
            'Ș' | 'ș' | 'Ț' | 'ț' | '€' => c,
            _ => '?',
        })
        .collect();
    let clean = clean.split_whitespace().collect::<Vec<_>>().join(" ");
    clean.chars().take(max).collect::<String>().trim_end().to_string()
}

/// Identification for the bank: letters without accents, digits and a few signs,
/// at most 35 characters, never empty.
pub fn reference_text(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        match c {
            'ä' | 'æ' => out.push_str("ae"),
            'ö' | 'œ' => out.push_str("oe"),
            'ü' => out.push_str("ue"),
            'Ä' | 'Æ' => out.push_str("Ae"),
            'Ö' | 'Œ' => out.push_str("Oe"),
            'Ü' => out.push_str("Ue"),
            'ß' => out.push_str("ss"),
            'à' | 'á' | 'â' | 'ã' | 'å' => out.push('a'),
            'ç' | 'ć' | 'č' => out.push('c'),
            'è' | 'é' | 'ê' | 'ë' => out.push('e'),
            'ì' | 'í' | 'î' | 'ï' => out.push('i'),
            'ñ' => out.push('n'),
            'ò' | 'ó' | 'ô' | 'õ' | 'ø' => out.push('o'),
            'š' | 'ş' => out.push('s'),
            'ù' | 'ú' | 'û' => out.push('u'),
            'ž' => out.push('z'),
            c if c.is_ascii_alphanumeric() || "+?-:().,' ".contains(c) => out.push(c),
            // A slash is allowed, but not at the ends and not twice in a row.
            '/' => out.push('-'),
            _ => {}
        }
    }
    let out: String = out.trim().chars().take(35).collect();
    if out.trim().is_empty() { "NOTPROVIDED".into() } else { out.trim_end().to_string() }
}

/// `reference_text`, and numbered when an earlier payment of the file has it
/// already: the bank reports each payment back under its own identification.
pub fn unique_reference(text: &str, taken: &mut HashSet<String>) -> String {
    let base = reference_text(text);
    let mut id = base.clone();
    for n in 2.. {
        if taken.insert(id.to_lowercase()) {
            break;
        }
        let suffix = format!("-{n}");
        let kept: String = base.chars().take(35 - suffix.len()).collect();
        id = format!("{}{suffix}", kept.trim_end());
    }
    id
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_keeps_accents_and_drops_what_banks_refuse() {
        assert_eq!(sps_text(" Bäckerei\n\u{2018}Süd\u{2019} \u{4e2d}€ ", 140), "Bäckerei 'Süd' ?€");
        assert_eq!(sps_text("ab cd", 3), "ab");
    }

    #[test]
    fn references_are_plain_and_short() {
        assert_eq!(reference_text("LOHN-2027-01-Müller/É"), "LOHN-2027-01-Mueller-");
        assert_eq!(reference_text(&"x".repeat(50)).len(), 35);
        assert_eq!(reference_text("中"), "NOTPROVIDED");
    }
}
