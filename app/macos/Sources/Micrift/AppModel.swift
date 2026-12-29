import AVFoundation
import MicriftCore
import Observation

/// UI state. Nothing here processes audio yet: the Rust engine is not connected.
@MainActor @Observable
final class AppModel {
    var point = VoicePreset.builtIn[2].point
    var engineMode = EngineMode.balanced
    var voiceOn = true
    var removeNoise = true
    var muted = false
    /// True while Space is held to compare with the unprocessed voice.
    var comparing = false

    private(set) var micAccess = AVCaptureDevice.authorizationStatus(for: .audio)
    private(set) var microphones: [String] = []
    private(set) var hasBlackHole = false
    var microphone = ""

    var voiceName: String { VoicePreset.matching(point)?.name ?? "Custom" }

    var statusLine: String {
        if muted { return "Mic muted" }
        return voiceOn ? "Voice is on · \(voiceName)" : "Voice is off"
    }

    var setupComplete: Bool { micAccess == .authorized && hasBlackHole && !microphone.isEmpty }

    /// Reads permission and device names. Does not open the microphone.
    func refreshDevices() {
        micAccess = AVCaptureDevice.authorizationStatus(for: .audio)
        let names = AVCaptureDevice.DiscoverySession(
            deviceTypes: [.microphone], mediaType: .audio, position: .unspecified
        ).devices.map(\.localizedName)
        hasBlackHole = names.contains("BlackHole 2ch")
        // BlackHole as input would feed Micrift back into itself.
        microphones = names.filter { !$0.hasPrefix("BlackHole") }
        if !microphones.contains(microphone) { microphone = microphones.first ?? "" }
    }

    func requestMicAccess() async {
        _ = await AVCaptureDevice.requestAccess(for: .audio)
        refreshDevices()
    }
}
