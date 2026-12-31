//! Opt-in in-app purchase / subscription plugin contract.
//!
//! Models StoreKit 2 (iOS/macOS) and Google Play Billing (Android) product
//! fetch, purchase flow, restore purchases, and entitlement queries.
//!
//! Reference native adapters:
//! - iOS: `swift/Adapters/AmeStoreKitBilling.swift` (`Product.products(for:)`,
//!   `product.purchase()`, `Transaction.currentEntitlements`,
//!   `transaction.finish()`).
//! - Android: `kotlin/mobile/ame/AmePlayBilling.kt` (`BillingClient`,
//!   `queryProductDetailsAsync`, `launchBillingFlow`, `acknowledgePurchase`,
//!   `queryPurchasesAsync`).
//!
//! Both adapters keep Play Billing / StoreKit out of the Rust dependency graph
//! and are registered via [`set_in_app_purchase_host_plugin`] and
//! [`crate::platform::set_billing_host_backend`].
//!
//! `confirm_pending(transaction_id)` must only succeed after server-side
//! receipt / JWS verification in production; `PurchaseResult::Pending` covers
//! deferred Play Billing purchases and `.pending` StoreKit transactions that
//! later need confirmation.

use std::sync::{Arc, RwLock};

use super::billing::{BillingBackend, BillingError, EntitlementLedger, EntitlementState};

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

impl PurchaseResult {
    /// Returns `true` when the purchase completed successfully.
    #[must_use]
    pub const fn is_purchased(&self) -> bool {
        matches!(self, Self::Purchased { .. })
    }

    /// Returns the transaction identifier when the purchase completed.
    #[must_use]
    pub fn transaction_id(&self) -> Option<&str> {
        match self {
            Self::Purchased { transaction_id } => Some(transaction_id.as_str()),
            _ => None,
        }
    }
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

impl PurchaseError {
    /// Returns `true` when store billing is unsupported on this platform.
    #[must_use]
    pub const fn is_unsupported(&self) -> bool {
        matches!(self, Self::Unsupported)
    }

    /// Returns `true` when the requested product identifier was not found.
    #[must_use]
    pub const fn is_not_found(&self) -> bool {
        matches!(self, Self::ProductNotFound)
    }
}

/// Host plugin contract for in-app purchases and subscriptions.
pub trait InAppPurchasePlugin {
    /// Fetches metadata for the given product identifiers.
    fn fetch_products(&self, product_ids: &[String]) -> Result<Vec<StoreProduct>, PurchaseError>;

    /// Initiates a purchase flow for `product_id`.
    fn purchase(&self, product_id: &str) -> Result<PurchaseResult, PurchaseError>;

    /// Restores previous purchases and returns active entitlement product IDs.
    fn restore_purchases(&self) -> Result<Vec<String>, PurchaseError>;

    /// Confirms (finishes) a pending store transaction.
    fn confirm_pending(&self, _transaction_id: &str) -> Result<(), PurchaseError> {
        Err(PurchaseError::Unsupported)
    }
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

type HostPurchasePlugin = Arc<dyn InAppPurchasePlugin + Send + Sync>;

static PURCHASE_HOST_PLUGIN: RwLock<Option<HostPurchasePlugin>> = RwLock::new(None);

/// Registers a platform store host bridge (StoreKit / Play Billing).
pub fn set_in_app_purchase_host_plugin(plugin: HostPurchasePlugin) {
    if let Ok(mut guard) = PURCHASE_HOST_PLUGIN.write() {
        *guard = Some(plugin);
    }
}

/// Clears any registered host purchase plugin.
pub fn clear_in_app_purchase_host_plugin() {
    if let Ok(mut guard) = PURCHASE_HOST_PLUGIN.write() {
        *guard = None;
    }
}

/// Returns the registered host purchase plugin, if any.
#[must_use]
pub fn in_app_purchase_host_plugin() -> Option<HostPurchasePlugin> {
    PURCHASE_HOST_PLUGIN
        .read()
        .ok()
        .and_then(|guard| guard.clone())
}

/// Returns `true` when the current target has a native store billing stack.
#[must_use]
pub const fn in_app_purchase_platform_supported() -> bool {
    cfg!(any(
        target_os = "ios",
        target_os = "macos",
        target_os = "android"
    ))
}

/// Native in-app purchase plugin delegating to a registered store host bridge.
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeInAppPurchasePlugin;

impl InAppPurchasePlugin for NativeInAppPurchasePlugin {
    fn fetch_products(&self, product_ids: &[String]) -> Result<Vec<StoreProduct>, PurchaseError> {
        match in_app_purchase_host_plugin() {
            Some(plugin) => plugin.fetch_products(product_ids),
            None => Err(PurchaseError::Unsupported),
        }
    }

