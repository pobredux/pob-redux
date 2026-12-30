/// The thousands separator and the decimal mark.
pub type Separators = (&'static str, &'static str);
pub const SEPARATORS: &[Separators] = &[(",", "."), (".", ","), ("", "."), ("", ","), (" ", "."), (" ", ","), ("'", ".")];

/// PoB's `formatNumSep(tostring(round(value, decimals)))`.
pub fn rounded(value: f64, decimals: i32, separators: Separators) -> Option<String> {
    if value == f64::INFINITY {
        return Some("inf".into());
    }
    let scale = 10f64.powi(decimals);
    let value = (value * scale + 0.5).floor() / scale;
    if !value.is_finite() || value.abs() >= 1e14 {
        return None;
    }
    // Lua writes numbers with 14 significant digits.
    let whole_digits = value.abs().max(1.0).log10().floor() as usize + 1;
    let text = format!("{:.*}", 14 - whole_digits.min(14), value.abs());
    let text = if text.contains('.') { text.trim_end_matches('0').trim_end_matches('.') } else { &text };
    let (whole, fraction) = text.split_once('.').unwrap_or((text, ""));
    let mut out = String::from(if value < 0.0 { "-" } else { "" });
    push_grouped(&mut out, whole, separators.0);
    if !fraction.is_empty() {
        out.push_str(separators.1);
        out.push_str(fraction);
    }
    Some(out)
}

pub fn push_grouped(out: &mut String, whole: &str, separator: &str) {
    for (at, digit) in whole.chars().enumerate() {
        if at > 0 && (whole.len() - at).is_multiple_of(3) {
            out.push_str(separator);
        }
        out.push(digit);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_numbers_like_pob() {
        let comma = (",", ".");
        assert_eq!(rounded(1234567.891, 2, comma).as_deref(), Some("1,234,567.89"));
        assert_eq!(rounded(-1234.5, 0, comma).as_deref(), Some("-1,234"));
        assert_eq!(rounded(12.0, 2, comma).as_deref(), Some("12"));
        assert_eq!(rounded(0.1 + 0.2, 2, comma).as_deref(), Some("0.3"));
        assert_eq!(rounded(-0.2, 0, comma).as_deref(), Some("0"));
        assert_eq!(rounded(1234.5, 1, (".", ",")).as_deref(), Some("1.234,5"));
        assert_eq!(rounded(f64::NAN, 0, comma), None);
    }
}
