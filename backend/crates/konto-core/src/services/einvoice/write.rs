//! Writes the CII syntax of EN 16931: the XML of an XRechnung and the one a
//! ZUGFeRD PDF carries.

use chrono::NaiveDate;
use rust_decimal::Decimal;

use super::Party;

/// Which rules the XML claims to follow.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Profile {
    XRechnung,
    /// ZUGFeRD / Factur-X profile "EN 16931"
    Zugferd,
}

pub(super) struct Item {
    pub name: String,
    pub description: Option<String>,
    pub quantity: Decimal,
    /// Price of one before the discount; never negative
    pub price: Decimal,
    pub discount: Decimal,
    pub net: Decimal,
    pub category: &'static str,
    pub rate: Decimal,
}

pub(super) struct VatGroup {
    pub category: &'static str,
    pub rate: Decimal,
    pub basis: Decimal,
    pub amount: Decimal,
    pub reason: Option<String>,
}

pub(super) struct Seller {
    pub party: Party,
    pub contact: String,
    pub phone: Option<String>,
    pub email: Option<String>,
    pub register_number: Option<String>,
}

pub(super) struct Document {
    /// 380 invoice, 381 credit note
    pub type_code: &'static str,
    pub number: String,
    pub issue_date: NaiveDate,
    pub due_date: Option<NaiveDate>,
    pub delivery: Option<(NaiveDate, Option<NaiveDate>)>,
    pub currency: String,
    pub buyer_reference: String,
    pub preceding: Option<(String, NaiveDate)>,
    pub seller: Seller,
    pub buyer: Party,
    pub buyer_email: Option<String>,
    pub items: Vec<Item>,
    pub taxes: Vec<VatGroup>,
    pub net: Decimal,
    pub tax: Decimal,
    pub total: Decimal,
    pub iban: Option<String>,
    /// As printed for the payment of an invoice
    pub payment_reference: String,
    pub bic: Option<String>,
    pub notes: Vec<String>,
}

