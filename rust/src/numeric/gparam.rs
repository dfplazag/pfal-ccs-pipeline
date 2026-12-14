//! Helpers for reading Galaxy tool_state parameter values (as stored in dag.json `params`) the way
//! Galaxy renders them into command lines / config files.
use crate::io::Job;
use serde_json::Value;

/// A parameter value if present and not null.
pub fn opt<'a>(job: &'a Job, path: &str) -> Option<&'a Value> {
    match job.param(path) {
        Ok(Value::Null) | Err(_) => None,
        Ok(v) => Some(v),
    }
}

/// Scalar parameter rendered as Galaxy would (`str(value)`); None if absent/null.
pub fn opt_str(job: &Job, path: &str) -> Option<String> {
    opt(job, path).map(scalar_str)
}

pub fn scalar_str(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Bool(b) => {
            if *b {
                "true".into()
            } else {
                "false".into()
            }
        }
        Value::Null => String::new(),
        Value::Array(a) => a.iter().map(scalar_str).collect::<Vec<_>>().join(","),
        other => other.to_string(),
    }
}

/// Boolean parameter (JSON bool, or "true"/"false"-like strings).
pub fn boolean(job: &Job, path: &str) -> bool {
    match opt(job, path) {
        Some(Value::Bool(b)) => *b,
        Some(Value::String(s)) => {
            matches!(s.to_ascii_lowercase().as_str(), "true" | "yes" | "1" | "on")
        }
        Some(Value::Number(n)) => n.as_f64().map_or(false, |x| x != 0.0),
        _ => false,
    }
}

/// `str($multi_select)`: comma-joined selected values, or "None" when nothing is selected.
pub fn multi_str(job: &Job, path: &str) -> String {
    match opt(job, path) {
        None => "None".into(),
        Some(v) => scalar_str(v),
    }
}
