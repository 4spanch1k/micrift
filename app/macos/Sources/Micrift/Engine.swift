import CMicrift

/// Owns the Rust engine. All calls stay on the main actor, so they never overlap.
@MainActor
final class Engine {
    enum State: UInt8 { case stopped, starting, running, failed }

    struct Status: Equatable {
        var state = State.stopped
        var dropped: UInt64 = 0
        var missing: UInt64 = 0
        var error = ""
    }

    // Lives as long as the app; the process exit releases the audio devices.
    private let handle = micrift_engine_new()!

    func start(device: String, aiFolder: String?, headphones: Bool) {
        if let aiFolder {
            micrift_engine_start(handle, device, aiFolder, headphones)
        } else {
            micrift_engine_start(handle, device, nil, headphones)
        }
    }
    func stop() { micrift_engine_stop(handle) }

    func set(_ params: MicriftParams) {
        var params = params
        micrift_engine_set(handle, &params)
    }

    func status() -> Status {
        var raw = MicriftStatus()
        micrift_engine_status(handle, &raw)
        let state = State(rawValue: raw.state) ?? .stopped
        var error = ""
        if state == .failed {
            error = Self.string { micrift_engine_error(handle, $0, $1) }
        }
        return Status(state: state, dropped: raw.dropped, missing: raw.missing, error: error)
    }

    /// Peak levels of the newest 10 ms blocks, oldest first.
    func waveform(blocks: Int) -> (input: [Float], output: [Float]) {
        var input = [Float](repeating: 0, count: blocks)
        var output = input
        let count = micrift_engine_waveform(handle, &input, &output, blocks)
        return (Array(input.prefix(count)), Array(output.prefix(count)))
    }

    static func microphones() -> [String] {
        string(micrift_input_devices).split(separator: "\n").map(String.init)
    }

    static var hasBlackHole: Bool { micrift_has_blackhole() }

    private static func string(_ fill: (UnsafeMutablePointer<CChar>, Int) -> Void) -> String {
        var buffer = [CChar](repeating: 0, count: 4096)
        buffer.withUnsafeMutableBufferPointer { fill($0.baseAddress!, $0.count) }
        return String(decoding: buffer.prefix { $0 != 0 }.map(UInt8.init(bitPattern:)), as: UTF8.self)
    }
}
