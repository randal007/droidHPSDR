//! Configuration keys from environment variables. Every key of [`Config`] is read from
//! `VERITYRF_<SECTION>_<KEY>` (the section and key upper-cased; `[host] kiss_port` is
//! `VERITYRF_HOST_KISS_PORT`). A key in a table nested below a section joins its further levels
//! with a double underscore (`[a.b] c` is `VERITYRF_A_B__C`); section names hold no underscore.
//!
//! The key list is taken from [`Config::default`] serialised to a TOML tree, so every field of
//! the configuration has a variable. A value is parsed as its key's type, set into the tree of
//! the configuration it overrides, and the tree is deserialised back into a [`Config`].
//! An empty variable is ignored.

use std::collections::BTreeMap;

use serde::Deserialize;
use toml::Value;

use crate::config::Config;

pub const PREFIX: &str = "VERITYRF_";

/// `VERITYRF_` variables that begin with a section name and are not configuration keys.
pub const NOT_CONFIG: &[&str] = &["VERITYRF_HOST_ARGS"];

/// A key's value type.
#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    Bool,
    Int,
    Float,
    Str,
    List(Box<Kind>),
    /// A type environment values are not parsed into (the TOML type is named).
    Unsupported(String),
}

impl Kind {
    pub fn name(&self) -> String {
        match self {
            Kind::Bool => "boolean (true/false, 1/0, yes/no, on/off)".into(),
            Kind::Int => "integer".into(),
            Kind::Float => "number".into(),
            Kind::Str => "string".into(),
            Kind::List(e) => format!("list of {} (comma- or space-separated, or a TOML array)", e.short()),
            Kind::Unsupported(t) => format!("{t} (not settable from the environment)"),
        }
    }

    fn short(&self) -> String {
        match self {
            Kind::Bool => "booleans".into(),
            Kind::Int => "integers".into(),
            Kind::Float => "numbers".into(),
            Kind::Str => "strings".into(),
            Kind::List(_) => "lists".into(),
            Kind::Unsupported(t) => t.clone(),
        }
    }

    fn short_name(&self) -> String {
        match self {
            Kind::Bool => "boolean".into(),
            Kind::Int => "integer".into(),
            Kind::Float => "number".into(),
            Kind::Str => "string".into(),
            Kind::List(e) => format!("list of {}", e.short()),
            Kind::Unsupported(t) => t.clone(),
        }
    }
}

/// One configuration key.
#[derive(Debug, Clone)]
pub struct Key {
    /// Section, (nested tables,) key.
    pub path: Vec<String>,
    pub var: String,
    pub kind: Kind,
    pub default: Value,
}

impl Key {
    /// `section.key`.
    pub fn dotted(&self) -> String {
        self.path.join(".")
    }
}

/// The variable of the key at `path`.
pub fn var_name(path: &[String]) -> String {
    let mut s = format!("{PREFIX}{}", path[0].to_uppercase());
    if path.len() > 1 {
        s.push('_');
        s.push_str(&path[1..].iter().map(|p| p.to_uppercase()).collect::<Vec<_>>().join("__"));
    }
    s
}

fn tree(c: &Config) -> Value {
    Value::try_from(c).expect("the configuration serialises to TOML")
}

/// Every key of the configuration, in file order of sections and keys.
pub fn keys() -> Vec<Key> {
    let t = tree(&Config::default());
    let mut out = Vec::new();
    walk(&t, &mut Vec::new(), &mut out);
    out
}

fn walk(v: &Value, path: &mut Vec<String>, out: &mut Vec<Key>) {
    match v {
        Value::Table(t) => {
            for (k, x) in t {
                path.push(k.clone());
                walk(x, path, out);
                path.pop();
            }
        }
        leaf => out.push(Key { var: var_name(path), kind: kind_of(path, leaf), default: leaf.clone(),
                               path: path.clone() }),
    }
}

