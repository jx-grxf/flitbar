//! Conversions developers look up all day, typed as `<command> <text>`.

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// `(what it is, the result)` pairs for the query, empty if it is not a conversion.
pub fn convert(query: &str) -> Vec<(&'static str, String)> {
    let query = query.trim();
    if let Some(digits) = query.strip_prefix("0x") {
        return i128::from_str_radix(digits, 16).map(|n| vec![("Decimal", n.to_string())]).unwrap_or_default();
    }
    let Some((command, text)) = query.split_once(' ') else { return Vec::new() };
    let text = text.trim();
    if text.is_empty() {
        return Vec::new();
    }
    match command.to_ascii_lowercase().as_str() {
        "b64" | "base64" => {
            let mut results = vec![("Base64", encode_base64(text.as_bytes()))];
            if let Some(decoded) = decode_base64(text).and_then(|bytes| String::from_utf8(bytes).ok())
                && !decoded.contains(char::is_control)
            {
                results.insert(0, ("Decoded Base64", decoded));
            }
            results
        }
        "url" => {
            let mut results = vec![("URL text", encode_url(text))];
            if let Some(decoded) = decode_url(text).filter(|decoded| decoded != text) {
                results.insert(0, ("Decoded URL text", decoded));
            }
            results
        }
        "hex" => text
            .parse::<u64>()
            .map(|n| vec![("Hexadecimal", format!("0x{n:X}")), ("Binary", format!("0b{n:b}"))])
            .unwrap_or_default(),
        "ts" | "unix" => text.parse().ok().and_then(utc).map(|date| vec![("UTC", date)]).unwrap_or_default(),
        "json" => serde_json::from_str::<serde_json::Value>(text)
            .and_then(|value| serde_json::to_string_pretty(&value))
            .map(|pretty| vec![("Formatted JSON", pretty)])
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

/// Escapes everything that has a meaning in an address.
pub fn encode_url(text: &str) -> String {
    let mut escaped = String::new();
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => escaped.push(byte as char),
            _ => escaped.push_str(&format!("%{byte:02X}")),
        }
    }
    escaped
}

fn decode_url(text: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text.as_bytes();
    while let Some((&byte, after)) = rest.split_first() {
        rest = after;
        if byte == b'%' {
            let digits = std::str::from_utf8(rest.get(..2)?).ok()?;
            bytes.push(u8::from_str_radix(digits, 16).ok()?);
            rest = &rest[2..];
        } else {
            bytes.push(byte);
        }
    }
    String::from_utf8(bytes).ok().filter(|text| !text.contains(char::is_control))
}

fn encode_base64(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let group = chunk.iter().enumerate().fold(0u32, |group, (i, &byte)| group | u32::from(byte) << (16 - 8 * i));
        for i in 0..4 {
            let symbol = ALPHABET[(group >> (18 - 6 * i) & 63) as usize];
            text.push(if i <= chunk.len() { symbol as char } else { '=' });
        }
    }
    text
}

/// Accepts the standard and the URL alphabet, with or without padding.
fn decode_base64(text: &str) -> Option<Vec<u8>> {
    let text = text.trim_end_matches('=');
    if text.len() % 4 == 1 {
        return None;
    }
    let (mut bytes, mut group, mut bits) = (Vec::with_capacity(text.len() * 3 / 4), 0u32, 0);
    for byte in text.bytes() {
        let byte = match byte {
            b'-' => b'+',
            b'_' => b'/',
            other => other,
        };
        group = group << 6 | ALPHABET.iter().position(|&symbol| symbol == byte)? as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            bytes.push((group >> bits) as u8);
            group &= (1 << bits) - 1;
        }
    }
    (group == 0).then_some(bytes)
}

/// Seconds or milliseconds since 1970 as a UTC date.
fn utc(timestamp: i64) -> Option<String> {
    let seconds = if timestamp.unsigned_abs() >= 100_000_000_000 { timestamp / 1000 } else { timestamp };
    let (days, time) = (seconds.div_euclid(86_400), seconds.rem_euclid(86_400));
    // Days to date after Howard Hinnant's `civil_from_days`.
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted.rem_euclid(146_097);
    let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 { shifted_month + 3 } else { shifted_month - 9 };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (0..=9999)
        .contains(&year)
        .then(|| format!("{year:04}-{month:02}-{day:02} {:02}:{:02}:{:02}", time / 3600, time / 60 % 60, time % 60))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn first(query: &str) -> Option<String> {
        convert(query).into_iter().next().map(|(_, result)| result)
    }

    #[test]
    fn base64_goes_both_ways() {
        for (plain, encoded) in [("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v"), ("Größe", "R3LDtsOfZQ==")] {
            assert_eq!(encode_base64(plain.as_bytes()), encoded);
            assert_eq!(decode_base64(encoded).unwrap(), plain.as_bytes());
        }
        assert_eq!(first("b64 SGVsbG8gV29ybGQ="), Some("Hello World".into()));
        assert_eq!(first("b64 hi!"), Some("aGkh".into()));
    }

    #[test]
    fn timestamps_become_dates() {
        assert_eq!(first("ts 0"), Some("1970-01-01 00:00:00".into()));
        assert_eq!(first("ts 951782400"), Some("2000-02-29 00:00:00".into()));
        assert_eq!(first("ts 1700000000123"), Some("2023-11-14 22:13:20".into()));
        assert_eq!(first("ts -1"), Some("1969-12-31 23:59:59".into()));
        assert_eq!(first(&format!("ts {}", i64::MIN)), None);
    }

    #[test]
    fn numbers_change_their_base() {
        assert_eq!(first("hex 255"), Some("0xFF".into()));
        assert_eq!(first("0xff"), Some("255".into()));
    }

    #[test]
    fn addresses_go_both_ways() {
        assert_eq!(first("url a b&ü"), Some("a%20b%26%C3%BC".into()));
        assert_eq!(first("url a%20b%26%C3%BC"), Some("a b&ü".into()));
        assert_eq!(first("url 100%"), Some("100%25".into()));
    }

    #[test]
    fn json_is_formatted() {
        assert_eq!(first(r#"json {"a":[1]}"#), Some("{\n  \"a\": [\n    1\n  ]\n}".into()));
    }

    #[test]
    fn ordinary_searches_are_not_conversions() {
        for query in ["", "visual studio", "json", "json viewer", "0xyz", "hex editor", "ts server"] {
            assert!(convert(query).is_empty(), "{query}");
        }
    }
}
