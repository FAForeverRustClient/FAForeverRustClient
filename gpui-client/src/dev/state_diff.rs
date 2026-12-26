//! What an update changed, as a list of paths (`ui/src/dev/stateDiff.ts`).

use serde_json::Value;

#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    pub path: String,
    pub before: String,
    pub after: String,
}

/// Longer lists of changes stop here.
pub const LIMIT: usize = 100;

fn preview(value: Option<&Value>) -> String {
    match value {
        None => "(absent)".into(),
        Some(Value::Array(items)) => format!("[{}]", items.len()),
        Some(value) => {
            let text = value.to_string();
            if text.chars().count() > 80 {
                format!("{}\u{2026}", text.chars().take(79).collect::<String>())
            } else {
                text
            }
        }
    }
}

/// Add the changes between two values to `found`, the deepest path of each.
pub fn compare(
    before: Option<&Value>,
    after: Option<&Value>,
    path: &str,
    limit: usize,
    found: &mut Vec<Change>,
) {
    if found.len() >= limit || before == after {
        return;
    }
    match (before, after) {
        (Some(Value::Object(old)), Some(Value::Object(new))) => {
            let added = new.keys().filter(|key| !old.contains_key(*key));
            for key in old.keys().chain(added) {
                let step = if path.is_empty() {
                    key.clone()
                } else {
                    format!("{path}.{key}")
                };
                compare(old.get(key), new.get(key), &step, limit, found);
            }
        }
        (Some(Value::Array(old)), Some(Value::Array(new))) => {
            if old.len() != new.len() {
                found.push(Change {
                    path: format!("{path}.length"),
                    before: old.len().to_string(),
                    after: new.len().to_string(),
                });
            }
            for index in 0..old.len().max(new.len()) {
                let step = format!("{path}[{index}]");
                compare(old.get(index), new.get(index), &step, limit, found);
                if found.len() >= limit {
                    return;
                }
            }
        }
        _ => found.push(Change {
            path: path.to_owned(),
            before: preview(before),
            after: preview(after),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn changes(before: Value, after: Value, limit: usize) -> Vec<Change> {
        let mut found = Vec::new();
        compare(Some(&before), Some(&after), "", limit, &mut found);
        found
    }

    #[test]
    fn names_the_deepest_path_that_changed_and_nothing_equal() {
        let found = changes(
            json!({"same": {"a": 1}, "games": [{"players": 1}, {"players": 2}]}),
            json!({"same": {"a": 1}, "games": [{"players": 1}, {"players": 3}]}),
            LIMIT,
        );
        assert_eq!(
            found,
            [Change {
                path: "games[1].players".into(),
                before: "2".into(),
                after: "3".into(),
            }]
        );
    }

    #[test]
    fn reports_a_list_that_grew_and_stops_at_the_limit() {
        let found = changes(json!({"a": []}), json!({"a": [1], "b": "new"}), LIMIT);
        let paths: Vec<_> = found.iter().map(|change| change.path.as_str()).collect();
        assert_eq!(paths, ["a.length", "a[0]", "b"]);
        assert_eq!(found[1].before, "(absent)");
        let many: Vec<_> = (0..50).collect();
        assert_eq!(changes(json!([]), json!(many), 5).len(), 5);
    }
}
