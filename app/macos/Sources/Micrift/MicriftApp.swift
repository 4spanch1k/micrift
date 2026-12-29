import SwiftUI

@main
struct MicriftApp: App {
    @State private var model = AppModel()
    @AppStorage("setupDone") private var setupDone = false

    var body: some Scene {
        Window("Micrift", id: "main") {
            Group {
                if setupDone {
                    MainView(model: model)
                } else {
                    SetupView(model: model) { setupDone = true }
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .ignoresSafeArea()
            // The hidden title bar still adds 32 pt, for 560 in total.
            .frame(width: 780, height: 528)
            .background { AuroraBackground() }
            .foregroundStyle(.white)
            .environment(\.colorScheme, .dark)
            // The interface is English only, so numbers follow it.
            .environment(\.locale, Locale(identifier: "en_US"))
            .onAppear { model.refreshDevices() }
        }
        .windowStyle(.hiddenTitleBar)
        .windowResizability(.contentSize)

        MenuBarExtra("Micrift", systemImage: "waveform") {
            MenuBarView(model: model)
                .environment(\.locale, Locale(identifier: "en_US"))
        }
        .menuBarExtraStyle(.window)
    }
}
