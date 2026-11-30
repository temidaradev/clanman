// swift-tools-version: 5.10
import PackageDescription

let package = Package(
    name: "ClanmanApple",
    platforms: [
        .macOS(.v14),
        .iOS(.v17),
    ],
    products: [
        .library(name: "ClanmanUI", targets: ["ClanmanUI"]),
        .executable(name: "ClanmanMac", targets: ["ClanmanMac"]),
    ],
    dependencies: [
        .package(url: "https://github.com/migueldeicaza/SwiftTerm.git", from: "1.2.0"),
    ],
    targets: [
        .target(
            name: "ClanmanUI",
            dependencies: [
                .product(name: "SwiftTerm", package: "SwiftTerm"),
            ],
            path: "Sources/ClanmanUI"
        ),
        .executableTarget(
            name: "ClanmanMac",
            dependencies: ["ClanmanUI"],
            path: "Sources/ClanmanMac"
        ),
    ]
)
