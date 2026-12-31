// ASAuthorizationController reference adapter for `WebAuthnBackend` (#2603).
//
// Mirrors `src/platform/webauthn.rs`. Use iOS 16+ Associated Domains with
// `webcredentials:<rp_id>` and a valid `PasskeyChallenge` (non-blank `rp_id`,
// non-empty `challenge`) before calling `register` / `authenticate`.

import AuthenticationServices
import Foundation

public struct AmePasskeyChallenge: Equatable {
    public let rpId: String
    public let challenge: Data

    public var isValid: Bool {
        !rpId.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty && !challenge.isEmpty
    }
}

public struct AmePasskeyResponse: Equatable {
    public let credentialId: Data
    public let payload: Data
    public let clientDataJSON: Data
    public let signature: Data?

    public init(credentialId: Data, payload: Data, clientDataJSON: Data, signature: Data? = nil) {
        self.credentialId = credentialId
        self.payload = payload
        self.clientDataJSON = clientDataJSON
        self.signature = signature
    }
}

public enum AmePasskeyError: Error {
    case unsupported
    case cancelled
    case backend(String)
}

@available(iOS 16.0, *)
@MainActor
public final class AmePasskeys: NSObject, ASAuthorizationControllerDelegate,
                                    ASAuthorizationControllerPresentationContextProviding {
    private let relyingParty: String
    private var continuation: CheckedContinuation<AmePasskeyResponse, Error>?

    public init(relyingParty: String) {
        self.relyingParty = relyingParty
        super.init()
    }

    public func register(
        challenge: AmePasskeyChallenge,
        userName: String,
        userId: Data
    ) async throws -> AmePasskeyResponse {
        guard challenge.isValid else {
            throw AmePasskeyError.backend("invalid passkey challenge")
        }
        let provider = ASAuthorizationPlatformPublicKeyCredentialProvider(
            relyingPartyIdentifier: challenge.rpId
        )
        let request = provider.createCredentialRegistrationRequest(
            challenge: challenge.challenge,
            name: userName,
            userID: userId
        )
        return try await perform(ASAuthorizationController(requests: [request]))
    }

    public func authenticate(challenge: AmePasskeyChallenge) async throws -> AmePasskeyResponse {
        guard challenge.isValid else {
            throw AmePasskeyError.backend("invalid passkey challenge")
        }
        let provider = ASAuthorizationPlatformPublicKeyCredentialProvider(
            relyingPartyIdentifier: challenge.rpId
        )
        let request = provider.createCredentialAssertionRequest(challenge: challenge.challenge)
        return try await perform(ASAuthorizationController(requests: [request]))
    }

    private func perform(_ controller: ASAuthorizationController) async throws -> AmePasskeyResponse {
        controller.delegate = self
        controller.presentationContextProvider = self
        return try await withCheckedThrowingContinuation { continuation in
            guard self.continuation == nil else {
                continuation.resume(throwing: AmePasskeyError.backend("request already in progress"))
                return
            }
            self.continuation = continuation
            controller.performRequests()
        }
    }

    private static func keyWindow() -> UIWindow? {
        let windows = UIApplication.shared.connectedScenes
            .compactMap { $0 as? UIWindowScene }
            .flatMap { $0.windows }
        return windows.first { $0.isKeyWindow } ?? windows.first
    }

    public func authorizationController(
        controller: ASAuthorizationController,
        didCompleteWithAuthorization authorization: ASAuthorization
    ) {
        let response: AmePasskeyResponse?
        if let credential = authorization.credential as? ASAuthorizationPlatformPublicKeyCredentialRegistration {
            response = AmePasskeyResponse(
                credentialId: credential.credentialID,
                payload: credential.rawAttestationObject ?? Data(),
                clientDataJSON: credential.rawClientDataJSON
            )
        } else if let credential = authorization.credential as? ASAuthorizationPlatformPublicKeyCredentialAssertion {
            response = AmePasskeyResponse(
                credentialId: credential.credentialID,
                payload: credential.rawAuthenticatorData,
                clientDataJSON: credential.rawClientDataJSON,
                signature: credential.signature
            )
        } else {
            response = nil
        }
        if let response {
            continuation?.resume(returning: response)
        } else {
            continuation?.resume(throwing: AmePasskeyError.backend("unsupported credential type"))
        }
        continuation = nil
    }

    public func authorizationController(
        controller: ASAuthorizationController,
        didCompleteWithError error: Error
    ) {
        if let authError = error as? ASAuthorizationError, authError.code == .canceled {
            continuation?.resume(throwing: AmePasskeyError.cancelled)
        } else {
            continuation?.resume(throwing: AmePasskeyError.backend(error.localizedDescription))
        }
        continuation = nil
    }

    public func presentationAnchor(for controller: ASAuthorizationController) -> ASPresentationAnchor {
        Self.keyWindow() ?? ASPresentationAnchor()
    }
}
