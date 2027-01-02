import MicriftCore
import SwiftUI

struct MainView: View {
    @Bindable var model: AppModel

    var body: some View {
        VStack(spacing: 12) {
            header
            HStack(spacing: 12) {
                VoiceMapView(point: $model.point)
                    .disabled(model.usesAI)
                    .opacity(model.usesAI ? 0.4 : 1)
                inspector.frame(width: 188)
            }
            footer
        }
        .padding([.horizontal, .bottom], 16)
        .padding(.top, 14)
        .background { HoldSpaceMonitor(isHeld: $model.comparing) }
    }

    private var header: some View {
        HStack(spacing: 10) {
            Text("Micrift").font(.headline).padding(.leading, 76)
            Circle()
                .fill(model.isLive ? Color.green : .orange)
                .frame(width: 7, height: 7)
                .accessibilityHidden(true)
            Text(model.engineLine)
                .font(.caption)
                .foregroundStyle(.white.opacity(0.8))
                .lineLimit(1)
                .help(model.engineLine)
            Spacer()
            Menu {
                Picker("Microphone", selection: $model.microphone) {
                    ForEach(model.microphones, id: \.self) { Text($0).tag($0) }
                }
                .pickerStyle(.inline)
                Picker("Send to", selection: $model.headphones) {
                    Text("BlackHole 2ch (Discord, OBS)").tag(false)
                    Text("Headphones (hear yourself)").tag(true)
                }
                .pickerStyle(.inline)
            } label: {
                Text("\(model.microphone.isEmpty ? "No microphone" : model.microphone)  →  \(model.outputName)")
                    .font(.callout.weight(.medium))
                    .lineLimit(1)
            }
            .menuStyle(.button)
            .buttonStyle(.plain)
            .padding(.horizontal, 16)
            .frame(height: 32)
            .glassPanel(cornerRadius: 16)
            .help("Choose the microphone and where the voice goes")
        }
        .frame(height: 32)
    }

    private var inspector: some View {
        VStack(alignment: .leading, spacing: 6) {
            readout("Pitch", model.point.pitch)
            readout("Formant", model.point.formant)
            Divider()
            Group {
                Toggle(isOn: $model.aiVoice) {
                    Text("AI voice").frame(maxWidth: .infinity, alignment: .leading)
                }
                .disabled(model.aiFolder == nil)
                .help(model.aiFolder == nil ? "This build has no AI voice files" : "Neural voice change")
                Toggle(isOn: $model.removeNoise) {
                    Text("Remove noise").frame(maxWidth: .infinity, alignment: .leading)
                }
                .disabled(model.usesAI)
            }
            .toggleStyle(.switch)
            .tint(.green)
            Divider()
            if model.usesAI {
                Text("The map and engine settings do not apply to the AI voice. It adds a noticeable delay.")
                    .font(.caption)
                    .foregroundStyle(.white.opacity(0.65))
                    .fixedSize(horizontal: false, vertical: true)
            } else {
                Text("Engine").font(.caption).foregroundStyle(.white.opacity(0.65))
                VStack(spacing: 2) {
                    ForEach(EngineMode.allCases) { mode in
                        engineRow(mode)
                    }
                }
            }
            Spacer(minLength: 0)
            WaveformView(title: "In", model: model, signal: \.inputLevels)
            WaveformView(title: "Out", model: model, signal: \.outputLevels, color: Color(hex: 0x8DF5E4))
        }
        .padding(14)
        .glassPanel()
    }

    private func readout(_ title: String, _ value: Double) -> some View {
        VStack(alignment: .leading, spacing: 0) {
            Text(title).font(.caption).foregroundStyle(.white.opacity(0.65))
            HStack(alignment: .firstTextBaseline, spacing: 4) {
                Text(value, format: .number.precision(.fractionLength(1))
                    .sign(strategy: .always(includingZero: false)))
                    .font(.system(size: 34, weight: .light).monospacedDigit())
                Text("st").font(.caption).foregroundStyle(.white.opacity(0.65))
            }
        }
        .accessibilityElement(children: .combine)
    }

