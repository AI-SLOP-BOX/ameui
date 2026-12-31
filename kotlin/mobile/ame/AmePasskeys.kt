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
import androidx.credentials.CreatePublicKeyCredentialRequest
import androidx.credentials.CreatePublicKeyCredentialResponse
import androidx.credentials.CreateCredentialCancellationException
import androidx.credentials.CredentialManager
import androidx.credentials.CustomCredential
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

class AmePasskeys(context: Context) {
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
        val requestJson = """
            {"challenge":"${challenge.challenge.toBase64Url()}",
             "rp":{"id":"${challenge.rpId}","name":"${challenge.rpId}"},
             "user":{"id":"${userId.toBase64Url()}","name":"$userName","displayName":"$userName"},
             "pubKeyCredParams":[{"type":"public-key","alg":-7},{"type":"public-key","alg":-257}]}
        """.trimIndent()
        val request = CreatePublicKeyCredentialRequest(requestJson)
        manager.createCredentialAsync(
            request = request,
            context = null,
            cancellationSignal = null,
            executor = Runnable::run,
            callback = object : androidx.credentials.CredentialManagerCallback<
                CreatePublicKeyCredentialResponse, androidx.credentials.exceptions.CreateCredentialException> {
                override fun onResult(result: CreatePublicKeyCredentialResponse) {
                    onResult(
                        AmePasskeyResult.Success(
                            AmePasskeyResponse(result.registrationResponseJson.toByteArray(), result.registrationResponseJson.toByteArray())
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
        val option = GetPublicKeyCredentialOption(
            requestJson = """{"challenge":"${challenge.challenge.toBase64Url()}","rpId":"${challenge.rpId}"}"""
        )
        val request = GetCredentialRequest(listOf(option))
        manager.getCredentialAsync(
            request = request,
            context = null,
            cancellationSignal = null,
            executor = Runnable::run,
            callback = object : androidx.credentials.CredentialManagerCallback<
                GetCredentialResponse, androidx.credentials.exceptions.GetCredentialException> {
                override fun onResult(result: GetCredentialResponse) {
                    val credential = result.credential
                    when (credential) {
                        is PublicKeyCredential -> onResult(
                            AmePasskeyResult.Success(
                                AmePasskeyResponse(ByteArray(0), credential.authenticationResponseJson.toByteArray())
                            )
                        )
                        is CustomCredential -> onResult(
                            AmePasskeyResult.Success(
                                AmePasskeyResponse(ByteArray(0), credential.data.toByteArray())
                            )
                        )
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
    java.util.Base64.getUrlEncoder().withoutPadding().encodeToString(this)
