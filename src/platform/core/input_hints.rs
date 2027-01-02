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

/// Per-field autocorrection preference for mobile/web text inputs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AutocorrectionPolicy {
    #[default]
    Default,
    Enabled,
    Disabled,
}

/// Per-field autocapitalization preference for mobile/web text inputs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CapitalizationPolicy {
    #[default]
    None,
    Sentences,
    Words,
    Characters,
}

/// Per-field spellcheck preference for text inputs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpellcheckPolicy {
    #[default]
    Default,
    Enabled,
    Disabled,
}

/// Typed writing-assistance policy attached to a text input field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub struct TextInputPolicy {
    pub autocorrection: AutocorrectionPolicy,
    pub capitalization: CapitalizationPolicy,
    pub spellcheck: SpellcheckPolicy,
}

impl TextInputPolicy {
    /// Strict policy for secure/sensitive inputs (password, OTP, codes).
    #[must_use]
    pub const fn disabled() -> Self {
        Self {
            autocorrection: AutocorrectionPolicy::Disabled,
            capitalization: CapitalizationPolicy::None,
            spellcheck: SpellcheckPolicy::Disabled,
        }
    }

    /// Returns platform-appropriate defaults for an [`InputHint`].
    #[must_use]
    pub const fn for_hint(hint: InputHint) -> Self {
        match hint {
            InputHint::Normal => Self {
                autocorrection: AutocorrectionPolicy::Default,
                capitalization: CapitalizationPolicy::Sentences,
                spellcheck: SpellcheckPolicy::Default,
            },
            InputHint::Email
            | InputHint::Url
            | InputHint::Number
            | InputHint::Tel
            | InputHint::Search
            | InputHint::Password => Self::disabled(),
        }
    }

    /// Android `android.text.InputType` text flags for this policy.
    #[must_use]
    pub const fn android_text_flags(self) -> u32 {
        let mut flags = 0_u32;
        if matches!(self.autocorrection, AutocorrectionPolicy::Enabled) {
            flags |= 0x0000_8000; // TYPE_TEXT_FLAG_AUTO_CORRECT
        }
        if matches!(self.autocorrection, AutocorrectionPolicy::Disabled)
            && matches!(self.spellcheck, SpellcheckPolicy::Disabled)
        {
            flags |= 0x0008_0000; // TYPE_TEXT_FLAG_NO_SUGGESTIONS
        }
        flags |= match self.capitalization {
            CapitalizationPolicy::None => 0,
            CapitalizationPolicy::Characters => 0x0000_1000, // TYPE_TEXT_FLAG_CAP_CHARACTERS
            CapitalizationPolicy::Words => 0x0000_2000,      // TYPE_TEXT_FLAG_CAP_WORDS
            CapitalizationPolicy::Sentences => 0x0000_4000,  // TYPE_TEXT_FLAG_CAP_SENTENCES
        };
        flags
    }

    /// iOS `UITextAutocorrectionType` case name.
    #[must_use]
    pub const fn ios_autocorrection_type(self) -> &'static str {
        match self.autocorrection {
            AutocorrectionPolicy::Default => "default",
            AutocorrectionPolicy::Enabled => "yes",
            AutocorrectionPolicy::Disabled => "no",
        }
    }

    /// iOS `UITextAutocapitalizationType` case name.
    #[must_use]
    pub const fn ios_autocapitalization_type(self) -> &'static str {
        match self.capitalization {
            CapitalizationPolicy::None => "none",
            CapitalizationPolicy::Sentences => "sentences",
            CapitalizationPolicy::Words => "words",
            CapitalizationPolicy::Characters => "allCharacters",
        }
    }

    /// iOS `UITextSpellCheckingType` case name.
    #[must_use]
    pub const fn ios_spell_checking_type(self) -> &'static str {
        match self.spellcheck {
            SpellcheckPolicy::Default => "default",
            SpellcheckPolicy::Enabled => "yes",
            SpellcheckPolicy::Disabled => "no",
        }
    }

    /// HTML `autocorrect` attribute value.
    #[must_use]
    pub const fn html_autocorrect(self) -> &'static str {
        match self.autocorrection {
            AutocorrectionPolicy::Disabled => "off",
            AutocorrectionPolicy::Default | AutocorrectionPolicy::Enabled => "on",
        }
    }

    /// HTML `autocapitalize` attribute value.
    #[must_use]
    pub const fn html_autocapitalize(self) -> &'static str {
        match self.capitalization {
            CapitalizationPolicy::None => "none",
            CapitalizationPolicy::Sentences => "sentences",
            CapitalizationPolicy::Words => "words",
            CapitalizationPolicy::Characters => "characters",
        }
    }

    /// HTML `spellcheck` attribute value.
    #[must_use]
    pub const fn html_spellcheck(self) -> &'static str {
        match self.spellcheck {
            SpellcheckPolicy::Disabled => "false",
            SpellcheckPolicy::Default | SpellcheckPolicy::Enabled => "true",
        }
    }
}

