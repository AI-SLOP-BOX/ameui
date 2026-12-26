//! Permission-aware OS contacts access contract (`CNContactStore` / `ContactsContract`) (#933).
//!
//! Defines explicit authorization states and minimal contact summary records
//! for opt-in contact pickers and read bridges on iOS, macOS, and Android.

/// OS authorization state for contacts access.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ContactsAccessStatus {
    #[default]
    NotDetermined,
    Authorized,
    Limited,
    Denied,
    Restricted,
}

impl ContactsAccessStatus {
    /// Returns `true` when at least partial contact reading is permitted.
    pub const fn can_read(self) -> bool {
        matches!(self, Self::Authorized | Self::Limited)
    }

    /// Returns `true` when the OS has not yet prompted the user.
    #[must_use]
    pub const fn needs_prompt(self) -> bool {
        matches!(self, Self::NotDetermined)
    }

    /// Returns `true` when access is denied or restricted by policy.
    #[must_use]
    pub const fn is_denied(self) -> bool {
        matches!(self, Self::Denied | Self::Restricted)
    }
}

/// Minimal contact summary returned by a host picker or read query.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContactSummary {
    pub id: String,
    pub display_name: String,
    pub email: Option<String>,
    pub phone: Option<String>,
}

impl ContactSummary {
    /// Returns the preferred reachable contact string (trimmed email, falling back to phone).
    #[must_use]
    pub fn primary_contact(&self) -> Option<&str> {
        self.email
            .as_deref()
            .map(str::trim)
            .filter(|e| !e.is_empty())
            .or_else(|| {
                self.phone
                    .as_deref()
                    .map(str::trim)
                    .filter(|p| !p.is_empty())
            })
    }

    /// Returns `true` when the contact record has at least one reachable method.
    pub fn has_reachability(&self) -> bool {
        self.primary_contact().is_some()
    }

    /// Returns `true` when `query` matches display name, email, or phone (ASCII case-insensitive).
    #[must_use]
    pub fn matches_query(&self, query: &str) -> bool {
        let needle = query.trim().to_ascii_lowercase();
        if needle.is_empty() {
            return true;
        }
        self.display_name.to_ascii_lowercase().contains(&needle)
            || self
                .email
                .as_deref()
                .is_some_and(|e| e.to_ascii_lowercase().contains(&needle))
            || self
                .phone
                .as_deref()
                .is_some_and(|p| p.to_ascii_lowercase().contains(&needle))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_contacts_permission_and_reachability() {
        assert!(!ContactsAccessStatus::Denied.can_read());
        assert!(ContactsAccessStatus::Denied.is_denied());
        assert!(ContactsAccessStatus::NotDetermined.needs_prompt());
        assert!(ContactsAccessStatus::Limited.can_read());
        assert!(ContactsAccessStatus::Authorized.can_read());

        let reachable = ContactSummary {
            id: "c1".to_owned(),
            display_name: "Ada".to_owned(),
            email: Some(" ada@example.com ".to_owned()),
            phone: Some("+1-555-0100".to_owned()),
        };
        let empty = ContactSummary {
            id: "c2".to_owned(),
            display_name: "No Info".to_owned(),
            email: Some("   ".to_owned()),
            phone: None,
        };
        assert_eq!(reachable.primary_contact(), Some("ada@example.com"));
        assert!(reachable.has_reachability());
        assert!(reachable.matches_query("EXAMPLE.COM"));
        assert!(reachable.matches_query("0100"));
        assert!(!reachable.matches_query("bob"));
        assert!(empty.matches_query("   "));
        assert_eq!(empty.primary_contact(), None);
        assert!(!empty.has_reachability());
    }
}
