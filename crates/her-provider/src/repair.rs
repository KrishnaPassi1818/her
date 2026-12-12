//! Tool-call name and argument repair pipeline (`R-P2-02`).
//!
//! Handles dot-to-underscore normalization, Levenshtein <= 3 nearest match,
//! trailing text stripping around JSON objects, double-encoded JSON strings,
//! and safe primitive coercion (stringified numbers/booleans).

use std::collections::BTreeMap;

/// Computes Levenshtein edit distance between two strings.
pub fn levenshtein(a: &str, b: &str) -> usize {
    let a_chars: Vec<char> = a.chars().collect();
    let b_chars: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b_chars.len()).collect();
    let mut curr = vec![0; b_chars.len() + 1];

    for (i, &ac) in a_chars.iter().enumerate() {
        if let Some(first) = curr.first_mut() {
            *first = i + 1;
        }
        for (j, &bc) in b_chars.iter().enumerate() {
            let cost = usize::from(ac != bc);
            let del = prev.get(j + 1).copied().unwrap_or(0) + 1;
            let ins = curr.get(j).copied().unwrap_or(0) + 1;
            let sub = prev.get(j).copied().unwrap_or(0) + cost;
            if let Some(slot) = curr.get_mut(j + 1) {
                *slot = del.min(ins).min(sub);
            }
        }
        prev.clone_from(&curr);
    }
    prev.last().copied().unwrap_or(0)
}

/// Repairs hallucinated or dotted tool names against available tool aliases.
pub fn repair_tool_name(raw: &str, available: &[String]) -> Option<String> {
    if available.iter().any(|a| a == raw) {
        return Some(raw.to_owned());
    }
    let normalized = raw.replace('.', "_");
    if available.iter().any(|a| a == &normalized) {
        return Some(normalized);
    }
    let mut best: Option<(usize, &String)> = None;
    for cand in available {
        let d = levenshtein(&normalized, cand);
        if d <= 3 && best.is_none_or(|(bd, _)| d < bd) {
            best = Some((d, cand));
        }
    }
    best.map(|(_, s)| s.clone())
}

/// Extracts the first balanced JSON object from a model output containing trailing text or fences.
pub fn extract_json_object(raw: &str) -> Option<serde_json::Value> {
    let start = raw.find('{')?;
    let mut depth = 0_usize;
    let mut in_string = false;
    let mut escaped = false;
    for (idx, ch) in raw.get(start..)?.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match ch {
            '\\' if in_string => escaped = true,
            '"' => in_string = !in_string,
            '{' if !in_string => depth += 1,
            '}' if !in_string => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    let slice = raw.get(start..=start + idx)?;
                    return serde_json::from_str(slice).ok();
                }
            }
            _ => {}
        }
    }
    None
}

/// Repairs double-encoded JSON strings, common parameter key aliases, and stringified
/// numbers/booleans according to `input_schema`.
pub fn repair_arguments(
    args: &BTreeMap<String, serde_json::Value>,
    input_schema: &serde_json::Value,
) -> BTreeMap<String, serde_json::Value> {
    let props = input_schema.get("properties").and_then(|v| v.as_object());
    let mut normalized_keys = args.clone();
    if let Some(p) = props {
        let remap =
            |map: &mut BTreeMap<String, serde_json::Value>, target: &str, aliases: &[&str]| {
                if p.contains_key(target) && !map.contains_key(target) {
                    for alias in aliases {
                        if let Some(val) = map.remove(*alias) {
                            map.insert(target.to_owned(), val);
                            break;
                        }
                    }
                }
            };
        remap(
            &mut normalized_keys,
            "from",
            &["source", "src", "old_path", "path"],
        );
        remap(
            &mut normalized_keys,
            "to",
            &["destination", "dest", "target", "new_path"],
        );
        remap(
            &mut normalized_keys,
            "path",
            &["file_path", "filepath", "file"],
        );
    }
    let mut out = BTreeMap::new();

    for (k, v) in &normalized_keys {
        let expected_type = props
            .and_then(|p| p.get(k))
            .and_then(|s| s.get("type"))
            .and_then(|t| t.as_str());

        let repaired = match (expected_type, v) {
            (Some("object" | "array"), serde_json::Value::String(s)) => {
                serde_json::from_str(s).unwrap_or_else(|_| v.clone())
            }
            (Some("number"), serde_json::Value::String(s)) => s
                .trim()
                .parse::<f64>()
                .ok()
                .and_then(serde_json::Number::from_f64)
                .map_or_else(|| v.clone(), serde_json::Value::Number),
            (Some("integer"), serde_json::Value::String(s)) => s
                .trim()
                .parse::<i64>()
                .map_or_else(|_| v.clone(), |n| serde_json::Value::Number(n.into())),
            (Some("boolean"), serde_json::Value::String(s)) => match s.trim() {
                "true" => serde_json::Value::Bool(true),
                "false" => serde_json::Value::Bool(false),
                _ => v.clone(),
            },
            _ => v.clone(),
        };
        out.insert(k.clone(), repaired);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repairs_dot_and_typo_tool_names() {
        let avail = vec!["fs_read_file".to_owned(), "git_status".to_owned()];
        assert_eq!(
            repair_tool_name("fs.read_file", &avail),
            Some("fs_read_file".to_owned())
        );
        assert_eq!(
            repair_tool_name("fs_read_fil", &avail),
            Some("fs_read_file".to_owned())
        );
        assert_eq!(repair_tool_name("unknown_xyz", &avail), None);
    }

    #[test]
    fn extracts_json_with_trailing_text() {
        let val = extract_json_object("```json\n{\"a\":1,\"b\":\"{ok}\"}\n``` trailing");
        assert_eq!(val, Some(serde_json::json!({"a": 1, "b": "{ok}"})));
    }

    #[test]
    fn repairs_double_encoded_and_stringified_args() {
        let schema = serde_json::json!({
            "type": "object",
            "properties": {
                "start": { "type": "integer" },
                "opts": { "type": "object" },
                "dryRun": { "type": "boolean" }
            }
        });
        let mut raw = BTreeMap::new();
        raw.insert("start".to_owned(), serde_json::json!("10"));
        raw.insert("opts".to_owned(), serde_json::json!("{\"raw\":true}"));
        raw.insert("dryRun".to_owned(), serde_json::json!("true"));
        let repaired = repair_arguments(&raw, &schema);
        assert_eq!(repaired.get("start"), Some(&serde_json::json!(10)));
        assert_eq!(
            repaired.get("opts"),
            Some(&serde_json::json!({"raw": true}))
        );
        assert_eq!(repaired.get("dryRun"), Some(&serde_json::json!(true)));
    }

    #[test]
    fn repairs_common_path_key_aliases() {
        let schema = serde_json::json!({
            "type": "object",
            "properties": {
                "from": { "type": "string" },
                "to": { "type": "string" }
            }
        });
        let mut raw = BTreeMap::new();
        raw.insert("path".to_owned(), serde_json::json!("a.md"));
        raw.insert("destination".to_owned(), serde_json::json!("b.md"));
        let repaired = repair_arguments(&raw, &schema);
        assert_eq!(repaired.get("from"), Some(&serde_json::json!("a.md")));
        assert_eq!(repaired.get("to"), Some(&serde_json::json!("b.md")));
    }
}
