// Google Play Billing Library reference adapter for `InAppPurchasePlugin` /
// `BillingBackend` (#2602).
//
// Mirrors `src/platform/in_app_purchase.rs` and `src/platform/billing.rs`.
// Play Billing stays an optional host Gradle dependency; Rust never depends on
// it. Register this adapter with `set_in_app_purchase_host_plugin` and
// `set_billing_host_backend` from the host.
//
//   implementation("com.android.billingclient:billing-ktx:7.1.1")
//
// Transaction verification: in production, send the purchase token to your
// server (Play Developer API `purchases.products.get` / `subscriptionsv2.get`)
// before granting entitlements. `confirmPending(transactionId)` acknowledges
// the purchase only after server verification.

package ui.ame.mobile

import android.app.Activity
import android.content.Context
import com.android.billingclient.api.AcknowledgePurchaseParams
import com.android.billingclient.api.BillingClient
import com.android.billingclient.api.BillingClientStateListener
import com.android.billingclient.api.BillingFlowParams
import com.android.billingclient.api.BillingResult
import com.android.billingclient.api.ProductDetails
import com.android.billingclient.api.PendingPurchasesParams
import com.android.billingclient.api.Purchase
import com.android.billingclient.api.PurchasesUpdatedListener
import com.android.billingclient.api.QueryProductDetailsParams
import com.android.billingclient.api.QueryPurchasesParams

data class AmeStoreProduct(
    val id: String,
    val displayName: String,
    val formattedPrice: String
)

sealed class AmePurchaseResult {
    data class Purchased(val transactionId: String) : AmePurchaseResult()
    object Pending : AmePurchaseResult()
    object Cancelled : AmePurchaseResult()
}

class AmePlayBilling(context: Context) {
    private var connected = false
    private var pendingPurchase: ((AmePurchaseResult) -> Unit)? = null
    private val detailsCache = mutableMapOf<String, ProductDetails>()

    private val purchasesUpdated = PurchasesUpdatedListener { result, purchases ->
        val callback = pendingPurchase
        pendingPurchase = null
        when (result.responseCode) {
            BillingClient.BillingResponseCode.OK -> {
                val purchase = purchases?.firstOrNull()
                if (purchase == null) {
                    callback?.invoke(AmePurchaseResult.Cancelled)
                } else when (purchase.purchaseState) {
                    Purchase.PurchaseState.PURCHASED ->
                        callback?.invoke(AmePurchaseResult.Purchased(purchase.purchaseToken))
                    Purchase.PurchaseState.PENDING ->
                        callback?.invoke(AmePurchaseResult.Pending)
                    else -> callback?.invoke(AmePurchaseResult.Cancelled)
                }
            }
            BillingClient.BillingResponseCode.USER_CANCELED ->
                callback?.invoke(AmePurchaseResult.Cancelled)
            else -> callback?.invoke(AmePurchaseResult.Cancelled)
        }
    }

    val client: BillingClient = BillingClient.newBuilder(context)
        .setListener(purchasesUpdated)
        .enablePendingPurchases(PendingPurchasesParams.newBuilder().enableOneTimeProducts().build())
        .build()

    fun start(onReady: (Boolean) -> Unit) {
        client.startConnection(object : BillingClientStateListener {
            override fun onBillingSetupFinished(result: BillingResult) {
                connected = result.responseCode == BillingClient.BillingResponseCode.OK
                onReady(connected)
            }
            override fun onBillingServiceDisconnected() {
                connected = false
            }
        })
    }

