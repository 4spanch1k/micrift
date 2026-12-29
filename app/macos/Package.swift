// swift-tools-version: 6.2
import PackageDescription

let package = Package(
    name: "Micrift",
    platforms: [.macOS(.v26)],
    targets: [
        .target(name: "MicriftCore"),
        .executableTarget(name: "Micrift", dependencies: ["MicriftCore"]),
        .testTarget(name: "MicriftCoreTests", dependencies: ["MicriftCore"]),
    ]
)