fn escape(value: &str) -> String {
    value
        .chars()
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
        .collect::<String>()
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// An element around others; nothing if it would be empty.
fn node(name: &str, children: &[String]) -> String {
    let inner = children.concat();
    if inner.is_empty() { inner } else { format!("<{name}>{inner}</{name}>") }
}

fn leaf(name: &str, value: &str) -> String {
    let value = value.trim();
    if value.is_empty() { String::new() } else { format!("<{name}>{}</{name}>", escape(value)) }
}

fn optional(name: &str, value: &Option<String>) -> String {
    leaf(name, value.as_deref().unwrap_or_default())
}

fn money(name: &str, value: Decimal) -> String {
    format!("<{name}>{:.2}</{name}>", value.round_dp(2))
}

fn day(name: &str, date: NaiveDate) -> String {
    let kind = if name.ends_with("FormattedIssueDateTime") { "qdt" } else { "udt" };
    format!("<{name}><{kind}:DateTimeString format=\"102\">{}</{kind}:DateTimeString></{name}>", date.format("%Y%m%d"))
}

fn email(value: &Option<String>) -> String {
    let Some(value) = value.as_deref().map(str::trim).filter(|v| !v.is_empty()) else { return String::new() };
    format!(
        "<ram:URIUniversalCommunication><ram:URIID schemeID=\"EM\">{}</ram:URIID></ram:URIUniversalCommunication>",
        escape(value)
    )
}

fn registration(scheme: &str, value: &Option<String>) -> String {
    let Some(value) = value.as_deref().map(str::trim).filter(|v| !v.is_empty()) else { return String::new() };
    node("ram:SpecifiedTaxRegistration", &[format!("<ram:ID schemeID=\"{scheme}\">{}</ram:ID>", escape(value))])
}

fn address(p: &Party) -> String {
    node("ram:PostalTradeAddress", &[
        optional("ram:PostcodeCode", &p.postal_code),
        optional("ram:LineOne", &p.street),
        optional("ram:CityName", &p.city),
        optional("ram:CountryID", &p.country),
    ])
}

fn item(position: usize, i: &Item) -> String {
    let rate = (i.category != "O").then(|| money("ram:RateApplicablePercent", i.rate)).unwrap_or_default();
    let discount = if i.discount.is_zero() {
        String::new()
    } else {
        node("ram:SpecifiedTradeAllowanceCharge", &[
            node("ram:ChargeIndicator", &[leaf("udt:Indicator", "false")]),
            money("ram:ActualAmount", i.discount),
            leaf("ram:Reason", "Rabatt"),
        ])
    };
    node("ram:IncludedSupplyChainTradeLineItem", &[
        node("ram:AssociatedDocumentLineDocument", &[leaf("ram:LineID", &position.to_string())]),
        node("ram:SpecifiedTradeProduct", &[
            leaf("ram:Name", &i.name),
            optional("ram:Description", &i.description),
        ]),
        node("ram:SpecifiedLineTradeAgreement", &[
            node("ram:NetPriceProductTradePrice", &[money("ram:ChargeAmount", i.price)]),
        ]),
        node("ram:SpecifiedLineTradeDelivery", &[format!(
            "<ram:BilledQuantity unitCode=\"C62\">{}</ram:BilledQuantity>",
            i.quantity.normalize()
        )]),
        node("ram:SpecifiedLineTradeSettlement", &[
            node("ram:ApplicableTradeTax", &[leaf("ram:TypeCode", "VAT"), leaf("ram:CategoryCode", i.category), rate]),
            discount,
            node("ram:SpecifiedTradeSettlementLineMonetarySummation", &[money("ram:LineTotalAmount", i.net)]),
        ]),
    ])
}

pub(super) fn xml(d: &Document, profile: Profile) -> String {
    let (process, guideline) = match profile {
        Profile::XRechnung => (
            node("ram:BusinessProcessSpecifiedDocumentContextParameter", &[
                leaf("ram:ID", "urn:fdc:peppol.eu:2017:poacc:billing:01:1.0"),
            ]),
            "urn:cen.eu:en16931:2017#compliant#urn:xeinkauf.de:kosit:xrechnung_3.0",
        ),
        Profile::Zugferd => (String::new(), "urn:cen.eu:en16931:2017"),
    };
    // Outside the scope of VAT, the standard allows no VAT IDs.
    let outside = d.taxes.iter().any(|t| t.category == "O");
    let vat_id = |p: &Party| if outside { None } else { p.vat_id.clone() };
    let seller = &d.seller;
    let seller_id = if outside { optional("ram:ID", &seller.party.tax_number) } else { String::new() };
    let contact = node("ram:DefinedTradeContact", &[
        leaf("ram:PersonName", &seller.contact),
        node("ram:TelephoneUniversalCommunication", &[optional("ram:CompleteNumber", &seller.phone)]),
        node("ram:EmailURIUniversalCommunication", &[optional("ram:URIID", &seller.email)]),
    ]);
    let notes: Vec<String> = d.notes.iter().map(|n| node("ram:IncludedNote", &[leaf("ram:Content", n)])).collect();
    let items: Vec<String> = d.items.iter().enumerate().map(|(n, i)| item(n + 1, i)).collect();
    let taxes: Vec<String> = d.taxes.iter().map(|t| {
        node("ram:ApplicableTradeTax", &[
            money("ram:CalculatedAmount", t.amount),
            leaf("ram:TypeCode", "VAT"),
            optional("ram:ExemptionReason", &t.reason),
            money("ram:BasisAmount", t.basis),
            leaf("ram:CategoryCode", t.category),
            // XRechnung wants a rate on every entry (BR-DE-14), also outside VAT.
            (t.category != "O" || profile == Profile::XRechnung)
                .then(|| money("ram:RateApplicablePercent", t.rate))
                .unwrap_or_default(),
        ])
    }).collect();
    let period = match d.delivery {
        Some((from, Some(to))) => node("ram:BillingSpecifiedPeriod", &[
            day("ram:StartDateTime", from),
            day("ram:EndDateTime", to),
        ]),
        _ => String::new(),
    };
    let delivered = match d.delivery {
        Some((from, None)) => node("ram:ActualDeliverySupplyChainEvent", &[day("ram:OccurrenceDateTime", from)]),
        _ => String::new(),
    };
    // Intra-Community supplies name the country the goods went to.
    let ship_to = if d.taxes.iter().any(|t| t.category == "K") {
        node("ram:ShipToTradeParty", &[address(&d.buyer)])
    } else {
        String::new()
    };
    let payment = d.iban.as_ref().map(|iban| {
        node("ram:SpecifiedTradeSettlementPaymentMeans", &[
            leaf("ram:TypeCode", if d.currency == "EUR" { "58" } else { "30" }),
            node("ram:PayeePartyCreditorFinancialAccount", &[leaf("ram:IBANID", iban)]),
            node("ram:PayeeSpecifiedCreditorFinancialInstitution", &[optional("ram:BICID", &d.bic)]),
        ])
    });
    let preceding = d.preceding.as_ref().map(|(number, date)| {
        node("ram:InvoiceReferencedDocument", &[
            leaf("ram:IssuerAssignedID", number),
            day("ram:FormattedIssueDateTime", *date),
        ])
    });
    let body = node("rsm:SupplyChainTradeTransaction", &[
        items.concat(),
        node("ram:ApplicableHeaderTradeAgreement", &[
            leaf("ram:BuyerReference", &d.buyer_reference),
            node("ram:SellerTradeParty", &[
                seller_id,
                leaf("ram:Name", &seller.party.name),
                node("ram:SpecifiedLegalOrganization", &[optional("ram:ID", &seller.register_number)]),
                contact,
                address(&seller.party),
                email(&seller.email),
                registration("VA", &vat_id(&seller.party)),
                registration("FC", &seller.party.tax_number),
            ]),
            node("ram:BuyerTradeParty", &[
                leaf("ram:Name", &d.buyer.name),
                address(&d.buyer),
                email(&d.buyer_email),
                registration("VA", &vat_id(&d.buyer)),
            ]),
        ]),
        format!("<ram:ApplicableHeaderTradeDelivery>{ship_to}{delivered}</ram:ApplicableHeaderTradeDelivery>"),
        node("ram:ApplicableHeaderTradeSettlement", &[
            leaf("ram:PaymentReference", &d.payment_reference),
            leaf("ram:InvoiceCurrencyCode", &d.currency),
            payment.unwrap_or_default(),
            taxes.concat(),
            period,
            node("ram:SpecifiedTradePaymentTerms", &[
                d.due_date.map(|due| day("ram:DueDateDateTime", due)).unwrap_or_else(|| {
                    leaf("ram:Description", "Gutschrift zur Verrechnung")
                }),
            ]),
            node("ram:SpecifiedTradeSettlementHeaderMonetarySummation", &[
                money("ram:LineTotalAmount", d.net),
                money("ram:TaxBasisTotalAmount", d.net),
                format!("<ram:TaxTotalAmount currencyID=\"{}\">{:.2}</ram:TaxTotalAmount>", escape(&d.currency), d.tax),
                money("ram:GrandTotalAmount", d.total),
                money("ram:DuePayableAmount", d.total),
            ]),
            preceding.unwrap_or_default(),
        ]),
    ]);
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <rsm:CrossIndustryInvoice xmlns:rsm=\"urn:un:unece:uncefact:data:standard:CrossIndustryInvoice:100\" \
         xmlns:ram=\"urn:un:unece:uncefact:data:standard:ReusableAggregateBusinessInformationEntity:100\" \
         xmlns:qdt=\"urn:un:unece:uncefact:data:standard:QualifiedDataType:100\" \
         xmlns:udt=\"urn:un:unece:uncefact:data:standard:UnqualifiedDataType:100\">{}{}{body}</rsm:CrossIndustryInvoice>",
        node("rsm:ExchangedDocumentContext", &[
            process,
            node("ram:GuidelineSpecifiedDocumentContextParameter", &[leaf("ram:ID", guideline)]),
        ]),
        node("rsm:ExchangedDocument", &[
            leaf("ram:ID", &d.number),
            leaf("ram:TypeCode", d.type_code),
            day("ram:IssueDateTime", d.issue_date),
            notes.concat(),
        ]),
    )
}
