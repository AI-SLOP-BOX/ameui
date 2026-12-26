use serde::{Deserialize, Serialize};

/// Semantic keyboard/input hint for single-line text fields.
///
/// Maps cleanly to Android `android.text.InputType`, iOS `UIKeyboardType`,
/// HTML `<input type>`, and desktop `winit::window::ImePurpose`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InputHint {
    #[default]
    Normal,
    Email,
    Url,
    Number,
    Tel,
    Search,
    Password,
}

impl InputHint {
    /// Parses a case-insensitive semantic input hint string.
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "normal" | "text" | "default" => Some(Self::Normal),
            "email" | "email_address" => Some(Self::Email),
            "url" | "uri" => Some(Self::Url),
            "number" | "numeric" | "digits" => Some(Self::Number),
            "tel" | "phone" | "telephone" => Some(Self::Tel),
            "search" => Some(Self::Search),
            "password" => Some(Self::Password),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Email => "email",
            Self::Url => "url",
            Self::Number => "number",
            Self::Tel => "tel",
            Self::Search => "search",
            Self::Password => "password",
        }
    }

    /// Maps to Android `android.text.InputType` bitmask constants.
    ///
    /// - `TYPE_CLASS_TEXT` = `0x0000_0001`
    /// - `TYPE_CLASS_NUMBER` = `0x0000_0002`
    /// - `TYPE_CLASS_PHONE` = `0x0000_0003`
    /// - `TYPE_TEXT_VARIATION_URI` = `0x0000_0010`
    /// - `TYPE_TEXT_VARIATION_EMAIL_ADDRESS` = `0x0000_0020`
    /// - `TYPE_TEXT_VARIATION_PASSWORD` = `0x0000_0080`
    pub const fn android_input_type(self) -> u32 {
        match self {
            Self::Normal | Self::Search => 0x0000_0001,
            Self::Url => 0x0000_0001 | 0x0000_0010,
            Self::Email => 0x0000_0001 | 0x0000_0020,
            Self::Number => 0x0000_0002,
            Self::Tel => 0x0000_0003,
            Self::Password => 0x0000_0001 | 0x0000_0080,
        }
    }

    /// Maps to the iOS `UIKeyboardType` enum case name.
    pub const fn ios_keyboard_type(self) -> &'static str {
        match self {
            Self::Normal | Self::Password => "default",
            Self::Email => "emailAddress",
            Self::Url => "URL",
            Self::Number => "numberPad",
            Self::Tel => "phonePad",
            Self::Search => "webSearch",
        }
    }

    /// Maps to the HTML `<input type="...">` attribute value.
    pub const fn html_input_type(self) -> &'static str {
        match self {
            Self::Normal => "text",
            Self::Email => "email",
            Self::Url => "url",
            Self::Number => "number",
            Self::Tel => "tel",
            Self::Search => "search",
            Self::Password => "password",
        }
    }

    /// Maps to `winit::window::ImePurpose` for desktop/winit hosts.
    pub const fn ime_purpose(self) -> winit::window::ImePurpose {
        match self {
            Self::Password => winit::window::ImePurpose::Password,
            Self::Normal | Self::Email | Self::Url | Self::Number | Self::Tel | Self::Search => {
                winit::window::ImePurpose::Normal
            }
        }
    }
}

/// Optional Autofill hint metadata for Android/iOS password managers and browsers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AutofillHint {
    Username,
    Password,
    NewPassword,
    Email,
    Tel,
    OneTimeCode,
    Name,
    StreetAddress,
    PostalCode,
    CreditCardNumber,
}

impl AutofillHint {
    /// Parses a case-insensitive autofill hint name.
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "username" => Some(Self::Username),
            "password" | "current-password" | "current_password" => Some(Self::Password),
            "new-password" | "new_password" | "newpassword" => Some(Self::NewPassword),
            "email" | "emailaddress" | "email_address" => Some(Self::Email),
            "tel" | "phone" | "phonenumber" | "phone_number" => Some(Self::Tel),
            "one-time-code" | "one_time_code" | "otp" | "smsotpcode" => Some(Self::OneTimeCode),
            "name" | "personname" | "person_name" => Some(Self::Name),
            "street-address" | "street_address" | "postaladdress" => Some(Self::StreetAddress),
            "postal-code" | "postal_code" | "postalcode" => Some(Self::PostalCode),
            "cc-number" | "credit_card_number" | "creditcardnumber" => Some(Self::CreditCardNumber),
            _ => None,
        }
    }

    /// Maps to Android `View.AUTOFILL_HINT_*` / `androidx.autofill.HintConstants`.
    pub const fn android_hint(self) -> &'static str {
        match self {
            Self::Username => "username",
            Self::Password => "password",
            Self::NewPassword => "newPassword",
            Self::Email => "emailAddress",
            Self::Tel => "phoneNumber",
            Self::OneTimeCode => "smsOTPCode",
            Self::Name => "personName",
            Self::StreetAddress => "postalAddress",
            Self::PostalCode => "postalCode",
            Self::CreditCardNumber => "creditCardNumber",
        }
    }

    /// Maps to iOS `UITextContentType` string identifier.
    pub const fn ios_content_type(self) -> &'static str {
        match self {
            Self::Username => "username",
            Self::Password => "password",
            Self::NewPassword => "newPassword",
            Self::Email => "emailAddress",
            Self::Tel => "telephoneNumber",
            Self::OneTimeCode => "oneTimeCode",
            Self::Name => "name",
            Self::StreetAddress => "fullStreetAddress",
            Self::PostalCode => "postalCode",
            Self::CreditCardNumber => "creditCardNumber",
        }
    }

    /// Maps to the HTML `autocomplete` attribute value.
    pub const fn html_autocomplete(self) -> &'static str {
        match self {
            Self::Username => "username",
            Self::Password => "current-password",
            Self::NewPassword => "new-password",
            Self::Email => "email",
            Self::Tel => "tel",
            Self::OneTimeCode => "one-time-code",
            Self::Name => "name",
            Self::StreetAddress => "street-address",
            Self::PostalCode => "postal-code",
            Self::CreditCardNumber => "cc-number",
        }
    }
}