fn scalar_kind(v: &Value) -> Kind {
    match v {
        Value::Boolean(_) => Kind::Bool,
        Value::Integer(_) => Kind::Int,
        Value::Float(_) => Kind::Float,
        Value::String(_) => Kind::Str,
        other => Kind::Unsupported(other.type_str().into()),
    }
}

fn kind_of(path: &[String], v: &Value) -> Kind {
    match v {
        Value::Array(a) => match a.first() {
            Some(x) => match scalar_kind(x) {
                Kind::Unsupported(t) => Kind::Unsupported(format!("array of {t}")),
                k => Kind::List(Box::new(k)),
            },
            None => Kind::List(Box::new(probe_elem(path))),
        },
        x => scalar_kind(x),
    }
}

/// The element type of a list whose default is empty: the first of string, boolean, number,
/// integer whose one-element list the configuration accepts.
fn probe_elem(path: &[String]) -> Kind {
    let cands = [(Value::String("N0CALL".into()), Kind::Str), (Value::Boolean(true), Kind::Bool),
                 (Value::Float(1.5), Kind::Float), (Value::Integer(1), Kind::Int)];
    for (v, k) in cands {
        let mut t = tree(&Config::default());
        set_path(&mut t, path, Value::Array(vec![v]));
        if Config::deserialize(t).is_ok() {
            return k;
        }
    }
    Kind::Unsupported("array".into())
}

fn set_path(t: &mut Value, path: &[String], v: Value) {
    let mut cur = t;
    for p in &path[..path.len() - 1] {
        cur = cur.as_table_mut().expect("a table").entry(p.clone())
            .or_insert_with(|| Value::Table(Default::default()));
    }
    cur.as_table_mut().expect("a table").insert(path[path.len() - 1].clone(), v);
}

/// The value at `path` of the configuration `c`.
pub fn get(c: &Config, path: &[String]) -> Option<Value> {
    let mut cur = tree(c);
    for p in path {
        cur = cur.as_table()?.get(p)?.clone();
    }
    Some(cur)
}

fn parse_bool(s: &str) -> Result<bool, String> {
    match s.trim().to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" | "on" => Ok(true),
        "false" | "0" | "no" | "off" => Ok(false),
        _ => Err("not a boolean".into()),
    }
}

fn parse_scalar(kind: &Kind, s: &str) -> Result<Value, String> {
    match kind {
        Kind::Bool => parse_bool(s).map(Value::Boolean),
        Kind::Int => s.trim().parse::<i64>().map(Value::Integer).map_err(|_| "not an integer".into()),
        Kind::Float => match s.trim().parse::<f64>() {
            Ok(f) if f.is_finite() => Ok(Value::Float(f)),
            _ => Err("not a number".into()),
        },
        Kind::Str => {
            let t = s.trim();
            let quoted = t.len() >= 2 && ((t.starts_with('"') && t.ends_with('"'))
                                          || (t.starts_with('\'') && t.ends_with('\'')));
            if quoted {
                literal(t).and_then(|v| v.as_str().map(|x| Value::String(x.into()))
                    .ok_or_else(|| "not a TOML string".into()))
            } else {
                Ok(Value::String(s.to_string()))
            }
        }
        Kind::List(_) | Kind::Unsupported(_) => Err("not a scalar".into()),
    }
}

fn literal(t: &str) -> Result<Value, String> {
    let tab: toml::Table = toml::from_str(&format!("v = {t}")).map_err(|e| e.message().to_string())?;
    Ok(tab["v"].clone())
}

