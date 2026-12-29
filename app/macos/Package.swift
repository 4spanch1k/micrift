// swift-tools-version: 6.2
import PackageDescription

// The Rust engine, built by `cargo build --release` at the repository root.
let engineDirectory = "\(Context.packageDirectory)/../../target/release"

let package = Package(
    name: "Micrift",
    platforms: [.macOS(.v26)],
    targets: [
        .target(name: "MicriftCore"),
        .target(
            name: "CMicrift",
            linkerSettings: [
                .unsafeFlags(["-L", engineDirectory]),
                .linkedLibrary("micrift"),
                .linkedLibrary("c++"),
                .linkedFramework("AudioToolbox"),
                .linkedFramework("AudioUnit"),
                .linkedFramework("CoreAudio"),
                .linkedFramework("CoreFoundation"),
            ]
        ),
        .executableTarget(name: "Micrift", dependencies: ["CMicrift", "MicriftCore"]),
        .testTarget(name: "MicriftCoreTests", dependencies: ["MicriftCore"]),
    ]
)
