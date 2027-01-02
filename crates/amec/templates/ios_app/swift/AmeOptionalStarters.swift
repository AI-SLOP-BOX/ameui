// Optional iOS starter references for the Tier 3 mobile contracts listed in
// #2566: in-app purchase, BLE, geolocation, and WebAuthn. Each type is a
// minimal, compiling starting point that an app wires into its own
// `register_host_*` adapters; none of them is installed by default.

import AuthenticationServices
import CoreBluetooth
import CoreLocation
import StoreKit
import UIKit

/// StoreKit 2 reference for `platform::in_app_purchase`.
public final class AmeInAppPurchaseStarter {
    public init() {}

    public func displayPrice(productID: String) async throws -> String? {
        let products = try await Product.products(for: [productID])
        return products.first?.displayPrice
    }

    /// Purchases `productID` and returns true when the transaction verified
    /// and was finished.
    public func purchase(productID: String) async throws -> Bool {
        guard let product = try await Product.products(for: [productID]).first else {
            return false
        }
        let result = try await product.purchase()
        switch result {
        case .success(.verified(let transaction)):
            await transaction.finish()
            return true
        case .success(.unverified), .pending, .userCancelled:
            return false
        @unknown default:
            return false
        }
    }
}

/// CoreBluetooth central reference for `platform::ble`.
public final class AmeBleStarter: NSObject, CBCentralManagerDelegate {
    private var central: CBCentralManager?
    public private(set) var state: CBManagerState = .unknown

    public override init() {
        super.init()
    }

    public func start() {
        central = CBCentralManager(delegate: self, queue: nil)
    }

    public func scan(serviceUUIDs: [CBUUID] = []) {
        guard let central, central.state == .poweredOn else { return }
        central.scanForPeripherals(
            withServices: serviceUUIDs.isEmpty ? nil : serviceUUIDs
        )
    }

    public func stop() {
        central?.stopScan()
    }

    public func centralManagerDidUpdateState(_ central: CBCentralManager) {
        state = central.state
    }
}

/// CoreLocation reference for `platform::geolocation`.
public final class AmeGeolocationStarter: NSObject, CLLocationManagerDelegate {
    private let manager = CLLocationManager()
    public var onLocation: ((CLLocationCoordinate2D?) -> Void)?

    public override init() {
        super.init()
        manager.delegate = self
    }

    public func requestLocation() {
        manager.requestWhenInUseAuthorization()
        manager.requestLocation()
    }

    public func locationManager(
        _ manager: CLLocationManager,
        didUpdateLocations locations: [CLLocation]
    ) {
        onLocation?(locations.last?.coordinate)
    }

    public func locationManager(_ manager: CLLocationManager, didFailWithError error: Error) {
        onLocation?(nil)
    }
}

/// AuthenticationServices reference for `platform::webauthn`.
public final class AmeWebAuthnStarter: NSObject,
    ASAuthorizationControllerDelegate,
    ASAuthorizationControllerPresentationContextProviding
{
    public var onCredential: ((String?) -> Void)?

    public override init() {
        super.init()
    }

    public func beginRegistration(relyingParty: String, challenge: Data, userName: String) {
        let provider = ASAuthorizationPlatformPublicKeyCredentialProvider(
            relyingPartyIdentifier: relyingParty
        )
        let request = provider.createCredentialRegistrationRequest(
            challenge: challenge,
            name: userName,
            userID: Data(userName.utf8)
        )
        let controller = ASAuthorizationController(authorizationRequests: [request])
        controller.delegate = self
        controller.presentationContextProvider = self
        controller.performRequests()
    }

    public func authorizationController(
        controller: ASAuthorizationController,
        didCompleteWithAuthorization authorization: ASAuthorization
    ) {
        if let credential = authorization.credential as? ASAuthorizationPlatformPublicKeyCredentialRegistration {
            onCredential?(credential.credentialID.base64EncodedString())
        }
    }

    public func authorizationController(
        controller: ASAuthorizationController,
        didCompleteWithError error: Error
    ) {
        onCredential?(nil)
    }

    public func presentationAnchor(
        for controller: ASAuthorizationController
    ) -> ASPresentationAnchor {
        let scene = UIApplication.shared.connectedScenes
            .compactMap { $0 as? UIWindowScene }
            .first
        return scene?.keyWindow ?? ASPresentationAnchor()
    }
}