/// Soft-keyboard return/editor action independent of hardware Enter (#1316).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImeAction {
    #[default]
    Default,
    Next,
    Done,
    Search,
    Send,
    Go,
}

impl ImeAction {
    /// Parses a case-insensitive editor action string.
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "default" | "return" | "enter" => Some(Self::Default),
            "next" => Some(Self::Next),
            "done" => Some(Self::Done),
            "search" => Some(Self::Search),
            "send" => Some(Self::Send),
            "go" => Some(Self::Go),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Next => "next",
            Self::Done => "done",
            Self::Search => "search",
            Self::Send => "send",
            Self::Go => "go",
        }
    }

    /// Maps to Android `android.view.inputmethod.EditorInfo.IME_ACTION_*`.
    #[must_use]
    pub const fn android_ime_action(self) -> u32 {
        match self {
            Self::Default => 0, // IME_ACTION_UNSPECIFIED
            Self::Go => 2,      // IME_ACTION_GO
            Self::Search => 3,  // IME_ACTION_SEARCH
            Self::Send => 4,    // IME_ACTION_SEND
            Self::Next => 5,    // IME_ACTION_NEXT
            Self::Done => 6,    // IME_ACTION_DONE
        }
    }

    /// Maps to iOS `UIReturnKeyType` enum case name.
    #[must_use]
    pub const fn ios_return_key_type(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Next => "next",
            Self::Done => "done",
            Self::Search => "search",
            Self::Send => "send",
            Self::Go => "go",
        }
    }

    /// Maps to HTML `enterkeyhint` attribute value.
    #[must_use]
    pub const fn html_enterkeyhint(self) -> &'static str {
        match self {
            Self::Default => "enter",
            Self::Next => "next",
            Self::Done => "done",
            Self::Search => "search",
            Self::Send => "send",
            Self::Go => "go",
        }
    }
}

/// Combined IME keyboard and Autofill metadata for a focused text input.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct InputHints {
    pub input_hint: InputHint,
    pub autofill: Option<AutofillHint>,
    #[serde(default)]
    pub policy: TextInputPolicy,
    #[serde(default)]
    pub ime_action: ImeAction,
}

impl InputHints {
    pub const fn new(input_hint: InputHint) -> Self {
        Self {
            input_hint,
            autofill: None,
            policy: TextInputPolicy::for_hint(input_hint),
            ime_action: ImeAction::Default,
        }
    }

    pub const fn with_ime_action(mut self, ime_action: ImeAction) -> Self {
        self.ime_action = ime_action;
        self
    }

    pub const fn with_autofill(mut self, autofill: AutofillHint) -> Self {
        self.autofill = Some(autofill);
        self
    }

    pub const fn with_policy(mut self, policy: TextInputPolicy) -> Self {
        self.policy = policy;
        self
    }

    /// Effective policy; sensitive inputs are always disabled.
    /// True for password, new-password, and OTP fields.
    #[must_use]
    pub const fn is_sensitive(self) -> bool {
        matches!(self.input_hint, InputHint::Password)
            || matches!(
                self.autofill,
                Some(
                    AutofillHint::Password | AutofillHint::NewPassword | AutofillHint::OneTimeCode
                )
            )
    }