    private func engineRow(_ mode: EngineMode) -> some View {
        let selected = model.engineMode == mode
        return Button {
            model.engineMode = mode
        } label: {
            HStack {
                Text(mode.title).fontWeight(selected ? .semibold : .regular)
                Spacer()
                Text("\(mode.processingDelayMs) ms")
                    .font(.caption)
                    .foregroundStyle(.white.opacity(0.7))
            }
            .padding(.horizontal, 10)
            .frame(height: 26)
            .background(.white.opacity(selected ? 0.24 : 0), in: .rect(cornerRadius: 10))
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(selected ? .isSelected : [])
    }

    private var footer: some View {
        HStack(spacing: 12) {
            Button {
                model.voiceOn.toggle()
            } label: {
                HStack {
                    Text(!model.isLive ? "Not running" : model.comparing ? "Comparing: original voice" : model.voiceOn ? "Voice is on" : "Voice is off")
                        .font(.title3.weight(.semibold))
                    Spacer()
                    Text("Hold Space to compare").font(.callout).opacity(0.65)
                }
                .foregroundStyle(lit ? Color.ink : .white)
                .padding(.horizontal, 28)
                .frame(height: 60)
                .contentShape(.capsule)
            }
            .buttonStyle(.plain)
            .glassEffect(.regular.tint(lit ? .white.opacity(0.85) : nil).interactive(), in: .capsule)

            Button {
                model.muted.toggle()
            } label: {
                HStack {
                    Text(model.muted ? "Mic muted" : "Mute mic").fontWeight(.medium)
                    Spacer()
                    Text("⇧⌘M").font(.callout).opacity(0.65)
                }
                .padding(.horizontal, 24)
                .frame(width: 188, height: 60)
                .contentShape(.capsule)
            }
            .buttonStyle(.plain)
            .glassEffect(.clear.tint(model.muted ? .red.opacity(0.7) : nil).interactive(), in: .capsule)
            .keyboardShortcut("m", modifiers: [.command, .shift])
        }
    }

    private var lit: Bool { model.isLive && model.voiceOn && !model.comparing }
}

/// Tracks Space being held in this window. SwiftUI's `onKeyPress` can miss the key-up,
/// which would leave the comparison stuck on.
private struct HoldSpaceMonitor: NSViewRepresentable {
    @Binding var isHeld: Bool

    func makeNSView(context: Context) -> MonitorView { MonitorView() }

    func updateNSView(_ view: MonitorView, context: Context) {
        view.onChange = { if isHeld != $0 { isHeld = $0 } }
    }

    static func dismantleNSView(_ view: MonitorView, coordinator: ()) { view.stop() }

    final class MonitorView: NSView {
        var onChange: (Bool) -> Void = { _ in }
        private var monitor: Any?

        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            stop()
            guard let window else { return }
            monitor = NSEvent.addLocalMonitorForEvents(matching: [.keyDown, .keyUp]) { [weak self] event in
                // With Full Keyboard Access, Space presses the focused control instead.
                guard let self, event.keyCode == 49, !NSApp.isFullKeyboardAccessEnabled,
                      event.modifierFlags.isDisjoint(with: [.command, .control, .option])
                else { return event }
                // A release counts wherever it lands; a press only in this window.
                if event.type == .keyDown && event.window !== self.window { return event }
                self.onChange(event.type == .keyDown)
                return nil
            }
            NotificationCenter.default.addObserver(
                self, selector: #selector(endHold), name: NSWindow.didResignKeyNotification, object: window
            )
        }

        @objc private func endHold() { onChange(false) }

        func stop() {
            if let monitor { NSEvent.removeMonitor(monitor) }
            monitor = nil
            NotificationCenter.default.removeObserver(self)
            onChange(false)
        }
    }
}
