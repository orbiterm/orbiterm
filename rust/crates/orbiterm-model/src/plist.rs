//! A small reader for XML property lists, enough for what `defaults export <domain> -` prints (dict, array, string, integer, real,
//! true, false, date, data). Nothing is written back: the old app's settings are only ever read.

use anyhow::{Result, anyhow, bail};
use serde_json::{Map, Number, Value};

/// The settings of a preferences domain as JSON (without its dates and data, which no setting of ours is). `defaults export` reads
/// the system's preferences cache, so it also sees what the old app has not written to disk yet. Mac only.
#[cfg(target_os = "macos")]
pub fn domain(name: &str) -> Result<Map<String, Value>> {
    let out = std::process::Command::new("/usr/bin/defaults").args(["export", name, "-"]).output()?;
    if !out.status.success() {
        bail!("defaults export {name} failed");
    }
    parse_dict(&String::from_utf8_lossy(&out.stdout))
}

/// The same from a property list file (XML ones; a binary one is converted with `plutil` first).
#[cfg(target_os = "macos")]
pub fn file(path: &std::path::Path) -> Result<Map<String, Value>> {
    let out = std::process::Command::new("/usr/bin/plutil").args(["-convert", "xml1", "-o", "-"]).arg(path).output()?;
    if !out.status.success() {
        bail!("plutil could not read {}", path.display());
    }
    parse_dict(&String::from_utf8_lossy(&out.stdout))
}

/// The top-level dictionary of an XML property list.
pub fn parse_dict(xml: &str) -> Result<Map<String, Value>> {
    let mut p = Parser { s: xml.as_bytes(), text: xml, i: 0 };
    p.skip_prolog()?;
    match p.value()? {
        Value::Object(m) => Ok(m),
        _ => bail!("the property list is not a dictionary"),
    }
}

struct Parser<'a> {
    s: &'a [u8],
    text: &'a str,
    i: usize,
}

impl Parser<'_> {
    fn skip_ws(&mut self) {
        while self.i < self.s.len() && self.s[self.i].is_ascii_whitespace() {
            self.i += 1;
        }
    }

    fn skip_prolog(&mut self) -> Result<()> {
        // <?xml ...?>, <!DOCTYPE ...>, comments, then <plist ...>.
        loop {
            self.skip_ws();
            let rest = &self.text[self.i..];
            if rest.starts_with("<?") {
                self.i += rest.find("?>").ok_or_else(|| anyhow!("unterminated declaration"))? + 2;
            } else if rest.starts_with("<!--") {
                self.i += rest.find("-->").ok_or_else(|| anyhow!("unterminated comment"))? + 3;
            } else if rest.starts_with("<!") {
                self.i += rest.find('>').ok_or_else(|| anyhow!("unterminated doctype"))? + 1;
            } else if rest.starts_with("<plist") {
                self.i += rest.find('>').ok_or_else(|| anyhow!("unterminated plist tag"))? + 1;
                return Ok(());
            } else {
                bail!("not a property list");
            }
        }
    }

    /// The next tag: its name and whether it closes itself (`<true/>`).
    fn tag(&mut self) -> Result<(String, bool, bool)> {
        self.skip_ws();
        loop {
            if self.text[self.i..].starts_with("<!--") {
                self.i += self.text[self.i..].find("-->").ok_or_else(|| anyhow!("unterminated comment"))? + 3;
                self.skip_ws();
            } else {
                break;
            }
        }
        if self.s.get(self.i) != Some(&b'<') {
            bail!("expected a tag");
        }
        let end = self.text[self.i..].find('>').ok_or_else(|| anyhow!("unterminated tag"))? + self.i;
        let inner = &self.text[self.i + 1..end];
        self.i = end + 1;
        let closing = inner.starts_with('/');
        let selfclosed = inner.ends_with('/');
        let name = inner.trim_start_matches('/').trim_end_matches('/').split_whitespace().next().unwrap_or("").to_owned();
        Ok((name, selfclosed, closing))
    }

    fn until_close(&mut self, name: &str) -> Result<String> {
        let close = format!("</{name}>");
        let at = self.text[self.i..].find(&close).ok_or_else(|| anyhow!("missing {close}"))?;
        let body = unescape(&self.text[self.i..self.i + at]);
        self.i += at + close.len();
        Ok(body)
    }

    fn value(&mut self) -> Result<Value> {
        let (name, selfclosed, closing) = self.tag()?;
        if closing {
            bail!("unexpected </{name}>");
        }
        Ok(match name.as_str() {
            "true" => Value::Bool(true),
            "false" => Value::Bool(false),
            "dict" => {
                let mut m = Map::new();
                if selfclosed {
                    return Ok(Value::Object(m));
                }
                loop {
                    let save = self.i;
                    let (n, _, closing) = self.tag()?;
                    if closing && n == "dict" {
                        break;
                    }
                    if n != "key" {
                        bail!("expected a key, found <{n}> at {save}");
                    }
                    let key = self.until_close("key")?;
                    let v = self.value()?;
                    if !v.is_null() {
                        m.insert(key, v);
                    }
                }
                Value::Object(m)
            }
            "array" => {
                let mut v = Vec::new();
                if selfclosed {
                    return Ok(Value::Array(v));
                }
                loop {
                    let save = self.i;
                    let (n, _, closing) = self.tag()?;
                    if closing && n == "array" {
                        break;
                    }
                    self.i = save;
                    let x = self.value()?;
                    if !x.is_null() {
                        v.push(x);
                    }
                }
                Value::Array(v)
            }
            "string" => Value::String(if selfclosed { String::new() } else { self.until_close(&name)? }),
            // Left out: as text they would be taken for a setting's own words.
            "date" | "data" => {
                if !selfclosed {
                    self.until_close(&name)?;
                }
                Value::Null
            }
            "integer" => {
                let t = self.until_close("integer")?;
                t.trim().parse::<i64>().map(|n| Value::Number(n.into())).or_else(|_| t.trim().parse::<u64>().map(|n| Value::Number(n.into()))).map_err(|_| anyhow!("bad integer"))?
            }
            "real" => {
                let t = self.until_close("real")?;
                Number::from_f64(t.trim().parse::<f64>().map_err(|_| anyhow!("bad real"))?).map_or(Value::Null, Value::Number)
            }
            other => bail!("unknown plist tag <{other}>"),
        })
    }
}

fn unescape(s: &str) -> String {
    if !s.contains('&') {
        return s.to_owned();
    }
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
}
