pub fn to_number(text: &str) -> Option<f64> {
    let t = text.trim_matches([' ', '\t', '\n', '\r', '\x0b', '\x0c']);
    let digits = t.strip_prefix(['+', '-']).unwrap_or(t);
    if let Some(hex) = digits.strip_prefix("0x").or_else(|| digits.strip_prefix("0X")) {
        let value = i64::from_str_radix(hex, 16).ok()? as f64;
        return Some(if t.starts_with('-') { -value } else { value });
    }
    if !digits.starts_with(|c: char| c.is_ascii_digit() || c == '.') {
        return None;
    }
    t.strip_prefix('+').unwrap_or(t).parse().ok()
}

pub fn text(value: f64) -> String {
    if value == value.trunc() && value.abs() < 1e14 {
        return if value == 0.0 && value.is_sign_negative() { "-0".into() } else { format!("{}", value as i64) };
    }
    if !value.is_finite() {
        return if value.is_nan() { "nan".into() } else if value > 0.0 { "inf".into() } else { "-inf".into() };
    }
    let exp_form = format!("{:.13e}", value);
    let (mantissa, exp) = exp_form.split_once('e').unwrap_or((&exp_form, "0"));
    let exp: i32 = exp.parse().unwrap_or(0);
    if !(-4..14).contains(&exp) {
        let mantissa = trim_zeros(mantissa);
        let sign = if exp < 0 { '-' } else { '+' };
        return format!("{mantissa}e{sign}{:02}", exp.abs());
    }
    let decimals = (13 - exp).max(0) as usize;
    trim_zeros(&format!("{value:.decimals$}")).to_string()
}

fn trim_zeros(text: &str) -> &str {
    if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.')
    } else {
        text
    }
}

pub fn round(value: f64) -> f64 {
    (value + 0.5).floor()
}

pub fn round_to(value: f64, places: i32) -> f64 {
    let factor = 10f64.powi(places);
    (value * factor + 0.5).floor() / factor
}

pub fn round_symmetric(value: f64, places: i32) -> f64 {
    let factor = 10f64.powi(places);
    if value >= 0.0 {
        (value * factor + 0.5).floor() / factor
    } else {
        (value * factor - 0.5).ceil() / factor
    }
}

pub fn floor_symmetric(value: f64, places: i32) -> f64 {
    let factor = 10f64.powi(places);
    (value * factor).trunc() / factor
}

pub fn always_positive_round(value: f64, places: i32) -> f64 {
    let factor = 10f64.powi(places);
    (value * factor + 0.5).trunc() / factor
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prints_like_lua() {
        assert_eq!(text(0.1 + 0.2), "0.3");
        assert_eq!(text(3.0), "3");
        assert_eq!(text(1.0 / 3.0), "0.33333333333333");
        assert_eq!(text(1e15), "1e+15");
        assert_eq!(text(0.00001), "1e-05");
    }

    #[test]
    fn reads_like_lua() {
        assert_eq!(to_number(" 12.5 "), Some(12.5));
        assert_eq!(to_number("+3"), Some(3.0));
        assert_eq!(to_number("abc"), None);
        assert_eq!(to_number("5."), Some(5.0));
    }
}
