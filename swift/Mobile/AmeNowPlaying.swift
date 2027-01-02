#if os(iOS)
// Reference iOS Now Playing / MediaSession adapter for AmeUI (#2606).
//
// Link with `MediaPlayer` and `AVFoundation`. `AppDelegate` should call
// `AmeNowPlaying.shared.activate()` during launch so remote commands are
// registered. Remote commands are forwarded to the Rust runtime through the
// `ame_media_controls_push_command(code, seekMs)` C-ABI export.

import AVFoundation
import MediaPlayer
import UIKit

@_silgen_name("ame_media_controls_push_command")
func ame_media_controls_push_command(_ code: Int32, _ seekMs: Int64)

@_cdecl("ame_ios_now_playing_set_metadata")
public func ame_ios_now_playing_set_metadata(
    _ title: UnsafePointer<CChar>?,
    _ artist: UnsafePointer<CChar>?,
    _ album: UnsafePointer<CChar>?,
    _ durationMs: Int64
) {
    let title = title.map { String(cString: $0) } ?? ""
    let artist = artist.map { String(cString: $0) }
    let album = album.map { String(cString: $0) }
    AmeNowPlaying.shared.setMetadata(
        title: title,
        artist: artist,
        album: album,
        durationMs: durationMs >= 0 ? durationMs : nil
    )
}

@_cdecl("ame_ios_now_playing_set_state")
public func ame_ios_now_playing_set_state(_ state: Int32, _ positionMs: Int64) {
    let playback: MPNowPlayingPlaybackState
    switch state {
    case 1: playback = .playing
    case 2: playback = .paused
    default: playback = .stopped
    }
    AmeNowPlaying.shared.setState(playback, positionMs: positionMs >= 0 ? positionMs : nil)
}

public final class AmeNowPlaying {
    public static let shared = AmeNowPlaying()

    private var info: [String: Any] = [
        MPMediaItemPropertyTitle: "",
        MPNowPlayingInfoPropertyPlaybackRate: 0.0,
        MPNowPlayingInfoPropertyElapsedPlaybackTime: 0.0,
    ]
    private var activated = false

    private func onMain(_ work: @escaping () -> Void) {
        if Thread.isMainThread {
            work()
        } else {
            DispatchQueue.main.async(execute: work)
        }
    }

    static func seekMilliseconds(fromSeconds seconds: TimeInterval) -> Int64? {
        guard seconds.isFinite else { return nil }
        let bounded = min(max(seconds * 1000.0, 0.0), Double(Int64.max / 2))
        return Int64(bounded)
    }

    public func activate() {
        if !Thread.isMainThread {
            onMain { [weak self] in self?.activate() }
            return
        }
        guard !activated else { return }
        activated = true
        let center = MPRemoteCommandCenter.shared()
        center.playCommand.addTarget { _ in
            ame_media_controls_push_command(1, -1)
            return .success
        }
        center.pauseCommand.addTarget { _ in
            ame_media_controls_push_command(2, -1)
            return .success
        }
        center.togglePlayPauseCommand.addTarget { _ in
            ame_media_controls_push_command(3, -1)
            return .success
        }
        center.nextTrackCommand.addTarget { _ in
            ame_media_controls_push_command(4, -1)
            return .success
        }
        center.previousTrackCommand.addTarget { _ in
            ame_media_controls_push_command(5, -1)
            return .success
        }
        center.changePlaybackPositionCommand.addTarget { event in
            guard let event = event as? MPChangePlaybackPositionCommandEvent,
                  let seekMs = AmeNowPlaying.seekMilliseconds(fromSeconds: event.positionTime) else {
                return .commandFailed
            }
            ame_media_controls_push_command(6, seekMs)
            return .success
        }
        center.playCommand.isEnabled = true
        center.pauseCommand.isEnabled = true
        center.togglePlayPauseCommand.isEnabled = true
        center.nextTrackCommand.isEnabled = true
        center.previousTrackCommand.isEnabled = true
        center.changePlaybackPositionCommand.isEnabled = true
    }

    public func setMetadata(title: String, artist: String?, album: String?, durationMs: Int64?) {
        if !Thread.isMainThread {
            onMain { [weak self] in
                self?.setMetadata(title: title, artist: artist, album: album, durationMs: durationMs)
            }
            return
        }
        info[MPMediaItemPropertyTitle] = title
        if let artist { info[MPMediaItemPropertyArtist] = artist } else { info.removeValue(forKey: MPMediaItemPropertyArtist) }
        if let album { info[MPMediaItemPropertyAlbumTitle] = album } else { info.removeValue(forKey: MPMediaItemPropertyAlbumTitle) }
        if let durationMs {
            info[MPMediaItemPropertyPlaybackDuration] = Double(durationMs) / 1000.0
        } else {
            info.removeValue(forKey: MPMediaItemPropertyPlaybackDuration)
        }
        MPNowPlayingInfoCenter.default().nowPlayingInfo = info
    }

    public func setState(_ state: MPNowPlayingPlaybackState, positionMs: Int64?) {
        if !Thread.isMainThread {
            onMain { [weak self] in self?.setState(state, positionMs: positionMs) }
            return
        }
        if let positionMs {
            info[MPNowPlayingInfoPropertyElapsedPlaybackTime] = Double(positionMs) / 1000.0
        } else {
            info.removeValue(forKey: MPNowPlayingInfoPropertyElapsedPlaybackTime)
        }
        info[MPNowPlayingInfoPropertyPlaybackRate] = state == .playing ? 1.0 : 0.0
        MPNowPlayingInfoCenter.default().nowPlayingInfo = info
        if #available(iOS 13.0, *) {
            MPNowPlayingInfoCenter.default().playbackState = state
        }
    }
}
#endif
