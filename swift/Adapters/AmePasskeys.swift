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
        self.relyingParty = relyingParty.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        super.init()
    }

    private func validate(_ challenge: AmePasskeyChallenge) throws {
        guard challenge.isValid else {
            throw AmePasskeyError.backend("invalid passkey challenge")
        }
        let challengeRpId = challenge.rpId
            .trimmingCharacters(in: .whitespacesAndNewlines)
            .lowercased()
        guard !relyingParty.isEmpty, challengeRpId == relyingParty else {
            throw AmePasskeyError.backend("passkey challenge rpId does not match relying party")
        }
    }

    public func register(
        challenge: AmePasskeyChallenge,
        userName: String,
        userId: Data
    ) async throws -> AmePasskeyResponse {
        try validate(challenge)
        let provider = ASAuthorizationPlatformPublicKeyCredentialProvider(
            relyingPartyIdentifier: relyingParty
        )
        let request = provider.createCredentialRegistrationRequest(
            challenge: challenge.challenge,
            name: userName,
            userID: userId
        )
        return try await perform(ASAuthorizationController(requests: [request]))
    }

    public func authenticate(challenge: AmePasskeyChallenge) async throws -> AmePasskeyResponse {
        try validate(challenge)
        let provider = ASAuthorizationPlatformPublicKeyCredentialProvider(
            relyingPartyIdentifier: relyingParty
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
        if let credential = authorization.credential as? ASAuthorizationPlatformPublicKeyCredentialRegistration {
            guard let attestation = credential.rawAttestationObject else {
                finish(.failure(AmePasskeyError.backend("missing attestation object")))
                return
            }
            finish(.success(AmePasskeyResponse(
                credentialId: credential.credentialID,
                payload: attestation,
                clientDataJSON: credential.rawClientDataJSON
            )))
        } else if let credential = authorization.credential as? ASAuthorizationPlatformPublicKeyCredentialAssertion {
            finish(.success(AmePasskeyResponse(
                credentialId: credential.credentialID,
                payload: credential.rawAuthenticatorData,
                clientDataJSON: credential.rawClientDataJSON,
                signature: credential.signature
            )))
        } else {
            finish(.failure(AmePasskeyError.backend("unsupported credential type")))
        }
    }

    public func authorizationController(
        controller: ASAuthorizationController,
        didCompleteWithError error: Error
    ) {
        if let authError = error as? ASAuthorizationError, authError.code == .canceled {
            finish(.failure(AmePasskeyError.cancelled))
        } else {
            finish(.failure(AmePasskeyError.backend(error.localizedDescription)))
        }
    }

    private func finish(_ result: Result<AmePasskeyResponse, Error>) {
        guard let continuation else { return }
        self.continuation = nil
        continuation.resume(with: result)
    }

    public func presentationAnchor(for controller: ASAuthorizationController) -> ASPresentationAnchor {
        Self.keyWindow() ?? ASPresentationAnchor()
    }
}
