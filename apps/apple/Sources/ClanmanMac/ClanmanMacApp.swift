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
                .frame(minWidth: 1080, minHeight: 680)
        }
        // Custom sidebar reaches the top edge; traffic lights float over it.
        .windowStyle(.hiddenTitleBar)
        .windowToolbarStyle(.unifiedCompact(showsTitle: false))
        .defaultSize(width: 1440, height: 900)
        .commands { ClanmanCommands() }

        // ⌘, — tabbed preferences (shares the app's view model).
        Settings {
            ClanmanSettingsWindow()
        }
    }
}

final class AppDelegate: NSObject, NSApplicationDelegate {
    func applicationDidFinishLaunching(_ notification: Notification) {
        NSApp.setActivationPolicy(.regular)
        NSApp.activate(ignoringOtherApps: true)
        NSApp.appearance = NSAppearance(named: .darkAqua)
    }
}
#endif
