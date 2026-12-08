use std::fmt::Write;

use serde_json::Value;

fn write_json_string(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => {
                let _ = write!(out, "\\u{:04x}", u32::from(c));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

fn write_java_double(d: f64, out: &mut String) {
    if d.is_nan() {
        out.push_str("NaN");
        return;
    }
    if d.is_infinite() {
        out.push_str(if d > 0.0 { "Infinity" } else { "-Infinity" });
        return;
    }
    let abs = d.abs();
    if d == 0.0 || (1e-3..1e7).contains(&abs) {
        let _ = write!(out, "{d:?}");
        return;
    }
    let sci = format!("{d:e}");
    let (mantissa, exp) = sci.split_once('e').unwrap_or((&sci, "0"));
    out.push_str(mantissa);
    if !mantissa.contains('.') {
        out.push_str(".0");
    }
    out.push('E');
    out.push_str(exp);
}

#[cfg(test)]
fn java_double(d: f64) -> String {
    let mut out = String::new();
    write_java_double(d, &mut out);
    out
}

fn write_number(n: &serde_json::Number, out: &mut String) {
    match (n.as_i64(), n.as_u64(), n.as_f64()) {
        (Some(i), _, _) => {
            let _ = write!(out, "{i}");
        }
        (None, Some(u), _) => {
            let _ = write!(out, "{u}");
        }
        (None, None, Some(f)) => write_java_double(f, out),
        _ => {
            let _ = write!(out, "{n}");
        }
    }
}

fn key_order(a: &str, b: &str) -> std::cmp::Ordering {
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    match (digits(a), digits(b)) {
        (true, true) => a.len().cmp(&b.len()).then_with(|| a.cmp(b)),
        (true, false) => std::cmp::Ordering::Less,
        (false, true) => std::cmp::Ordering::Greater,
        (false, false) => a.cmp(b),
    }
}

fn pad(out: &mut String, level: usize) {
    for _ in 0..level {
        out.push_str("    ");
    }
}

fn write(value: &Value, level: usize, out: &mut String) {
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Number(n) => write_number(n, out),
        Value::String(s) => write_json_string(s, out),
        Value::Array(items) if items.is_empty() => out.push_str("[]"),
        Value::Object(map) if map.is_empty() => out.push_str("{}"),
        Value::Array(items) => {
            out.push_str("[\n");
            for (i, item) in items.iter().enumerate() {
                pad(out, level + 1);
                write(item, level + 1, out);
                out.push_str(if i + 1 < items.len() { ",\n" } else { "\n" });
            }
            pad(out, level);
            out.push(']');
        }
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort_by(|a, b| key_order(a, b));
            out.push_str("{\n");
            for (i, key) in keys.iter().enumerate() {
                pad(out, level + 1);
                write_json_string(key, out);
                out.push_str(" : ");
                write(&map[key.as_str()], level + 1, out);
                out.push_str(if i + 1 < keys.len() { ",\n" } else { "\n" });
            }
            pad(out, level);
            out.push('}');
        }
    }
}

#[must_use]
pub fn render(value: &Value) -> String {
    let mut out = String::new();
    write(value, 0, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn scalars_render_like_typesafe_json() {
        assert_eq!(render(&json!("UI_LOGIN")), "\"UI_LOGIN\"");
        assert_eq!(render(&json!(4599)), "4599");
        assert_eq!(render(&json!(12.0)), "12.0");
        assert_eq!(render(&json!(0.8)), "0.8");
        assert_eq!(render(&json!(true)), "true");
        assert_eq!(render(&json!("D:\\x \"q\"\n")), "\"D:\\\\x \\\"q\\\"\\n\"");
    }

    #[test]
    fn java_double_uses_scientific_outside_range() {
        assert_eq!(java_double(1e7), "1.0E7");
        assert_eq!(java_double(1.5e-5), "1.5E-5");
        assert_eq!(java_double(123.25), "123.25");
    }

    #[test]
    fn objects_sort_keys_and_indent_four_spaces() {
        let v = json!({"b": [1, 2], "a": {}, "10": "x", "9": "y"});
        assert_eq!(
            render(&v),
            "{\n    \"9\" : \"y\",\n    \"10\" : \"x\",\n    \"a\" : {},\n    \"b\" : [\n        1,\n        2\n    ]\n}"
        );
    }
}
