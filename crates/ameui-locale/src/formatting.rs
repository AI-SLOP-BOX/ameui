use super::Locale;

/// Formats a number with fixed fractional precision and optional thousands
/// separators. Uses Latin digits and falls back to English separators.
/// Halfway values round away from zero, and a value that rounds to zero never
/// keeps a negative sign.
pub fn format_number(locale: &Locale, value: f64, grouping: bool, decimals: u8) -> String {
    if !value.is_finite() {
        return value.to_string();
    }
    let (decimal, separator) = match (locale.language(), locale.region()) {
        ("de", Some("CH" | "LI")) => ('.', '’'),
        ("fr", Some("CA")) | ("pt", Some("PT")) | ("ru", _) => (',', '\u{00a0}'),
        ("fr", _) => (',', '\u{202f}'),
        ("de" | "es" | "it" | "pt", _) => (',', '.'),
        _ => ('.', ','),
    };
    let magnitude = value.abs();
    let scale = 10f64.powi(i32::from(decimals));
    let rounded = if scale.is_finite() && (magnitude * scale).is_finite() {
        (magnitude * scale).round() / scale
    } else {
        magnitude
    };
    let rounded = format!("{rounded:.precision$}", precision = usize::from(decimals));
    let (whole, fraction) = rounded
        .split_once('.')
        .map_or((rounded.as_str(), None), |(whole, fraction)| {
            (whole, Some(fraction))
        });
    let rounds_to_zero = whole.bytes().all(|digit| digit == b'0')
        && fraction.is_none_or(|fraction| fraction.bytes().all(|digit| digit == b'0'));
    let negative = value.is_sign_negative() && !rounds_to_zero;
    let mut result = String::with_capacity(rounded.len() + usize::from(negative));
    if negative {
        result.push('-');
    }
    for (index, digit) in whole.bytes().enumerate() {
        if grouping && index > 0 && (whole.len() - index).is_multiple_of(3) {
            result.push(separator);
        }
        result.push(char::from(digit));
    }
    if let Some(fraction) = fraction {
        result.push(decimal);
        result.push_str(fraction);
    }
    result
}

/// A local Gregorian date and time supplied after any timezone conversion.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LocalDateTime {
    pub year: u16,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
}

/// Formats a numeric date and time to minute precision. Invalid calendar
/// dates and clock times return None. Unknown locales use US English.
pub fn format_date_time(locale: &Locale, local: LocalDateTime) -> Option<String> {
    let LocalDateTime {
        year,
        month,
        day,
        hour,
        minute,
    } = local;
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400)) => {
            29
        }
        2 => 28,
        _ => return None,
    };
    if year == 0 || day == 0 || day > days || hour > 23 || minute > 59 {
        return None;
    }
    let date_time = match (locale.language(), locale.region()) {
        ("ja" | "zh", _) => format!("{year:04}/{month:02}/{day:02} {hour:02}:{minute:02}"),
        ("ko", _) => format!("{year:04}. {month}. {day}. {hour:02}:{minute:02}"),
        ("de" | "ru", _) => format!("{day:02}.{month:02}.{year:04} {hour:02}:{minute:02}"),
        ("en" | "fr", Some("CA")) => {
            format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}")
        }
        ("fr" | "es" | "it" | "pt", _) | ("en", Some("GB" | "AU" | "NZ" | "IE")) => {
            format!("{day:02}/{month:02}/{year:04} {hour:02}:{minute:02}")
        }
        _ => {
            let period = if hour < 12 { "AM" } else { "PM" };
            let hour = (hour + 11) % 12 + 1;
            format!("{month}/{day}/{year:04} {hour}:{minute:02} {period}")
        }
    };
    Some(date_time)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_the_same_values_in_japanese_german_and_english() {
        let local = LocalDateTime {
            year: 2026,
            month: 12,
            day: 1,
            hour: 16,
            minute: 5,
        };
        for (tag, number, date) in [
            ("ja-JP", "1,234.5", "2026/12/01 16:05"),
            ("de-DE", "1.234,5", "01.12.2026 16:05"),
            ("en-US", "1,234.5", "12/1/2026 4:05 PM"),
            ("en-GB", "1,234.5", "01/12/2026 16:05"),
        ] {
            let locale = Locale::parse(tag).unwrap();
            assert_eq!(format_number(&locale, 1234.5, true, 1), number);
            assert_eq!(format_date_time(&locale, local).as_deref(), Some(date));
        }
    }

    #[test]
    fn rounds_half_away_from_zero_and_never_signs_rounded_zero() {
        let en = Locale::parse("en").unwrap();
        assert_eq!(format_number(&en, 2.5, false, 0), "3");
        assert_eq!(format_number(&en, -2.5, false, 0), "-3");
        assert_eq!(format_number(&en, 0.5, false, 0), "1");
        assert_eq!(format_number(&en, -0.001, false, 2), "0.00");
        assert_eq!(format_number(&en, -0.0, true, 0), "0");
        assert_eq!(format_number(&en, -0.5, false, 1), "-0.5");
        assert_eq!(format_number(&en, -0.04, false, 1), "0.0");
        assert_eq!(format_number(&en, -0.999, false, 2), "-1.00");
    }

    #[test]
    fn grouping_and_calendar_boundaries() {
        let fr = Locale::parse("fr").unwrap();
        assert_eq!(format_number(&fr, -9999.996, true, 2), "-10\u{202f}000,00");
        assert_eq!(format_number(&fr, -9999.996, false, 2), "-10000,00");

        let en = Locale::parse("en").unwrap();
        let midnight = LocalDateTime {
            year: 2024,
            month: 2,
            day: 29,
            hour: 0,
            minute: 0,
        };
        assert_eq!(
            format_date_time(&en, midnight).as_deref(),
            Some("2/29/2024 12:00 AM")
        );
        assert_eq!(
            format_date_time(
                &en,
                LocalDateTime {
                    year: 2100,
                    ..midnight
                }
            ),
            None
        );
    }
}
