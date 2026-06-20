use crate::db::{Condition, Filter, MatchValue};
use anyhow::{bail, Context, Result};
use regex::Regex;
use std::collections::HashMap;

lazy_static::lazy_static! {
    static ref CONDITION_RE: Regex = Regex::new(
        r"^\s*([A-Za-z0-9_\-]+)\s*(==|=|!=|>=|<=|>|<|~=)\s*(.+?)\s*$"
    ).expect("invalid filter regex");
}

pub fn parse(filter_strings: &[String]) -> Result<Filter> {
    let mut must = Vec::new();
    for f in filter_strings {
        for part in f.split("&&") {
            let cond = parse_condition(part)?;
            must.push(cond);
        }
    }
    Ok(Filter { must })
}

fn parse_condition(s: &str) -> Result<Condition> {
    let captures = CONDITION_RE
        .captures(s)
        .with_context(|| format!("Invalid filter condition: '{}'", s))?;
    let key = captures[1].to_string();
    let op = &captures[2];
    let raw_value = captures[3].trim();
    let value = parse_value(raw_value)?;

    match op {
        "==" | "=" => Ok(Condition::Eq { key, value }),
        "!=" => Ok(Condition::Ne { key, value }),
        ">" => ensure_numeric_op(key, value, |k, v| Condition::Gt { key: k, value: v }),
        ">=" => ensure_numeric_op(key, value, |k, v| Condition::Gte { key: k, value: v }),
        "<" => ensure_numeric_op(key, value, |k, v| Condition::Lt { key: k, value: v }),
        "<=" => ensure_numeric_op(key, value, |k, v| Condition::Lte { key: k, value: v }),
        "~=" => {
            let pattern = match value {
                MatchValue::String(p) => p,
                _ => bail!("Operator ~= only applies to strings"),
            };
            // Validate the regex
            Regex::new(&pattern).with_context(|| format!("Invalid regex: '{}'", pattern))?;
            Ok(Condition::Regex { key, pattern })
        }
        _ => bail!("Unsupported filter operator: {}", op),
    }
}

fn parse_value(raw: &str) -> Result<MatchValue> {
    let trimmed = raw.trim();
    if (trimmed.starts_with('"') && trimmed.ends_with('"'))
        || (trimmed.starts_with('\'') && trimmed.ends_with('\''))
    {
        let inner = &trimmed[1..trimmed.len() - 1];
        return Ok(MatchValue::String(unescape(inner)));
    }

    if trimmed.eq_ignore_ascii_case("true") {
        return Ok(MatchValue::Bool(true));
    }
    if trimmed.eq_ignore_ascii_case("false") {
        return Ok(MatchValue::Bool(false));
    }

    if let Ok(i) = trimmed.parse::<i64>() {
        return Ok(MatchValue::Integer(i));
    }
    if let Ok(f) = trimmed.parse::<f64>() {
        return Ok(MatchValue::Float(f));
    }

    Ok(MatchValue::String(trimmed.to_string()))
}

fn ensure_numeric_op<F>(key: String, value: MatchValue, builder: F) -> Result<Condition>
where
    F: FnOnce(String, MatchValue) -> Condition,
{
    match value {
        MatchValue::Integer(_) | MatchValue::Float(_) => Ok(builder(key, value)),
        _ => bail!(
            "Numeric operator requires a numeric value for key '{}'",
            key
        ),
    }
}

fn unescape(s: &str) -> String {
    s.replace("\\\"", "\"").replace("\\'", "'")
}

/// Checks whether a chunk payload matches the filter on the client side.
/// Used for operators that Qdrant does not support directly (Ne, Regex),
/// and as an additional safeguard for the rest.
pub fn matches_payload(payload: &HashMap<String, serde_json::Value>, filter: &Filter) -> bool {
    for cond in &filter.must {
        if !matches_condition(payload, cond) {
            return false;
        }
    }
    true
}

fn matches_condition(payload: &HashMap<String, serde_json::Value>, cond: &Condition) -> bool {
    match cond {
        Condition::Eq { key, value } => payload
            .get(key)
            .map_or(false, |v| json_matches_value(v, value)),
        Condition::Ne { key, value } => payload
            .get(key)
            .map_or(true, |v| !json_matches_value(v, value)),
        Condition::Gt { key, value }
        | Condition::Gte { key, value }
        | Condition::Lt { key, value }
        | Condition::Lte { key, value } => compare(payload.get(key), value, cond),
        Condition::Regex { key, pattern } => match payload.get(key).and_then(|v| v.as_str()) {
            Some(text) => {
                let re = match Regex::new(pattern) {
                    Ok(re) => re,
                    Err(_) => return false,
                };
                re.is_match(text)
            }
            None => false,
        },
    }
}

fn json_matches_value(v: &serde_json::Value, mv: &MatchValue) -> bool {
    match mv {
        MatchValue::String(s) => v.as_str() == Some(s.as_str()),
        MatchValue::Integer(i) => {
            v.as_i64() == Some(*i) || v.as_f64().map(|f| f as i64 == *i) == Some(true)
        }
        MatchValue::Float(f) => v.as_f64().map(|vf| (vf - *f).abs() < f64::EPSILON) == Some(true),
        MatchValue::Bool(b) => v.as_bool() == Some(*b),
    }
}

fn compare(v: Option<&serde_json::Value>, mv: &MatchValue, cond: &Condition) -> bool {
    let Some(v) = v else { return false };
    let lhs = match v {
        serde_json::Value::Number(n) => n.as_f64(),
        _ => None,
    };
    let Some(lhs) = lhs else { return false };
    let rhs = match mv {
        MatchValue::Integer(i) => *i as f64,
        MatchValue::Float(f) => *f,
        _ => return false,
    };
    match cond {
        Condition::Gt { .. } => lhs > rhs,
        Condition::Gte { .. } => lhs >= rhs,
        Condition::Lt { .. } => lhs < rhs,
        Condition::Lte { .. } => lhs <= rhs,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_eq_string() {
        let f = parse(&["category == \"api\"".to_string()]).unwrap();
        assert_eq!(f.must.len(), 1);
    }
}
