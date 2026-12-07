// swift-tools-version: 5.9
import PackageDescription

let package = Package(
    name: "GCloudAuthWatch",
    platforms: [
        .macOS(.v13)
    ],
    products: [
        .executable(name: "GCloudAuthWatch", targets: ["GCloudAuthWatch"])
    ],
    targets: [
        .executableTarget(
            name: "GCloudAuthWatch",
            path: "Sources/GCloudAuthWatch"
        )
    ]
)
