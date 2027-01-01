//! What a reply costs at list price, and how a model is named.

use std::sync::LazyLock;

use regex::Regex;

/// List price, $ per million tokens. Cache writes bill 1.25x input (5m TTL) or 2x input (1h TTL); cache reads bill `cr`.
pub struct Price {
    pub input: f64,
    pub output: f64,
    pub cr: f64,
    /// The model's context window in tokens (0: unknown).
    pub ctx: f64,
    /// Past this many tokens in one request the `long_*` prices apply.
    pub long_at: Option<i64>,
    pub long_in: f64,
    pub long_out: f64,
    pub long_cr: f64,
}

const fn price(input: f64, output: f64, cr: f64, ctx: f64) -> Price {
    Price { input, output, cr, ctx, long_at: None, long_in: 0.0, long_out: 0.0, long_cr: 0.0 }
}

/// In order: the first whose name the model starts with wins, so a longer name goes before its shorter one.
static PRICES: [(&str, Price); 11] = [
    ("claude-fable-5-1", price(10.0, 50.0, 0.25, 1e6)),
    ("claude-mythos-5-1", price(10.0, 50.0, 0.25, 1e6)),
    ("claude-fable-5", price(10.0, 50.0, 1.0, 1e6)),
    ("claude-mythos-5", price(10.0, 50.0, 1.0, 1e6)),
    ("claude-opus-5-5", price(4.0, 20.0, 0.2, 1e6)),
    ("claude-opus-5", price(5.0, 25.0, 0.5, 1e6)),
    ("claude-opus-4", price(5.0, 25.0, 0.5, 1e6)),
    ("claude-sonnet-5", price(2.0, 10.0, 0.2, 1e6)),
    ("claude-sonnet-4", price(3.0, 15.0, 0.3, 1e6)),
    ("claude-haiku-5-5", Price { long_at: Some(100_000), long_in: 0.5, long_out: 2.5, long_cr: 0.05, ..price(0.1, 0.5, 0.01, 0.0) }),
    ("claude-haiku-4-5", price(1.0, 5.0, 0.1, 2e5)),
];

pub fn price_for(model: Option<&str>) -> Option<&'static Price> {
    let model = model.filter(|m| !m.is_empty())?;
    PRICES.iter().find(|(name, _)| model.starts_with(name)).map(|(_, p)| p)
}

/// The tokens of one reply.
#[derive(Default)]
pub struct Spent {
    pub input: i64,
    pub output: i64,
    /// Read from the cache, and written to it (`written_1h`: how many of these for an hour).
    pub read: i64,
    pub written: i64,
    pub written_1h: i64,
    /// Fast mode costs twice as much.
    pub fast: bool,
}

pub fn cost(model: Option<&str>, t: &Spent) -> f64 {
    let Some(p) = price_for(model) else { return 0.0 };
    let w5m = (t.written - t.written_1h).max(0) as f64;
    let (mut input, mut output, mut read) = (p.input, p.output, p.cr);
    if p.long_at.is_some_and(|at| t.input + t.read + t.written > at) {
        (input, output, read) = (p.long_in, p.long_out, p.long_cr);
    }
    let speed = if t.fast { 2.0 } else { 1.0 };
    speed * (t.input as f64 * input + t.output as f64 * output + t.read as f64 * read + w5m * input * 1.25 + t.written_1h as f64 * input * 2.0) / 1e6
}

/// What reading `read` tokens from the cache saved against the input price.
pub fn cache_saved(model: Option<&str>, read: i64) -> f64 {
    price_for(model).map_or(0.0, |p| read as f64 * (p.input - p.cr) / 1e6)
}

static DATE_TAIL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"-\d{8}$").expect("a fixed pattern"));
static NAME_TWO: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^([a-z]+)-(\d+)-(\d+)$").expect("a fixed pattern"));
static NAME_ONE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^([a-z]+)-(\d+)$").expect("a fixed pattern"));

/// "claude-opus-5-5-20260101" -> "opus 5.5"; "claude-fable-5" -> "fable 5".
pub fn short_model(model: Option<&str>) -> String {
    let Some(m) = model.filter(|m| !m.is_empty()) else { return String::new() };
    let s = m.strip_prefix("claude-").unwrap_or(m);
    let s = DATE_TAIL.replace(s, "");
    let s = NAME_TWO.replace(&s, "$1 $2.$3");
    NAME_ONE.replace(&s, "$1 $2").into_owned()
}
