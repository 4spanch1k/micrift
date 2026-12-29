import CoreGraphics
import Foundation

/// A point on the voice map: pitch and formant shift in semitones.
public struct VoicePoint: Equatable, Sendable {
    public static let pitchRange = -12.0...12.0
    public static let formantRange = -8.0...8.0
    public static let step = 0.5

    public var pitch: Double
    public var formant: Double

    /// Values are clamped to the map and rounded to `step`.
    public init(pitch: Double, formant: Double) {
        self.pitch = Self.snap(pitch, to: Self.pitchRange)
        self.formant = Self.snap(formant, to: Self.formantRange)
    }

    private static func snap(_ value: Double, to range: ClosedRange<Double>) -> Double {
        let rounded = (value / step).rounded() * step
        return min(max(rounded, range.lowerBound), range.upperBound) + 0 // turns -0 into 0
    }

    /// Position inside a map of the given size. Higher formant is higher on screen.
    public func position(in size: CGSize) -> CGPoint {
        let pitchSpan = Self.pitchRange.upperBound - Self.pitchRange.lowerBound
        let formantSpan = Self.formantRange.upperBound - Self.formantRange.lowerBound
        return CGPoint(
            x: (pitch - Self.pitchRange.lowerBound) / pitchSpan * size.width,
            y: (Self.formantRange.upperBound - formant) / formantSpan * size.height
        )
    }

    public init(position: CGPoint, in size: CGSize) {
        let pitchSpan = Self.pitchRange.upperBound - Self.pitchRange.lowerBound
        let formantSpan = Self.formantRange.upperBound - Self.formantRange.lowerBound
        self.init(
            pitch: Self.pitchRange.lowerBound + position.x / max(size.width, 1) * pitchSpan,
            formant: Self.formantRange.upperBound - position.y / max(size.height, 1) * formantSpan
        )
    }
}

public struct VoicePreset: Identifiable, Equatable, Sendable {
    public let name: String
    public let point: VoicePoint
    public var id: String { name }

    public static let builtIn: [VoicePreset] = [
        .init(name: "Natural", point: .init(pitch: 0, formant: 0)),
        .init(name: "Deep", point: .init(pitch: -4, formant: -2)),
        .init(name: "Bright", point: .init(pitch: 4, formant: 2)),
        .init(name: "Giant", point: .init(pitch: -8, formant: -5)),
        .init(name: "Tiny", point: .init(pitch: 9, formant: 4)),
    ]

    public static func matching(_ point: VoicePoint) -> VoicePreset? {
        builtIn.first { $0.point == point }
    }
}

/// Mirrors the engine's `performance`, `balanced` and `quality` settings.
public enum EngineMode: String, CaseIterable, Identifiable, Sendable {
    case performance, balanced, quality

    public var id: Self { self }
    public var title: String { rawValue.capitalized }

    /// Signalsmith window and interval in frames at 48 kHz.
    public var frames: (window: UInt32, interval: UInt32) {
        switch self {
        case .performance: (2880, 720)
        case .balanced: (4096, 1024)
        case .quality: (5760, 1440)
        }
    }

    /// Signalsmith-reported processing latency, not end-to-end latency.
    public var processingDelayMs: Int {
        switch self {
        case .performance: 60
        case .balanced: 85
        case .quality: 120
        }
    }
}
