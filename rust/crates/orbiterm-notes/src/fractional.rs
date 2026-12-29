//! Fractional indexing (the `fractional-indexing` package the notes' model uses): keys between two keys, so a block moves by
//! changing one field and two writers moving different blocks never collide.

const DIGITS: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
const ZERO: u8 = b'0';

fn digit_index(c: u8) -> usize {
    DIGITS.iter().position(|d| *d == c).unwrap_or(0)
}

fn midpoint(a: &str, b: Option<&str>) -> Result<String, String> {
    let (ab, bb) = (a.as_bytes(), b.map(str::as_bytes));
    if let Some(b) = b
        && a >= b {
            return Err(format!("{a} >= {b}"));
        }
    if ab.last() == Some(&ZERO) || bb.is_some_and(|b| b.last() == Some(&ZERO)) {
        return Err("trailing zero".into());
    }
    if let Some(b) = bb {
        // The longest common prefix goes; `a` is padded with zeros as we go.
        let mut n = 0;
        while ab.get(n).copied().unwrap_or(ZERO) == *b.get(n).unwrap_or(&0) {
            n += 1;
        }
        if n > 0 {
            let rest_a = if n <= a.len() { &a[n..] } else { "" };
            return Ok(format!("{}{}", &b2s(&b[..n]), midpoint(rest_a, Some(&b2s(&b[n..])))?));
        }
    }
    let digit_a = ab.first().map_or(0, |c| digit_index(*c));
    let digit_b = bb.map_or(DIGITS.len(), |b| digit_index(b[0]));
    if digit_b - digit_a > 1 {
        // JavaScript's Math.round rounds a half up.
        let mid = (digit_a + digit_b).div_ceil(2);
        return Ok((DIGITS[mid] as char).to_string());
    }
    if let Some(b) = bb.filter(|b| b.len() > 1) {
        return Ok((b[0] as char).to_string());
    }
    let rest = if a.is_empty() { "" } else { &a[1..] };
    Ok(format!("{}{}", DIGITS[digit_a] as char, midpoint(rest, None)?))
}

