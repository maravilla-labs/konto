//! The UN/CEFACT CII syntax of EN 16931, used by XRechnung and ZUGFeRD.

use konto_common::error::AppError;

use super::xml::Node;
use super::{date, decimal, missing, EInvoice, Line, Party, Tax};

const DATE: &str = "%Y%m%d";

fn party(root: &Node, path: &str) -> Party {
    let Some(p) = root.first(path) else { return Party::default() };
    let registration = |scheme: &str| {
        p.all("SpecifiedTaxRegistration/ID")
            .into_iter()
            .find(|id| id.attribute("schemeID") == Some(scheme))
            .and_then(Node::value)
    };
    Party {
        name: p.get("Name").unwrap_or_default(),
        street: p.get("PostalTradeAddress/LineOne"),
        postal_code: p.get("PostalTradeAddress/PostcodeCode"),
        city: p.get("PostalTradeAddress/CityName"),
        country: p.get("PostalTradeAddress/CountryID"),
        vat_id: registration("VA"),
        tax_number: registration("FC"),
    }
}

pub fn read(root: &Node) -> Result<EInvoice, AppError> {
    let trade = root.first("SupplyChainTradeTransaction").ok_or_else(|| missing("content"))?;
    let settlement = trade.first("ApplicableHeaderTradeSettlement").ok_or_else(|| missing("totals"))?;
    let sums = settlement
        .first("SpecifiedTradeSettlementHeaderMonetarySummation")
        .ok_or_else(|| missing("totals"))?;
    let amount = |name: &str| decimal(sums.get(name));
    let currency = settlement.get("InvoiceCurrencyCode").ok_or_else(|| missing("currency"))?;
    // The tax may be stated again in the currency of the accounts.
    let tax_total = sums
        .all("TaxTotalAmount")
        .into_iter()
        .find(|n| n.attribute("currencyID").is_none_or(|c| c == currency));
    Ok(EInvoice {
        number: root.get("ExchangedDocument/ID").unwrap_or_default(),
        type_code: root.get("ExchangedDocument/TypeCode").unwrap_or_else(|| "380".into()),
        issue_date: date(root.get("ExchangedDocument/IssueDateTime/DateTimeString"), DATE)
            .ok_or_else(|| missing("issue date"))?,
        due_date: date(settlement.get("SpecifiedTradePaymentTerms/DueDateDateTime/DateTimeString"), DATE),
        delivery_date: date(
            trade.get("ApplicableHeaderTradeDelivery/ActualDeliverySupplyChainEvent/OccurrenceDateTime/DateTimeString"),
            DATE,
        ),
        seller: party(trade, "ApplicableHeaderTradeAgreement/SellerTradeParty"),
        buyer: party(trade, "ApplicableHeaderTradeAgreement/BuyerTradeParty"),
        lines: trade
            .all("IncludedSupplyChainTradeLineItem")
            .into_iter()
            .map(|l| Line {
                name: l.get("SpecifiedTradeProduct/Name").unwrap_or_default(),
                quantity: decimal(l.get("SpecifiedLineTradeDelivery/BilledQuantity")),
                net: decimal(l.get(
                    "SpecifiedLineTradeSettlement/SpecifiedTradeSettlementLineMonetarySummation/LineTotalAmount",
                ))
                .unwrap_or_default(),
            })
            .collect(),
        taxes: settlement
            .all("ApplicableTradeTax")
            .into_iter()
            .map(|t| Tax {
                category: t.get("CategoryCode").unwrap_or_default(),
                rate: decimal(t.get("RateApplicablePercent")).unwrap_or_default(),
                basis: decimal(t.get("BasisAmount")).unwrap_or_default(),
                amount: decimal(t.get("CalculatedAmount")).unwrap_or_default(),
            })
            .collect(),
        net_total: amount("TaxBasisTotalAmount").ok_or_else(|| missing("total"))?,
        tax_total: decimal(tax_total.and_then(Node::value)).unwrap_or_default(),
        gross_total: amount("GrandTotalAmount").ok_or_else(|| missing("total"))?,
        payable: amount("DuePayableAmount").ok_or_else(|| missing("amount due"))?,
        iban: settlement.get("SpecifiedTradeSettlementPaymentMeans/PayeePartyCreditorFinancialAccount/IBANID"),
        payment_reference: settlement.get("PaymentReference"),
        currency,
    })
}