    fun fetchProducts(
        productIds: List<String>,
        onResult: (List<AmeStoreProduct>) -> Unit
    ) {
        val products = productIds.flatMap { id ->
            PRODUCT_TYPES.map { type ->
                QueryProductDetailsParams.Product.newBuilder()
                    .setProductId(id)
                    .setProductType(type)
                    .build()
            }
        }
        val params = QueryProductDetailsParams.newBuilder().setProductList(products).build()
        client.queryProductDetailsAsync(params) { result, details ->
            if (result.responseCode != BillingClient.BillingResponseCode.OK) {
                onResult(emptyList())
                return@queryProductDetailsAsync
            }
            details.forEach { detailsCache[it.productId] = it }
            onResult(details.mapNotNull { it.toProduct() })
        }
    }

    fun purchase(activity: Activity, productId: String, onResult: (AmePurchaseResult) -> Unit) {
        if (pendingPurchase != null) {
            onResult(AmePurchaseResult.Cancelled)
            return
        }
        pendingPurchase = onResult
        val cached = detailsCache[productId]
        if (cached != null) {
            launchFlow(activity, cached)
            return
        }
        fetchProducts(listOf(productId)) {
            val details = detailsCache[productId]
            if (details == null) {
                pendingPurchase = null
                onResult(AmePurchaseResult.Cancelled)
            } else {
                launchFlow(activity, details)
            }
        }
    }

    private fun launchFlow(activity: Activity, details: ProductDetails) {
        val builder = BillingFlowParams.ProductDetailsParams.newBuilder()
            .setProductDetails(details)
        if (details.productType == BillingClient.ProductType.SUBS) {
            val offerToken = details.subscriptionOfferDetails?.firstOrNull()?.offerToken
            if (offerToken.isNullOrEmpty()) {
                pendingPurchase?.invoke(AmePurchaseResult.Cancelled)
                pendingPurchase = null
                return
            }
            builder.setOfferToken(offerToken)
        }
        val flow = BillingFlowParams.newBuilder()
            .setProductDetailsParamsList(listOf(builder.build()))
            .build()
        val result = client.launchBillingFlow(activity, flow)
        if (result.responseCode != BillingClient.BillingResponseCode.OK) {
            val callback = pendingPurchase
            pendingPurchase = null
            callback?.invoke(AmePurchaseResult.Cancelled)
        }
    }

    /** Restores owned products and their purchase tokens. */
    fun restorePurchases(onResult: (List<String>) -> Unit) {
        val owned = mutableListOf<String>()
        var remaining = PRODUCT_TYPES.size
        for (productType in PRODUCT_TYPES) {
            val params = QueryPurchasesParams.newBuilder()
                .setProductType(productType)
                .build()
            client.queryPurchasesAsync(params) { result, purchases ->
                if (result.responseCode == BillingClient.BillingResponseCode.OK) {
                    purchases
                        .filter { it.purchaseState == Purchase.PurchaseState.PURCHASED }
                        .flatMapTo(owned) { it.products }
                }
                remaining -= 1
                if (remaining == 0) {
                    onResult(owned.distinct())
                }
            }
        }
    }

    /** Acknowledges a purchase token after server-side verification. */
    fun confirmPending(purchaseToken: String, onDone: (Boolean) -> Unit) {
        val params = AcknowledgePurchaseParams.newBuilder()
            .setPurchaseToken(purchaseToken)
            .build()
        client.acknowledgePurchase(params) { result ->
            onDone(result.responseCode == BillingClient.BillingResponseCode.OK)
        }
    }

    private fun ProductDetails.toProduct(): AmeStoreProduct? {
        if (productType == BillingClient.ProductType.INAPP) {
            val price = oneTimePurchaseOfferDetails?.formattedPrice ?: return null
            return AmeStoreProduct(productId, name, price)
        }
        val offer = subscriptionOfferDetails?.firstOrNull() ?: return null
        val price = offer.pricingPhases.pricingPhaseList.firstOrNull()?.formattedPrice.orEmpty()
        return AmeStoreProduct(productId, name, price)
    }

    private companion object {
        val PRODUCT_TYPES = listOf(
            BillingClient.ProductType.SUBS,
            BillingClient.ProductType.INAPP
        )
    }
}
