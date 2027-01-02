//! The UBL 2.1 syntax of EN 16931.

use konto_common::error::AppError;

use super::xml::Node;
use super::{date, decimal, missing, EInvoice, Line, Party, Tax};

const DATE: &str = "%Y-%m-%d";

fn party(root: &Node, path: &str) -> Party {
    let Some(p) = root.first(path) else { return Party::default() };
    let tax = |vat: bool| {
        p.all("PartyTaxScheme")
            .into_iter()
            .find(|s| (s.get("TaxScheme/ID").as_deref() == Some("VAT")) == vat)
            .and_then(|s| s.get("CompanyID"))
    };
    Party {
        name: p.get("PartyLegalEntity/RegistrationName").or_else(|| p.get("PartyName/Name")).unwrap_or_default(),
        street: p.get("PostalAddress/StreetName"),
        postal_code: p.get("PostalAddress/PostalZone"),
        city: p.get("PostalAddress/CityName"),
        country: p.get("PostalAddress/Country/IdentificationCode"),
        vat_id: tax(true),
        tax_number: tax(false),
    }
}

pub fn read(root: &Node) -> Result<EInvoice, AppError> {
    let credit = root.name == "CreditNote";
    let amount = |path: &str| decimal(root.get(path));
    // A second TaxTotal without a breakdown states the tax in another currency.
    let total = root.all("TaxTotal").into_iter().find(|t| t.first("TaxSubtotal").is_some());
    let taxes = total
        .map(|t| t.all("TaxSubtotal"))
        .unwrap_or_default()
        .into_iter()
        .map(|s| Tax {
            category: s.get("TaxCategory/ID").unwrap_or_default(),
            rate: decimal(s.get("TaxCategory/Percent")).unwrap_or_default(),
            basis: decimal(s.get("TaxableAmount")).unwrap_or_default(),
            amount: decimal(s.get("TaxAmount")).unwrap_or_default(),
        })
        .collect();
    let (line, quantity) = if credit { ("CreditNoteLine", "CreditedQuantity") } else { ("InvoiceLine", "InvoicedQuantity") };
    Ok(EInvoice {
        number: root.get("ID").unwrap_or_default(),
        type_code: root
            .get(if credit { "CreditNoteTypeCode" } else { "InvoiceTypeCode" })
            .unwrap_or_else(|| if credit { "381" } else { "380" }.to_string()),
        issue_date: date(root.get("IssueDate"), DATE).ok_or_else(|| missing("issue date"))?,
        due_date: date(root.get("DueDate").or_else(|| root.get("PaymentMeans/PaymentDueDate")), DATE),
        delivery_date: date(root.get("Delivery/ActualDeliveryDate"), DATE),
        currency: root.get("DocumentCurrencyCode").ok_or_else(|| missing("currency"))?,
        seller: party(root, "AccountingSupplierParty/Party"),
        buyer: party(root, "AccountingCustomerParty/Party"),
        lines: root
            .all(line)
            .into_iter()
            .map(|l| Line {
                name: l.get("Item/Name").unwrap_or_default(),
                quantity: decimal(l.get(quantity)),
                net: decimal(l.get("LineExtensionAmount")).unwrap_or_default(),
            })
            .collect(),
        taxes,
        net_total: amount("LegalMonetaryTotal/TaxExclusiveAmount").ok_or_else(|| missing("total"))?,
        tax_total: decimal(total.and_then(|t| t.get("TaxAmount"))).unwrap_or_default(),
        gross_total: amount("LegalMonetaryTotal/TaxInclusiveAmount").ok_or_else(|| missing("total"))?,
        payable: amount("LegalMonetaryTotal/PayableAmount").ok_or_else(|| missing("amount due"))?,
        iban: root.get("PaymentMeans/PayeeFinancialAccount/ID"),
        payment_reference: root.get("PaymentMeans/PaymentID"),
    })
}
