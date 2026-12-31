//! StoreKit / Play Billing entitlement lifecycle (#1440, #2602).
//!
//! Native adapters (`swift/Adapters/AmeStoreKitBilling.swift` for StoreKit 2,
//! `kotlin/mobile/ame/AmePlayBilling.kt` for Play Billing) register with
//! [`set_billing_host_backend`]. Transaction verification stays server-side:
//! `confirm_pending` finishes/acknowledges a transaction only after receipt or
//! JWS verification succeeds.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, RwLock};

use serde::{Deserialize, Serialize};

use super::in_app_purchase::{PurchaseError, PurchaseResult};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum EntitlementState {
    Inactive,
    Pending,
    Active { product_id: String },
    Revoked,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BillingError {
    Unsupported,
    Cancelled,
    Deferred,
    ProductNotFound,
    VerificationFailed(String),
    Backend(String),
}

impl From<PurchaseError> for BillingError {
    fn from(error: PurchaseError) -> Self {
        match error {
            PurchaseError::Unsupported => Self::Unsupported,
            PurchaseError::ProductNotFound => Self::ProductNotFound,
            PurchaseError::Backend(message) => Self::Backend(message),
        }
    }
}

pub trait BillingBackend: Send + Sync {
    fn entitlement(&self, product_id: &str) -> Result<EntitlementState, BillingError>;

    /// Refreshes the entitlement from the store and returns the current state.
    fn refresh_entitlement(&self, product_id: &str) -> Result<EntitlementState, BillingError> {
        self.entitlement(product_id)
    }

    /// Restores previously purchased product identifiers as active entitlements.
    fn restore_entitlements(&self) -> Result<Vec<EntitlementState>, BillingError> {
        Err(BillingError::Unsupported)
    }

    /// Confirms (finishes) a pending store transaction.
    fn confirm_pending(&self, _transaction_id: &str) -> Result<(), BillingError> {
        Err(BillingError::Unsupported)
    }
}

#[derive(Debug, Default)]
pub struct NoopBillingBackend;

impl BillingBackend for NoopBillingBackend {
    fn entitlement(&self, _product_id: &str) -> Result<EntitlementState, BillingError> {
        Err(BillingError::Unsupported)
    }
}

type HostBillingBackend = Arc<dyn BillingBackend>;

static BILLING_HOST_BACKEND: RwLock<Option<HostBillingBackend>> = RwLock::new(None);

/// Registers a platform billing host bridge (StoreKit / Play Billing).
pub fn set_billing_host_backend(backend: HostBillingBackend) {
    if let Ok(mut guard) = BILLING_HOST_BACKEND.write() {
        *guard = Some(backend);
    }
}

/// Clears any registered host billing bridge.
pub fn clear_billing_host_backend() {
    if let Ok(mut guard) = BILLING_HOST_BACKEND.write() {
        *guard = None;
    }
}

/// Returns the registered host billing bridge, if any.
#[must_use]
pub fn billing_host_backend() -> Option<HostBillingBackend> {
    BILLING_HOST_BACKEND
        .read()
        .ok()
        .and_then(|guard| guard.clone())
}

/// Returns `true` when the current target has a native store billing stack.
#[must_use]
pub const fn billing_platform_supported() -> bool {
    cfg!(any(
        target_os = "ios",
        target_os = "macos",
        target_os = "android"
    ))
}

/// Native billing backend delegating to a registered StoreKit / Play host bridge.
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeBillingBackend;

impl BillingBackend for NativeBillingBackend {
    fn entitlement(&self, product_id: &str) -> Result<EntitlementState, BillingError> {
        match billing_host_backend() {
            Some(host) => host.entitlement(product_id),
            None => Err(BillingError::Unsupported),
        }
    }

    fn refresh_entitlement(&self, product_id: &str) -> Result<EntitlementState, BillingError> {
        match billing_host_backend() {
            Some(host) => host.refresh_entitlement(product_id),
            None => Err(BillingError::Unsupported),
        }
    }

    fn restore_entitlements(&self) -> Result<Vec<EntitlementState>, BillingError> {
        match billing_host_backend() {
            Some(host) => host.restore_entitlements(),
            None => Err(BillingError::Unsupported),
        }
    }

    fn confirm_pending(&self, transaction_id: &str) -> Result<(), BillingError> {
        match billing_host_backend() {
            Some(host) => host.confirm_pending(transaction_id),
            None => Err(BillingError::Unsupported),
        }
    }
}

/// Persisted per-product entitlement record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntitlementRecord {
    pub state: EntitlementState,
    pub transaction_id: Option<String>,
    pub confirmed: bool,
    pub updated_at_ms: u64,
}

