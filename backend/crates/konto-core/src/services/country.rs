//! Countries are stored as ISO 3166 codes. Older contacts and imports may hold a
//! name such as "Schweiz", which banks, QR codes and the VAT rules cannot use.

/// Code and names in German, French, Italian and English.
const COUNTRIES: &[(&str, [&str; 4])] = &[
    ("CH", ["Schweiz", "Suisse", "Svizzera", "Switzerland"]),
    ("LI", ["Liechtenstein", "Liechtenstein", "Liechtenstein", "Liechtenstein"]),
    ("DE", ["Deutschland", "Allemagne", "Germania", "Germany"]),
    ("AT", ["Österreich", "Autriche", "Austria", "Austria"]),
    ("FR", ["Frankreich", "France", "Francia", "France"]),
    ("IT", ["Italien", "Italie", "Italia", "Italy"]),
    ("BE", ["Belgien", "Belgique", "Belgio", "Belgium"]),
    ("BG", ["Bulgarien", "Bulgarie", "Bulgaria", "Bulgaria"]),
    ("HR", ["Kroatien", "Croatie", "Croazia", "Croatia"]),
    ("CY", ["Zypern", "Chypre", "Cipro", "Cyprus"]),
    ("CZ", ["Tschechien", "Tchéquie", "Cechia", "Czechia"]),
    ("DK", ["Dänemark", "Danemark", "Danimarca", "Denmark"]),
    ("EE", ["Estland", "Estonie", "Estonia", "Estonia"]),
    ("FI", ["Finnland", "Finlande", "Finlandia", "Finland"]),
    ("GR", ["Griechenland", "Grèce", "Grecia", "Greece"]),
    ("HU", ["Ungarn", "Hongrie", "Ungheria", "Hungary"]),
    ("IE", ["Irland", "Irlande", "Irlanda", "Ireland"]),
    ("LV", ["Lettland", "Lettonie", "Lettonia", "Latvia"]),
    ("LT", ["Litauen", "Lituanie", "Lituania", "Lithuania"]),
    ("LU", ["Luxemburg", "Luxembourg", "Lussemburgo", "Luxembourg"]),
    ("MT", ["Malta", "Malte", "Malta", "Malta"]),
    ("NL", ["Niederlande", "Pays-Bas", "Paesi Bassi", "Netherlands"]),
    ("PL", ["Polen", "Pologne", "Polonia", "Poland"]),
    ("PT", ["Portugal", "Portugal", "Portogallo", "Portugal"]),
    ("RO", ["Rumänien", "Roumanie", "Romania", "Romania"]),
    ("SK", ["Slowakei", "Slovaquie", "Slovacchia", "Slovakia"]),
    ("SI", ["Slowenien", "Slovénie", "Slovenia", "Slovenia"]),
    ("ES", ["Spanien", "Espagne", "Spagna", "Spain"]),
    ("SE", ["Schweden", "Suède", "Svezia", "Sweden"]),
    ("NO", ["Norwegen", "Norvège", "Norvegia", "Norway"]),
    ("GB", ["Vereinigtes Königreich", "Royaume-Uni", "Regno Unito", "United Kingdom"]),
    ("US", ["Vereinigte Staaten", "États-Unis", "Stati Uniti", "United States"]),
    ("CA", ["Kanada", "Canada", "Canada", "Canada"]),
    ("TR", ["Türkei", "Turquie", "Turchia", "Turkey"]),
    ("AE", ["Vereinigte Arabische Emirate", "Émirats arabes unis", "Emirati Arabi Uniti", "United Arab Emirates"]),
    ("IN", ["Indien", "Inde", "India", "India"]),
    ("CN", ["China", "Chine", "Cina", "China"]),
    ("JP", ["Japan", "Japon", "Giappone", "Japan"]),
];

/// Other spellings in use.
const ALIASES: &[(&str, &str)] = &[
    ("GB", "uk"), ("GB", "england"), ("GB", "grossbritannien"), ("GB", "great britain"),
    ("US", "usa"), ("US", "united states of america"), ("NL", "holland"), ("NL", "the netherlands"),
    ("CZ", "czech republic"), ("CZ", "tschechische republik"), ("TR", "türkiye"),
];

/// The two-letter code for a code or country name; other text only trimmed.
pub fn code(country: &str) -> String {
    let country = country.trim();
    if country.len() == 2 && country.chars().all(|c| c.is_ascii_alphabetic()) && !country.eq_ignore_ascii_case("uk") {
        return country.to_uppercase();
    }
    let lower = country.to_lowercase();
    let named = COUNTRIES.iter().find(|(_, names)| names.iter().any(|n| n.to_lowercase() == lower));
    named
        .map(|(code, _)| *code)
        .or_else(|| ALIASES.iter().find(|(_, alias)| *alias == lower).map(|(code, _)| *code))
        .unwrap_or(country)
        .to_string()
}

/// The country's name for an address, or the stored text if it is not known.
pub fn name(country: &str, language: &str) -> String {
    let code = code(country);
    let column = match language { "de" => 0, "fr" => 1, "it" => 2, _ => 3 };
    let known = COUNTRIES.iter().find(|(c, _)| *c == code);
    known.map_or(code.clone(), |(_, names)| names[column].to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_codes_become_codes() {
        for (text, expected) in [
            ("CH", "CH"), (" ch ", "CH"), ("Schweiz", "CH"), ("SUISSE", "CH"), ("österreich", "AT"),
            ("uk", "GB"), ("USA", "US"), ("BR", "BR"), ("", ""), ("Atlantis", "Atlantis"),
        ] {
            assert_eq!(code(text), expected);
        }
        assert_eq!(name("DE", "fr"), "Allemagne");
        assert_eq!(name("Atlantis", "de"), "Atlantis");
    }
}
