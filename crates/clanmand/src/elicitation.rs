use clanman_protocol::ChatInputChoice;
use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::chat_input::InputTracker;

pub async fn answer(tracker: &InputTracker, session: Uuid, params: Value) -> Value {
    let message = params["message"]
        .as_str()
        .unwrap_or("The harness is asking for input.");
    if let Some(url) = params["url"].as_str() {
        let answer = tracker
            .ask(
                session,
                "Open the requested page",
                format!("{message}\n{url}"),
                vec![choice("accept", "Continue"), choice("decline", "Decline")],
                false,
                false,
            )
            .await;
        return json!({"action": answer.as_deref().unwrap_or("cancel")});
    }

    let schema = &params["requestedSchema"];
    let Some(fields) = schema["properties"].as_object() else {
        return json!({"action": "cancel"});
    };
    let mut values = Map::new();
    for (key, field) in fields {
        let title = field["title"].as_str().unwrap_or(key);
        let required = schema["required"]
            .as_array()
            .is_some_and(|list| list.iter().any(|v| v == key));
        let description = field["description"].as_str();
        let mut prompt = [Some(message), description]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join("\n");
        if field["type"] == "array" {
            let Some(selected) =
                choose_many(tracker, session, title, &prompt, field, required).await
            else {
                return json!({"action": "decline"});
            };
            if let Some(selected) = selected {
                values.insert(key.clone(), json!(selected));
            }
            continue;
        }
        let mut options = enum_options(field);
        if field["type"] == "boolean" && options.is_empty() {
            options = vec![(json!(true), "Yes".into()), (json!(false), "No".into())];
        }
        let mut choices: Vec<_> = options
            .iter()
            .enumerate()
            .map(|(i, (_, label))| choice(&i.to_string(), label))
            .collect();
        if !required {
            choices.push(choice("clanman:skip", "Skip"));
        }
        choices.push(choice("clanman:decline", "Decline request"));
        let accepts_text = options.is_empty();
        loop {
            let Ok(answer) = tracker
                .ask(
                    session,
                    title,
                    prompt.clone(),
                    choices.clone(),
                    accepts_text,
                    false,
                )
                .await
            else {
                return json!({"action": "cancel"});
            };
            match answer.as_str() {
                "clanman:skip" if !required => break,
                "clanman:decline" => return json!({"action": "decline"}),
                _ => {}
            }
            let value = if accepts_text {
                match field["type"].as_str() {
                    Some("integer") => answer.parse::<i64>().ok().map(|value| json!(value)),
                    Some("number") => answer
                        .parse::<f64>()
                        .ok()
                        .filter(|value| value.is_finite())
                        .map(|value| json!(value)),
                    _ => Some(json!(answer)),
                }
            } else {
                answer
                    .parse::<usize>()
                    .ok()
                    .and_then(|i| options.get(i))
                    .map(|(value, _)| value.clone())
            };
            if let Some(value) = value {
                values.insert(key.clone(), value);
                break;
            }
            prompt = format!(
                "Enter a valid {}.\n{message}",
                field["type"].as_str().unwrap_or("value")
            );
        }
    }

    let result = tracker
        .ask(
            session,
            "Submit requested information?",
            message.into(),
            vec![choice("accept", "Submit"), choice("decline", "Decline")],
            false,
            false,
        )
        .await;
    match result.as_deref() {
        Ok("accept") => json!({"action": "accept", "content": values}),
        Ok("decline") => json!({"action": "decline"}),
        _ => json!({"action": "cancel"}),
    }
}

async fn choose_many(
    tracker: &InputTracker,
    session: Uuid,
    title: &str,
    prompt: &str,
    field: &Value,
    required: bool,
) -> Option<Option<Vec<Value>>> {
    let options = enum_options(&field["items"]);
    let min = field["minItems"].as_u64().unwrap_or(0) as usize;
    let max = field["maxItems"].as_u64().unwrap_or(options.len() as u64) as usize;
    if min > max || min > options.len() {
        return None;
    }
    let mut selected: Vec<usize> = Vec::new();
    loop {
        let mut choices: Vec<_> = options
            .iter()
            .enumerate()
            .filter_map(|(index, (_, label))| {
                let included = selected.contains(&index);
                (included || selected.len() < max).then(|| {
                    choice(
                        &index.to_string(),
                        &format!("{} {label}", if included { "Remove" } else { "Add" }),
                    )
                })
            })
            .collect();
        if selected.len() >= min {
            choices.push(choice("done", "Use selected options"));
        }
        if !required {
            choices.push(choice("skip", "Skip"));
        }
        choices.push(choice("decline", "Decline request"));
        let active = selected
            .iter()
            .map(|&i| options[i].1.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        let answer = tracker
            .ask(
                session,
                title,
                format!(
                    "{prompt}\nSelected: {}",
                    if active.is_empty() { "None" } else { &active }
                ),
                choices,
                false,
                false,
            )
            .await
            .ok()?;
        match answer.as_str() {
            "done" => {
                return Some(Some(
                    selected.into_iter().map(|i| options[i].0.clone()).collect(),
                ));
            }
            "skip" => return Some(None),
            "decline" => return None,
            _ => {
                let index = answer.parse::<usize>().ok()?;
                if selected.contains(&index) {
                    selected.retain(|i| *i != index);
                } else {
                    selected.push(index);
                }
            }
        }
    }
}

fn enum_options(field: &Value) -> Vec<(Value, String)> {
    if let Some(titled) = field["oneOf"]
        .as_array()
        .or_else(|| field["anyOf"].as_array())
    {
        return titled
            .iter()
            .filter_map(|entry| {
                let value = entry.get("const")?;
                Some((
                    value.clone(),
                    entry["title"].as_str().or_else(|| value.as_str())?.into(),
                ))
            })
            .collect();
    }
    field["enum"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
        .map(|(i, value)| {
            let label = field["enumNames"][i]
                .as_str()
                .or_else(|| value.as_str())
                .map(str::to_owned)
                .unwrap_or_else(|| value.to_string());
            (value.clone(), label)
        })
        .collect()
}

fn choice(id: &str, label: &str) -> ChatInputChoice {
    ChatInputChoice {
        id: id.into(),
        label: label.into(),
    }
}
