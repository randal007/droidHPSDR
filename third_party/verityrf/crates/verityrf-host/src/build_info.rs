//! The engine's build: its version, the source's git commit and the target it was built for.

use serde_json::{json, Value};

/// The engine's version (the crate version, e.g. `1.2.3`).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// The source's short git commit (empty: not known at build time).
pub const COMMIT: &str = env!("VERITYRF_COMMIT");
/// The target triple (e.g. `x86_64-unknown-linux-gnu`).
pub const TARGET: &str = env!("VERITYRF_TARGET");

/// `VerityRF 1.2.3 (abc1234) x86_64-unknown-linux-gnu`; no commit: no parentheses.
pub fn describe() -> String {
    let c = if COMMIT.is_empty() { String::new() } else { format!(" ({COMMIT})") };
    format!("VerityRF {VERSION}{c} {TARGET}")
}

/// `{"app_version":..,"app_commit":..,"app_target":..}`.
pub fn fields() -> Value {
    json!({"app_version": VERSION, "app_commit": COMMIT, "app_target": TARGET})
}

/// Adds `fields()` to the object `v`.
pub fn add_to(v: &mut Value) {
    if let (Some(o), Value::Object(f)) = (v.as_object_mut(), fields()) {
        o.extend(f);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn fields_and_describe() {
        let f = super::fields();
        assert_eq!(f["app_version"], env!("CARGO_PKG_VERSION"));
        assert!(!super::TARGET.is_empty());
        assert!(super::COMMIT.chars().all(|c| c.is_ascii_alphanumeric()));
        assert!(super::describe().starts_with(&format!("VerityRF {}", super::VERSION)));
        let mut v = serde_json::json!({"a": 1});
        super::add_to(&mut v);
        assert_eq!(v["a"], 1);
        assert_eq!(v["app_target"], super::TARGET);
    }
}
