import SwiftUI

struct SetupView: View {
    @Bindable var model: AppModel
    let finish: () -> Void
    @Environment(\.openURL) private var openURL

    var body: some View {
        VStack(spacing: 12) {
            Text("Set up Micrift").font(.largeTitle.weight(.semibold))
            Text("Three steps. Audio is processed on this Mac.")
                .opacity(0.75)
                .padding(.bottom, 12)

            step(1, "Allow microphone access", "Micrift needs your mic to change your voice.",
                 done: model.micAccess == .authorized) {
                switch model.micAccess {
                case .authorized:
                    Text("Allowed").opacity(0.7)
                case .notDetermined:
                    Button("Allow") { Task { await model.requestMicAccess() } }
                default:
                    Button("Open Settings") {
                        openURL(URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone")!)
                    }
                }
            }
            step(2, "Install BlackHole 2ch", "A free virtual device that carries your voice to other apps.",
                 done: model.hasBlackHole) {
                if model.hasBlackHole {
                    Text("Installed").opacity(0.7)
                } else {
                    Button("Get it") { openURL(URL(string: "https://existential.audio/blackhole/")!) }
                }
            }
            step(3, "Choose your microphone", "Pick a physical mic to avoid a feedback loop.",
                 done: !model.microphone.isEmpty) {
                Picker("Microphone", selection: $model.microphone) {
                    ForEach(model.microphones, id: \.self) { Text($0).tag($0) }
                }
                .labelsHidden()
                .frame(width: 170)
            }

            Text("Then select “BlackHole 2ch” as the microphone in Discord, OBS or your game.")
                .font(.callout.weight(.medium))
                .padding(.top, 8)

            ZStack {
                Button(action: finish) {
                    Text("Start using Micrift").fontWeight(.semibold).padding(.horizontal, 12)
                }
                .disabled(!model.setupComplete)
                HStack {
                    Spacer()
                    Button("Skip for now", action: finish).buttonStyle(.plain).opacity(0.7)
                }
            }
            .padding(.top, 12)
        }
        .buttonStyle(.glass)
        .controlSize(.large)
        .padding(.horizontal, 36)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .padding(.horizontal, 74)
        // Picks up BlackHole once the user has installed it.
        .task {
            while !Task.isCancelled {
                model.refreshDevices()
                try? await Task.sleep(for: .seconds(2))
            }
        }
    }

    private func step(
        _ number: Int, _ title: String, _ detail: String, done: Bool,
        @ViewBuilder trailing: () -> some View
    ) -> some View {
        HStack(spacing: 16) {
            Image(systemName: done ? "checkmark" : "\(number).circle")
                .font(done ? .body.weight(.bold) : .title2)
                .frame(width: 32, height: 32)
                .background(done ? Color.green : .white.opacity(0.18), in: .circle)
                .accessibilityLabel(done ? "Done" : "Step \(number)")
            VStack(alignment: .leading, spacing: 4) {
                Text(title).font(.headline)
                Text(detail).font(.caption).opacity(0.75)
            }
            Spacer()
            trailing()
        }
        .padding(.horizontal, 20)
        .frame(height: 84)
        .glassPanel(cornerRadius: 20)
    }
}
