import SwiftUI

/// The last 1.5 s of one signal as bars; newest on the right.
struct WaveformView: View {
    let title: String
    let model: AppModel
    /// Read here, not by the parent, so new levels redraw only this view.
    let signal: KeyPath<AppModel, [Float]>
    var color = Color.white

    private let bars = 50
    private let blocksPerBar = 3

    var body: some View {
        let levels = model[keyPath: signal]
        return VStack(alignment: .leading, spacing: 2) {
            Text(title).font(.caption).foregroundStyle(.white.opacity(0.65))
            Canvas { context, size in
                let step = size.width / Double(bars)
                for bar in 0..<bars {
                    let end = levels.count - (bars - 1 - bar) * blocksPerBar
                    let start = max(end - blocksPerBar, 0)
                    let level = end > start ? levels[start..<end].max() ?? 0 : 0
                    // Decibels from -54 dB up, so that normal speech is clearly visible.
                    let loudness = 1 + 20 * log10(max(Double(level), 1e-6)) / 54
                    let height = max(2, min(max(loudness, 0), 1) * size.height)
                    let rect = CGRect(x: Double(bar) * step, y: (size.height - height) / 2,
                                      width: step * 0.65, height: height)
                    context.fill(Path(roundedRect: rect, cornerRadius: 1), with: .color(color.opacity(0.9)))
                }
            }
            .frame(height: 22)
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("\(title) level")
        .accessibilityValue(Double(levels.last ?? 0).formatted(.percent.precision(.fractionLength(0))))
    }
}
