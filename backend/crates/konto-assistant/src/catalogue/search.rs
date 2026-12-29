//! Finds actions by words, so that they need not all be listed all the time.

use serde_json::{Value, json};

use super::{Action, MODULES, action, all};
use crate::tools;

const MOST: usize = 10;
/// So few come with their arguments, which saves a second question.
const WITH_ARGUMENTS: usize = 3;

struct Hit {
    points: usize,
    name: String,
    about: String,
    run_with: String,
    action: Option<&'static Action>,
}

fn points(words: &[String], name: &str, module: &str, about: &str) -> usize {
    let (name, about) = (name.to_lowercase(), about.to_lowercase());
    let one = |word: &String| {
        // "invoices" also means "invoice".
        let stem = word.strip_suffix('s').filter(|stem| stem.len() > 2).unwrap_or(word);
        let in_name = name.split('_').any(|part| part.starts_with(stem));
        usize::from(in_name) * 4 + usize::from(module.starts_with(stem)) * 2 + usize::from(about.contains(stem))
    };
    words.iter().map(one).sum()
}

fn full(action: &Action) -> Value {
    json!({ "action": action.name, "does": action.about(), "run_with": action.runner(), "arguments": action.input })
}

pub fn find_actions(given: &Value) -> Result<Value, String> {
    if let Some(name) = given["action"].as_str() {
        return action(name).map(full).ok_or_else(|| {
            format!("There is no action \"{name}\". Look for it with search, or call find_actions without arguments for all names.")
        });
    }
    let search = given["search"].as_str().unwrap_or_default().to_lowercase();
    let words: Vec<String> = search.split(|c: char| !c.is_alphanumeric()).filter(|w| w.len() > 1).map(String::from).collect();
    let actions = all().iter().map(|action| Hit {
        points: points(&words, &action.name, action.module, action.about()),
        name: action.name.clone(), about: action.about().into(), run_with: action.runner().into(), action: Some(action),
    });
    let tools = tools::own().map(|tool| {
        let text = |key: &str| tool[key].as_str().unwrap_or_default().to_string();
        let (name, about) = (text("name"), text("description"));
        Hit { points: points(&words, &name, "", &about), run_with: name.clone(), name, about, action: None }
    });
    let mut hits: Vec<Hit> = actions.chain(tools).filter(|hit| hit.points > 0).collect();
    if hits.is_empty() {
        let names = |module: &str| all().iter().filter(|a| a.module == module).map(|a| a.name.clone()).collect::<Vec<_>>();
        let modules: serde_json::Map<String, Value> = MODULES.iter().map(|(m, _)| (m.to_string(), json!(names(m)))).collect();
        let note = if words.is_empty() { "All actions by module." } else { "Nothing fits these words. All actions by module:" };
        return Ok(json!({ "note": format!("{note} Give one as action to see its arguments."), "actions": modules }));
    }
    hits.sort_by_key(|hit| std::cmp::Reverse(hit.points));
    let more = hits.len().saturating_sub(MOST);
    let found: Vec<Value> = hits.iter().take(MOST).enumerate().map(|(i, hit)| match hit.action {
        Some(action) if i < WITH_ARGUMENTS && !action.is_tool() => full(action),
        _ => json!({ "action": hit.name, "does": hit.about, "run_with": hit.run_with }),
    }).collect();
    Ok(json!({ "found": found, "more": more, "note": "Without arguments shown: give the name as action to see them, unless it is a tool of its own." }))
}
