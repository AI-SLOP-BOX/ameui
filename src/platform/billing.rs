//! StoreKit / Play Billing entitlement lifecycle (#1440).

#[derive(Debug, Clone, PartialEq, Eq)]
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
    VerificationFailed(String),
}

pub trait BillingBackend: Send + Sync {
    fn entitlement(&self, product_id: &str) -> Result<EntitlementState, BillingError>;
}

#[derive(Debug, Default)]
pub struct NoopBillingBackend;

impl BillingBackend for NoopBillingBackend {
    fn entitlement(&self, _product_id: &str) -> Result<EntitlementState, BillingError> {
        Err(BillingError::Unsupported)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
