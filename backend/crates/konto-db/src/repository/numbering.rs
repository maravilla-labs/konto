/// Next number for `prefix`: one above the highest already used.
///
/// Counting rows instead would hand out a used number again as soon as an
/// earlier one is missing (deleted, or imported with a gap).
pub fn next_number<S: AsRef<str>>(
    prefix: &str,
    width: usize,
    used: impl IntoIterator<Item = S>,
) -> String {
    let highest = used
        .into_iter()
        .filter_map(|n| n.as_ref().strip_prefix(prefix)?.parse::<u64>().ok())
        .max()
        .unwrap_or(0);
    format!("{prefix}{:0width$}", highest + 1)
}

#[cfg(test)]
mod tests {
    use super::next_number;

    #[test]
    fn continues_after_the_highest_number() {
        assert_eq!(next_number("RE-2027-", 3, Vec::<String>::new()), "RE-2027-001");
        assert_eq!(next_number("RE-2027-", 3, ["RE-2027-001", "RE-2027-003"]), "RE-2027-004");
        assert_eq!(next_number("RE-2027-", 3, ["RE-2027-999", "RE-2027-1000"]), "RE-2027-1001");
        assert_eq!(next_number("RE-2027-", 3, ["RE-2027-002", "RE-2027-X9"]), "RE-2027-003");
    }
}
