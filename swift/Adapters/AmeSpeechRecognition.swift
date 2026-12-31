// SFSpeechRecognizer / AVAudioEngine reference adapter (#2600).
//
// Mirrors `src/platform/speech_recognition.rs`. The Rust side implements the
// same streaming path natively on iOS; this adapter is for Swift hosts that
// register a `SpeechRecognitionBackend` via `set_speech_recognition_host_backend`.
//
// Required Info.plist keys:
//   NSSpeechRecognitionUsageDescription — why the app recognizes speech
//   NSMicrophoneUsageDescription        — why the app records audio

import AVFoundation
import Foundation
import Speech

public enum AmeSpeechEvent {
    case partialTranscript(String)
    case finalTranscript(String)
    case error(String)
}

public final class AmeSpeechRecognition {
    public enum SpeechError: Error { case unsupported, permissionDenied, backend(String) }
    public enum PermissionStatus { case granted, denied, permanentlyDenied, notDetermined }

    private let recognizer: SFSpeechRecognizer?
    private var request: SFSpeechAudioBufferRecognitionRequest?
    private var task: SFSpeechRecognitionTask?
    private let engine = AVAudioEngine()
    private var events: [AmeSpeechEvent] = []
    private let lock = NSLock()

    public init(locale: Locale? = nil) {
        self.recognizer = locale.map { SFSpeechRecognizer(locale: $0) } ?? SFSpeechRecognizer()
    }

    public func permissionStatus() -> PermissionStatus {
        let speech = SFSpeechRecognizer.authorizationStatus()
        let mic = AVAudioSession.sharedInstance().recordPermission
        if speech == .authorized && mic == .granted { return .granted }
        if speech == .denied || speech == .restricted || mic == .denied { return .denied }
        return .notDetermined
    }

    public func requestPermission(completion: @escaping (PermissionStatus) -> Void) {
        SFSpeechRecognizer.requestAuthorization { _ in
            AVAudioSession.sharedInstance().requestRecordPermission { _ in
                DispatchQueue.main.async { completion(self.permissionStatus()) }
            }
        }
    }

    public func start(locale: String? = nil) throws {
        guard permissionStatus() == .granted else { throw SpeechError.permissionDenied }
        let activeRecognizer: SFSpeechRecognizer?
        if let locale {
            activeRecognizer = SFSpeechRecognizer(locale: Locale(identifier: locale))
        } else {
            activeRecognizer = recognizer
        }
        guard let recognizer = activeRecognizer, recognizer.isAvailable else {
            throw SpeechError.backend("speech recognizer unavailable")
        }
        lock.lock()
        stopEngineLocked()
        lock.unlock()

        let request = SFSpeechAudioBufferRecognitionRequest()
        request.shouldReportPartialResults = true
        lock.lock()
        self.request = request
        lock.unlock()

        do {
            let session = AVAudioSession.sharedInstance()
            try session.setCategory(.playAndRecord, mode: .measurement, options: .duckOthers)
            try session.setActive(true, options: .notifyOthersOnDeactivation)

            let input = engine.inputNode
            let format = input.outputFormat(forBus: 0)
            input.installTap(onBus: 0, bufferSize: 1024, format: format) { buffer, _ in
                request.append(buffer)
            }
            engine.prepare()
            try engine.start()
        } catch {
            lock.lock()
            stopEngineLocked()
            lock.unlock()
            throw error
        }

        let task = recognizer.recognitionTask(with: request) { [weak self] result, error in
            guard let self else { return }
            self.lock.lock()
            defer { self.lock.unlock() }
            if let error {
                self.events.append(.error(error.localizedDescription))
                return
            }
            guard let result else { return }
            let text = result.bestTranscription.formattedString
            self.events.append(result.isFinal ? .finalTranscript(text) : .partialTranscript(text))
        }
        lock.lock()
        self.task = task
        lock.unlock()
    }

    public func stop() throws {
        lock.lock()
        defer { lock.unlock() }
        guard task != nil else { throw SpeechError.backend("no active session") }
        stopEngineLocked()
    }

    public func pollEvent() -> AmeSpeechEvent? {
        lock.lock()
        defer { lock.unlock() }
        return events.isEmpty ? nil : events.removeFirst()
    }

    private func stopEngineLocked() {
        if engine.isRunning { engine.stop() }
        engine.inputNode.removeTap(onBus: 0)
        request?.endAudio()
        task?.cancel()
        request = nil
        task = nil
        try? AVAudioSession.sharedInstance().setActive(false)
    }
}
