// Reference iOS audio output route adapter for AmeUI (#2611).
//
// Link with `AVFAudio`. Observes `AVAudioSessionRouteChangeNotification` and
// reports the current output route into Rust (`ame_audio_report_route`) so
// media players receive `became_noisy()` events when headphones or Bluetooth
// disconnect. Route codes: 0 = speaker, 1 = wired, 2 = bluetooth, 3 = external.

import AVFAudio
import Foundation

@_silgen_name("ame_audio_report_route")
func ame_audio_report_route(_ raw: Int32)

@_cdecl("ame_ios_audio_route")
public func ame_ios_audio_route() -> Int32 {
    AmeAudioRoute.shared.currentRouteCode()
}

public final class AmeAudioRoute {
    public static let shared = AmeAudioRoute()
    private var observing = false

    public func startObserving() {
        guard !observing else { return }
        observing = true
        NotificationCenter.default.addObserver(
            self,
            selector: #selector(routeChanged(_:)),
            name: AVAudioSession.routeChangeNotification,
            object: AVAudioSession.sharedInstance()
        )
        ame_audio_report_route(currentRouteCode())
    }

    public func stopObserving() {
        guard observing else { return }
        observing = false
        NotificationCenter.default.removeObserver(self)
    }

    @objc private func routeChanged(_ notification: Notification) {
        ame_audio_report_route(currentRouteCode())
    }

    public func currentRouteCode() -> Int32 {
        let outputs = AVAudioSession.sharedInstance().currentRoute.outputs
        for output in outputs {
            switch output.portType {
            case .builtInSpeaker, .builtInReceiver:
                return 0
            case .headphones, .usbAudio:
                return 1
            case .bluetoothA2DP, .bluetoothHFP, .bluetoothLE:
                return 2
            case .hdmi, .airPlay:
                return 3
            default:
                continue
            }
        }
        return 0
    }
}
