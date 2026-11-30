// swift-tools-version: 5.10
import PackageDescription

let package = Package(
    name: "ClanmanIOS",
    platforms: [
        .iOS(.v17),
        .macOS(.v14),
    ],
    products: [
        .library(name: "ClanmanIOS", targets: ["ClanmanIOS"]),
    ],
    dependencies: [
        .package(url: "https://github.com/migueldeicaza/SwiftTerm.git", from: "1.2.0"),
    ],
    targets: [
        .target(
            name: "ClanmanIOS",
            dependencies: [
                .product(name: "SwiftTerm", package: "SwiftTerm"),
            ],
            path: "Sources/ClanmanIOS"
        ),
    ]
)
