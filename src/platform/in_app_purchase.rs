//! Opt-in in-app purchase / subscription plugin contract.
//!
//! Models StoreKit 2 (iOS/macOS) and Google Play Billing (Android) product
//! fetch, purchase flow, restore purchases, and entitlement queries.

/// Metadata for a store product or subscription plan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoreProduct {
    pub id: String,
    pub display_name: String,
    pub formatted_price: String,
}

/// Outcome of a purchase attempt.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PurchaseResult {
    Purchased { transaction_id: String },
    Pending,
    Cancelled,
}

/// Errors reported by an in-app purchase backend.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PurchaseError {
    /// Store billing is unavailable on the current platform.
    Unsupported,
    /// The requested product identifier was not found.
    ProductNotFound,
    /// Host billing backend returned an error description.
    Backend(String),
}

/// Host plugin contract for in-app purchases and subscriptions.
pub trait InAppPurchasePlugin {
    /// Fetches metadata for the given product identifiers.
    fn fetch_products(&self, product_ids: &[String]) -> Result<Vec<StoreProduct>, PurchaseError>;

    /// Initiates a purchase flow for `product_id`.
    fn purchase(&self, product_id: &str) -> Result<PurchaseResult, PurchaseError>;

    /// Restores previous purchases and returns active entitlement product IDs.
    fn restore_purchases(&self) -> Result<Vec<String>, PurchaseError>;
}

/// Default no-op plugin returning `Unsupported` when billing is unavailable.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopInAppPurchasePlugin;

impl InAppPurchasePlugin for NoopInAppPurchasePlugin {
    fn fetch_products(&self, _product_ids: &[String]) -> Result<Vec<StoreProduct>, PurchaseError> {
        Err(PurchaseError::Unsupported)
    }

    fn purchase(&self, _product_id: &str) -> Result<PurchaseResult, PurchaseError> {
        Err(PurchaseError::Unsupported)
    }

    fn restore_purchases(&self) -> Result<Vec<String>, PurchaseError> {
        Err(PurchaseError::Unsupported)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noop_plugin_returns_unsupported() {
        let plugin = NoopInAppPurchasePlugin;
        assert_eq!(
            plugin.fetch_products(&["pro_monthly".to_owned()]),
            Err(PurchaseError::Unsupported)
        );
        assert_eq!(
            plugin.purchase("pro_monthly"),
            Err(PurchaseError::Unsupported)
        );
        assert_eq!(plugin.restore_purchases(), Err(PurchaseError::Unsupported));
    }
}
