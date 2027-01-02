//! Accessible time-of-day picker model (#1226).

/// Hour display convention for [`TimeOfDay`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ClockFormat {
    #[default]
    Hour24,
    Hour12,
}

/// Validated wall-clock time-of-day value (`0..=23`, `0..=59`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TimeOfDay {
    pub hour: u8,
    pub minute: u8,
}

impl TimeOfDay {
    pub fn new(hour: u8, minute: u8) -> Self {
        Self {
            hour: hour.min(23),
            minute: minute.min(59),
        }
    }

    /// Parses `"HH:MM"` strictly (`00..=23`, `00..=59`).
    pub fn parse_hh_mm(input: &str) -> Option<Self> {
        let (h, m) = input.trim().split_once(':')?;
        if h.len() != 2 || m.len() != 2 {
            return None;
        }
        if !h.bytes().all(|b| b.is_ascii_digit()) || !m.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let hour: u8 = h.parse().ok()?;
        let minute: u8 = m.parse().ok()?;
        if hour > 23 || minute > 59 {
            return None;
        }
        Some(Self { hour, minute })
    }

    /// Steps the hour with wrap-around across midnight.
    pub fn step_hour(self, delta: i8) -> Self {
        let next = (i16::from(self.hour) + i16::from(delta)).rem_euclid(24) as u8;
        Self {
            hour: next,
            minute: self.minute,
        }
    }

    /// Steps the minute with wrap-around (carrying into the hour).
    pub fn step_minute(self, delta: i8) -> Self {
        let total = (i16::from(self.hour) * 60 + i16::from(self.minute) + i16::from(delta))
            .rem_euclid(24 * 60);
        Self {
            hour: (total / 60) as u8,
            minute: (total % 60) as u8,
        }
    }

    /// Formats the time using `format` for display and screen-reader announcements.
    pub fn format(self, format: ClockFormat) -> String {
        match format {
            ClockFormat::Hour24 => format!("{:02}:{:02}", self.hour, self.minute),
            ClockFormat::Hour12 => {
                let (period, h12) = if self.hour == 0 {
                    ("AM", 12)
                } else if self.hour < 12 {
                    ("AM", self.hour)
                } else if self.hour == 12 {
                    ("PM", 12)
                } else {
                    ("PM", self.hour - 12)
                };
                format!("{h12}:{:02} {period}", self.minute)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_clamps_steps_and_formats_time_of_day() {
        assert_eq!(TimeOfDay::new(99, 99), TimeOfDay::new(23, 59));
        let t = TimeOfDay::parse_hh_mm("00:05").unwrap();
        assert_eq!(t.format(ClockFormat::Hour24), "00:05");
        assert_eq!(t.format(ClockFormat::Hour12), "12:05 AM");
        assert_eq!(t.step_minute(-10), TimeOfDay::new(23, 55));
        assert_eq!(t.step_hour(-1), TimeOfDay::new(23, 5));
        assert_eq!(
            TimeOfDay::new(13, 30).format(ClockFormat::Hour12),
            "1:30 PM"
        );
        assert!(TimeOfDay::parse_hh_mm("24:00").is_none());
        assert!(TimeOfDay::parse_hh_mm("12:60").is_none());
        assert!(TimeOfDay::parse_hh_mm("+1:05").is_none());
        assert!(TimeOfDay::parse_hh_mm("00:+5").is_none());
        assert!(TimeOfDay::parse_hh_mm("+0:+0").is_none());
    }
}
