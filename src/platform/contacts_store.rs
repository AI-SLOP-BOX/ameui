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
    /// Returns `true` when the contact record has at least one reachable method.
    pub fn has_reachability(&self) -> bool {
        self.email.as_deref().is_some_and(|e| !e.trim().is_empty())
            || self.phone.as_deref().is_some_and(|p| !p.trim().is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_contacts_permission_and_reachability() {
        assert!(!ContactsAccessStatus::Denied.can_read());
        assert!(ContactsAccessStatus::Limited.can_read());
        assert!(ContactsAccessStatus::Authorized.can_read());

        let reachable = ContactSummary {
            id: "c1".to_owned(),
            display_name: "Ada".to_owned(),
            email: Some("ada@example.com".to_owned()),
            phone: None,
        };
        let empty = ContactSummary {
            id: "c2".to_owned(),
            display_name: "No Info".to_owned(),
            email: Some("   ".to_owned()),
            phone: None,
        };
        assert!(reachable.has_reachability());
        assert!(!empty.has_reachability());
    }
}
