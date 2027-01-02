//! Reads bank statements in the camt.053 format (ISO 20022).
use std::str::FromStr;

use chrono::NaiveDate;
use konto_common::error::AppError;
use rust_decimal::Decimal;

use super::xml_tree::Node;

/// A bank transaction before it is stored.
#[derive(Debug, Clone, Default)]
pub struct ParsedTransaction {
    pub transaction_date: NaiveDate,
    pub value_date: NaiveDate,
    /// Negative when money went out.
    pub amount: Decimal,
    pub description: String,
    pub counterparty_name: Option<String>,
    pub counterparty_iban: Option<String>,
    pub reference: Option<String>,
    pub bank_reference: Option<String>,
    pub end_to_end_id: Option<String>,
    /// The payments a bank booked together, when their amounts are all known.
    pub parts: Vec<ParsedTransaction>,
    /// Name, IBAN, reference and text as earlier versions read them, to
    /// recognise what they imported.
    pub before: Option<Box<ParsedTransaction>>,
}

#[derive(Debug, Clone, Default)]
pub struct Statement {
    pub iban: Option<String>,
    pub currency: Option<String>,
    pub from: Option<NaiveDate>,
    pub to: Option<NaiveDate>,
    pub opening: Option<Decimal>,
    pub closing: Option<Decimal>,
    pub transactions: Vec<ParsedTransaction>,
}

fn date(node: &Node, path: &str) -> Option<NaiveDate> {
    let found = node.at(path)?;
    let text = found.text("Dt").or_else(|| found.text("DtTm")).unwrap_or_else(|| found.text.clone());
    NaiveDate::parse_from_str(text.get(..10)?, "%Y-%m-%d").ok()
}

fn signed(node: &Node, amount: &Node, otherwise: Option<&Node>) -> Option<Decimal> {
    let amount = Decimal::from_str(amount.text.trim()).ok()?;
    let direction = node.text("CdtDbtInd").or_else(|| otherwise?.text("CdtDbtInd"));
    Some(if direction.as_deref() == Some("DBIT") { -amount } else { amount })
}

/// The texts of one payment. `amount` tells who the other side is.
fn describe(details: Option<&Node>, entry: &Node, amount: Decimal) -> ParsedTransaction {
    let mut found = ParsedTransaction { amount, ..ParsedTransaction::default() };
    if let Some(details) = details {
        let side = if amount < Decimal::ZERO { "Cdtr" } else { "Dbtr" };
        let parties = |path: &str| details.text(&format!("RltdPties/{path}"));
        found.counterparty_name = parties(&format!("{side}/Nm")).or_else(|| parties(&format!("{side}/Pty/Nm")))
            .or_else(|| parties(&format!("Ultmt{side}/Nm"))).or_else(|| parties(&format!("Ultmt{side}/Pty/Nm")));
        found.counterparty_iban = parties(&format!("{side}Acct/Id/IBAN"));
        found.reference = details.at("RmtInf").into_iter().flat_map(|r| r.all("Strd"))
            .find_map(|s| s.text("CdtrRefInf/Ref"));
        found.end_to_end_id = details.text("Refs/EndToEndId").filter(|id| id != "NOTPROVIDED");
        found.bank_reference = details.text("Refs/AcctSvcrRef");
        let texts: Vec<_> = details.at("RmtInf").into_iter().flat_map(|r| r.all("Ustrd")).map(|u| u.text.trim()).collect();
        found.description = texts.join(" ");
        if found.description.is_empty() {
            found.description = details.text("AddtlTxInf").unwrap_or_default();
        }
    }
    if found.description.is_empty() {
        found.description = entry.text("AddtlNtryInf").unwrap_or_default();
    }
    found
}

fn as_before(entry: &Node) -> ParsedTransaction {
    let (mut found, mut description) = (ParsedTransaction::default(), None);
    entry.texts("Ntry", &mut |path, text| {
        let text = || Some(text.to_string());
        if path == "Ntry|AcctSvcrRef" {
            found.bank_reference = text();
        } else if path.ends_with("RmtInf|Strd|CdtrRefInf|Ref") {
            found.reference = text();
        } else if path.ends_with("RmtInf|Ustrd") || path.ends_with("AddtlNtryInf") {
            description = description.take().or_else(text);
        } else if path.contains("RltdPties|Dbtr|Nm") || path.contains("RltdPties|Cdtr|Nm") {
            found.counterparty_name = text();
        } else if path.contains("RltdPties|DbtrAcct|Id|IBAN") || path.contains("RltdPties|CdtrAcct|Id|IBAN") {
            found.counterparty_iban = text();
        }
    });
    found.description = description.unwrap_or_default();
    found
}