    fn purchase(&self, product_id: &str) -> Result<PurchaseResult, PurchaseError> {
        match in_app_purchase_host_plugin() {
            Some(plugin) => plugin.purchase(product_id),
            None => Err(PurchaseError::Unsupported),
        }
    }

    fn restore_purchases(&self) -> Result<Vec<String>, PurchaseError> {
        match in_app_purchase_host_plugin() {
            Some(plugin) => plugin.restore_purchases(),
            None => Err(PurchaseError::Unsupported),
        }
    }

    fn confirm_pending(&self, transaction_id: &str) -> Result<(), PurchaseError> {
        match in_app_purchase_host_plugin() {
            Some(plugin) => plugin.confirm_pending(transaction_id),
            None => Err(PurchaseError::Unsupported),
        }
    }
}

/// Coordinates store purchases with a persistent entitlement ledger.
#[derive(Debug, Default)]
pub struct PurchaseManager {
    ledger: EntitlementLedger,
}

impl PurchaseManager {
    /// Creates a manager with an empty entitlement ledger.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates a manager from a previously persisted ledger.
    #[must_use]
    pub fn from_ledger(ledger: EntitlementLedger) -> Self {
        Self { ledger }
    }

    /// Borrows the underlying entitlement ledger.
    #[must_use]
    pub fn ledger(&self) -> &EntitlementLedger {
        &self.ledger
    }

    /// Returns the active entitlement product ids.
    #[must_use]
    pub fn active_entitlements(&self) -> Vec<String> {
        self.ledger.active_product_ids()
    }

    /// Fetches product metadata from `plugin`.
    pub fn fetch_products(
        &self,
        plugin: &dyn InAppPurchasePlugin,
        product_ids: &[String],
    ) -> Result<Vec<StoreProduct>, PurchaseError> {
        plugin.fetch_products(product_ids)
    }

    /// Runs a purchase and applies the result to the entitlement ledger.
    pub fn purchase(
        &mut self,
        plugin: &dyn InAppPurchasePlugin,
        product_id: &str,
        now_ms: u64,
    ) -> Result<PurchaseResult, PurchaseError> {
        let result = plugin.purchase(product_id)?;
        self.ledger.apply_purchase(product_id, &result, now_ms);
        Ok(result)
    }

    /// Confirms a pending transaction with the store and updates the ledger.
    pub fn confirm_pending(
        &mut self,
        plugin: &dyn InAppPurchasePlugin,
        product_id: &str,
        transaction_id: &str,
        now_ms: u64,
    ) -> Result<EntitlementState, PurchaseError> {
        plugin.confirm_pending(transaction_id)?;
        self.ledger
            .confirm_pending(product_id, transaction_id, now_ms)
            .map_err(billing_to_purchase_error)
    }

    /// Restores purchases from `plugin` and marks them active in the ledger.
    pub fn restore(
        &mut self,
        plugin: &dyn InAppPurchasePlugin,
        now_ms: u64,
    ) -> Result<Vec<String>, PurchaseError> {
        let ids = plugin.restore_purchases()?;
        self.ledger.restore_ids(&ids, now_ms);
        Ok(ids)
    }

