//! Which part of the cash flow statement a movement against an account is in.

use konto_common::account_class::{AccountClass, CashFlow};
use konto_db::entities::account;

/// Words in account names for money lent or borrowed, and for the owners.
const LOAN: &[&str] = &["darlehen", "loan", "prêt", "prestit", "mutuo"];
const OWNER: &[&str] = &[
    "gesellschafter", "aktionär", "aktionaer", "inhaber", "beteiligte", "shareholder", "owner", "director",
    "actionnaire", "associé", "azionist", "soci ", "dividend", "ausschüttung",
];
/// Running business with the same words: interest, wages, and what is owed for them.
const RUNNING: &[&str] = &["zins", "interest", "intérêt", "interess", "lohn", "salär", "salaire", "salar", "wage"];

/// The class of the account decides, except for loans and money of or with the
/// owners that a chart keeps among receivables and payables, such as 2260
/// "KK Gesellschafter": those are financing (owed) or investing (lent out).
pub fn of(a: &account::Model) -> CashFlow {
    let class = AccountClass::parse(&a.account_class);
    let owed = class == AccountClass::CurrentLiability;
    if !owed && class != AccountClass::CurrentAsset {
        return class.cash_flow();
    }
    let name = format!("{} ", a.name.to_lowercase());
    let has = |words: &[&str]| words.iter().any(|w| name.contains(w));
    if !has(RUNNING) && (has(LOAN) || has(OWNER)) {
        return if owed { CashFlow::Financing } else { CashFlow::Investing };
    }
    class.cash_flow()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flow(name: &str, class: &str) -> CashFlow {
        let now = chrono::NaiveDateTime::default();
        of(&account::Model {
            id: String::new(),
            number: 0,
            name: name.into(),
            account_type: String::new(),
            account_class: class.into(),
            description: None,
            parent_id: None,
            currency_id: None,
            is_active: true,
            created_at: now,
            updated_at: now,
        })
    }

    #[test]
    fn loans_and_owners_are_not_operating() {
        for name in ["KK Gesellschafter", "Darlehen Aktionär", "Shareholder loan", "Prêt actionnaire", "Beschlossene Dividende"] {
            assert_eq!(flow(name, "current_liability"), CashFlow::Financing, "{name}");
        }
        assert_eq!(flow("Darlehen an Mitarbeitende", "current_asset"), CashFlow::Investing);
        for name in ["Verbindlichkeiten Kreditoren", "Darlehenszinsen", "Lohnkonto Inhaber", "Geschuldete MWST"] {
            assert_eq!(flow(name, "current_liability"), CashFlow::Operating, "{name}");
        }
        assert_eq!(flow("Bankdarlehen", "loan"), CashFlow::Financing);
        assert_eq!(flow("Darlehen", "fixed_asset"), CashFlow::Investing);
    }
}
