#if os(iOS)
// Reference iOS QR / barcode scanner adapter for AmeUI (#2608).
//
// Uses `AVCaptureSession` + `AVCaptureMetadataOutput` (no third-party SDK).
// The host app must declare `NSCameraUsageDescription` in Info.plist.
// Rust side: `src/platform/barcode_scanner.rs`.

import AVFoundation
import UIKit

@_silgen_name("ame_barcode_push_result")
func ame_barcode_push_result(_ format: Int32, _ value: UnsafePointer<CChar>?)

@_silgen_name("ame_barcode_set_scanning")
func ame_barcode_set_scanning(_ active: Bool)

@_cdecl("ame_ios_barcode_start")
public func ame_ios_barcode_start(_ formats: UnsafePointer<UInt32>?, _ count: Int) -> Int32 {
    var selected: [BarcodeFormatCode] = []
    if let formats, count > 0 {
        selected = (0..<count).compactMap { BarcodeFormatCode(rawValue: Int(formats[$0])) }
    }
    return AmeBarcodeScanner.shared.start(formats: selected) ? 1 : 0
}

@_cdecl("ame_ios_barcode_stop")
public func ame_ios_barcode_stop() {
    AmeBarcodeScanner.shared.stop()
}

public enum BarcodeFormatCode: Int {
    case qrCode = 1
    case ean13 = 2
    case ean8 = 3
    case upcA = 4
    case code128 = 5
    case dataMatrix = 6
    case pdf417 = 7

    var metadataType: AVMetadataObject.ObjectType {
        switch self {
        case .qrCode: return .qr
        case .ean13: return .ean13
        case .ean8: return .ean8
        case .upcA: return .ean13
        case .code128: return .code128
        case .dataMatrix: return .dataMatrix
        case .pdf417: return .pdf417
        }
    }

    static func from(metadataType: AVMetadataObject.ObjectType, value: String) -> BarcodeFormatCode? {
        switch metadataType {
        case .qr: return .qrCode
        case .ean13:
            let isUpcA = value.count == 13 && value.hasPrefix("0")
            return isUpcA ? .upcA : .ean13
        case .ean8: return .ean8
        case .upce: return .upcA
        case .code128: return .code128
        case .dataMatrix: return .dataMatrix
        case .pdf417: return .pdf417
        default: return nil
        }
    }
}

public final class AmeBarcodeScanner: NSObject, AVCaptureMetadataOutputObjectsDelegate {
    public static let shared = AmeBarcodeScanner()

    private let session = AVCaptureSession()
    private let queue = DispatchQueue(label: "ame.barcode.scanner")
    private var configured = false
    private var metadataOutput: AVCaptureMetadataOutput?

    /// Returns `false` when camera permission is denied or unavailable.
    public func start(formats: [BarcodeFormatCode]) -> Bool {
        let effective = formats.isEmpty ? [BarcodeFormatCode.qrCode, .ean13, .ean8, .upcA, .code128, .dataMatrix, .pdf417] : formats
        switch AVCaptureDevice.authorizationStatus(for: .video) {
        case .authorized:
            return configureAndStart(effective)
        case .notDetermined:
            AVCaptureDevice.requestAccess(for: .video) { [weak self] granted in
                if granted { _ = self?.configureAndStart(effective) }
            }
            return false
        default:
            return false
        }
    }

    private func configureAndStart(_ formats: [BarcodeFormatCode]) -> Bool {
        queue.async { [weak self] in
            guard let self else { return }
            if !self.configured {
                guard let device = AVCaptureDevice.default(for: .video),
                      let input = try? AVCaptureDeviceInput(device: device),
                      self.session.canAddInput(input) else { return }
                self.session.addInput(input)
                let output = AVCaptureMetadataOutput()
                guard self.session.canAddOutput(output) else { return }
                self.session.addOutput(output)
                output.setMetadataObjectsDelegate(self, queue: DispatchQueue.main)
                self.metadataOutput = output
                self.configured = true
            }
            if let output = self.metadataOutput {
                let available = output.availableMetadataObjectTypes
                let wanted = formats.map(\.metadataType).filter { available.contains($0) }
                output.metadataObjectTypes = wanted
            }
            if !self.session.isRunning {
                self.session.startRunning()
                ame_barcode_set_scanning(true)
            }
        }
        return true
    }

    /// Releases the camera session immediately so no lock or battery is leaked.
    public func stop() {
        queue.async { [weak self] in
            guard let self else { return }
            if self.session.isRunning { self.session.stopRunning() }
            ame_barcode_set_scanning(false)
        }
    }

    public func metadataOutput(
        _ output: AVCaptureMetadataOutput,
        didOutput metadataObjects: [AVMetadataObject],
        from connection: AVCaptureConnection
    ) {
        for object in metadataObjects {
            guard let readable = object as? AVMetadataMachineReadableCodeObject,
                  let value = readable.stringValue,
                  let code = BarcodeFormatCode.from(metadataType: readable.type, value: value) else { continue }
            ame_barcode_push_result(Int32(code.rawValue), value)
            break
        }
    }
}
#endif
