//! Declarative `plugin.toml` mini-widgets: pure schema, template evaluation and card rendering,
//! completely free of OS or network code.
use crate::i18n::{plural, tr};
use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeMap;

/// Ready-to-use sample `plugin.toml` written when the user clicks "Create example".
pub const EXAMPLE_TOML: &str = r#"name = "Bitcoin"
description = "BTC spot price (USD)"
icon = "bolt"
interval = 300

[[request]]
name = "btc"
url = "https://api.coinbase.com/v2/prices/BTC-USD/spot"

[bar]
pieces = [
  { dim = "BTC" },
  { number = "{btc.data.amount|money:USD}" },
]

[[card]]
kind = "big_number"
value = "{btc.data.amount|money:USD}"
unit = "USD spot"

[[card]]
kind = "rows"
items = [
  { label = "Asset", value = "{btc.data.base}" },
  { label = "Currency", value = "{btc.data.currency}" },
]

[[card]]
kind = "buttons"
items = [
  { label = "Coinbase", url = "https://www.coinbase.com/price/bitcoin" },
]
"#;

/// Definition parsed from a `plugin.toml` file.
#[derive(Clone, Debug, PartialEq)]
pub struct PluginDef {
    pub id: String,
    pub name: String,
    pub description: String,
    pub icon: String,
    /// Minimum refresh interval in seconds (clamped to >= 15).
    pub interval: u64,
    pub enabled: bool,
    pub requests: Vec<RequestDef>,
    pub command: Vec<String>,
    pub bar: Vec<BarPiece>,
    pub cards: Vec<CardDef>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct RequestDef {
    #[serde(default = "default_req_name")]
    pub name: String,
    pub url: String,
    #[serde(default = "default_method")]
    pub method: String,
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    #[serde(default)]
    pub body: Option<String>,
}

fn default_req_name() -> String {
    "data".into()
}
fn default_method() -> String {
    "GET".into()
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(untagged)]
pub enum BarPiece {
    Number { number: String },
    Text { text: String },
    Dim { dim: String },
    Ring { ring: String },
    Dots { dots: String },
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
struct RawBar {
    pieces: Vec<BarPiece>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct RowItem {
    pub label: String,
    pub value: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ButtonItem {
    pub label: String,
    pub url: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CardDef {
    BigNumber {
        value: String,
        #[serde(default)]
        unit: String,
    },
    Rows {
        #[serde(default)]
        items: Vec<RowItem>,
    },
    Chart {
        points: String,
        #[serde(default)]
        label: String,
    },
    Note {
        text: String,
    },
    Buttons {
        #[serde(default)]
        items: Vec<ButtonItem>,
    },
}

#[derive(Deserialize)]
struct RawPlugin {
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    icon: String,
    #[serde(default = "default_interval")]
    interval: u64,
    #[serde(default = "default_true")]
    enabled: bool,
    #[serde(default, rename = "request")]
    requests: Vec<RequestDef>,
    #[serde(default)]
    command: Vec<String>,
    #[serde(default)]
    bar: RawBar,
    #[serde(default, rename = "card")]
    cards: Vec<CardDef>,
}

fn default_interval() -> u64 {
    300
}
fn default_true() -> bool {
    true
}

/// Rendered bar element ready for painting.
#[derive(Clone, Debug, PartialEq)]
pub enum RenderedPiece {
    Number(String),
    Text(String),
    Dim(String),
    /// Progress 0.0..=1.0.
    Ring(f32),
    /// 0..=4 intensity levels.
    Dots(Vec<u8>),
}

/// Rendered card block ready for painting in the popup panel.
#[derive(Clone, Debug, PartialEq)]
pub enum RenderedCard {
    BigNumber { value: String, unit: String },
    Rows(Vec<(String, String)>),
    Chart { label: String, points: Vec<f32>, peak: String },
    Note(String),
    Buttons(Vec<(String, String)>),
}

/// Snapshot of one plugin shown on the bar and in the Plugins panel.
#[derive(Clone, Debug, PartialEq)]
pub struct PluginState {
    pub id: String,
    pub name: String,
    pub description: String,
    pub icon: String,
    pub interval: u64,
    pub enabled: bool,
    pub bar: Vec<RenderedPiece>,
    pub cards: Vec<RenderedCard>,
    pub updated_at: i64,
    pub error: Option<String>,
}

impl PluginState {
    pub fn failed(id: String, name: String, description: String, icon: String, interval: u64, error: String, now: i64) -> Self {
        Self { id, name, description, icon, interval, enabled: true, bar: vec![], cards: vec![], updated_at: now, error: Some(error) }
    }
    /// Plain summary for tooltips and screen readers.
    pub fn summary(&self) -> String {
        let parts: Vec<&str> = self
            .bar
            .iter()
            .filter_map(|p| match p {
                RenderedPiece::Number(s) | RenderedPiece::Text(s) | RenderedPiece::Dim(s) if !s.is_empty() => Some(s.as_str()),
                _ => None,
            })
            .collect();
        if parts.is_empty() {
            self.name.clone()
        } else {
            format!("{}: {}", self.name, parts.join(" "))
        }
    }
}

/// Parse a `plugin.toml` document.
pub fn parse(id: &str, toml_text: &str) -> Result<PluginDef, String> {
    let raw: RawPlugin = toml::from_str(toml_text).map_err(|e| e.message().to_string())?;
    let name = raw.name.trim().to_string();
    if name.is_empty() {
        return Err("name is empty".into());
    }
    if raw.requests.is_empty() && raw.command.is_empty() {
        return Err("needs [[request]] or command".into());
    }
    for req in &raw.requests {
        if !allowed_request_url(&req.url) {
            return Err(format!("URL not allowed: {}", req.url));
        }
        let m = req.method.to_ascii_uppercase();
        if !matches!(m.as_str(), "GET" | "POST") {
            return Err(format!("method not allowed: {}", req.method));
        }
    }
    Ok(PluginDef {
        id: id.to_string(),
        name,
        description: raw.description.trim().to_string(),
        icon: raw.icon.trim().to_ascii_lowercase(),
        interval: raw.interval.max(15),
        enabled: raw.enabled,
        requests: raw.requests,
        command: raw.command,
        bar: raw.bar.pieces,
        cards: raw.cards,
    })
}

/// Only HTTPS or loopback HTTP (`localhost` / `127.0.0.1`) is allowed for plugin requests.
/// Template placeholders like `{field}` are tolerated during static validation.
pub fn allowed_request_url(url: &str) -> bool {
    let u = url.trim();
    if u.is_empty() || u.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return false;
    }
    let lower = u.to_ascii_lowercase();
    if lower.starts_with("https://") {
        return u.len() > 8;
    }
    if let Some(rest) = lower.strip_prefix("http://") {
        let host = rest.split(['/', ':', '?', '#']).next().unwrap_or("");
        return host == "localhost" || host == "127.0.0.1";
    }
    false
}

/// Clickable card buttons may only open `https://` or `http://` links.
pub fn allowed_button_url(url: &str) -> bool {
    let u = url.trim();
    if u.is_empty() || u.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return false;
    }
    let lower = u.to_ascii_lowercase();
    (lower.starts_with("https://") && u.len() > 8) || (lower.starts_with("http://") && u.len() > 7)
}

/// Collected JSON payloads keyed by request name (or `"data"` for a local command).
#[derive(Default)]
pub struct PluginData(BTreeMap<String, Value>);

impl PluginData {
    pub fn new() -> Self {
        Self::default()
    }
    /// Parse a JSON response/output payload and store it under `name`.
    pub fn insert_json(&mut self, name: impl Into<String>, bytes: &[u8]) -> Result<(), String> {
        let val: Value = serde_json::from_slice(bytes).map_err(|e| format!("Invalid JSON: {e}"))?;
        self.0.insert(name.into(), val);
        Ok(())
    }
    /// Evaluate a `{path|filter}` template against the data collected so far.
    pub fn eval_template(&self, template: &str, now: i64) -> String {
        eval_template(template, &self.0, now)
    }
}

impl PluginDef {
    /// Evaluate bar pieces and card blocks against collected [`PluginData`].
    pub fn render_data(&self, data: &PluginData, now: i64) -> PluginState {
        self.render(&data.0, now)
    }
    /// Evaluate bar pieces and card blocks against fetched JSON `data`.
    pub fn render(&self, data: &BTreeMap<String, Value>, now: i64) -> PluginState {
        let bar = self
            .bar
            .iter()
            .filter_map(|p| match p {
                BarPiece::Number { number } => Some(RenderedPiece::Number(eval_template(number, data, now))),
                BarPiece::Text { text } => Some(RenderedPiece::Text(eval_template(text, data, now))),
                BarPiece::Dim { dim } => Some(RenderedPiece::Dim(eval_template(dim, data, now))),
                BarPiece::Ring { ring } => {
                    let v = eval_number(ring, data, now)?;
                    let frac = if v > 1.0 { (v / 100.0) as f32 } else { v as f32 };
                    Some(RenderedPiece::Ring(frac.clamp(0.0, 1.0)))
                }
                BarPiece::Dots { dots } => {
                    let vals = eval_numbers(dots, data, now);
                    if vals.is_empty() {
                        return None;
                    }
                    let max = vals.iter().copied().fold(0.0_f64, f64::max).max(1.0);
                    let levels = vals.into_iter().take(10).map(|v| if v <= 0.0 { 0 } else { ((v / max) * 4.0).ceil().clamp(1.0, 4.0) as u8 }).collect();
                    Some(RenderedPiece::Dots(levels))
                }
            })
            .collect();

        let cards = self
            .cards
            .iter()
            .filter_map(|c| match c {
                CardDef::BigNumber { value, unit } => {
                    let v = eval_template(value, data, now);
                    let u = eval_template(unit, data, now);
                    (!v.is_empty()).then_some(RenderedCard::BigNumber { value: v, unit: u })
                }
                CardDef::Rows { items } => {
                    let rows: Vec<_> = items.iter().map(|r| (eval_template(&r.label, data, now), eval_template(&r.value, data, now))).filter(|(k, v)| !k.is_empty() || !v.is_empty()).collect();
                    (!rows.is_empty()).then_some(RenderedCard::Rows(rows))
                }
                CardDef::Chart { points, label } => {
                    let raw = eval_numbers(points, data, now);
                    if raw.len() < 2 {
                        return None;
                    }
                    let peak_val = raw.iter().copied().fold(0.0_f64, f64::max);
                    let scale = if peak_val > 0.0 { peak_val } else { 1.0 };
                    let norm: Vec<f32> = raw.iter().map(|v| (*v / scale).clamp(0.0, 1.0) as f32).collect();
                    Some(RenderedCard::Chart { label: eval_template(label, data, now), points: norm, peak: format_short(peak_val) })
                }
                CardDef::Note { text } => {
                    let s = eval_template(text, data, now);
                    (!s.is_empty()).then_some(RenderedCard::Note(s))
                }
                CardDef::Buttons { items } => {
                    let btns: Vec<_> = items.iter().map(|b| (eval_template(&b.label, data, now), eval_template(&b.url, data, now))).filter(|(l, u)| !l.is_empty() && allowed_button_url(u)).collect();
                    (!btns.is_empty()).then_some(RenderedCard::Buttons(btns))
                }
            })
            .collect();

        PluginState {
            id: self.id.clone(),
            name: self.name.clone(),
            description: self.description.clone(),
            icon: self.icon.clone(),
            interval: self.interval,
            enabled: self.enabled,
            bar,
            cards,
            updated_at: now,
            error: None,
        }
    }
}

/// Evaluate `{path|filter|filter}` placeholders inside a template string.
pub fn eval_template(tpl: &str, data: &BTreeMap<String, Value>, now: i64) -> String {
    let mut out = String::with_capacity(tpl.len());
    let mut rest = tpl;
    while let Some(start) = rest.find('{') {
        out.push_str(&rest[..start]);
        rest = &rest[start + 1..];
        let Some(end) = rest.find('}') else {
            out.push('{');
            out.push_str(rest);
            return out;
        };
        let expr = rest[..end].trim();
        rest = &rest[end + 1..];
        out.push_str(&eval_expr(expr, data, now));
    }
    out.push_str(rest);
    out
}

fn eval_expr(expr: &str, data: &BTreeMap<String, Value>, now: i64) -> String {
    let mut parts = expr.split('|').map(str::trim);
    let Some(path) = parts.next() else {
        return String::new();
    };
    let Some(mut val) = eval_path(path, data, now) else {
        return String::new();
    };
    for filter in parts {
        val = apply_filter(val, filter, now);
    }
    value_to_string(&val)
}

fn eval_number(expr: &str, data: &BTreeMap<String, Value>, now: i64) -> Option<f64> {
    let s = if expr.contains('{') {
        eval_template(expr, data, now)
    } else {
        let v = eval_expr(expr, data, now);
        if v.is_empty() {
            expr.to_string()
        } else {
            v
        }
    };
    s.trim().trim_end_matches('%').replace(',', "").parse::<f64>().ok()
}

fn eval_numbers(path: &str, data: &BTreeMap<String, Value>, now: i64) -> Vec<f64> {
    let clean = path.trim().trim_start_matches('{').trim_end_matches('}');
    match eval_path(clean, data, now) {
        Some(Value::Array(arr)) => arr.iter().filter_map(value_as_f64).collect(),
        _ => vec![],
    }
}

/// Resolve a dotted path with optional `[idx]` / `[start:end]` slices and array field projections.
pub fn eval_path(path: &str, data: &BTreeMap<String, Value>, now: i64) -> Option<Value> {
    if path == "now" {
        return Some(Value::from(now));
    }
    let mut segs = path.split('.').filter(|s| !s.is_empty());
    let first = segs.next()?;
    let (root_key, root_bracket) = split_bracket(first);
    let mut cur = data.get(root_key).cloned().or_else(|| data.get("data").and_then(|d| d.get(root_key)).cloned())?;
    if let Some(b) = root_bracket {
        cur = apply_bracket(cur, b)?;
    }
    for seg in segs {
        let (key, bracket) = split_bracket(seg);
        if !key.is_empty() {
            cur = match cur {
                Value::Object(map) => map.get(key)?.clone(),
                Value::Array(arr) => {
                    let projected: Vec<Value> = arr.into_iter().filter_map(|item| item.get(key).cloned()).collect();
                    Value::Array(projected)
                }
                _ => return None,
            };
        }
        if let Some(b) = bracket {
            cur = apply_bracket(cur, b)?;
        }
    }
    Some(cur)
}

fn split_bracket(seg: &str) -> (&str, Option<&str>) {
    match seg.find('[') {
        Some(i) if seg.ends_with(']') => (&seg[..i], Some(&seg[i + 1..seg.len() - 1])),
        _ => (seg, None),
    }
}

fn apply_bracket(val: Value, spec: &str) -> Option<Value> {
    let Value::Array(arr) = val else { return None };
    let len = arr.len() as isize;
    if let Some((a, b)) = spec.split_once(':') {
        let norm = |s: &str, default: isize| -> isize {
            let v = if s.trim().is_empty() { default } else { s.trim().parse::<isize>().unwrap_or(default) };
            let idx = if v < 0 { len + v } else { v };
            idx.clamp(0, len)
        };
        let start = norm(a, 0) as usize;
        let end = norm(b, len) as usize;
        if start >= end {
            return Some(Value::Array(vec![]));
        }
        Some(Value::Array(arr[start..end].to_vec()))
    } else {
        let idx = spec.trim().parse::<isize>().ok()?;
        let pos = if idx < 0 { len + idx } else { idx };
        (0..len).contains(&pos).then(|| arr[pos as usize].clone())
    }
}

fn value_as_f64(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().replace(',', "").parse::<f64>().ok(),
        _ => None,
    }
}

fn value_to_string(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => s.clone(),
        Value::Array(a) => a.iter().map(value_to_string).collect::<Vec<_>>().join(", "),
        Value::Object(_) => v.to_string(),
    }
}

fn apply_filter(val: Value, filter: &str, now: i64) -> Value {
    let (name, arg) = filter.split_once(':').map_or((filter, None), |(n, a)| (n.trim(), Some(a.trim())));
    match name {
        "sum" => match &val {
            Value::Array(a) => Value::from(a.iter().filter_map(value_as_f64).sum::<f64>()),
            _ => val,
        },
        "avg" => match &val {
            Value::Array(a) => {
                let nums: Vec<f64> = a.iter().filter_map(value_as_f64).collect();
                if nums.is_empty() {
                    Value::from(0.0)
                } else {
                    Value::from(nums.iter().sum::<f64>() / nums.len() as f64)
                }
            }
            _ => val,
        },
        "min" => match &val {
            Value::Array(a) => a.iter().filter_map(value_as_f64).reduce(f64::min).map_or(Value::Null, Value::from),
            _ => val,
        },
        "max" => match &val {
            Value::Array(a) => a.iter().filter_map(value_as_f64).reduce(f64::max).map_or(Value::Null, Value::from),
            _ => val,
        },
        "count" => match &val {
            Value::Array(a) => Value::from(a.len() as u64),
            Value::Object(m) => Value::from(m.len() as u64),
            Value::String(s) => Value::from(s.chars().count() as u64),
            _ => Value::from(0u64),
        },
        "first" => match val {
            Value::Array(mut a) if !a.is_empty() => a.remove(0),
            other => other,
        },
        "last" => match val {
            Value::Array(mut a) => a.pop().unwrap_or(Value::Null),
            other => other,
        },
        "short" => value_as_f64(&val).map_or(val, |n| Value::String(format_short(n))),
        "round" => {
            let places = arg.and_then(|a| a.parse::<usize>().ok()).unwrap_or(0).min(6);
            value_as_f64(&val).map_or(val, |n| Value::String(format!("{n:.places$}")))
        }
        "percent" => value_as_f64(&val).map_or(val, |n| {
            let p = if (0.0..=1.0).contains(&n) { n * 100.0 } else { n };
            Value::String(format!("{}%", p.round() as i64))
        }),
        "money" => {
            let cur = arg.unwrap_or("USD");
            value_as_f64(&val).map_or(val, |n| Value::String(format_money(n, cur)))
        }
        "ago" => value_as_f64(&val).map_or(val, |ts| Value::String(format_ago(now - ts as i64))),
        "upper" => Value::String(value_to_string(&val).to_uppercase()),
        "lower" => Value::String(value_to_string(&val).to_lowercase()),
        "trim" => Value::String(value_to_string(&val).trim().to_string()),
        _ => val,
    }
}

pub fn format_short(n: f64) -> String {
    let abs = n.abs();
    if abs >= 1_000_000_000.0 {
        format!("{:.1}B", n / 1_000_000_000.0)
    } else if abs >= 1_000_000.0 {
        format!("{:.1}M", n / 1_000_000.0)
    } else if abs >= 1_000.0 {
        format!("{:.1}K", n / 1_000.0)
    } else if (n - n.round()).abs() < 1e-6 {
        format!("{}", n.round() as i64)
    } else {
        format!("{n:.1}")
    }
}

fn with_commas(int_str: &str) -> String {
    let (neg, digits) = int_str.strip_prefix('-').map_or((false, int_str), |d| (true, d));
    let mut out = String::with_capacity(digits.len() + digits.len() / 3 + usize::from(neg));
    if neg {
        out.push('-');
    }
    for (i, ch) in digits.chars().enumerate() {
        let left = digits.len() - i;
        if i > 0 && left % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

fn format_money(n: f64, currency: &str) -> String {
    let code = currency.to_ascii_uppercase();
    let zero_dec = matches!(code.as_str(), "KRW" | "JPY" | "VND");
    let formatted = if zero_dec {
        with_commas(&format!("{}", n.round() as i64))
    } else {
        let raw = format!("{n:.2}");
        match raw.split_once('.') {
            Some((int, dec)) if dec == "00" && n.abs() >= 1000.0 => with_commas(int),
            Some((int, dec)) => format!("{}.{dec}", with_commas(int)),
            None => with_commas(&raw),
        }
    };
    match code.as_str() {
        "USD" => format!("${formatted}"),
        "EUR" => format!("€{formatted}"),
        "GBP" => format!("£{formatted}"),
        "KRW" => format!("₩{formatted}"),
        "JPY" => format!("¥{formatted}"),
        _ => format!("{formatted} {currency}"),
    }
}

fn format_ago(secs: i64) -> String {
    let s = secs.max(0);
    match s {
        0..=59 => tr("now").into(),
        60..=3599 => format!("{} {}", s / 60, tr("min")),
        3600..=86399 => format!("{} {}", s / 3600, tr("h")),
        _ => plural((s / 86400) as u64, "day", "days"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_example_and_renders_money_and_cards() {
        let def = parse("bitcoin", EXAMPLE_TOML).unwrap();
        assert_eq!(def.name, "Bitcoin");
        assert_eq!(def.interval, 300);
        let mut data = BTreeMap::new();
        data.insert("btc".into(), json!({"data": {"amount": "94321.50", "base": "BTC", "currency": "USD"}}));
        let st = def.render(&data, 1_700_000_000);
        assert_eq!(st.bar, vec![RenderedPiece::Dim("BTC".into()), RenderedPiece::Number("$94,321.50".into())]);
        assert_eq!(st.cards.len(), 3);
        assert_eq!(st.cards[0], RenderedCard::BigNumber { value: "$94,321.50".into(), unit: "USD spot".into() });
        assert_eq!(st.summary(), "Bitcoin: BTC $94,321.50");
    }

    #[test]
    fn slices_projects_and_chains_filters() {
        let toml = r#"
name = "npm"
interval = 5
[[request]]
name = "week"
url = "https://api.npmjs.org/downloads/range/last-month/react"
[bar]
pieces = [{ number = "{week.downloads[-3:].downloads|sum|short}" }, { ring = "75" }]
[[card]]
kind = "chart"
points = "week.downloads.downloads"
label = "Downloads"
"#;
        let def = parse("npm", toml).unwrap();
        // Interval is clamped to >= 15s.
        assert_eq!(def.interval, 15);
        let mut data = BTreeMap::new();
        data.insert("week".into(), json!({"downloads": [{"downloads": 100}, {"downloads": 500}, {"downloads": 600}, {"downloads": 900}]}));
        let st = def.render(&data, 1000);
        assert_eq!(st.bar, vec![RenderedPiece::Number("2.0K".into()), RenderedPiece::Ring(0.75)]);
        assert_eq!(st.cards.len(), 1);
        match &st.cards[0] {
            RenderedCard::Chart { label, points, peak } => {
                assert_eq!(label, "Downloads");
                assert_eq!(points.len(), 4);
                assert_eq!(peak, "900");
            }
            other => panic!("unexpected card: {other:?}"),
        }
    }

    #[test]
    fn rejects_unsafe_urls() {
        assert!(allowed_request_url("https://api.example.com/v1"));
        assert!(allowed_request_url("http://127.0.0.1:8080/health"));
        assert!(allowed_request_url("http://localhost:3000/status"));
        assert!(!allowed_request_url("http://example.com/v1"));
        assert!(!allowed_request_url("file:///C:/secret.json"));
        assert!(!allowed_button_url("file:///C:/Windows/calc.exe"));
        assert!(!allowed_button_url("javascript:alert(1)"));
        assert!(allowed_button_url("https://example.com"));
        assert!(parse("bad", "name = 'Bad'\n[[request]]\nurl = 'http://evil.com/a'").is_err());
    }
}
