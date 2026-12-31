// AVPlayer reference adapter for `VideoPlayerBackend` (#2604).
//
// Mirrors the expanded media_kit-style contract in
// `src/platform/video_player.rs`: playback state (including buffering/error),
// transport, volume/mute/rate/looping, audio/subtitle track selection, and a
// rendering surface handle (`AVPlayerLayer` or `AVPlayerItemVideoOutput`).
// Supports HLS (`.m3u8`), MP4, and HLS audio/subtitle groups.

import AVFoundation
import UIKit

public enum AmePlaybackState: Equatable {
    case idle
    case buffering
    case playing
    case paused
    case ended
    case error(String)
}

public struct AmeMediaTrack: Equatable {
    public let id: String
    public let label: String
    public let language: String?
    public let selected: Bool
}

public enum AmeVideoSurfaceHandle: Equatable {
    case texture(id: UInt32, width: Int, height: Int)
    case nativeView(id: UInt64)
    case overlayRect(x: Double, y: Double, width: Double, height: Double)
}

public enum AmeVideoError: Error {
    case unsupported
    case invalidSource
    case decodeFailed(String)
}

@MainActor
public final class AmeVideoPlayer {
    private let player = AVPlayer()
    private let playerLayer = AVPlayerLayer()
    private var item: AVPlayerItem?
    private var timeObserver: Any?
    private var statusObservation: NSKeyValueObservation?
    private var surface: AmeVideoSurfaceHandle?
    private var looping = false
    private var muted = false
    private var volume: Float = 1.0
    private var rate: Float = 1.0

    public init() {
        playerLayer.player = player
        player.actionAtItemEnd = .pause
        timeObserver = player.addPeriodicTimeObserver(
            forInterval: CMTime(value: 1, timescale: 4),
            queue: .main
        ) { [weak self] _ in
            self?.handleEndIfNeeded()
        }
    }

    /// Removes the periodic time observer and detaches the current item.
    /// Call on the main actor before dropping the player.
    public func dispose() {
        if let timeObserver {
            player.removeTimeObserver(timeObserver)
            self.timeObserver = nil
        }
        player.pause()
        player.replaceCurrentItem(with: nil)
        statusObservation = nil
    }

    public func load(uri: String) throws -> AmePlaybackState {
        guard let url = URL(string: uri), !uri.isEmpty else { throw AmeVideoError.invalidSource }
        let item = AVPlayerItem(url: url)
        self.item = item
        statusObservation = item.observe(\.status, options: [.new]) { [weak self] item, _ in
            DispatchQueue.main.async {
                switch item.status {
                case .failed:
                    self?.status = .error(item.error?.localizedDescription ?? "decode failed")
                case .readyToPlay:
                    if self?.status == .buffering {
                        self?.status = .paused
                    }
                default:
                    break
                }
            }
        }
        player.replaceCurrentItem(with: item)
        status = .buffering
        return status
    }

    public func setPlaying(_ playing: Bool) throws -> AmePlaybackState {
        if playing {
            player.playImmediately(atRate: rate)
            status = .playing
        } else {
            player.pause()
            status = .paused
        }
        return status
    }

    public func seek(positionMs: UInt64) throws -> UInt64 {
        let target = CMTime(value: CMTimeValue(positionMs), timescale: 1000)
        player.seek(to: target, toleranceBefore: .zero, toleranceAfter: .zero)
        return positionMs
    }

    public var playbackState: AmePlaybackState { status }

    public var positionMs: UInt64 {
        let seconds = CMTimeGetSeconds(player.currentTime())
        return seconds.isFinite && seconds > 0 ? UInt64(seconds * 1000) : 0
    }

    public var durationMs: UInt64 {
        guard let duration = item?.duration, duration.isNumeric else { return 0 }
        let seconds = CMTimeGetSeconds(duration)
        return seconds.isFinite && seconds > 0 ? UInt64(seconds * 1000) : 0
    }

    public func setVolume(_ value: Float) throws {
        guard value.isFinite, (0.0...1.0).contains(value) else {
            throw AmeVideoError.decodeFailed("volume out of range")
        }
        volume = value
        player.volume = muted ? 0 : value
    }

    public func setMuted(_ value: Bool) throws {
        muted = value
        player.volume = muted ? 0 : volume
    }

    public func setPlaybackRate(_ value: Float) throws {
        guard value.isFinite, value > 0 else {
            throw AmeVideoError.decodeFailed("invalid playback rate")
        }
        rate = value
        if player.timeControlStatus == .playing { player.rate = value }
    }

    public func setLooping(_ value: Bool) throws {
        looping = value
    }

    public func audioTracks() -> [AmeMediaTrack] {
        guard let group = item?.asset.mediaSelectionGroup(forMediaCharacteristic: .audible) else {
            return []
        }
        let selected = item?.currentMediaSelection.selectedMediaOption(in: group)
        return group.options.enumerated().map { index, option in
            AmeMediaTrack(
                id: "audio-\(index)",
                label: option.displayName,
                language: option.locale?.identifier,
                selected: option == selected
            )
        }
    }

    private func trackIndex(_ id: String, prefix: String) -> Int? {
        guard id.hasPrefix(prefix) else { return nil }
        return Int(id.dropFirst(prefix.count))
    }

    public func selectAudioTrack(id: String) throws {
        guard let item,
              let group = item.asset.mediaSelectionGroup(forMediaCharacteristic: .audible),
              let index = trackIndex(id, prefix: "audio-"),
              group.options.indices.contains(index) else {
            throw AmeVideoError.decodeFailed("unknown audio track")
        }
        item.select(group.options[index], in: group)
    }

    public func subtitleTracks() -> [AmeMediaTrack] {
        guard let group = item?.asset.mediaSelectionGroup(forMediaCharacteristic: .legible) else {
            return []
        }
        let selected = item?.currentMediaSelection.selectedMediaOption(in: group)
        return group.options.enumerated().map { index, option in
            AmeMediaTrack(
                id: "subtitle-\(index)",
                label: option.displayName,
                language: option.locale?.identifier,
                selected: option == selected
            )
        }
    }

    public func selectSubtitleTrack(id: String?) throws {
        guard let item,
              let group = item.asset.mediaSelectionGroup(forMediaCharacteristic: .legible) else {
            return
        }
        guard let id else {
            item.select(nil, in: group)
            return
        }
        guard let index = trackIndex(id, prefix: "subtitle-"),
              group.options.indices.contains(index) else {
            throw AmeVideoError.decodeFailed("unknown subtitle track")
        }
        item.select(group.options[index], in: group)
    }

    public var surfaceHandle: AmeVideoSurfaceHandle? { surface }

    public func attachSurface(_ handle: AmeVideoSurfaceHandle) throws {
        switch handle {
        case .overlayRect(let x, let y, let width, let height):
            guard x.isFinite, y.isFinite, width.isFinite, height.isFinite,
                  width > 0, height > 0 else {
                throw AmeVideoError.invalidSource
            }
            playerLayer.frame = CGRect(x: x, y: y, width: width, height: height)
        case .nativeView:
            break
        case .texture(let id, let width, let height):
            guard width > 0, height > 0 else { throw AmeVideoError.invalidSource }
            _ = id
            break
        }
        surface = handle
    }

    public func detachSurface() throws {
        surface = nil
    }

    private var status: AmePlaybackState = .idle

    private func handleEndIfNeeded() {
        guard let item, item.duration.isNumeric else { return }
        if player.currentTime() >= item.duration {
            if looping {
                player.seek(to: .zero)
                player.playImmediately(atRate: rate)
            } else {
                status = .ended
            }
        }
    }
}
