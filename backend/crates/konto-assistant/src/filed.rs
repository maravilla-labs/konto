//! Tells the assistant when what it changed is dated in a VAT return that was
//! handed in, so that the user hears of it.

use serde_json::Value;

use crate::api::Books;

const NOTICE: &str = "This date is in a VAT return already handed in. VAT booked or taken back for it does not count \
in the current return: Konto lists it under corrections for earlier periods (report vat, prior_corrections). Tell the \
user. If a supplier bill only reached them after that return was handed in, they may claim its input tax in the \
current return instead (Art. 40 MWSTG): the expense field bill_received_on does that, set before approving.";

const RECEIVED_LATER: &str = "This date is in a VAT return already handed in, but the bill was received after that: \
its input tax counts in the return of the day received (bill_received_on), not under corrections.";

impl Books {
    pub(crate) async fn vat_notice(&self, done: &mut Value) {
        let dates: Vec<String> = ["expense_date", "issue_date", "date"]
            .iter()
            .filter_map(|key| done[*key].as_str().or_else(|| done["data"][*key].as_str()))
            .map(str::to_string)
            .collect();
        if dates.is_empty() {
            return;
        }
        // Only a note: without the list nothing is said.
        let Ok(filed) = self.get("/vat-returns", &[]).await else { return };
        let covering = |date: &String| {
            filed.as_array().into_iter().flatten().find(|r| {
                r["from_date"].as_str().is_some_and(|from| from <= date.as_str())
                    && r["to_date"].as_str().is_some_and(|to| date.as_str() <= to)
            })
        };
        let Some(found) = dates.iter().find_map(covering) else { return };
        let received = done["bill_received_on"].as_str().or_else(|| done["data"]["bill_received_on"].as_str());
        let later = received.zip(found["filed_on"].as_str()).is_some_and(|(day, filed_on)| day > filed_on);
        if let Some(done) = done.as_object_mut() {
            done.insert("vat_notice".into(), if later { RECEIVED_LATER } else { NOTICE }.into());
        }
    }
}