/// Combined IME keyboard and Autofill metadata for a focused text input.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct InputHints {
    pub input_hint: InputHint,
    pub autofill: Option<AutofillHint>,
}

impl InputHints {
    pub const fn new(input_hint: InputHint) -> Self {
        Self {
            input_hint,
            autofill: None,
        }
    }

    pub const fn with_autofill(mut self, autofill: AutofillHint) -> Self {
        self.autofill = Some(autofill);
        self
    }

    pub const fn android_input_type(self) -> u32 {
        self.input_hint.android_input_type()
    }

    pub const fn android_autofill_hint(self) -> Option<&'static str> {
        match self.autofill {
            Some(hint) => Some(hint.android_hint()),
            None => None,
        }
    }

    /// Forwards to [`InputHint::ios_keyboard_type`].
    #[must_use]
    pub const fn ios_keyboard_type(self) -> &'static str {
        self.input_hint.ios_keyboard_type()
    }

    /// Forwards to [`InputHint::html_input_type`].
    #[must_use]
    pub const fn html_input_type(self) -> &'static str {
        self.input_hint.html_input_type()
    }

    /// Forwards to [`InputHint::ime_purpose`].
    #[must_use]
    pub const fn ime_purpose(self) -> winit::window::ImePurpose {
        self.input_hint.ime_purpose()
    }

    /// Maps the optional autofill hint to iOS `UITextContentType`.
    #[must_use]
    pub const fn ios_content_type(self) -> Option<&'static str> {
        match self.autofill {
            Some(hint) => Some(hint.ios_content_type()),
            None => None,
        }
    }

    /// Maps the optional autofill hint to HTML `autocomplete`.
    #[must_use]
    pub const fn html_autocomplete(self) -> Option<&'static str> {
        match self.autofill {
            Some(hint) => Some(hint.html_autocomplete()),
            None => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{AutofillHint, InputHint, InputHints};

    #[test]
    fn input_hint_parses_and_maps_to_platform_constants() {
        assert_eq!(InputHint::parse(" EMAIL "), Some(InputHint::Email));
        assert_eq!(InputHint::parse("uri"), Some(InputHint::Url));
        assert_eq!(InputHint::parse("numeric"), Some(InputHint::Number));
        assert_eq!(InputHint::parse("phone"), Some(InputHint::Tel));
        assert_eq!(InputHint::parse("search"), Some(InputHint::Search));
        assert_eq!(InputHint::parse("password"), Some(InputHint::Password));
        assert_eq!(InputHint::parse("unknown"), None);

        assert_eq!(InputHint::Email.android_input_type(), 0x21);
        assert_eq!(InputHint::Url.android_input_type(), 0x11);
        assert_eq!(InputHint::Number.android_input_type(), 0x02);
        assert_eq!(InputHint::Tel.android_input_type(), 0x03);
        assert_eq!(InputHint::Password.android_input_type(), 0x81);

        assert_eq!(InputHint::Email.ios_keyboard_type(), "emailAddress");
        assert_eq!(InputHint::Url.ios_keyboard_type(), "URL");
        assert_eq!(InputHint::Number.ios_keyboard_type(), "numberPad");
        assert_eq!(InputHint::Tel.ios_keyboard_type(), "phonePad");
        assert_eq!(InputHint::Search.ios_keyboard_type(), "webSearch");

        assert_eq!(
            InputHint::Password.ime_purpose(),
            winit::window::ImePurpose::Password
        );
        assert_eq!(
            InputHint::Email.ime_purpose(),
            winit::window::ImePurpose::Normal
        );
    }

    #[test]
    fn autofill_hint_parses_and_maps_to_android_ios_html() {
        assert_eq!(
            AutofillHint::parse("current-password"),
            Some(AutofillHint::Password)
        );
        assert_eq!(
            AutofillHint::parse("one-time-code"),
            Some(AutofillHint::OneTimeCode)
        );
        assert_eq!(AutofillHint::Email.android_hint(), "emailAddress");
        assert_eq!(AutofillHint::OneTimeCode.android_hint(), "smsOTPCode");
        assert_eq!(AutofillHint::OneTimeCode.ios_content_type(), "oneTimeCode");
        assert_eq!(
            AutofillHint::Password.html_autocomplete(),
            "current-password"
        );

        let hints = InputHints::new(InputHint::Email).with_autofill(AutofillHint::Email);
        assert_eq!(hints.android_input_type(), 0x21);
        assert_eq!(hints.android_autofill_hint(), Some("emailAddress"));
        assert_eq!(hints.ios_keyboard_type(), "emailAddress");
        assert_eq!(hints.html_input_type(), "email");
        assert_eq!(hints.ime_purpose(), winit::window::ImePurpose::Normal);
        assert_eq!(hints.ios_content_type(), Some("emailAddress"));
        assert_eq!(hints.html_autocomplete(), Some("email"));
        assert_eq!(InputHints::new(InputHint::Search).ios_content_type(), None);
        assert_eq!(InputHints::new(InputHint::Search).html_autocomplete(), None);
    }
}