/// `s` as a value of `kind`. Strings are taken as given, except one in TOML quotes (`"..."`,
/// `'...'`), which is unquoted (`""` is the empty string). A list is a TOML or JSON array
/// literal (`["A", "B"]`) or its items separated by commas and/or white space.
pub fn parse(kind: &Kind, s: &str) -> Result<Value, String> {
    match kind {
        Kind::List(e) => {
            let t = s.trim();
            if t.starts_with('[') {
                let v = literal(t)?;
                let items = v.as_array().ok_or("not an array")?;
                let mut out = Vec::new();
                for x in items {
                    out.push(match (e.as_ref(), x) {
                        (Kind::Float, Value::Integer(i)) => Value::Float(*i as f64),
                        (k, x) if scalar_kind(x) == *k => x.clone(),
                        (k, x) => return Err(format!("item {x} is not a {}", k.short_name())),
                    });
                }
                Ok(Value::Array(out))
            } else {
                t.split(|c: char| c == ',' || c.is_whitespace()).filter(|p| !p.is_empty())
                    .map(|p| parse_scalar(e, p).map_err(|m| format!("item {p:?}: {m}")))
                    .collect::<Result<Vec<_>, _>>().map(Value::Array)
            }
        }
        Kind::Unsupported(t) => Err(format!("{t} keys are not settable from the environment")),
        k => parse_scalar(k, s),
    }
}

fn article(s: &str) -> String {
    let an = s.starts_with(|c: char| "aeiou".contains(c));
    format!("{} {s}", if an { "an" } else { "a" })
}

/// A configuration with the environment's values set.
#[derive(Debug, Clone)]
pub struct FromEnv {
    pub config: Config,
    /// (variable, `section.key`) of every value taken.
    pub set: Vec<(String, String)>,
    /// Variables that name no key, and the like.
    pub warnings: Vec<String>,
}

impl FromEnv {
    /// `err` (an error of [`Config::check`]) with the variable that set the key it names.
    pub fn annotate(&self, err: &str) -> String {
        let mut hits: Vec<&(String, String)> = self.set.iter().filter(|(_, k)| err.contains(k.as_str())).collect();
        hits.sort_by_key(|(_, k)| std::cmp::Reverse(k.len()));
        match hits.first() {
            Some((v, _)) => format!("{err} (set by {v})"),
            None => err.to_string(),
        }
    }
}

/// The variables of the process environment that begin with [`PREFIX`].
pub fn process_vars() -> Vec<(String, String)> {
    std::env::vars_os()
        .filter_map(|(k, v)| Some((k.into_string().ok()?, v.into_string().ok()?)))
        .filter(|(k, _)| k.starts_with(PREFIX))
        .collect()
}

/// `base` with the values of `vars` set. A variable of the wrong type is an error naming it
/// and the type; a `VERITYRF_<SECTION>_...` variable that names no key is a warning. The
/// result is not checked ([`Config::check`]): options applied after it may still change it.
pub fn apply(base: &Config, vars: impl IntoIterator<Item = (String, String)>) -> Result<FromEnv, String> {
    let keys = keys();
    let vars: BTreeMap<String, String> = vars.into_iter().filter(|(k, _)| k.starts_with(PREFIX)).collect();
    let given = |n: &str| vars.get(n).filter(|v| !v.is_empty());
    let mut take: BTreeMap<&str, (&str, &str)> = BTreeMap::new();
    for k in &keys {
        if let Some(v) = given(&k.var) {
            take.insert(&k.var, (&k.var, v));
        }
    }
    let mut t = tree(base);
    let mut set = Vec::new();
    for k in &keys {
        let Some((src, raw)) = take.get(k.var.as_str()) else { continue };
        let v = parse(&k.kind, raw).map_err(|e| {
            format!("{src}={raw:?}: {e}: {} takes {}", k.dotted(), article(&k.kind.name()))
        })?;
        let mut trial = t.clone();
        set_path(&mut trial, &k.path, v.clone());
        if let Err(e) = Config::deserialize(trial) {
            return Err(format!("{src}={raw:?}: {} ({}): {}", k.dotted(), k.kind.short_name(), e.message().trim()));
        }
        set_path(&mut t, &k.path, v);
        set.push((src.to_string(), k.dotted()));
    }
    let config = Config::deserialize(t).map_err(|e| format!("environment: {}", e.message().trim()))?;
    let mut sections: Vec<String> = keys.iter().map(|k| k.path[0].to_uppercase()).collect();
    sections.dedup();
    let mut warnings = Vec::new();
    for name in vars.keys() {
        let rest = &name[PREFIX.len()..];
        let known = keys.iter().any(|k| &k.var == name) || NOT_CONFIG.contains(&name.as_str());
        if known {
            continue;
        }
        if let Some(sec) = sections.iter().find(|s| rest.starts_with(&format!("{s}_"))) {
            let names: Vec<&str> = keys.iter().filter(|k| k.path[0].to_uppercase() == *sec)
                .map(|k| k.var.as_str()).collect();
            warnings.push(format!("{name} is not a configuration variable and is ignored; the [{}] ones are {}",
                                  sec.to_lowercase(), names.join(", ")));
        }
    }
    Ok(FromEnv { config, set, warnings })
}