    pub const fn effective_policy(self) -> TextInputPolicy {
        if self.is_sensitive() {
            TextInputPolicy::disabled()
        } else {
            self.policy
        }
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

impl ImeAction {
    /// Returns whether activating this IME action should insert a newline instead of dispatching.
    #[must_use]
    pub const fn should_insert_newline(self, multiline: bool, composing: bool) -> bool {
        if composing {
            return false;
        }
        matches!(self, Self::Default) && multiline
    }

    /// Returns whether this action requests moving focus to the next field.
    #[must_use]
    pub const fn advances_focus(self) -> bool {
        matches!(self, Self::Next)
    }

    /// Returns whether this action triggers form/query submission instead of focus traversal.
    #[must_use]
    pub const fn submits_form(self) -> bool {
        matches!(self, Self::Go | Self::Search | Self::Send | Self::Done)
    }
}

/// Bounded surrounding-text snapshot for native IME queries (#1315).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SurroundingTextSnapshot {
    pub session_id: u64,
    pub text: String,
    pub selection_start_utf16: usize,
    pub selection_end_utf16: usize,
}

impl SurroundingTextSnapshot {
    /// Captures bounded surrounding text for `session_id`, redacting content on secure inputs.
    #[must_use]
    pub fn capture(
        session_id: u64,
        full_text: &str,
        selection_start_byte: usize,
        selection_end_byte: usize,
        hints: InputHints,
    ) -> Self {
        if hints.is_sensitive() {
            return Self {
                session_id,
                text: String::new(),
                selection_start_utf16: 0,
                selection_end_utf16: 0,
            };
        }
        let mut start = selection_start_byte.min(full_text.len());
        while start > 0 && !full_text.is_char_boundary(start) {
            start -= 1;
        }
        let mut end = selection_end_byte.min(full_text.len()).max(start);
        while end > start && !full_text.is_char_boundary(end) {
            end -= 1;
        }
        Self {
            session_id,
            text: full_text.to_owned(),
            selection_start_utf16: full_text[..start].encode_utf16().count(),
            selection_end_utf16: full_text[..end].encode_utf16().count(),
        }
    }
}

/// Converts a UTF-16 code-unit offset inside `text` to a UTF-8 byte index on a char boundary.
#[must_use]
pub fn utf16_offset_to_utf8(text: &str, utf16_offset: usize) -> Option<usize> {
    let mut seen = 0usize;
    for (byte_idx, ch) in text.char_indices() {
        if seen == utf16_offset {
            return Some(byte_idx);
        }
        seen += ch.len_utf16();
        if seen > utf16_offset {
            return None;
        }
    }
    (seen == utf16_offset).then_some(text.len())
}

/// Validates and applies a native IME range replacement only for the active `session_id`.
pub fn apply_ime_replacement(
    active_session_id: u64,
    request_session_id: u64,
    text: &str,
    start_utf16: usize,
    end_utf16: usize,
    replacement: &str,
) -> Option<String> {
    if active_session_id != request_session_id || start_utf16 > end_utf16 {
        return None;
    }
    let start = utf16_offset_to_utf8(text, start_utf16)?;
    let end = utf16_offset_to_utf8(text, end_utf16)?;
    let mut out = String::with_capacity(text.len() - (end - start) + replacement.len());
    out.push_str(&text[..start]);
    out.push_str(replacement);
    out.push_str(&text[end..]);
    Some(out)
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

    #[test]
    fn text_input_policy_defaults_and_clamps_secure_fields() {
        use super::{
            AutocorrectionPolicy, CapitalizationPolicy, SpellcheckPolicy, TextInputPolicy,
        };

        let prose = InputHints::new(InputHint::Normal).effective_policy();
        assert_eq!(prose.capitalization, CapitalizationPolicy::Sentences);
        assert_eq!(prose.ios_autocapitalization_type(), "sentences");
        assert_eq!(prose.html_spellcheck(), "true");

        let custom = InputHints::new(InputHint::Normal)
            .with_policy(TextInputPolicy {
                autocorrection: AutocorrectionPolicy::Enabled,
                capitalization: CapitalizationPolicy::Words,
                spellcheck: SpellcheckPolicy::Enabled,
            })
            .effective_policy();
        assert_eq!(custom.ios_autocorrection_type(), "yes");
        assert_eq!(custom.html_autocapitalize(), "words");
        assert_eq!(custom.android_text_flags() & 0x0000_8000, 0x0000_8000);

        let clamped_pw = InputHints::new(InputHint::Password)
            .with_policy(custom)
            .effective_policy();
        assert_eq!(clamped_pw, TextInputPolicy::disabled());
        assert_eq!(clamped_pw.android_text_flags(), 0x0008_0000);
        assert_eq!(clamped_pw.html_autocorrect(), "off");
        assert_eq!(clamped_pw.html_spellcheck(), "false");

        let clamped_otp = InputHints::new(InputHint::Number)
            .with_autofill(AutofillHint::OneTimeCode)
            .with_policy(custom)
            .effective_policy();
        assert_eq!(clamped_otp, TextInputPolicy::disabled());
    }

    #[test]
    fn ime_action_parses_and_maps_to_platform_constants() {
        use super::ImeAction;

        assert_eq!(ImeAction::parse(" NEXT "), Some(ImeAction::Next));
        assert_eq!(ImeAction::parse("enter"), Some(ImeAction::Default));
        assert_eq!(ImeAction::parse("send"), Some(ImeAction::Send));
        assert_eq!(ImeAction::parse("bogus"), None);

        assert_eq!(ImeAction::Go.android_ime_action(), 2);
        assert_eq!(ImeAction::Search.android_ime_action(), 3);
        assert_eq!(ImeAction::Send.android_ime_action(), 4);
        assert_eq!(ImeAction::Next.android_ime_action(), 5);
        assert_eq!(ImeAction::Done.android_ime_action(), 6);
        assert_eq!(ImeAction::Done.ios_return_key_type(), "done");
        assert_eq!(ImeAction::Search.html_enterkeyhint(), "search");

        let hints = InputHints::new(InputHint::Search).with_ime_action(ImeAction::Search);
        assert_eq!(hints.ime_action, ImeAction::Search);
        assert_eq!(hints.ime_action.android_ime_action(), 3);

        assert!(ImeAction::Default.should_insert_newline(true, false));
        assert!(!ImeAction::Default.should_insert_newline(true, true));
        assert!(!ImeAction::Default.should_insert_newline(false, false));
        assert!(!ImeAction::Send.should_insert_newline(true, false));
        assert!(ImeAction::Next.advances_focus());
        assert!(!ImeAction::Next.submits_form());
        assert!(ImeAction::Search.submits_form());
        assert!(ImeAction::Send.submits_form());
        assert!(ImeAction::Go.submits_form());
        assert!(ImeAction::Done.submits_form());
    }

    #[test]
    fn surrounding_text_redacts_passwords_and_guards_stale_ime_replacements() {
        use super::{SurroundingTextSnapshot, apply_ime_replacement, utf16_offset_to_utf8};

        let secure = SurroundingTextSnapshot::capture(
            7,
            "secret123",
            0,
            6,
            InputHints::new(InputHint::Password),
        );
        assert!(secure.text.is_empty());
        assert_eq!(secure.selection_start_utf16, 0);

        let otp = SurroundingTextSnapshot::capture(
            8,
            "123456",
            0,
            6,
            InputHints::new(InputHint::Number).with_autofill(AutofillHint::OneTimeCode),
        );
        assert!(otp.text.is_empty(), "OTP fields must be redacted");
        let mid_utf8 =
            SurroundingTextSnapshot::capture(9, "a😀b", 3, 4, InputHints::new(InputHint::Normal));
        assert_eq!(
            (mid_utf8.selection_start_utf16, mid_utf8.selection_end_utf16),
            (1, 1)
        );

        let emoji = "a😀b";
        assert_eq!(utf16_offset_to_utf8(emoji, 1), Some(1));
        assert_eq!(utf16_offset_to_utf8(emoji, 2), None); // inside surrogate pair
        assert_eq!(utf16_offset_to_utf8(emoji, 3), Some(5));

        assert_eq!(
            apply_ime_replacement(9, 8, emoji, 1, 3, "Z"),
            None,
            "stale session must be rejected"
        );
        assert_eq!(
            apply_ime_replacement(9, 9, emoji, 1, 3, "Z"),
            Some("aZb".to_owned())
        );
    }
}