/// One line of the statement; `None` if the bank has not booked it yet.
fn transaction(entry: &Node) -> Result<Option<ParsedTransaction>, AppError> {
    let status = entry.text("Sts").or_else(|| entry.text("Sts/Cd"));
    if status.is_some_and(|s| s != "BOOK") {
        return Ok(None);
    }
    let amount = entry.at("Amt").and_then(|a| signed(entry, a, None));
    let booked = date(entry, "BookgDt").or_else(|| date(entry, "ValDt"));
    let (Some(amount), Some(booked)) = (amount, booked) else {
        return Err(AppError::Validation(
            "The statement has a line without an amount or a date. Nothing was imported.".into(),
        ));
    };
    let value_date = date(entry, "ValDt").unwrap_or(booked);
    let dated = |t: ParsedTransaction| ParsedTransaction { transaction_date: booked, value_date, ..t };

    let details: Vec<&Node> = entry.all("NtryDtls").flat_map(|d| d.all("TxDtls")).collect();
    let single = if details.len() == 1 { Some(details[0]) } else { None };
    let mut found = dated(describe(single, entry, amount));
    found.bank_reference = entry.text("AcctSvcrRef").or(found.bank_reference);
    found.before = Some(Box::new(dated(ParsedTransaction { amount, ..as_before(entry) })));

    if details.len() > 1 {
        let parts: Option<Vec<_>> = details.iter().map(|d| {
            let part = d.at("Amt").or_else(|| d.at("AmtDtls/TxAmt/Amt"))?;
            Some(dated(describe(Some(d), entry, signed(d, part, Some(entry))?)))
        }).collect();
        found.parts = parts.filter(|p| p.iter().map(|t| t.amount).sum::<Decimal>() == amount).unwrap_or_default();
        for part in &mut found.parts {
            part.bank_reference = part.bank_reference.take().or_else(|| found.bank_reference.clone());
        }
    }
    Ok(Some(found))
}

fn balance(statement: &Node, codes: &[&str]) -> Option<(Decimal, Option<NaiveDate>)> {
    codes.iter().find_map(|code| {
        let found = statement.all("Bal").find(|b| b.text("Tp/CdOrPrtry/Cd").as_deref() == Some(code))?;
        Some((signed(found, found.at("Amt")?, None)?, date(found, "Dt")))
    })
}

fn statement(node: &Node) -> Result<Statement, AppError> {
    let mut transactions = Vec::new();
    for entry in node.all("Ntry") {
        transactions.extend(transaction(entry)?);
    }
    let (opening, closing) = (balance(node, &["OPBD", "PRCD"]), balance(node, &["CLBD"]));
    if let (Some((opening, _)), Some((closing, _))) = (opening, closing) {
        let moved: Decimal = transactions.iter().map(|t| t.amount).sum();
        if opening + moved != closing {
            return Err(AppError::Validation(format!(
                "The statement is not complete: it starts with {opening:.2}, its lines add up to {moved:.2}, but it \
                 ends with {closing:.2}. Nothing was imported. Download the file from the bank again."
            )));
        }
    }
    let currency = node.text("Acct/Ccy").or_else(|| node.all("Ntry").find_map(|n| n.at("Amt")?.currency.clone()));
    let days = || transactions.iter().map(|t| t.transaction_date);
    Ok(Statement {
        iban: node.text("Acct/Id/IBAN"),
        currency: currency.or_else(|| node.at("Bal/Amt")?.currency.clone()),
        from: date(node, "FrToDt/FrDtTm").or_else(|| days().min()).or(opening.and_then(|o| o.1)),
        to: closing.and_then(|c| c.1).or_else(|| date(node, "FrToDt/ToDtTm")).or_else(|| days().max()),
        opening: opening.map(|o| o.0),
        closing: closing.map(|c| c.0),
        transactions,
    })
}

/// All statements of a file. A file with a mistake is refused as a whole.
pub fn read(xml: &str) -> Result<Vec<Statement>, AppError> {
    let document = Node::read(xml)?;
    let mut found = Vec::new();
    document.find("Stmt", &mut found);
    if found.is_empty() {
        return Err(AppError::Validation(
            "This is not a bank statement in the format camt.053. Choose that format when you download it from the bank.".into(),
        ));
    }
    found.into_iter().map(statement).collect()
}
