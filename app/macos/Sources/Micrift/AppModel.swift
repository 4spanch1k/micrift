import AppKit
import AVFoundation
import CMicrift
import MicriftCore
import Observation

/// UI state, kept in step with the Rust engine about 30 times a second.
@MainActor @Observable
final class AppModel {
    var point = VoicePreset.builtIn[2].point
    var engineMode = EngineMode.balanced
    var voiceOn = true
    var removeNoise = true
    var muted = false
    /// True while Space is held to compare with the unprocessed voice.
    var comparing = false
    var microphone = ""

    private(set) var micAccess = AVCaptureDevice.authorizationStatus(for: .audio)
    private(set) var microphones: [String] = []
    private(set) var hasBlackHole = false
    private(set) var engineStatus = Engine.Status()
    private(set) var inputLevels: [Float] = []
    private(set) var outputLevels: [Float] = []

    @ObservationIgnored private let engine = Engine()
    @ObservationIgnored private var activeMicrophone: String?

    init() {
        refreshDevices()
        // A rebuilt or updated app can lose its permission after setup is done.
        if UserDefaults.standard.bool(forKey: "setupDone") && micAccess == .notDetermined {
            Task { await requestMicAccess() }
        }
        Task { [weak self] in
            var tick = 0
            while let self {
                tick += 1
                if tick % 60 == 0 { refreshDevices() }
                sync(updateLevels: tick % 2 == 0)
                try? await Task.sleep(for: .milliseconds(33))
            }
        }
    }

    var voiceName: String { VoicePreset.matching(point)?.name ?? "Custom" }
    var isLive: Bool { engineStatus.state == .running }

    /// What the engine is doing, or what stops it from running.
    var engineLine: String {
        if micAccess != .authorized { return "Microphone access needed" }
        if !hasBlackHole { return "Install BlackHole 2ch" }
        if microphone.isEmpty { return "No microphone" }
        switch engineStatus.state {
        case .stopped: return "Not running"
        case .starting: return "Starting…"
        case .failed: return engineStatus.error
        case .running:
            let lost = engineStatus.dropped + engineStatus.missing
            return lost == 0 ? "Live" : "Live · \(lost) frames lost"
        }
    }

    var statusLine: String {
        if !isLive { return engineLine }
        if muted { return "Mic muted" }
        return voiceOn ? "Voice is on · \(voiceName)" : "Voice is off"
    }

    var setupComplete: Bool { micAccess == .authorized && hasBlackHole && !microphone.isEmpty }

    /// Reads permission and device names. Does not open the microphone.
    func refreshDevices() {
        let access = AVCaptureDevice.authorizationStatus(for: .audio)
        if access != micAccess { micAccess = access }
        let blackHole = Engine.hasBlackHole
        if blackHole != hasBlackHole { hasBlackHole = blackHole }
        let names = Engine.microphones()
        if names != microphones { microphones = names }
        if !names.contains(microphone) { microphone = names.first ?? "" }
    }

    func requestMicAccess() async {
        _ = await AVCaptureDevice.requestAccess(for: .audio)
        refreshDevices()
    }

    private func sync(updateLevels: Bool) {
        let frames = engineMode.frames
        engine.set(MicriftParams(
            window: frames.window,
            interval: frames.interval,
            pitch: Float(point.pitch),
            formant: Float(point.formant),
            voice: voiceOn && !comparing,
            denoise: removeNoise && !comparing,
            muted: muted
        ))

        let wanted = UserDefaults.standard.bool(forKey: "setupDone") && setupComplete ? microphone : nil
        if wanted != activeMicrophone {
            activeMicrophone = wanted
            if let wanted { engine.start(device: wanted) } else { engine.stop() }
        }

        let status = engine.status()
        if status != engineStatus { engineStatus = status }
        // Levels nobody can see are not worth redrawing. The status item is not a window.
        let onScreen = NSApp.windows.contains {
            $0.level != .statusBar && $0.occlusionState.contains(.visible)
        }
        guard updateLevels && onScreen else { return }
        let levels = status.state == .running ? engine.waveform(blocks: 150) : (input: [], output: [])
        if levels.input != inputLevels { inputLevels = levels.input }
        if levels.output != outputLevels { outputLevels = levels.output }
    }
}
