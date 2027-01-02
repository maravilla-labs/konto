//! VAT rates of a German company and the accounts each of them books to.
//! Rates: § 12 UStG (19 and 7 percent); § 13b, § 1a, § 4 Nr. 1 and § 19 UStG
//! (gesetze-im-internet.de, read 30 December 2026).
use konto_db::entities::vat_rate;
use rust_decimal::Decimal;
use sea_orm::sea_query::OnConflict;
use sea_orm::*;
use std::collections::HashMap;

/// Account numbers by process and by annual accounts, as in the chart.
type Numbers = Option<(i32, i32)>;

struct Rate {
    id: &'static str,
    code: &'static str,
    name: &'static str,
    percent: i64,
    vat_type: &'static str,
    category: &'static str,
    revenue: Numbers,
    tax: Numbers,
    input: Numbers,
}

const fn sale(
    id: &'static str,
    code: &'static str,
    name: &'static str,
    percent: i64,
    category: &'static str,
    revenue: (i32, i32),
    tax: Numbers,
) -> Rate {
    let revenue = Some(revenue);
    Rate { id, code, name, percent, vat_type: "output", category, revenue, tax, input: None }
}

const fn purchase(
    id: &'static str,
    code: &'static str,
    name: &'static str,
    percent: i64,
    category: &'static str,
    input: (i32, i32),
    tax: Numbers,
) -> Rate {
    let input = Some(input);
    Rate { id, code, name, percent, vat_type: "input", category, revenue: None, tax, input }
}

#[rustfmt::skip]
const RATES: [Rate; 15] = [
    sale("vat-de19", "DE19", "Umsatzsteuer 19 %", 19, "standard", (8400, 4400), Some((1776, 3806))),
    sale("vat-de7", "DE7", "Umsatzsteuer 7 %", 7, "standard", (8300, 4300), Some((1771, 3801))),
    // The two ids customers abroad get by themselves, see VatResolutionService.
    sale("vat-rc0", "RC0", "Leistung an Unternehmen in der EU (Reverse Charge)", 0, "zero_reverse_charge", (8336, 4336), None),
    sale("vat-ex0", "EX0", "Ausfuhr in Länder außerhalb der EU", 0, "zero_export", (8120, 4120), None),
    sale("vat-de-drittland", "AUSL0", "Leistung im Ausland (hier nicht steuerbar)", 0, "zero_outside", (8120, 4120), None),
    sale("vat-de-eul", "EUL0", "Innergemeinschaftliche Lieferung", 0, "zero_eu_supply", (8125, 4125), None),
    sale("vat-de-13b", "13B0", "Der Kunde schuldet die Steuer (§ 13b UStG)", 0, "zero_reverse_charge_domestic", (8337, 4337), None),
    sale("vat-de-frei", "FREI0", "Steuerfreier Umsatz im Inland", 0, "exempt", (8100, 4100), None),
    sale("vat-de-ku", "KU0", "Kleinunternehmer (§ 19 UStG)", 0, "small_business", (8192, 4184), None),
    purchase("vat-de-v19", "VST19", "Vorsteuer 19 %", 19, "standard", (1576, 1406), None),
    purchase("vat-de-v7", "VST7", "Vorsteuer 7 %", 7, "standard", (1571, 1401), None),
    purchase("vat-de-eu19", "IGE19", "Innergemeinschaftlicher Erwerb 19 %", 19, "acquisition", (1574, 1404), Some((1774, 3804))),
    purchase("vat-de-eu7", "IGE7", "Innergemeinschaftlicher Erwerb 7 %", 7, "acquisition", (1574, 1404), Some((1774, 3804))),
    purchase("vat-de-eub19", "13BEU19", "Leistung eines Unternehmers aus der EU, § 13b UStG 19 %", 19, "acquisition", (1577, 1407), Some((1787, 3837))),
    purchase("vat-de-b19", "13BE19", "Leistung aus dem Drittland u. a., § 13b UStG 19 %", 19, "acquisition", (1577, 1407), Some((1787, 3837))),
];

/// Creates the rates, or points them to the accounts of the chart just installed.
pub(super) async fn install(
    db: &DatabaseTransaction,
    by_process: bool,
    accounts: &HashMap<i32, String>,
) -> Result<(), DbErr> {
    let account = |numbers: Numbers| {
        numbers.and_then(|(p, a)| accounts.get(&if by_process { p } else { a }).cloned())
    };
    use vat_rate::Column as C;
    for rate in RATES {
        let model = vat_rate::ActiveModel {
            id: Set(rate.id.to_string()),
            code: Set(rate.code.to_string()),
            name: Set(rate.name.to_string()),
            rate: Set(Decimal::from(rate.percent)),
            vat_type: Set(rate.vat_type.to_string()),
            vat_category: Set(rate.category.to_string()),
            is_active: Set(true),
            valid_from: Set(None),
            valid_to: Set(None),
            revenue_account_id: Set(account(rate.revenue)),
            tax_account_id: Set(account(rate.tax)),
            input_account_id: Set(account(rate.input)),
        };
        let update = OnConflict::column(C::Id)
            .update_columns([
                C::Code, C::Name, C::Rate, C::VatType, C::VatCategory, C::IsActive,
                C::RevenueAccountId, C::TaxAccountId, C::InputAccountId,
            ])
            .to_owned();
        vat_rate::Entity::insert(model).on_conflict(update).exec_without_returning(db).await?;
    }
    Ok(())
}