/// The comment lines above each key in the example file, joined: `section.key` → text.
fn example_notes() -> BTreeMap<String, String> {
    let text = include_str!("../../../verityrf.example.toml");
    let mut out = BTreeMap::new();
    let (mut sec, mut notes) = (String::new(), Vec::<String>::new());
    for line in text.lines() {
        let l = line.trim();
        if l.is_empty() {
            notes.clear();
        } else if l.starts_with('[') {
            sec = l.trim_matches(|c| c == '[' || c == ']').to_string();
            notes.clear();
        } else {
            let body = l.trim_start_matches('#').trim();
            let key = body.split_once('=').map(|(k, _)| k.trim()).filter(|k| {
                !k.is_empty() && k.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
            });
            match key {
                Some(k) if !sec.is_empty() => {
                    out.insert(format!("{sec}.{k}"), notes.join(" ").split_whitespace().collect::<Vec<_>>().join(" "));
                    notes.clear();
                }
                _ if l.starts_with('#') => notes.push(body.to_string()),
                _ => notes.clear(),
            }
        }
    }
    out
}

fn show(v: &Value) -> String {
    match v {
        Value::String(s) if s.is_empty() => "(empty)".into(),
        Value::String(s) => s.clone(),
        Value::Array(a) if a.is_empty() => "(empty)".into(),
        Value::Array(a) => a.iter().map(show).collect::<Vec<_>>().join(","),
        other => other.to_string(),
    }
}

