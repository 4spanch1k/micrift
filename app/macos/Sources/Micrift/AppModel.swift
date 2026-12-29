import AppKit
import AVFoundation
import CMicrift
import MicriftCore
import Observation

/// UI state, kept in step with the Rust engine about 30 times a second.
@MainActor @Observable
final class AppModel {
    var point = AppModel.savedPoint() {
        didSet {
            defaults.set(point.pitch, forKey: "pitch")
            defaults.set(point.formant, forKey: "formant")
        }
    }
    var engineMode = EngineMode.allCases.first {
        $0.title == UserDefaults.standard.string(forKey: "engineMode")
    } ?? .balanced {
        didSet { defaults.set(engineMode.title, forKey: "engineMode") }
    }
    var voiceOn = true
    var removeNoise = UserDefaults.standard.object(forKey: "removeNoise") as? Bool ?? true {
        didSet { defaults.set(removeNoise, forKey: "removeNoise") }
    }
    var muted = false
    /// True while Space is held to compare with the unprocessed voice.
    var comparing = false
    /// Empty when there is none. Falls back to another while the chosen one is unplugged.
    var microphone = "" {
        didSet {
            if !choosingAutomatically && !microphone.isEmpty { defaults.set(microphone, forKey: "microphone") }
        }
    }

    private(set) var micAccess = AVCaptureDevice.authorizationStatus(for: .audio)
    private(set) var microphones: [String] = []
    private(set) var hasBlackHole = false
    private(set) var engineStatus = Engine.Status()
    private(set) var inputLevels: [Float] = []
    private(set) var outputLevels: [Float] = []

    @ObservationIgnored private let defaults = UserDefaults.standard
    @ObservationIgnored private var choosingAutomatically = false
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
            return lost < 480 ? "Live" : "Live · \(lost / 48) ms of audio lost"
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
        // The user's choice wins over an automatic fallback, which is never saved.
        choosingAutomatically = true
        defer { choosingAutomatically = false }
        if let chosen = defaults.string(forKey: "microphone"), names.contains(chosen) {
            if microphone != chosen { microphone = chosen }
        } else if !names.contains(microphone) {
            microphone = names.first ?? ""
        }
    }

    func requestMicAccess() async {
        _ = await AVCaptureDevice.requestAccess(for: .audio)
        refreshDevices()
    }

    private static func savedPoint() -> VoicePoint {
        let defaults = UserDefaults.standard
        guard defaults.object(forKey: "pitch") != nil else { return VoicePreset.builtIn[2].point }
        return VoicePoint(pitch: defaults.double(forKey: "pitch"), formant: defaults.double(forKey: "formant"))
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
        // Levels nobody can see are not worth redrawing. The status item always exists.
        let onScreen = NSApp.windows.contains {
            !$0.className.contains("StatusBar") && $0.occlusionState.contains(.visible)
        }
        guard updateLevels && onScreen else { return }
        let levels = status.state == .running ? engine.waveform(blocks: 150) : (input: [], output: [])
        if levels.input != inputLevels { inputLevels = levels.input }
        if levels.output != outputLevels { outputLevels = levels.output }
    }
}
