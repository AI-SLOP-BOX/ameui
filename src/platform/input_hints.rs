//! Semantic text input hints and mobile autofill metadata contract (#821).

/// Semantic soft-keyboard hint for `TextField` controls.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum InputHint {
    #[default]
    Text,
    Email,
    Url,
    Number,
    Tel,
    Search,
    Password,
}

impl InputHint {
    /// Parses a DSL hint string into an [`InputHint`].
    #[must_use]
    pub fn from_dsl(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "email" => Self::Email,
            "url" | "uri" => Self::Url,
            "number" | "numeric" => Self::Number,
            "tel" | "phone" => Self::Tel,
            "search" => Self::Search,
            "password" => Self::Password,
            _ => Self::Text,
        }
    }

    /// Returns whether text input should be masked by default.
    #[must_use]
    pub const fn is_sensitive(self) -> bool {
        matches!(self, Self::Password)
    }
}

/// Credential / autofill hint exposed to Android Autofill and iOS AutoFill bridges.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AutofillHint {
    #[default]
    None,
    Username,
    Password,
    NewPassword,
    Email,
    Phone,
    OneTimeCode,
}

impl AutofillHint {
    /// Returns the Android `View.AUTOFILL_HINT_*` token when applicable.
    #[must_use]
    pub const fn android_hint(self) -> Option<&'static str> {
        match self {
            Self::None => None,
            Self::Username => Some("username"),
            Self::Password | Self::NewPassword => Some("password"),
            Self::Email => Some("emailAddress"),
            Self::Phone => Some("phone"),
            Self::OneTimeCode => Some("smsOTPCode"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_dsl_hints_and_maps_autofill_tokens() {
        assert_eq!(InputHint::from_dsl("EMAIL"), InputHint::Email);
        assert_eq!(InputHint::from_dsl("uri"), InputHint::Url);
        assert_eq!(InputHint::from_dsl("numeric"), InputHint::Number);
        assert_eq!(InputHint::from_dsl("phone"), InputHint::Tel);
        assert!(InputHint::from_dsl("password").is_sensitive());
        assert!(!InputHint::from_dsl("search").is_sensitive());
        assert_eq!(AutofillHint::Email.android_hint(), Some("emailAddress"));
        assert_eq!(AutofillHint::OneTimeCode.android_hint(), Some("smsOTPCode"));
        assert_eq!(AutofillHint::None.android_hint(), None);
    }
}
