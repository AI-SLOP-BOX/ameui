// Android Credential Manager reference adapter for `WebAuthnBackend` (#2603).
//
// Mirrors `src/platform/webauthn.rs`. Requires the Digital Asset Links file
// `https://<rp_id>/.well-known/assetlinks.json` hosted by the app domain and:
//
//   implementation("androidx.credentials:credentials:1.3.0")
//   implementation("androidx.credentials:credentials-play-services-auth:1.3.0")
//
// Validate `PasskeyChallenge` (`rp_id` non-blank and `challenge` non-empty)
// before dispatching to Credential Manager. User cancellation maps to
// `PasskeyError.Cancelled`.

package ui.ame.mobile

import android.content.Context
import org.json.JSONArray
import org.json.JSONObject
import androidx.credentials.CreatePublicKeyCredentialRequest
import androidx.credentials.CreatePublicKeyCredentialResponse
import androidx.credentials.exceptions.CreateCredentialCancellationException
import androidx.credentials.CredentialManager
import androidx.credentials.GetCredentialRequest
import androidx.credentials.GetCredentialResponse
import androidx.credentials.GetPublicKeyCredentialOption
import androidx.credentials.PublicKeyCredential
import androidx.credentials.exceptions.GetCredentialCancellationException

data class AmePasskeyChallenge(
    val rpId: String,
    val challenge: ByteArray
) {
    val isValid: Boolean
        get() = rpId.isNotBlank() && challenge.isNotEmpty()
}

data class AmePasskeyResponse(
    val credentialId: ByteArray,
    val payload: ByteArray
)

sealed class AmePasskeyResult {
    data class Success(val response: AmePasskeyResponse) : AmePasskeyResult()
    object Cancelled : AmePasskeyResult()
    data class Error(val message: String) : AmePasskeyResult()
}

class AmePasskeys(private val context: Context) {
    private val manager = CredentialManager.create(context)

    fun register(
        challenge: AmePasskeyChallenge,
        userName: String,
        userId: ByteArray,
        onResult: (AmePasskeyResult) -> Unit
    ) {
        if (!challenge.isValid) {
            onResult(AmePasskeyResult.Error("invalid passkey challenge"))
            return
        }
        val requestJson = JSONObject()
            .put("challenge", challenge.challenge.toBase64Url())
            .put(
                "rp",
                JSONObject()
                    .put("id", challenge.rpId)
                    .put("name", challenge.rpId)
            )
            .put(
                "user",
                JSONObject()
                    .put("id", userId.toBase64Url())
                    .put("name", userName)
                    .put("displayName", userName)
            )
            .put(
                "pubKeyCredParams",
                JSONArray()
                    .put(JSONObject().put("type", "public-key").put("alg", -7))
                    .put(JSONObject().put("type", "public-key").put("alg", -257))
            )
            .toString()
        val request = CreatePublicKeyCredentialRequest(requestJson)
        manager.createCredentialAsync(
            request = request,
            context = context,
            cancellationSignal = null,
            executor = Runnable::run,
            callback = object : androidx.credentials.CredentialManagerCallback<
                CreatePublicKeyCredentialResponse, androidx.credentials.exceptions.CreateCredentialException> {
                override fun onResult(result: CreatePublicKeyCredentialResponse) {
                    val json = result.registrationResponseJson
                    onResult(
                        AmePasskeyResult.Success(
                            AmePasskeyResponse(
                                credentialIdFromJson(json),
                                json.toByteArray(Charsets.UTF_8)
                            )
                        )
                    )
                }

                override fun onError(e: androidx.credentials.exceptions.CreateCredentialException) {
                    if (e is CreateCredentialCancellationException) {
                        onResult(AmePasskeyResult.Cancelled)
                    } else {
                        onResult(AmePasskeyResult.Error(e.message ?: "create credential failed"))
                    }
                }
            }
        )
    }

    fun authenticate(
        challenge: AmePasskeyChallenge,
        onResult: (AmePasskeyResult) -> Unit
    ) {
        if (!challenge.isValid) {
            onResult(AmePasskeyResult.Error("invalid passkey challenge"))
            return
        }
        val requestJson = JSONObject()
            .put("challenge", challenge.challenge.toBase64Url())
            .put("rpId", challenge.rpId)
            .toString()
        val option = GetPublicKeyCredentialOption(requestJson = requestJson)
        val request = GetCredentialRequest(listOf(option))
        manager.getCredentialAsync(
            request = request,
            context = context,
            cancellationSignal = null,
            executor = Runnable::run,
            callback = object : androidx.credentials.CredentialManagerCallback<
                GetCredentialResponse, androidx.credentials.exceptions.GetCredentialException> {
                override fun onResult(result: GetCredentialResponse) {
                    val credential = result.credential
                    when (credential) {
                        is PublicKeyCredential -> {
                            val json = credential.authenticationResponseJson
                            onResult(
                                AmePasskeyResult.Success(
                                    AmePasskeyResponse(
                                        credentialIdFromJson(json),
                                        json.toByteArray(Charsets.UTF_8)
                                    )
                                )
                            )
                        }
                        else -> onResult(AmePasskeyResult.Error("unsupported credential type"))
                    }
                }

                override fun onError(e: androidx.credentials.exceptions.GetCredentialException) {
                    if (e is GetCredentialCancellationException) {
                        onResult(AmePasskeyResult.Cancelled)
                    } else {
                        onResult(AmePasskeyResult.Error(e.message ?: "get credential failed"))
                    }
                }
            }
        )
    }
}

private fun ByteArray.toBase64Url(): String =
    android.util.Base64.encodeToString(
        this,
        android.util.Base64.URL_SAFE or android.util.Base64.NO_WRAP or android.util.Base64.NO_PADDING
    )

private fun credentialIdFromJson(json: String): ByteArray {
    return try {
        val id = JSONObject(json).optString("id", "")
        if (id.isEmpty()) ByteArray(0) else android.util.Base64.decode(
            id,
            android.util.Base64.URL_SAFE or android.util.Base64.NO_WRAP or android.util.Base64.NO_PADDING
        )
    } catch (_: Throwable) {
        ByteArray(0)
    }
}
