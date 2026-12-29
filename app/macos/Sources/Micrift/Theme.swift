import SwiftUI

extension Color {
    init(hex: UInt32) {
        self.init(
            red: Double(hex >> 16 & 0xFF) / 255,
            green: Double(hex >> 8 & 0xFF) / 255,
            blue: Double(hex & 0xFF) / 255
        )
    }

    static let ink = Color(hex: 0x0A1530)
}

/// The coloured light behind the glass, so the look does not depend on the wallpaper.
struct AuroraBackground: View {
    var body: some View {
        MeshGradient(
            width: 3, height: 3,
            points: [
                [0, 0], [0.55, 0], [1, 0],
                [0, 0.5], [0.45, 0.55], [1, 0.45],
                [0, 1], [0.55, 1], [1, 1],
            ],
            colors: [
                Color(hex: 0x1456E0), Color(hex: 0x1A49B8), Color(hex: 0xE4558A),
                Color(hex: 0x102A6B), Color(hex: 0x0D4F7A), Color(hex: 0x3A2B8C),
                Color(hex: 0xC9803F), Color(hex: 0x00A598), Color(hex: 0x3A2BC4),
            ]
        )
        .ignoresSafeArea()
    }
}

extension View {
    func glassPanel(cornerRadius: CGFloat = 22) -> some View {
        glassEffect(.clear, in: .rect(cornerRadius: cornerRadius))
    }
}
