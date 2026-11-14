// swift-tools-version:5.9
import PackageDescription

let package = Package(
    name: "AmeHost",
    platforms: [.macOS(.v13), .iOS(.v16)],
    products: [.library(name: "AmeHost", targets: ["AmeHost"])],
    targets: [
        .target(name: "AmeHost"),
        .executableTarget(name: "AmeHostTestHelper"),
        .testTarget(name: "AmeHostTests", dependencies: ["AmeHost"]),
    ]
)
