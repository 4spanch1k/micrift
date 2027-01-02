import MicriftCore
import SwiftUI

struct MenuBarView: View {
    @Bindable var model: AppModel
    @Environment(\.openWindow) private var openWindow

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Toggle(isOn: $model.voiceOn) {
                VStack(alignment: .leading, spacing: 2) {
                    Text("Micrift").font(.headline)
                    Text(model.statusLine).font(.caption).opacity(0.7)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            VoiceMapView(point: $model.point, compact: true)
                .frame(height: 188)
                .disabled(model.usesAI)
                .opacity(model.usesAI ? 0.4 : 1)
            HStack(spacing: 4) {
                ForEach(VoicePreset.builtIn) { preset in
                    presetChip(preset)
                }
            }
            .disabled(model.usesAI)
            .opacity(model.usesAI ? 0.4 : 1)
            HStack(spacing: 12) {
                WaveformView(title: "In", model: model, signal: \.inputLevels)
                WaveformView(title: "Out", model: model, signal: \.outputLevels, color: Color(hex: 0x8DF5E4))
            }
            Divider()
            Toggle(isOn: $model.aiVoice) {
                Text("AI voice").frame(maxWidth: .infinity, alignment: .leading)
            }
            .disabled(model.aiFolder == nil)
            Toggle(isOn: $model.removeNoise) {
                Text("Remove noise").frame(maxWidth: .infinity, alignment: .leading)
            }
            .disabled(model.usesAI)
            Toggle(isOn: $model.muted) {
                Text("Mute mic").frame(maxWidth: .infinity, alignment: .leading)
            }
            Divider()
            Picker("Input", selection: $model.microphone) {
                ForEach(model.microphones, id: \.self) { Text($0).tag($0) }
            }
            Picker("Send to", selection: $model.headphones) {
                Text("BlackHole 2ch").tag(false)
                Text("Headphones").tag(true)
            }
            HStack {
                Button {
                    openWindow(id: "main")
                    NSApp.activate()
                } label: {
                    Text("Open Micrift").frame(maxWidth: .infinity)
                }
                Button("Quit") { NSApp.terminate(nil) }
            }
            .buttonStyle(.glass)
            .controlSize(.large)
        }
        .toggleStyle(.switch)
        .tint(.green)
        .padding(16)
        .frame(width: 320)
        .background { AuroraBackground() }
        .foregroundStyle(.white)
        .environment(\.colorScheme, .dark)
        .onAppear { model.refreshDevices() }
    }

    private func presetChip(_ preset: VoicePreset) -> some View {
        let selected = preset.point == model.point
        return Button(preset.name) { model.point = preset.point }
            .buttonStyle(.plain)
            .font(.caption.weight(selected ? .semibold : .medium))
            .foregroundStyle(selected ? Color.ink : .white)
            .frame(maxWidth: .infinity, minHeight: 28)
            .background(.white.opacity(selected ? 0.95 : 0.14), in: .capsule)
            .accessibilityAddTraits(selected ? .isSelected : [])
    }
}
