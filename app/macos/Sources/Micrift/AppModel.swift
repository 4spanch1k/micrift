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
    /// The neural voice instead of pitch and formant shifting.
    var aiVoice = UserDefaults.standard.bool(forKey: "aiVoice") {
        didSet { defaults.set(aiVoice, forKey: "aiVoice") }
    }
    /// Listen yourself instead of sending to BlackHole.
    var headphones = UserDefaults.standard.bool(forKey: "headphones") {
        didSet { defaults.set(headphones, forKey: "headphones") }
    }
    /// Present when the app was bundled with the AI voice files.
    let aiFolder: String? = Bundle.main.resourceURL
        .map { $0.appending(path: "ai").path(percentEncoded: false) }
        .flatMap { FileManager.default.fileExists(atPath: $0) ? $0 : nil }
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
    @ObservationIgnored private var activeRoute: Route?

    private struct Route: Equatable {
        var microphone: String
        var aiFolder: String?
        var headphones: Bool
    }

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

    var usesAI: Bool { aiVoice && aiFolder != nil }
    var voiceName: String { usesAI ? "AI" : VoicePreset.matching(point)?.name ?? "Custom" }
    var outputName: String { headphones ? "Headphones" : "BlackHole 2ch" }
    var isLive: Bool { engineStatus.state == .running }

    /// What the engine is doing, or what stops it from running.
    var engineLine: String {
        if micAccess != .authorized { return "Microphone access needed" }
        if !hasBlackHole && !headphones { return "Install BlackHole 2ch" }
        if microphone.isEmpty { return "No microphone" }
        switch engineStatus.state {
        case .stopped: return "Not running"
        case .starting: return usesAI ? "Loading the AI voice…" : "Starting…"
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

        let ready = UserDefaults.standard.bool(forKey: "setupDone") && micAccess == .authorized
            && !microphone.isEmpty && (hasBlackHole || headphones)
        let wanted = ready
            ? Route(microphone: microphone, aiFolder: usesAI ? aiFolder : nil, headphones: headphones)
            : nil
        if wanted != activeRoute {
            activeRoute = wanted
            if let wanted {
                engine.start(device: wanted.microphone, aiFolder: wanted.aiFolder, headphones: wanted.headphones)
            } else {
                engine.stop()
            }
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