    /// Refreshes a single entitlement through a billing backend.
    pub fn refresh_entitlement(
        &mut self,
        billing: &dyn BillingBackend,
        product_id: &str,
        now_ms: u64,
    ) -> Result<EntitlementState, BillingError> {
        self.ledger.refresh(billing, product_id, now_ms)
    }
}

fn billing_to_purchase_error(error: BillingError) -> PurchaseError {
    match error {
        BillingError::Unsupported => PurchaseError::Unsupported,
        BillingError::ProductNotFound => PurchaseError::ProductNotFound,
        BillingError::Backend(message) => PurchaseError::Backend(message),
        other => PurchaseError::Backend(format!("{other:?}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;
    use std::sync::Mutex;

    static HOST_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn noop_plugin_returns_unsupported() {
        let plugin = NoopInAppPurchasePlugin;
        assert!(
            plugin
                .fetch_products(&["pro_monthly".to_owned()])
                .unwrap_err()
                .is_unsupported()
        );
        assert!(PurchaseError::ProductNotFound.is_not_found());
        assert_eq!(
            plugin.purchase("pro_monthly"),
            Err(PurchaseError::Unsupported)
        );
        assert_eq!(plugin.restore_purchases(), Err(PurchaseError::Unsupported));
        assert_eq!(
            plugin.confirm_pending("tx"),
            Err(PurchaseError::Unsupported)
        );
    }

    #[test]
    fn inspects_purchase_result() {
        let done = PurchaseResult::Purchased {
            transaction_id: "tx_42".to_owned(),
        };
        assert!(done.is_purchased());
        assert_eq!(done.transaction_id(), Some("tx_42"));
        assert!(!PurchaseResult::Pending.is_purchased());
        assert_eq!(PurchaseResult::Cancelled.transaction_id(), None);
    }

    struct MockStore {
        products: Vec<StoreProduct>,
        outcomes: Mutex<VecDeque<Result<PurchaseResult, PurchaseError>>>,
        restored: Vec<String>,
        confirmed: Mutex<Vec<String>>,
    }

    impl MockStore {
        fn new(outcomes: Vec<Result<PurchaseResult, PurchaseError>>) -> Self {
            Self {
                products: vec![
                    StoreProduct {
                        id: "pro_monthly".to_owned(),
                        display_name: "Pro Monthly".to_owned(),
                        formatted_price: "$4.99".to_owned(),
                    },
                    StoreProduct {
                        id: "coins_100".to_owned(),
                        display_name: "100 Coins".to_owned(),
                        formatted_price: "$0.99".to_owned(),
                    },
                ],
                outcomes: Mutex::new(outcomes.into()),
                restored: vec!["coins_100".to_owned()],
                confirmed: Mutex::new(Vec::new()),
            }
        }
    }

    impl InAppPurchasePlugin for MockStore {
        fn fetch_products(
            &self,
            product_ids: &[String],
        ) -> Result<Vec<StoreProduct>, PurchaseError> {
            let mut found = Vec::new();
            for id in product_ids {
                let product = self
                    .products
                    .iter()
                    .find(|product| &product.id == id)
                    .ok_or(PurchaseError::ProductNotFound)?;
                found.push(product.clone());
            }
            Ok(found)
        }

        fn purchase(&self, _product_id: &str) -> Result<PurchaseResult, PurchaseError> {
            self.outcomes
                .lock()
                .unwrap()
                .pop_front()
                .unwrap_or(Err(PurchaseError::Backend("no queued outcome".to_owned())))
        }

        fn restore_purchases(&self) -> Result<Vec<String>, PurchaseError> {
            Ok(self.restored.clone())
        }

        fn confirm_pending(&self, transaction_id: &str) -> Result<(), PurchaseError> {
            self.confirmed
                .lock()
                .unwrap()
                .push(transaction_id.to_owned());
            Ok(())
        }
    }

    #[test]
    fn mock_store_covers_success_cancellation_deferred_and_failure() {
        let store = MockStore::new(vec![
            Ok(PurchaseResult::Purchased {
                transaction_id: "tx-success".to_owned(),
            }),
            Ok(PurchaseResult::Cancelled),
            Ok(PurchaseResult::Pending),
            Err(PurchaseError::Backend("payment declined".to_owned())),
        ]);
        let mut manager = PurchaseManager::new();

        let products = manager
            .fetch_products(&store, &["pro_monthly".to_owned()])
            .unwrap();
        assert_eq!(products.len(), 1);
        assert_eq!(products[0].formatted_price, "$4.99");
        assert!(
            manager
                .fetch_products(&store, &["missing".to_owned()])
                .unwrap_err()
                .is_not_found()
        );

        // Success activates entitlement.
        let success = manager.purchase(&store, "pro_monthly", 100).unwrap();
        assert!(success.is_purchased());
        assert_eq!(
            manager.ledger().state("pro_monthly"),
            EntitlementState::Active {
                product_id: "pro_monthly".to_owned()
            }
        );

        // Cancellation leaves entitlements untouched.
        let cancelled = manager.purchase(&store, "coins_100", 200).unwrap();
        assert_eq!(cancelled, PurchaseResult::Cancelled);
        assert_eq!(
            manager.ledger().state("coins_100"),
            EntitlementState::Inactive
        );

        // Deferred purchase stays pending until confirmed.
        let deferred = manager.purchase(&store, "coins_100", 300).unwrap();
        assert_eq!(deferred, PurchaseResult::Pending);
        assert_eq!(
            manager.ledger().state("coins_100"),
            EntitlementState::Pending
        );
        assert_eq!(
            manager
                .confirm_pending(&store, "coins_100", "tx-deferred", 350)
                .unwrap(),
            EntitlementState::Active {
                product_id: "coins_100".to_owned()
            }
        );
        assert_eq!(store.confirmed.lock().unwrap().as_slice(), &["tx-deferred"]);

        // Failure propagates and leaves the ledger unchanged.
        assert_eq!(
            manager.purchase(&store, "pro_monthly", 400),
            Err(PurchaseError::Backend("payment declined".to_owned()))
        );
        assert_eq!(
            manager.ledger().state("pro_monthly"),
            EntitlementState::Active {
                product_id: "pro_monthly".to_owned()
            }
        );

        // Restore activates returned products.
        let restored = manager.restore(&store, 500).unwrap();
        assert_eq!(restored, vec!["coins_100".to_owned()]);
        assert_eq!(
            manager.active_entitlements(),
            vec!["coins_100".to_owned(), "pro_monthly".to_owned()]
        );
    }

    #[test]
    fn confirming_without_pending_state_reports_error() {
        let store = MockStore::new(vec![]);
        let mut manager = PurchaseManager::new();
        let err = manager
            .confirm_pending(&store, "pro_monthly", "tx-unknown", 10)
            .unwrap_err();
        assert!(matches!(err, PurchaseError::Backend(_)));
        assert_eq!(store.confirmed.lock().unwrap().as_slice(), &["tx-unknown"]);
    }

    #[test]
    fn host_bridge_routes_store_calls_and_falls_back_to_unsupported() {
        let _guard = HOST_LOCK.lock().unwrap();
        clear_in_app_purchase_host_plugin();
        let native = NativeInAppPurchasePlugin;
        assert_eq!(
            native.purchase("pro_monthly"),
            Err(PurchaseError::Unsupported)
        );
        assert_eq!(native.restore_purchases(), Err(PurchaseError::Unsupported));
        assert_eq!(
            native.confirm_pending("tx"),
            Err(PurchaseError::Unsupported)
        );

        let store = Arc::new(MockStore::new(vec![Ok(PurchaseResult::Purchased {
            transaction_id: "tx-host".to_owned(),
        })]));
        set_in_app_purchase_host_plugin(Arc::clone(&store) as HostPurchasePlugin);
        let products = native.fetch_products(&["coins_100".to_owned()]).unwrap();
        assert_eq!(products[0].id, "coins_100");
        assert!(native.purchase("coins_100").unwrap().is_purchased());
        assert_eq!(
            native.restore_purchases().unwrap(),
            vec!["coins_100".to_owned()]
        );
        native.confirm_pending("tx-host").unwrap();
        assert_eq!(store.confirmed.lock().unwrap().as_slice(), &["tx-host"]);
        assert!(
            in_app_purchase_platform_supported()
                == cfg!(any(
                    target_os = "ios",
                    target_os = "macos",
                    target_os = "android"
                ))
        );
        clear_in_app_purchase_host_plugin();
    }

    #[test]
    fn store_adapter_contract_parity_matches_entitlement_ledger() {
        let store = MockStore::new(vec![
            Ok(PurchaseResult::Purchased {
                transaction_id: "storekit-tx-1".to_owned(),
            }),
            Ok(PurchaseResult::Pending),
            Ok(PurchaseResult::Cancelled),
        ]);
        let mut manager = PurchaseManager::new();

        let products = manager
            .fetch_products(&store, &["pro_monthly".to_owned(), "coins_100".to_owned()])
            .unwrap();
        assert_eq!(products.len(), 2);
        assert_eq!(products[0].display_name, "Pro Monthly");
        assert_eq!(products[1].formatted_price, "$0.99");

        manager.purchase(&store, "pro_monthly", 1).unwrap();
        assert_eq!(
            manager.ledger().state("pro_monthly"),
            EntitlementState::Active {
                product_id: "pro_monthly".to_owned()
            }
        );

        manager.purchase(&store, "coins_100", 2).unwrap();
        assert_eq!(
            manager.ledger().state("coins_100"),
            EntitlementState::Pending
        );
        assert_eq!(
            manager
                .confirm_pending(&store, "coins_100", "play-tx-2", 3)
                .unwrap(),
            EntitlementState::Active {
                product_id: "coins_100".to_owned()
            }
        );

        manager.purchase(&store, "coins_100", 4).unwrap();
        assert_eq!(
            manager.ledger().state("coins_100"),
            EntitlementState::Active {
                product_id: "coins_100".to_owned()
            },
            "cancelling a new purchase keeps the previous entitlement"
        );

        let restored = manager.restore(&store, 5).unwrap();
        assert_eq!(restored, vec!["coins_100".to_owned()]);
        assert_eq!(
            manager.active_entitlements(),
            vec!["coins_100".to_owned(), "pro_monthly".to_owned()]
        );
    }
}
