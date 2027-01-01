// Reference iOS Picture-in-Picture adapter for AmeUI (#2605).
//
// Link with `AVKit`. The host app must declare `UIBackgroundModes: audio` in
// Info.plist so PiP playback continues in the background.
//
// Rust side: `src/platform/picture_in_picture.rs` calls the `@_cdecl`
// entrypoints below and receives delegate callbacks through
// `ame_pip_report_state(0..3)` (0 = inactive, 1 = starting, 2 = active,
// 3 = stopping).

import AVKit
import UIKit

@_cdecl("ame_ios_pip_is_supported")
public func ame_ios_pip_is_supported() -> Bool {
    AVPictureInPictureController.isPictureInPictureSupported()
}

@_cdecl("ame_ios_pip_set_auto_enter")
public func ame_ios_pip_set_auto_enter(_ enabled: Bool) {
    AmePiPController.shared.setAutoEnterEnabled(enabled)
}

@_cdecl("ame_ios_pip_enter")
public func ame_ios_pip_enter(_ width: UInt32, _ height: UInt32) -> Bool {
    AmePiPController.shared.enter(width: Int(width), height: Int(height))
}

@_cdecl("ame_ios_pip_exit")
public func ame_ios_pip_exit() -> Bool {
    AmePiPController.shared.exit()
}

@_silgen_name("ame_pip_report_state")
func ame_pip_report_state(_ raw: Int32)

public final class AmePiPController: NSObject, AVPictureInPictureControllerDelegate {
    public static let shared = AmePiPController()

    private var controller: AVPictureInPictureController?
    private var autoEnter = false

    /// Call from the player layer once the `AVPlayerLayer` (or iOS 15+
    /// `contentSource`) is attached.
    public func attach(playerLayer: AVPlayerLayer) {
        precondition(Thread.isMainThread, "PiP attachment must run on the main thread")
        let source = AVPictureInPictureController.ContentSource(playerLayer: playerLayer)
        let controller = AVPictureInPictureController(contentSource: source)
        controller.delegate = self
        controller.canStartPictureInPictureAutomaticallyFromInline = autoEnter
        self.controller = controller
    }

    /// iOS 15+ video-call style PiP source.
    @available(iOS 15.0, *)
    public func attach(
        sampleBufferDisplayLayer: AVSampleBufferDisplayLayer,
        playbackDelegate: AVPictureInPictureSampleBufferPlaybackDelegate
    ) {
        precondition(Thread.isMainThread, "PiP attachment must run on the main thread")
        let source = AVPictureInPictureController.ContentSource(
            sampleBufferDisplayLayer: sampleBufferDisplayLayer,
            playbackDelegate: playbackDelegate
        )
        let controller = AVPictureInPictureController(contentSource: source)
        controller.delegate = self
        controller.canStartPictureInPictureAutomaticallyFromInline = autoEnter
        self.controller = controller
    }

    public func setAutoEnterEnabled(_ enabled: Bool) {
        if Thread.isMainThread {
            autoEnter = enabled
            controller?.canStartPictureInPictureAutomaticallyFromInline = enabled
            return
        }
        DispatchQueue.main.async { [weak self] in
            self?.autoEnter = enabled
            self?.controller?.canStartPictureInPictureAutomaticallyFromInline = enabled
        }
    }

    public func enter(width: Int, height: Int) -> Bool {
        if !Thread.isMainThread {
            return DispatchQueue.main.sync { self.enter(width: width, height: height) }
        }
        guard width > 0, height > 0 else { return false }
        guard AVPictureInPictureController.isPictureInPictureSupported() else { return false }
        guard let controller else { return false }
        if controller.isPictureInPictureActive { return true }
        if !controller.isPictureInPicturePossible { return false }
        controller.startPictureInPicture()
        return true
    }

    public func exit() -> Bool {
        if !Thread.isMainThread {
            return DispatchQueue.main.sync { self.exit() }
        }
        guard let controller, controller.isPictureInPictureActive else { return false }
        controller.stopPictureInPicture()
        return true
    }

    public func pictureInPictureControllerWillStartPictureInPicture(_ controller: AVPictureInPictureController) {
        ame_pip_report_state(1)
    }

    public func pictureInPictureControllerDidStartPictureInPicture(_ controller: AVPictureInPictureController) {
        ame_pip_report_state(2)
    }

    public func pictureInPictureControllerWillStopPictureInPicture(_ controller: AVPictureInPictureController) {
        ame_pip_report_state(3)
    }

    public func pictureInPictureControllerDidStopPictureInPicture(_ controller: AVPictureInPictureController) {
        ame_pip_report_state(0)
    }

    public func pictureInPictureController(_ controller: AVPictureInPictureController, failedToStartPictureInPictureWithError error: Error) {
        ame_pip_report_state(0)
    }
}