/// Serializable entitlement store with refresh, restoration, and confirmation.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct EntitlementLedger {
    entries: BTreeMap<String, EntitlementRecord>,
}

impl EntitlementLedger {
    /// Creates an empty ledger.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns the current state for `product_id`, defaulting to `Inactive`.
    #[must_use]
    pub fn state(&self, product_id: &str) -> EntitlementState {
        self.entries
            .get(product_id)
            .map_or(EntitlementState::Inactive, |record| record.state.clone())
    }

    /// Returns the stored record for `product_id`, if present.
    #[must_use]
    pub fn record(&self, product_id: &str) -> Option<&EntitlementRecord> {
        self.entries.get(product_id)
    }

    /// Applies a purchase result, leaving the previous state on cancellation.
    pub fn apply_purchase(
        &mut self,
        product_id: &str,
        result: &PurchaseResult,
        now_ms: u64,
    ) -> EntitlementState {
        match result {
            PurchaseResult::Purchased { transaction_id } => {
                self.entries.insert(
                    product_id.to_owned(),
                    EntitlementRecord {
                        state: EntitlementState::Active {
                            product_id: product_id.to_owned(),
                        },
                        transaction_id: Some(transaction_id.clone()),
                        confirmed: true,
                        updated_at_ms: now_ms,
                    },
                );
            }
            PurchaseResult::Pending => {
                self.entries.insert(
                    product_id.to_owned(),
                    EntitlementRecord {
                        state: EntitlementState::Pending,
                        transaction_id: None,
                        confirmed: false,
                        updated_at_ms: now_ms,
                    },
                );
            }
            PurchaseResult::Cancelled => {}
        }
        self.state(product_id)
    }

    /// Promotes a pending entitlement to active after host confirmation.
    pub fn confirm_pending(
        &mut self,
        product_id: &str,
        transaction_id: &str,
        now_ms: u64,
    ) -> Result<EntitlementState, BillingError> {
        let Some(record) = self.entries.get_mut(product_id) else {
            return Err(BillingError::VerificationFailed(format!(
                "no pending entitlement for {product_id}"
            )));
        };
        if !matches!(
            record.state,
            EntitlementState::Pending | EntitlementState::Active { .. }
        ) {
            return Err(BillingError::VerificationFailed(format!(
                "entitlement for {product_id} is not pending"
            )));
        }
        record.state = EntitlementState::Active {
            product_id: product_id.to_owned(),
        };
        record.transaction_id = Some(transaction_id.to_owned());
        record.confirmed = true;
        record.updated_at_ms = now_ms;
        Ok(self.state(product_id))
    }

    /// Refreshes a product's entitlement from `backend` and stores the result.
    pub fn refresh(
        &mut self,
        backend: &dyn BillingBackend,
        product_id: &str,
        now_ms: u64,
    ) -> Result<EntitlementState, BillingError> {
        let state = backend.refresh_entitlement(product_id)?;
        self.store_state(product_id, state.clone(), now_ms);
        Ok(state)
    }

    /// Stores an externally verified state for `product_id`.
    pub fn store_state(
        &mut self,
        product_id: &str,
        state: EntitlementState,
        now_ms: u64,
    ) -> EntitlementState {
        let confirmed = matches!(state, EntitlementState::Active { .. });
        let existing_tx = self
            .entries
            .get(product_id)
            .and_then(|record| record.transaction_id.clone());
        self.entries.insert(
            product_id.to_owned(),
            EntitlementRecord {
                state,
                transaction_id: existing_tx,
                confirmed,
                updated_at_ms: now_ms,
            },
        );
        self.state(product_id)
    }

    /// Marks a product as revoked.
    pub fn revoke(&mut self, product_id: &str, now_ms: u64) -> EntitlementState {
        self.store_state(product_id, EntitlementState::Revoked, now_ms)
    }

    /// Restores product ids returned by the store as active entitlements.
    pub fn restore_ids(&mut self, product_ids: &[String], now_ms: u64) {
        for product_id in product_ids {
            self.store_state(
                product_id,
                EntitlementState::Active {
                    product_id: product_id.clone(),
                },
                now_ms,
            );
        }
    }

