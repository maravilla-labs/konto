//! Made-up bank statements in the camt.053 format.

use std::str::FromStr;

use rust_decimal::Decimal;

pub const IBAN: &str = "CH9300762011623852957";

#[derive(Clone, Copy, Default)]
pub struct Line<'a> {
    pub day: &'a str,
    /// Negative when it went out.
    pub amount: &'a str,
    pub name: &'a str,
    pub reference: &'a str,
    pub text: &'a str,
}

pub fn line<'a>(day: &'a str, amount: &'a str, name: &'a str, reference: &'a str, text: &'a str) -> Line<'a> {
    Line { day, amount, name, reference, text }
}

fn side(amount: Decimal) -> &'static str {
    if amount < Decimal::ZERO { "DBIT" } else { "CRDT" }
}

pub fn entry(at: usize, line: &Line) -> String {
    let amount = Decimal::from_str(line.amount).unwrap();
    let party = if amount < Decimal::ZERO { "Cdtr" } else { "Dbtr" };
    let strd = match line.reference {
        "" => String::new(),
        r => format!("<Strd><CdtrRefInf><Ref>{r}</Ref></CdtrRefInf></Strd>"),
    };
    let day = format!("<Dt>{}</Dt>", line.day);
    format!(
        "<Ntry><Amt Ccy=\"CHF\">{}</Amt><CdtDbtInd>{}</CdtDbtInd><Sts><Cd>BOOK</Cd></Sts><BookgDt>{day}</BookgDt>\
         <ValDt>{day}</ValDt><AcctSvcrRef>{}-{at}</AcctSvcrRef><NtryDtls><TxDtls><RltdPties><{party}><Pty><Nm>{}</Nm></Pty></{party}>\
         </RltdPties><RmtInf><Ustrd>{}</Ustrd>{strd}</RmtInf></TxDtls></NtryDtls></Ntry>",
        amount.abs(), side(amount), line.day, line.name, line.text,
    )
}

fn balance(code: &str, amount: Decimal, day: &str) -> String {
    format!("<Bal><Tp><CdOrPrtry><Cd>{code}</Cd></CdOrPrtry></Tp><Amt Ccy=\"CHF\">{}</Amt><CdtDbtInd>{}</CdtDbtInd><Dt><Dt>{day}</Dt></Dt></Bal>",
            amount.abs(), side(amount))
}

/// A complete statement that starts with 0.
pub fn statement(iban: &str, lines: &[Line]) -> String {
    let total: Decimal = lines.iter().map(|l| Decimal::from_str(l.amount).unwrap()).sum();
    let days = (lines.first().map_or("2031-01-01", |l| l.day), lines.last().map_or("2031-01-01", |l| l.day));
    let entries: String = lines.iter().enumerate().map(|(i, l)| entry(i, l)).collect();
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?><Document xmlns=\"urn:iso:std:iso:20022:tech:xsd:camt.053.001.08\"><BkToCstmrStmt>\
         <Stmt><Acct><Id><IBAN>{iban}</IBAN></Id><Ccy>CHF</Ccy></Acct>{}{}{entries}</Stmt></BkToCstmrStmt></Document>",
        balance("OPBD", Decimal::ZERO, days.0), balance("CLBD", total, days.1),
    )
}
