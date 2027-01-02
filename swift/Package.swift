// swift-tools-version:5.9
import PackageDescription

let package = Package(
    name: "AmeHost",
    platforms: [.macOS(.v13), .iOS(.v16)],
    products: [
        .library(name: "AmeHost", targets: ["AmeHost"]),
        .library(name: "AmeMobile", targets: ["AmeMobile"]),
    ],
    targets: [
        .target(name: "AmeHost"),
        .target(name: "AmeMobile", path: "Mobile"),
        .executableTarget(name: "AmeHostTestHelper", dependencies: ["AmeHost"]),
        .testTarget(name: "AmeHostTests", dependencies: ["AmeHost"]),
    ]
)