/// The list of configuration variables as Markdown (docs/env-vars.md is this text).
pub fn render_docs() -> String {
    let notes = example_notes();
    let mut s = String::from(
"# VerityRF modem: configuration from environment variables

This file is generated by `verityrf --print-env-vars`; a test fails when it is out of date.

Every key of the configuration file (`verityrf.example.toml`) is also read from an environment
variable `VERITYRF_<SECTION>_<KEY>`: the section and key upper-cased, joined by `_` (`[host]
kiss_port` is `VERITYRF_HOST_KISS_PORT`). A key in a table nested below a section would join the
further levels with `__` (`[a.b] c`: `VERITYRF_A_B__C`).

- Precedence: defaults < config file < environment < command-line options.
- An empty variable is ignored (as if unset).
- Booleans: `true`/`false`, `1`/`0`, `yes`/`no`, `on`/`off` (any case).
- Strings are taken as given; a value in TOML quotes is unquoted, so `\"\"` sets the empty string.
- Lists: items separated by commas and/or spaces (`N0CALL,N0CALL-1`), or a TOML/JSON array
  (`[\"N0CALL\", \"N0CALL-1\"]`; `[]` is the empty list).
- A value of the wrong type stops `verityrf` with an error naming the variable and the type;
  a `VERITYRF_<SECTION>_...` variable that names no key is reported as a warning.
- `verityrf --no-env` ignores these variables; `verityrf --print-config` shows the
  configuration in effect and the keys taken from the environment.

| Variable | Key | Type | Default | Meaning |
|---|---|---|---|---|
");
    for k in keys() {
        let note = notes.get(&k.dotted()).cloned().unwrap_or_default().replace('|', "\\|");
        let def = if k.dotted() == "audio.backend" { "pulse (Linux), cpal (elsewhere)".to_string() } else { show(&k.default) };
        s.push_str(&format!("| `{}` | `{}` | {} | {} | {} |\n", k.var, k.dotted(), k.kind.short_name(),
                            def.replace('|', "\\|"), note));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    /// A value of `k` other than its default, and the variable text that gives it.
    fn other_value(k: &Key) -> Vec<(String, Value)> {
        match (&k.kind, &k.default) {
            (Kind::Bool, Value::Boolean(b)) => vec![(if *b { "off" } else { "yes" }.into(), Value::Boolean(!b))],
            (Kind::Int, Value::Integer(i)) => [i + 1, i - 1, 1, 0].iter().filter(|x| *x != i)
                .map(|x| (x.to_string(), Value::Integer(*x))).collect(),
            (Kind::Float, Value::Float(f)) => [f + 0.25, f - 0.25].iter()
                .map(|x| (x.to_string(), Value::Float(*x))).collect(),
            (Kind::Str, Value::String(s)) => {
                let n = if s.is_empty() { "N0CALL".to_string() } else { format!("{s}x") };
                vec![(n.clone(), Value::String(n))]
            }
            (Kind::List(e), _) => {
                let (txt, items) = match e.as_ref() {
                    Kind::Str => ("N0CALL, N0CALL-1", vec![Value::String("N0CALL".into()), Value::String("N0CALL-1".into())]),
                    Kind::Int => ("1 2", vec![Value::Integer(1), Value::Integer(2)]),
                    Kind::Float => ("0.5,1.5", vec![Value::Float(0.5), Value::Float(1.5)]),
                    Kind::Bool => ("true,false", vec![Value::Boolean(true), Value::Boolean(false)]),
                    other => panic!("{} ({}): no environment parsing for a list of {other:?}", k.var, k.dotted()),
                };
                vec![(txt.into(), Value::Array(items))]
            }
            (kind, d) => panic!("{} ({}): no environment parsing for {kind:?} (default {d})", k.var, k.dotted()),
        }
    }

    #[test]
    fn every_key_is_set_by_its_variable() {
        let all = keys();
        assert!(all.len() >= 40, "{} keys", all.len());
        for k in &all {
            let cands = other_value(k);
            let mut done = false;
            for (txt, want) in &cands {
                assert_ne!(*want, k.default, "{}: the test value is the default", k.var);
                let Ok(r) = apply(&Config::default(), env(&[(&k.var, txt)])) else { continue };
                assert_eq!(get(&r.config, &k.path).as_ref(), Some(want), "{}={txt:?} did not set {}", k.var, k.dotted());
                assert_eq!(r.set, vec![(k.var.clone(), k.dotted())]);
                assert!(r.warnings.is_empty(), "{:?}", r.warnings);
                let mut rest = r.config.clone();
                let back = apply(&rest, env(&[])).unwrap().config;
                assert_eq!(back, rest);
                set_rest_default(&mut rest, k);
                assert_eq!(rest, Config::default(), "{} changed more than {}", k.var, k.dotted());
                done = true;
                break;
            }
            assert!(done, "{} ({}): none of {cands:?} was accepted", k.var, k.dotted());
        }
    }

    fn set_rest_default(c: &mut Config, k: &Key) {
        let mut t = tree(c);
        set_path(&mut t, &k.path, k.default.clone());
        *c = Config::deserialize(t).unwrap();
    }

    /// The field names serde knows for the table at `path` (from its unknown-field error).
    fn serde_fields(path: &[&str]) -> Vec<String> {
        let mut doc = String::new();
        if path.is_empty() {
            doc.push_str("zz_unknown_section = 1\n");
        } else {
            doc.push_str(&format!("[{}]\nzz_unknown_key = 1\n", path.join(".")));
        }
        let e = toml::from_str::<Config>(&doc).unwrap_err().message().to_string();
        let list = e.split_once("expected").map(|(_, l)| l).unwrap_or_else(|| panic!("{e}"));
        list.split('`').skip(1).step_by(2).map(String::from).collect()
    }

    #[test]
    fn every_serde_field_has_a_variable() {
        let all = keys();
        let sections = serde_fields(&[]);
        assert!(sections.len() >= 6, "{sections:?}");
        for s in &sections {
            let fields = serde_fields(&[s]);
            assert!(!fields.is_empty(), "{s}");
            for f in fields {
                assert!(all.iter().any(|k| k.path.len() >= 2 && k.path[0] == *s && k.path[1] == f),
                        "{s}.{f} has no environment variable: its default is not written by the \
                         serialiser (an Option that is None?); give it a value by default");
            }
        }
    }

    #[test]
    fn names_are_distinct_and_unambiguous() {
        let all = keys();
        let mut names: Vec<&str> = all.iter().map(|k| k.var.as_str()).collect();
        names.sort();
        let n = names.len();
        names.dedup();
        assert_eq!(names.len(), n, "two keys share a variable");
        for k in &all {
            assert!(!k.path[0].contains('_'), "section [{}] has an underscore", k.path[0]);
            assert!(!NOT_CONFIG.contains(&k.var.as_str()), "{}", k.var);
        }
        assert!(all.iter().any(|k| k.var == "VERITYRF_HOST_KISS_PORT"));
        assert!(all.iter().any(|k| k.var == "VERITYRF_STATION_MYCALLS" && k.kind == Kind::List(Box::new(Kind::Str))));
        assert_eq!(var_name(&["a".into(), "b".into(), "c_d".into()]), "VERITYRF_A_B__C_D");
    }

    #[test]
    fn docs_are_current() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/env-vars.md");
        let have = std::fs::read_to_string(&path).unwrap_or_default();
        assert!(have == render_docs(),
                "docs/env-vars.md is out of date: cargo run -p verityrf -- --print-env-vars > docs/env-vars.md");
        for k in keys() {
            assert!(have.contains(&format!("`{}`", k.var)), "{}", k.var);
            assert!(!example_notes().get(&k.dotted()).map(|s| s.is_empty()).unwrap_or(true),
                    "{} has no comment in verityrf.example.toml", k.dotted());
        }
        let docker = include_str!("../../../docker/README.md");
        assert!(docker.contains("docs/env-vars.md"), "docker/README.md does not point to the list");
    }

    #[test]
    fn booleans() {
        for (t, b) in [("true", true), ("1", true), ("YES", true), ("On", true), ("false", false), ("0", false),
                       ("no", false), ("OFF", false), (" on ", true)] {
            let r = apply(&Config::default(), env(&[("VERITYRF_STATION_CW_ID", t)])).unwrap();
            assert_eq!(r.config.station.cw_id, b, "{t}");
        }
        let e = apply(&Config::default(), env(&[("VERITYRF_STATION_CW_ID", "maybe")])).unwrap_err();
        assert!(e.contains("VERITYRF_STATION_CW_ID") && e.contains("boolean"), "{e}");
    }

    #[test]
    fn lists() {
        let calls = |t: &str| apply(&Config::default(), env(&[("VERITYRF_STATION_MYCALLS", t)])).unwrap().config.station.mycalls;
        let two = vec!["N0CALL".to_string(), "N0CALL-1".to_string()];
        assert_eq!(calls("N0CALL N0CALL-1"), two);
        assert_eq!(calls("N0CALL,N0CALL-1"), two);
        assert_eq!(calls(" N0CALL ,  N0CALL-1 "), two);
        assert_eq!(calls("[\"N0CALL\", \"N0CALL-1\"]"), two);
        assert_eq!(calls("['N0CALL','N0CALL-1']"), two);
        assert_eq!(calls("[]"), Vec::<String>::new());
        assert_eq!(calls("N0CALL"), vec!["N0CALL".to_string()]);
        let e = apply(&Config::default(), env(&[("VERITYRF_STATION_MYCALLS", "[1, 2]")])).unwrap_err();
        assert!(e.contains("VERITYRF_STATION_MYCALLS") && e.contains("list of strings"), "{e}");
    }

    #[test]
    fn numbers_strings_and_errors() {
        let r = apply(&Config::default(), env(&[("VERITYRF_HOST_KISS_PORT", "0"), ("VERITYRF_MODEM_AMP", "0.42"),
                                                ("VERITYRF_PTT_MAX", "60"), ("VERITYRF_PTT_RIGCTLD", "192.0.2.1:4532"),
                                                ("VERITYRF_STATION_CW_ID", "true")])).unwrap();
        assert_eq!((r.config.host.kiss_port, r.config.modem.amp, r.config.ptt.max), (0, 0.42, 60.0));
        assert_eq!((r.config.ptt.rigctld.as_str(), r.config.station.cw_id), ("192.0.2.1:4532", true));
        let e = apply(&Config::default(), env(&[("VERITYRF_HOST_KISS_PORT", "eighty")])).unwrap_err();
        assert!(e.contains("VERITYRF_HOST_KISS_PORT") && e.contains("integer"), "{e}");
        let e = apply(&Config::default(), env(&[("VERITYRF_HOST_KISS_PORT", "70000")])).unwrap_err();
        assert!(e.contains("VERITYRF_HOST_KISS_PORT") && e.contains("host.kiss_port"), "{e}");
        let e = apply(&Config::default(), env(&[("VERITYRF_MODEM_AMP", "loud")])).unwrap_err();
        assert!(e.contains("VERITYRF_MODEM_AMP") && e.contains("number"), "{e}");
        // empty: ignored; quoted empty: the empty string
        let base = Config::parse("[log]\ndir = \"/x\"\n").unwrap();
        assert_eq!(apply(&base, env(&[("VERITYRF_LOG_DIR", "")])).unwrap().config.log.dir, "/x");
        assert_eq!(apply(&base, env(&[("VERITYRF_LOG_DIR", "\"\"")])).unwrap().config.log.dir, "");
        assert_eq!(apply(&base, env(&[("VERITYRF_LOG_DIR", "' a b '")])).unwrap().config.log.dir, " a b ");
    }

    #[test]
    fn unknown_variables_warn() {
        let r = apply(&Config::default(), env(&[("VERITYRF_MODEM_MODEE", "fm"), ("VERITYRF_HOST_ARGS", "--kiss,0"),
                                                ("VERITYRF_TESTDATA", "/x"), ("VERITYRF_PAT_A", "N0CALL"),
                                                ("VERITYRF_LOGDIR", "/x"), ("VERITYRF_GUI_VIEW", "x"),
                                                ("OTHER_MODEM_MODE", "fm")])).unwrap();
        assert_eq!(r.warnings.len(), 1, "{:?}", r.warnings);
        assert!(r.warnings[0].contains("VERITYRF_MODEM_MODEE") && r.warnings[0].contains("VERITYRF_MODEM_MODE"));
        assert_eq!(r.config, Config::default());
    }

    #[test]
    fn variable_and_annotation() {
        let on = |v: &[(&str, &str)]| apply(&Config::default(), env(v)).unwrap().config.modem.weak_links;
        assert!(on(&[("VERITYRF_MODEM_WEAK_LINKS", "1")]));
        assert!(!on(&[("VERITYRF_MODEM_WEAK_LINKS", "0")]));
        let r = apply(&Config::default(), env(&[("VERITYRF_MODEM_BANDWIDTH", "1000")])).unwrap();
        let e = r.annotate(&r.config.check().unwrap_err());
        assert!(e.contains("modem.bandwidth") && e.ends_with("(set by VERITYRF_MODEM_BANDWIDTH)"), "{e}");
    }
}
