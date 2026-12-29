import MicriftCore
import SwiftUI

/// Pitch runs left to right, formant bottom to top. Drag anywhere to move the droplet.
struct VoiceMapView: View {
    @Binding var point: VoicePoint
    var compact = false

    private var handleSize: CGFloat { compact ? 40 : 76 }
    /// Drags ending this close to a preset land exactly on it.
    private let snapDistance: CGFloat = 12

    var body: some View {
        GeometryReader { proxy in
            let size = proxy.size
            let handle = point.position(in: size)
            ZStack {
                grid(handle: handle)
                if !compact { axisLabels(size) }
                ForEach(VoicePreset.builtIn) { preset in
                    presetPin(preset, at: preset.point.position(in: size))
                }
                Circle()
                    .fill(.white)
                    .frame(width: compact ? 10 : 14)
                    .frame(width: handleSize, height: handleSize)
                    .glassEffect(.clear.interactive(), in: .circle)
                    .position(handle)
                if !compact && VoicePreset.matching(point) == nil {
                    Text("Custom")
                        .font(.title3.weight(.semibold))
                        .position(x: min(handle.x + 76, size.width - 40), y: max(handle.y - 28, 14))
                }
            }
            .contentShape(.rect)
            .gesture(
                DragGesture(minimumDistance: 0).onChanged { drag in
                    point = snapped(drag.location, in: size)
                }
            )
        }
        .glassPanel(cornerRadius: compact ? 16 : 22)
        .focusable()
        .focusEffectDisabled()
        .onMoveCommand { direction in
            switch direction {
            case .left: move(pitch: -1)
            case .right: move(pitch: 1)
            case .up: move(formant: 1)
            case .down: move(formant: -1)
            @unknown default: break
            }
        }
        .accessibilityElement()
        .accessibilityLabel("Voice map")
        .accessibilityValue("Pitch \(point.pitch.formatted()), formant \(point.formant.formatted()) semitones")
        .accessibilityAdjustableAction { direction in
            move(pitch: direction == .increment ? 1 : -1)
        }
        .accessibilityActions {
            Button("Raise formant") { move(formant: 1) }
            Button("Lower formant") { move(formant: -1) }
        }
    }

    private func move(pitch: Double = 0, formant: Double = 0) {
        point = VoicePoint(
            pitch: point.pitch + pitch * VoicePoint.step,
            formant: point.formant + formant * VoicePoint.step
        )
    }

    private func snapped(_ location: CGPoint, in size: CGSize) -> VoicePoint {
        let near = VoicePreset.builtIn.first {
            let pin = $0.point.position(in: size)
            return hypot(pin.x - location.x, pin.y - location.y) < snapDistance
        }
        return near?.point ?? VoicePoint(position: location, in: size)
    }

    private func grid(handle: CGPoint) -> some View {
        Canvas { context, size in
            for pitch in stride(from: -11.0, through: 11, by: compact ? 2 : 1) {
                for formant in stride(from: -7.0, through: 7, by: compact ? 2 : 1) {
                    let dot = VoicePoint(pitch: pitch, formant: formant).position(in: size)
                    context.fill(
                        Path(ellipseIn: CGRect(x: dot.x - 1, y: dot.y - 1, width: 2, height: 2)),
                        with: .color(.white.opacity(0.3))
                    )
                }
            }
            func line(_ rect: CGRect, _ opacity: Double) {
                context.fill(Path(rect), with: .color(.white.opacity(opacity)))
            }
            line(CGRect(x: size.width / 2, y: 0, width: 1, height: size.height), 0.18)
            line(CGRect(x: 0, y: size.height / 2, width: size.width, height: 1), 0.18)
            line(CGRect(x: handle.x, y: 0, width: 1, height: size.height), 0.5)
            line(CGRect(x: 0, y: handle.y, width: size.width, height: 1), 0.5)
        }
    }

    private func axisLabels(_ size: CGSize) -> some View {
        ZStack {
            Text("lower").position(x: 28, y: size.height / 2 - 12)
            Text("higher").position(x: size.width - 30, y: size.height / 2 - 12)
            Text("small head").position(x: size.width / 2 + 40, y: 18)
            Text("large head").position(x: size.width / 2 + 40, y: size.height - 18)
        }
        .font(.caption)
        .foregroundStyle(.white.opacity(0.65))
    }

    private func presetPin(_ preset: VoicePreset, at pin: CGPoint) -> some View {
        let selected = preset.point == point
        return ZStack {
            Circle()
                .fill(.white.opacity(0.9))
                .frame(width: compact ? 8 : 10)
                .position(pin)
            if !compact {
                Text(preset.name)
                    .font(selected ? .title3.weight(.semibold) : .body.weight(.medium))
                    .fixedSize()
                    .frame(width: 90, alignment: .leading)
                    .position(x: pin.x + (selected ? 89 : 56), y: pin.y + (selected ? -24 : 14))
            }
        }
    }
}
