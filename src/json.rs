//! Minimal JSON output + helpers. We hand-roll emission (no serde) to stay zero-dep.
//! Input is received as application/x-www-form-urlencoded, so no full JSON parser is needed.

/// Escape a string for safe inclusion inside JSON double quotes.
pub fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0C}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

/// "key":"value" fragment.
pub fn kv(key: &str, value: &str) -> String {
    format!("\"{}\":\"{}\"", esc(key), esc(value))
}

/// "key":number fragment.
pub fn kn(key: &str, value: i64) -> String {
    format!("\"{}\":{}", esc(key), value)
}

/// "key":bool fragment.
pub fn kb(key: &str, value: bool) -> String {
    format!("\"{}\":{}", esc(key), value)
}

/// URL-decode (form + percent). '+' -> space.
pub fn url_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                let h = hex_val(bytes[i + 1]);
                let l = hex_val(bytes[i + 2]);
                match (h, l) {
                    (Some(h), Some(l)) => {
                        out.push((h << 4) | l);
                        i += 3;
                    }
                    _ => {
                        out.push(bytes[i]);
                        i += 1;
                    }
                }
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// URL-encode a string for use in a query value.
pub fn url_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for &b in s.as_bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

fn parse_hex4(b: &[u8]) -> Option<u32> {
    if b.len() < 4 { return None; }
    let mut v: u32 = 0;
    for &c in &b[..4] { v = v * 16 + hex_val(c)? as u32; }
    Some(v)
}

/// Minimal extraction of a JSON string value for `key`. Best-effort, not a full JSON parser.
/// Finds `"key"` then `:` then a `"..."` string. Decodes escapes incl. `\uXXXX` (with surrogate
/// pairs) and preserves UTF-8 bytes correctly. Returns None if not present.
pub fn json_str(s: &str, key: &str) -> Option<String> {
    let pat = format!("\"{key}\"");
    let mut idx = s.find(&pat)? + pat.len();
    let bytes = s.as_bytes();
    while idx < bytes.len() && matches!(bytes[idx], b' ' | b':' | b'\t' | b'\n' | b'\r') { idx += 1; }
    if idx >= bytes.len() || bytes[idx] != b'"' { return None; }
    idx += 1;
    let mut out: Vec<u8> = Vec::new();
    while idx < bytes.len() {
        match bytes[idx] {
            b'\\' if idx + 1 < bytes.len() => {
                match bytes[idx + 1] {
                    b'u' => {
                        match parse_hex4(&bytes[idx + 2..]) {
                            Some(mut code) => {
                                idx += 6;
                                if (0xD800..0xDC00).contains(&code) {
                                    // high surrogate: try to pair with a following \uXXXX low surrogate
                                    if idx + 1 < bytes.len() && bytes[idx] == b'\\' && bytes[idx + 1] == b'u' {
                                        if let Some(lo) = parse_hex4(&bytes[idx + 2..]) {
                                            if (0xDC00..0xE000).contains(&lo) {
                                                code = 0x10000 + (((code - 0xD800) << 10) | (lo - 0xDC00));
                                                idx += 6;
                                            }
                                        }
                                    }
                                }
                                match char::from_u32(code) {
                                    Some(ch) => { let mut buf = [0u8; 4]; out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes()); }
                                    None => out.extend_from_slice("\u{fffd}".as_bytes()),
                                }
                            }
                            None => { idx += 2; }
                        }
                    }
                    b'n' => { out.push(b'\n'); idx += 2; }
                    b't' => { out.push(b'\t'); idx += 2; }
                    b'r' => { out.push(b'\r'); idx += 2; }
                    b'b' => { out.push(0x08); idx += 2; }
                    b'f' => { out.push(0x0C); idx += 2; }
                    other => { out.push(other); idx += 2; }
                }
            }
            b'"' => return Some(String::from_utf8_lossy(&out).into_owned()),
            c => { out.push(c); idx += 1; }
        }
    }
    None
}

/// Minimal extraction of a JSON number for `key`.
pub fn json_num(s: &str, key: &str) -> Option<f64> {
    let pat = format!("\"{key}\"");
    let mut idx = s.find(&pat)? + pat.len();
    let bytes = s.as_bytes();
    while idx < bytes.len() && (bytes[idx] == b' ' || bytes[idx] == b':' || bytes[idx] == b'\t') { idx += 1; }
    let start = idx;
    while idx < bytes.len() && (bytes[idx].is_ascii_digit() || matches!(bytes[idx], b'-'|b'+'|b'.'|b'e'|b'E')) { idx += 1; }
    s[start..idx].parse().ok()
}

/// Parse "a=1&b=2" form body into pairs (decoded). Returns empty vec on anything odd.
pub fn parse_form(s: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for pair in s.split('&') {
        if pair.is_empty() {
            continue;
        }
        match pair.split_once('=') {
            Some((k, v)) => out.push((url_decode(k), url_decode(v))),
            None => out.push((url_decode(pair), String::new())),
        }
    }
    out
}

/// Get a single form field.
pub fn form_get<'a>(pairs: &'a [(String, String)], key: &str) -> Option<&'a str> {
    pairs.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
}

/// Extract query string params from a URL path like "/api/search?q=x&limit=5".
pub fn query_pairs(url: &str) -> Vec<(String, String)> {
    match url.split_once('?') {
        Some((_, q)) => parse_form(q),
        None => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn escapes_json() {
        assert_eq!(esc("a\"b\\c\nd"), "a\\\"b\\\\c\\nd");
    }
    #[test]
    fn decodes_form() {
        let p = parse_form("a=1&b=hello+world&c=%20x%26y");
        assert_eq!(form_get(&p, "a"), Some("1"));
        assert_eq!(form_get(&p, "b"), Some("hello world"));
        assert_eq!(form_get(&p, "c"), Some(" x&y"));
    }
    #[test]
    fn json_str_unicode() {
        assert_eq!(json_str(r#"{"title":"Café ó \u00f3 \ud83d\ude00"}"#, "title").as_deref(), Some("Café ó ó 😀"));
        assert_eq!(json_str(r#"{"name":"a/b\"c.mp3"}"#, "name").as_deref(), Some("a/b\"c.mp3"));
    }
    #[test]
    fn query_split() {
        let p = query_pairs("/api/search?q=hello&limit=5");
        assert_eq!(form_get(&p, "q"), Some("hello"));
        assert_eq!(form_get(&p, "limit"), Some("5"));
    }
}