    /// Returns all product identifiers whose entitlement is currently active.
    #[must_use]
    pub fn active_product_ids(&self) -> Vec<String> {
        self.entries
            .iter()
            .filter(|(_, record)| matches!(record.state, EntitlementState::Active { .. }))
            .map(|(product_id, _)| product_id.clone())
            .collect()
    }

    /// Serializes the ledger to JSON for persistence.
    pub fn to_json(&self) -> Result<String, BillingError> {
        serde_json::to_string(self)
            .map_err(|error| BillingError::Backend(format!("cannot serialize ledger: {error}")))
    }

    /// Restores a ledger from JSON.
    pub fn from_json(json: &str) -> Result<Self, BillingError> {
        serde_json::from_str(json)
            .map_err(|error| BillingError::Backend(format!("cannot parse ledger: {error}")))
    }

    /// Writes the ledger JSON to `path` via an atomic temp-file replacement.
    pub fn save_to_path(&self, path: &Path) -> Result<(), BillingError> {
        let json = self.to_json()?;
        crate::atomic_file::atomic_write(path, json.as_bytes())
            .map_err(|error| BillingError::Backend(format!("cannot write ledger: {error}")))
    }

    /// Reads a ledger JSON file from `path`, rejecting oversized input.
    pub fn load_from_path(path: &Path) -> Result<Self, BillingError> {
        const MAX_LEDGER_BYTES: usize = 1024 * 1024;
        let bytes = crate::atomic_file::read_file_bounded(path, MAX_LEDGER_BYTES)
            .map_err(|error| BillingError::Backend(format!("cannot read ledger: {error}")))?;
        let json = std::str::from_utf8(&bytes)
            .map_err(|error| BillingError::Backend(format!("cannot read ledger: {error}")))?;
        Self::from_json(json)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    static HOST_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn noop_billing_backend_and_entitlement_states() {
        let b = NoopBillingBackend;
        assert_eq!(b.entitlement("pro.monthly"), Err(BillingError::Unsupported));
        let active = EntitlementState::Active {
            product_id: "pro.monthly".into(),
        };
        assert_ne!(active, EntitlementState::Inactive);
        assert_ne!(active, EntitlementState::Revoked);
    }

    struct FakeBilling {
        state: EntitlementState,
        confirmed: Mutex<Vec<String>>,
        fail: bool,
    }

    impl BillingBackend for FakeBilling {
        fn entitlement(&self, _product_id: &str) -> Result<EntitlementState, BillingError> {
            if self.fail {
                Err(BillingError::Backend("store offline".to_owned()))
            } else {
                Ok(self.state.clone())
            }
        }
        fn restore_entitlements(&self) -> Result<Vec<EntitlementState>, BillingError> {
            Ok(vec![self.state.clone()])
        }
        fn confirm_pending(&self, transaction_id: &str) -> Result<(), BillingError> {
            self.confirmed
                .lock()
                .unwrap()
                .push(transaction_id.to_owned());
            Ok(())
        }
    }

    #[test]
    fn ledger_tracks_purchase_pending_confirmation_and_restore() {
        let mut ledger = EntitlementLedger::new();
        assert_eq!(ledger.state("pro"), EntitlementState::Inactive);

        let active = ledger.apply_purchase(
            "pro",
            &PurchaseResult::Purchased {
                transaction_id: "tx-1".to_owned(),
            },
            10,
        );
        assert_eq!(
            active,
            EntitlementState::Active {
                product_id: "pro".to_owned()
            }
        );
        assert_eq!(ledger.active_product_ids(), vec!["pro".to_owned()]);
        assert!(ledger.record("pro").unwrap().confirmed);

        let pending = ledger.apply_purchase("coins", &PurchaseResult::Pending, 20);
        assert_eq!(pending, EntitlementState::Pending);
        assert!(!ledger.record("coins").unwrap().confirmed);
        assert_eq!(
            ledger.confirm_pending("coins", "tx-2", 30).unwrap(),
            EntitlementState::Active {
                product_id: "coins".to_owned()
            }
        );
        assert_eq!(
            ledger.record("coins").unwrap().transaction_id.as_deref(),
            Some("tx-2")
        );
        assert!(ledger.confirm_pending("missing", "tx-3", 40).is_err());

        ledger.restore_ids(&["yearly".to_owned()], 50);
        assert_eq!(ledger.active_product_ids(), vec!["coins", "pro", "yearly"]);

        ledger.revoke("pro", 60);
        assert_eq!(ledger.state("pro"), EntitlementState::Revoked);
        assert_eq!(ledger.active_product_ids(), vec!["coins", "yearly"]);

        assert_eq!(
            ledger.apply_purchase("coins", &PurchaseResult::Cancelled, 70),
            EntitlementState::Active {
                product_id: "coins".to_owned()
            }
        );
    }

    #[test]
    fn ledger_refresh_updates_state_and_keeps_it_on_failure() {
        let mut ledger = EntitlementLedger::new();
        ledger.store_state("pro", EntitlementState::Inactive, 0);
        let fake = FakeBilling {
            state: EntitlementState::Active {
                product_id: "pro".to_owned(),
            },
            confirmed: Mutex::new(Vec::new()),
            fail: false,
        };
        assert_eq!(
            ledger.refresh(&fake, "pro", 10).unwrap(),
            EntitlementState::Active {
                product_id: "pro".to_owned()
            }
        );
        assert!(ledger.record("pro").unwrap().confirmed);

        let failing = FakeBilling {
            state: EntitlementState::Inactive,
            confirmed: Mutex::new(Vec::new()),
            fail: true,
        };
        assert_eq!(
            ledger.refresh(&failing, "pro", 20),
            Err(BillingError::Backend("store offline".to_owned()))
        );
        assert_eq!(
            ledger.state("pro"),
            EntitlementState::Active {
                product_id: "pro".to_owned()
            }
        );

        assert_eq!(
            NativeBillingBackend.confirm_pending("tx"),
            Err(BillingError::Unsupported)
        );
    }

    #[test]
    fn ledger_json_roundtrip_persists_entitlements() {
        let mut ledger = EntitlementLedger::new();
        ledger.apply_purchase(
            "pro.monthly",
            &PurchaseResult::Purchased {
                transaction_id: "tx-9".to_owned(),
            },
            123,
        );
        let json = ledger.to_json().unwrap();
        let restored = EntitlementLedger::from_json(&json).unwrap();
        assert_eq!(restored, ledger);
        assert_eq!(
            restored.state("pro.monthly"),
            EntitlementState::Active {
                product_id: "pro.monthly".to_owned()
            }
        );
        assert!(EntitlementLedger::from_json("{not json").is_err());

        let path = std::env::temp_dir().join(format!(
            "ameui-entitlement-{}-{}.json",
            std::process::id(),
            line!()
        ));
        ledger.save_to_path(&path).unwrap();
        let loaded = EntitlementLedger::load_from_path(&path).unwrap();
        assert_eq!(loaded, ledger);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn ledger_load_rejects_oversized_files_without_truncating_saves() {
        let path = std::env::temp_dir().join(format!(
            "ameui-entitlement-oversized-{}-{}.json",
            std::process::id(),
            line!()
        ));
        std::fs::File::create(&path)
            .unwrap()
            .set_len(1024 * 1024 + 1)
            .unwrap();
        let error = EntitlementLedger::load_from_path(&path)
            .err()
            .expect("oversized ledger must be rejected");
        assert!(
            format!("{error:?}").contains("exceeds bounded read limit"),
            "{error:?}"
        );
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn host_bridge_routes_entitlement_calls() {
        let _guard = HOST_LOCK.lock().unwrap();
        clear_billing_host_backend();
        let fake = Arc::new(FakeBilling {
            state: EntitlementState::Active {
                product_id: "pro".to_owned(),
            },
            confirmed: Mutex::new(Vec::new()),
            fail: false,
        });
        set_billing_host_backend(Arc::clone(&fake) as HostBillingBackend);
        let native = NativeBillingBackend;
        assert_eq!(
            native.entitlement("pro").unwrap(),
            EntitlementState::Active {
                product_id: "pro".to_owned()
            }
        );
        native.confirm_pending("tx-1").unwrap();
        assert_eq!(fake.confirmed.lock().unwrap().as_slice(), &["tx-1"]);
        assert_eq!(native.restore_entitlements().unwrap().len(), 1);
        clear_billing_host_backend();
        assert_eq!(native.entitlement("pro"), Err(BillingError::Unsupported));
    }
}
