// StoreKit 2 reference adapter for `InAppPurchasePlugin` / `BillingBackend` (#2602).
//
// Mirrors `src/platform/in_app_purchase.rs` and `src/platform/billing.rs`.
// Register the Swift instance with `set_in_app_purchase_host_plugin` and
// `set_billing_host_backend` through your Rust/Swift bridge.
//
// Transaction verification: in production, send the JWS (`Transaction.jwsRepresentation`)
// or receipt to your server and verify it there before granting entitlements or
// calling `confirm_pending(transaction_id:)`. `confirm_pending` calls
// `transaction.finish()` only for verified transactions.

import StoreKit

public struct AmeStoreProduct: Equatable {
    public let id: String
    public let displayName: String
    public let formattedPrice: String
}

public enum AmePurchaseResult {
    case purchased(transactionId: String)
    case pending
    case cancelled
}

public enum AmePurchaseError: Error {
    case unsupported
    case productNotFound
    case backend(String)
}

@MainActor
public final class AmeStoreKitBilling {
    private var products: [String: Product] = [:]
    private var pendingTransactions: [String: Transaction] = [:]

    public init() {}

    public func fetchProducts(ids: [String]) async throws -> [AmeStoreProduct] {
        let fetched = try await Product.products(for: ids)
        var result: [AmeStoreProduct] = []
        for id in ids {
            guard let product = fetched.first(where: { $0.id == id }) else {
                throw AmePurchaseError.productNotFound
            }
            products[id] = product
            result.append(
                AmeStoreProduct(
                    id: product.id,
                    displayName: product.displayName,
                    formattedPrice: product.displayPrice
                )
            )
        }
        return result
    }

    public func purchase(productId: String) async throws -> AmePurchaseResult {
        let product: Product
        if let cached = products[productId] {
            product = cached
        } else {
            guard let fetched = try await Product.products(for: [productId]).first else {
                throw AmePurchaseError.productNotFound
            }
            products[productId] = fetched
            product = fetched
        }
        let result = try await product.purchase()
        switch result {
        case .success(let verification):
            guard case .verified(let transaction) = verification else {
                throw AmePurchaseError.backend("unverified StoreKit transaction")
            }
            pendingTransactions[String(transaction.id)] = transaction
            // Unlock locally; call `confirmPending` after server verification.
            return .purchased(transactionId: String(transaction.id))
        case .pending:
            return .pending
        case .userCancelled:
            return .cancelled
        @unknown default:
            return .cancelled
        }
    }

    public func restorePurchases() async throws -> [String] {
        var active: [String] = []
        for await result in Transaction.currentEntitlements {
            if case .verified(let transaction) = result,
               transaction.revocationDate == nil {
                pendingTransactions[String(transaction.id)] = transaction
                active.append(transaction.productID)
            }
        }
        return Array(Set(active)).sorted()
    }

    /// Finishes a previously purchased transaction after server-side verification.
    public func confirmPending(transactionId: String) async throws {
        let transaction: Transaction
        if let cached = pendingTransactions[transactionId] {
            transaction = cached
        } else {
            guard let numericId = UInt64(transactionId) else {
                throw AmePurchaseError.backend("invalid transaction \(transactionId)")
            }
            var found: Transaction?
            for await result in Transaction.unfinished {
                if case .verified(let candidate) = result,
                   candidate.id == numericId {
                    found = candidate
                    break
                }
            }
            guard let latest = found else {
                throw AmePurchaseError.backend("unknown transaction \(transactionId)")
            }
            guard latest.revocationDate == nil else {
                throw AmePurchaseError.backend("revoked transaction \(transactionId)")
            }
            transaction = latest
        }
        await transaction.finish()
        pendingTransactions.removeValue(forKey: transactionId)
    }

    public func entitlement(productId: String) async -> Bool {
        for await result in Transaction.currentEntitlements {
            if case .verified(let transaction) = result,
               transaction.productID == productId,
               transaction.revocationDate == nil {
                return true
            }
        }
        return false
    }
}
