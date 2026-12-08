#[must_use]
pub fn java_double_to_string(value: f64) -> String {
    if value.is_nan() {
        return "NaN".to_owned();
    }
    if value.is_infinite() {
        return if value > 0.0 { "Infinity" } else { "-Infinity" }.to_owned();
    }
    if value == 0.0 {
        return if value.is_sign_negative() {
            "-0.0"
        } else {
            "0.0"
        }
        .to_owned();
    }
    let scientific = format!("{value:e}");
    format_scientific(&scientific)
}

#[must_use]
pub fn java_float_to_string(value: f32) -> String {
    if value.is_nan() {
        return "NaN".to_owned();
    }
    if value.is_infinite() {
        return if value > 0.0 { "Infinity" } else { "-Infinity" }.to_owned();
    }
    if value == 0.0 {
        return if value.is_sign_negative() {
            "-0.0"
        } else {
            "0.0"
        }
        .to_owned();
    }
    let scientific = format!("{value:e}");
    format_scientific(&scientific)
}

fn format_scientific(scientific: &str) -> String {
    let (mantissa, exponent) = scientific.split_once('e').unwrap_or((scientific, "0"));
    let exponent: i32 = exponent.parse().unwrap_or(0);
    let negative = mantissa.starts_with('-');
    let mantissa = mantissa.trim_start_matches('-');
    let digits: String = mantissa.chars().filter(|c| *c != '.').collect();
    let mut out = String::new();
    if negative {
        out.push('-');
    }
    if (-3..7).contains(&exponent) {
        let point = exponent + 1;
        if point <= 0 {
            out.push_str("0.");
            for _ in 0..-point {
                out.push('0');
            }
            out.push_str(&digits);
        } else if usize::try_from(point).is_ok_and(|point| point >= digits.len()) {
            let point = usize::try_from(point).unwrap_or(0);
            out.push_str(&digits);
            for _ in digits.len()..point {
                out.push('0');
            }
            out.push_str(".0");
        } else {
            let point = usize::try_from(point).unwrap_or(0);
            out.push_str(&digits[..point]);
            out.push('.');
            out.push_str(&digits[point..]);
        }
    } else {
        out.push_str(&digits[..1]);
        out.push('.');
        if digits.len() > 1 {
            out.push_str(&digits[1..]);
        } else {
            out.push('0');
        }
        out.push('E');
        out.push_str(&exponent.to_string());
    }
    out
}

#[must_use]
pub fn to_int(value: f64) -> i32 {
    if value.is_nan() {
        return 0;
    }
    if value == f64::INFINITY {
        return i32::MAX;
    }
    if value == f64::NEG_INFINITY {
        return i32::MIN;
    }
    if value >= 2_147_483_647.0 {
        return i32::MAX;
    }
    if value <= -2_147_483_648.0 {
        return i32::MIN;
    }
    #[expect(clippy::cast_possible_truncation)]
    {
        value as i32
    }
}

#[must_use]
pub fn is_zero(value: f64) -> bool {
    value.to_bits() << 1 == 0
}

#[must_use]
pub fn is_one(value: f64) -> bool {
    value.to_bits() == 1_f64.to_bits()
}

#[must_use]
pub fn decimal_format_0_1(value: f64) -> String {
    if value.is_nan() {
        return "NaN".to_owned();
    }
    if value.is_infinite() {
        return if value > 0.0 { "∞" } else { "-∞" }.to_owned();
    }
    if value == 0.0 {
        return if value.is_sign_negative() { "-0" } else { "0" }.to_owned();
    }
    let rounded = format!("{value:.1}");
    if let Some(stripped) = rounded.strip_suffix(".0") {
        stripped.to_owned()
    } else {
        rounded
    }
}