fn b2s(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

fn integer_length(head: u8) -> Result<usize, String> {
    match head {
        b'a'..=b'z' => Ok((head - b'a') as usize + 2),
        b'A'..=b'Z' => Ok((b'Z' - head) as usize + 2),
        _ => Err(format!("invalid order key head: {}", head as char)),
    }
}

fn integer_part(key: &str) -> Result<&str, String> {
    let len = integer_length(*key.as_bytes().first().ok_or("empty key")?)?;
    if len > key.len() {
        return Err(format!("invalid order key: {key}"));
    }
    Ok(&key[..len])
}

/// The keys come from other people's apps too, and everything below cuts them by the byte.
fn validate(key: &str) -> Result<(), String> {
    if !key.bytes().all(|b| DIGITS.contains(&b)) || key == format!("A{}", "0".repeat(26)) {
        return Err(format!("invalid order key: {key}"));
    }
    let i = integer_part(key)?;
    if key[i.len()..].ends_with('0') {
        return Err(format!("invalid order key: {key}"));
    }
    Ok(())
}

fn increment(x: &str) -> Result<Option<String>, String> {
    let b = x.as_bytes();
    let head = b[0];
    let mut digs: Vec<u8> = b[1..].to_vec();
    let mut carry = true;
    for i in (0..digs.len()).rev() {
        if !carry {
            break;
        }
        let d = digit_index(digs[i]) + 1;
        if d == DIGITS.len() {
            digs[i] = DIGITS[0];
        } else {
            digs[i] = DIGITS[d];
            carry = false;
        }
    }
    if carry {
        if head == b'Z' {
            return Ok(Some(format!("a{}", DIGITS[0] as char)));
        }
        if head == b'z' {
            return Ok(None);
        }
        let h = head + 1;
        if h > b'a' {
            digs.push(DIGITS[0]);
        } else {
            digs.pop();
        }
        Ok(Some(format!("{}{}", h as char, b2s(&digs))))
    } else {
        Ok(Some(format!("{}{}", head as char, b2s(&digs))))
    }
}

fn decrement(x: &str) -> Result<Option<String>, String> {
    let b = x.as_bytes();
    let head = b[0];
    let last = *DIGITS.last().unwrap_or(&b'z');
    let mut digs: Vec<u8> = b[1..].to_vec();
    let mut borrow = true;
    for i in (0..digs.len()).rev() {
        if !borrow {
            break;
        }
        let d = digit_index(digs[i]) as i64 - 1;
        if d == -1 {
            digs[i] = last;
        } else {
            digs[i] = DIGITS[d as usize];
            borrow = false;
        }
    }
    if borrow {
        if head == b'a' {
            return Ok(Some(format!("Z{}", last as char)));
        }
        if head == b'A' {
            return Ok(None);
        }
        let h = head - 1;
        if h < b'Z' {
            digs.push(last);
        } else {
            digs.pop();
        }
        Ok(Some(format!("{}{}", h as char, b2s(&digs))))
    } else {
        Ok(Some(format!("{}{}", head as char, b2s(&digs))))
    }
}

/// A key between `a` and `b` (either may be missing: the start or the end).
pub fn key_between(a: Option<&str>, b: Option<&str>) -> Result<String, String> {
    if let Some(a) = a {
        validate(a)?;
    }
    if let Some(b) = b {
        validate(b)?;
    }
    if let (Some(a), Some(b)) = (a, b)
        && a >= b {
            return Err(format!("{a} >= {b}"));
        }
    match (a, b) {
        (None, None) => Ok("a0".into()),
        (None, Some(b)) => {
            let ib = integer_part(b)?;
            let fb = &b[ib.len()..];
            if ib == format!("A{}", "0".repeat(26)) {
                return Ok(format!("{ib}{}", midpoint("", Some(fb))?));
            }
            if ib < b {
                return Ok(ib.to_owned());
            }
            decrement(ib)?.ok_or_else(|| "cannot decrement any more".into())
        }
        (Some(a), None) => {
            let ia = integer_part(a)?;
            let fa = &a[ia.len()..];
            match increment(ia)? {
                Some(i) => Ok(i),
                None => Ok(format!("{ia}{}", midpoint(fa, None)?)),
            }
        }
        (Some(a), Some(b)) => {
            let ia = integer_part(a)?;
            let fa = &a[ia.len()..];
            let ib = integer_part(b)?;
            let fb = &b[ib.len()..];
            if ia == ib {
                return Ok(format!("{ia}{}", midpoint(fa, Some(fb))?));
            }
            let i = increment(ia)?.ok_or("cannot increment any more")?;
            if i.as_str() < b {
                return Ok(i);
            }
            Ok(format!("{ia}{}", midpoint(fa, None)?))
        }
    }
}

/// `n` keys between `a` and `b`, in order.
pub fn n_keys_between(a: Option<&str>, b: Option<&str>, n: usize) -> Result<Vec<String>, String> {
    if n == 0 {
        return Ok(vec![]);
    }
    if n == 1 {
        return Ok(vec![key_between(a, b)?]);
    }
    if b.is_none() {
        let mut c = key_between(a, b)?;
        let mut out = vec![c.clone()];
        for _ in 0..n - 1 {
            c = key_between(Some(&c), b)?;
            out.push(c.clone());
        }
        return Ok(out);
    }
    if a.is_none() {
        let mut c = key_between(a, b)?;
        let mut out = vec![c.clone()];
        for _ in 0..n - 1 {
            c = key_between(a, Some(&c))?;
            out.push(c.clone());
        }
        out.reverse();
        return Ok(out);
    }
    let mid = n / 2;
    let c = key_between(a, b)?;
    let mut out = n_keys_between(a, Some(&c), mid)?;
    out.push(c.clone());
    out.extend(n_keys_between(Some(&c), b, n - mid - 1)?);
    Ok(out)
}
