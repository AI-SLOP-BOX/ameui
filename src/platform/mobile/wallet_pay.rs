//! Wallet Pay contract for Apple Pay and Google Pay (#2630).
//!
//! SDK and merchant configuration bindings belong in the optional
//! `ameui-wallet-pay` plugin crate (`PKPaymentAuthorizationController` on
//! Apple platforms, Google Pay API on Android/Web). Unsupported hosts use
//! [`NoopWalletPayBackend`]. Payment tokens are redacted from `Debug`.

/// Wallet payment provider.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WalletPayProvider {
    ApplePay,
    GooglePay,
}

/// Currency code (ISO 4217, e.g. `JPY`).
pub fn validate_currency_code(code: &str) -> Result<(), WalletPayError> {
    if code.len() == 3 && code.chars().all(|c| c.is_ascii_uppercase()) {
        Ok(())
    } else {
        Err(WalletPayError::InvalidRequest(
            "currency_code must be a 3-letter uppercase ISO 4217 code".to_string(),
        ))
    }
}

/// Country code (ISO 3166-1 alpha-2, e.g. `JP`).
pub fn validate_country_code(code: &str) -> Result<(), WalletPayError> {
    if code.len() == 2 && code.chars().all(|c| c.is_ascii_uppercase()) {
        Ok(())
    } else {
        Err(WalletPayError::InvalidRequest(
            "country_code must be a 2-letter uppercase ISO 3166 code".to_string(),
        ))
    }
}

/// A line item in a payment sheet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaymentItem {
    pub label: String,
    pub amount: i64,
    pub currency_code: String,
}

impl PaymentItem {
    /// Validates the label, non-negative amount, and currency.
    pub fn validate(&self) -> Result<(), WalletPayError> {
        if self.label.trim().is_empty() || self.label.len() > 128 {
            return Err(WalletPayError::InvalidRequest(
                "payment item label must be 1..=128 characters".to_string(),
            ));
        }
        if self.amount < 0 {
            return Err(WalletPayError::InvalidRequest(
                "payment item amount must not be negative".to_string(),
            ));
        }
        validate_currency_code(&self.currency_code)
    }
}

/// Payment sheet request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaymentRequest {
    pub provider: WalletPayProvider,
    /// Apple Pay merchant identifier or Google Pay merchant id.
    pub merchant_id: String,
    pub country_code: String,
    pub currency_code: String,
    pub items: Vec<PaymentItem>,
    /// Minor-unit total; must equal the sum of item amounts.
    pub total: i64,
}

impl PaymentRequest {
    /// Validates every field, including that `total` matches the item sum.
    pub fn validate(&self) -> Result<(), WalletPayError> {
        if self.merchant_id.trim().is_empty() || self.merchant_id.len() > 128 {
            return Err(WalletPayError::InvalidRequest(
                "merchant_id must be 1..=128 characters".to_string(),
            ));
        }
        validate_country_code(&self.country_code)?;
        validate_currency_code(&self.currency_code)?;
        if self.items.is_empty() || self.items.len() > 64 {
            return Err(WalletPayError::InvalidRequest(
                "payment request requires 1..=64 items".to_string(),
            ));
        }
        let mut sum: i64 = 0;
        for item in &self.items {
            item.validate()?;
            if item.currency_code != self.currency_code {
                return Err(WalletPayError::InvalidRequest(
                    "all items must use the request currency".to_string(),
                ));
            }
            sum = sum
                .checked_add(item.amount)
                .ok_or_else(|| WalletPayError::InvalidRequest("amount overflow".to_string()))?;
        }
        if self.total < 0 || self.total != sum {
            return Err(WalletPayError::InvalidRequest(
                "total must equal the sum of item amounts".to_string(),
            ));
        }
        Ok(())
    }
}

/// Outcome of the payment sheet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WalletPayStatus {
    Authorized,
    Cancelled,
    Failed,
}

/// Result returned by the wallet sheet.
#[derive(Clone, PartialEq, Eq)]
pub struct WalletPayResult {
    pub provider: WalletPayProvider,
    pub status: WalletPayStatus,
    /// Opaque payment token (redacted from debug output).
    pub payment_token: Option<String>,
    pub transaction_id: Option<String>,
}

impl std::fmt::Debug for WalletPayResult {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WalletPayResult")
            .field("provider", &self.provider)
            .field("status", &self.status)
            .field(
                "payment_token",
                &self.payment_token.as_ref().map(|_| "<redacted>"),
            )
            .field("transaction_id", &self.transaction_id)
            .finish()
    }
}

