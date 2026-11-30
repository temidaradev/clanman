import SwiftUI
import ClanmanUI

#if os(macOS)
import AppKit

@main
struct ClanmanMacApp: App {
    @NSApplicationDelegateAdaptor(AppDelegate.self) var appDelegate

    var body: some Scene {
        WindowGroup("Clanman") {
            ClanmanRootView()
                .frame(minWidth: 1120, minHeight: 720)
        }
        .windowStyle(.titleBar)
        .defaultSize(width: 1440, height: 900)
    }
}

final class AppDelegate: NSObject, NSApplicationDelegate {
    func applicationDidFinishLaunching(_ notification: Notification) {
        NSApp.setActivationPolicy(.regular)
        NSApp.activate(ignoringOtherApps: true)
    }
}
#endif
