import SwiftUI

@main
struct GCloudAuthWatchApp: App {
    @StateObject private var monitor = ADCMonitor()

    var body: some Scene {
        MenuBarExtra {
            MenuContentView(monitor: monitor)
        } label: {
            HStack(spacing: 4) {
                Image(systemName: monitor.menuBarSymbolName)
                if !monitor.menuBarLabelText.isEmpty {
                    Text(monitor.menuBarLabelText)
                        .monospacedDigit()
                }
            }
        }
        .menuBarExtraStyle(.window)
    }
}