/// Errors returned by wallet pay backends.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WalletPayError {
    Unsupported,
    ProviderUnavailable(WalletPayProvider),
    InvalidRequest(String),
    Cancelled,
    Backend(String),
}

impl std::fmt::Display for WalletPayError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unsupported => f.write_str("wallet pay is unsupported on this host"),
            Self::ProviderUnavailable(_) => f.write_str("wallet pay provider is unavailable"),
            Self::InvalidRequest(reason) => write!(f, "invalid payment request: {reason}"),
            Self::Cancelled => f.write_str("payment was cancelled by the user"),
            Self::Backend(reason) => write!(f, "wallet pay backend error: {reason}"),
        }
    }
}

impl std::error::Error for WalletPayError {}

/// Backend contract for Apple Pay / Google Pay.
pub trait WalletPayBackend: Send + Sync {
    /// Returns whether `provider` can present a payment sheet on this device.
    fn is_available(&self, provider: WalletPayProvider) -> bool;
    /// Presents the payment sheet and completes the transaction.
    fn authorize(&self, request: &PaymentRequest) -> Result<WalletPayResult, WalletPayError>;
    /// Cancels an in-flight payment sheet, if any.
    fn cancel(&self) -> Result<(), WalletPayError>;
}

/// No-op wallet pay backend used without the plugin binding.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopWalletPayBackend;

impl WalletPayBackend for NoopWalletPayBackend {
    fn is_available(&self, _provider: WalletPayProvider) -> bool {
        false
    }

    fn authorize(&self, request: &PaymentRequest) -> Result<WalletPayResult, WalletPayError> {
        request.validate()?;
        Err(WalletPayError::Unsupported)
    }

    fn cancel(&self) -> Result<(), WalletPayError> {
        Err(WalletPayError::Unsupported)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request() -> PaymentRequest {
        PaymentRequest {
            provider: WalletPayProvider::ApplePay,
            merchant_id: "merchant.com.example.app".into(),
            country_code: "JP".into(),
            currency_code: "JPY".into(),
            items: vec![
                PaymentItem {
                    label: "Coffee".into(),
                    amount: 500,
                    currency_code: "JPY".into(),
                },
                PaymentItem {
                    label: "Tax".into(),
                    amount: 50,
                    currency_code: "JPY".into(),
                },
            ],
            total: 550,
        }
    }

    #[test]
    fn validates_request_codes_and_totals() {
        assert!(request().validate().is_ok());
        assert!(validate_currency_code("JPY").is_ok());
        assert!(validate_currency_code("jpy").is_err());
        assert!(validate_currency_code("JP").is_err());
        assert!(validate_country_code("JP").is_ok());
        assert!(validate_country_code("jpn").is_err());

        let bad_total = PaymentRequest {
            total: 100,
            ..request()
        };
        assert!(bad_total.validate().is_err());
        let bad_merchant = PaymentRequest {
            merchant_id: "  ".into(),
            ..request()
        };
        assert!(bad_merchant.validate().is_err());
        let mut items = request();
        items.items[0].amount = -1;
        items.total = 49;
        assert!(items.validate().is_err());
        let mut mixed = request();
        mixed.items[0].currency_code = "USD".into();
        assert!(mixed.validate().is_err());
        let mut overflow = request();
        overflow.items = vec![PaymentItem {
            label: "Big".into(),
            amount: i64::MAX,
            currency_code: "JPY".into(),
        }];
        overflow.total = i64::MAX;
        overflow.items.push(PaymentItem {
            label: "One".into(),
            amount: 1,
            currency_code: "JPY".into(),
        });
        assert!(overflow.validate().is_err());
    }

    #[test]
    fn result_debug_redacts_payment_token() {
        let result = WalletPayResult {
            provider: WalletPayProvider::GooglePay,
            status: WalletPayStatus::Authorized,
            payment_token: Some("super-secret-token".into()),
            transaction_id: Some("tx-1".into()),
        };
        let debug = format!("{result:?}");
        assert!(debug.contains("<redacted>"));
        assert!(!debug.contains("super-secret-token"));
    }

    #[test]
    fn noop_backend_reports_unsupported() {
        let backend = NoopWalletPayBackend;
        assert!(!backend.is_available(WalletPayProvider::ApplePay));
        assert_eq!(
            backend.authorize(&request()),
            Err(WalletPayError::Unsupported)
        );
        assert_eq!(backend.cancel(), Err(WalletPayError::Unsupported));
        let bad = PaymentRequest {
            total: 1,
            ..request()
        };
        assert!(matches!(
            backend.authorize(&bad),
            Err(WalletPayError::InvalidRequest(_))
        ));
    }
}
