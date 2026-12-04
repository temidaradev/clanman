import SwiftUI
import SwiftTerm
#if os(macOS)
import AppKit
#else
import UIKit
#endif

/// The daemon's PTY WebSocket: raw terminal bytes in Binary frames both ways, resize as a
/// Text frame `{"type":"resize","cols":N,"rows":M}`. Reconnects with backoff.
@MainActor
final class PTYConnection: ObservableObject {
    enum State: Equatable {
        case connecting
        case connected
        case reconnecting(attempt: Int)
    }

    @Published private(set) var state: State = .connecting
    let url: URL
    weak var terminal: TerminalView?
    private var task: URLSessionWebSocketTask?
    private var loop: Task<Void, Never>?
    private var pingTask: Task<Void, Never>?
    private var flushTask: Task<Void, Never>?
    private var pendingBytes: [UInt8] = []
    private var size: (cols: Int, rows: Int)?

    init(url: URL) {
        self.url = url
    }

    func start() {
        guard loop == nil else { return }
        loop = Task { [weak self] in await self?.run() }
    }

    func stop() {
        loop?.cancel()
        loop = nil
        pingTask?.cancel()
        pingTask = nil
        flushTask?.cancel()
        flushTask = nil
        pendingBytes.removeAll(keepingCapacity: false)
        task?.cancel(with: .goingAway, reason: nil)
        task = nil
    }

    /// Forces a fresh connection now (skips the backoff wait).
    func reconnectNow() {
        stop()
        start()
    }

    func send(_ bytes: ArraySlice<UInt8>) {
        guard let ws = task else { return }
        ws.send(.data(Data(bytes))) { [weak self, weak ws] err in
            guard err != nil else { return }
            Task { @MainActor in
                if self?.task === ws {
                    ws?.cancel(with: .abnormalClosure, reason: nil)
                }
            }
        }
    }

    func resize(cols: Int, rows: Int) {
        guard cols > 0, rows > 0 else { return }
        if let size, size.cols == cols, size.rows == rows { return }
        size = (cols, rows)
        sendResize(on: task)
    }

    private func sendResize(on task: URLSessionWebSocketTask?) {
        guard let task, let size else { return }
        task.send(.string("{\"type\":\"resize\",\"cols\":\(size.cols),\"rows\":\(size.rows)}")) { _ in }
    }

    /// Coalesces rapid bursts of terminal frames (~12ms) into one CoreText layout pass.
    private func enqueueBytes(_ data: Data) {
        pendingBytes.append(contentsOf: data)
        if pendingBytes.count >= 65_536 {
            flushNow()
            return
        }
        guard flushTask == nil else { return }
        flushTask = Task { [weak self] in
            try? await Task.sleep(nanoseconds: 12_000_000)
            self?.flushNow()
        }
    }

    private func flushNow() {
        flushTask?.cancel()
        flushTask = nil
        guard !pendingBytes.isEmpty else { return }
        let batch = pendingBytes
        pendingBytes.removeAll(keepingCapacity: true)
        terminal?.feed(byteArray: batch[...])
    }

    private func run() async {
        var attempt = 0
        while !Task.isCancelled {
            state = attempt == 0 ? .connecting : .reconnecting(attempt: attempt)
            let ws = URLSession.shared.webSocketTask(with: url)
            ws.maximumMessageSize = 16 * 1024 * 1024
            task = ws
            ws.resume()
            sendResize(on: ws)
            pingTask?.cancel()
            pingTask = Task { [weak ws] in
                while !Task.isCancelled {
                    try? await Task.sleep(nanoseconds: 15_000_000_000)
                    guard !Task.isCancelled, let ws else { break }
                    let alive = await withCheckedContinuation { (cont: CheckedContinuation<Bool, Never>) in
                        ws.sendPing { err in cont.resume(returning: err == nil) }
                    }
                    if !alive {
                        ws.cancel(with: .abnormalClosure, reason: nil)
                        break
                    }
                }
            }
            do {
                while !Task.isCancelled {
                    let message = try await ws.receive()
                    if state != .connected {
                        state = .connected
                        attempt = 0
                    }
                    switch message {
                    case let .data(data):
                        enqueueBytes(data)
                    case let .string(text):
                        // Control messages are JSON; anything else is terminal output.
                        if !text.hasPrefix("{\"type\"") {
                            enqueueBytes(Data(text.utf8))
                        }
                    @unknown default:
                        break
                    }
                }
            } catch {
                // Fall through to reconnect.
            }
            flushNow()
            pingTask?.cancel()
            pingTask = nil
            ws.cancel(with: .goingAway, reason: nil)
            if Task.isCancelled { break }
            attempt += 1
            let delay = min(8.0, pow(2.0, Double(attempt - 1)))
            state = .reconnecting(attempt: attempt)
            try? await Task.sleep(nanoseconds: UInt64(delay * 1_000_000_000))
        }
    }
}

/// Terminal for a session on any daemon (remote hosts on macOS, always on iOS), backed by
/// SwiftTerm + the PTY WebSocket. Same palette and scroll handling as `TmuxTerminalView`.
struct RemoteTerminalView: View {
    let theme: ClanmanTheme
    @StateObject private var connection: PTYConnection
    @Environment(\.scenePhase) private var scenePhase
    @AppStorage(SettingsKey.terminalFontSize) private var fontSize = SettingsDefault.terminalFontSize
    @AppStorage(SettingsKey.terminalFontFamily) private var fontFamily = ""
    @AppStorage(SettingsKey.optionAsMeta) private var optionAsMeta = true
    @AppStorage(SettingsKey.terminalScrollback) private var scrollback = SettingsDefault.terminalScrollback

    init(url: URL, theme: ClanmanTheme) {
        self.theme = theme
        _connection = StateObject(wrappedValue: PTYConnection(url: url))
    }

    private var appearance: TerminalAppearance {
        TerminalAppearance(theme: theme, fontFamily: fontFamily, fontSize: fontSize,
                           optionAsMeta: optionAsMeta, scrollback: scrollback)
    }

    var body: some View {
        PTYTerminalRepresentable(connection: connection, appearance: appearance)
            .overlay { overlay }
            .onAppear { connection.start() }
            .onDisappear { connection.stop() }
            .onChange(of: scenePhase) { _, phase in
                if phase == .active, connection.state != .connected {
                    connection.reconnectNow()
                }
            }
            .animation(.snappy(duration: 0.2), value: connection.state)
    }

    @ViewBuilder
    private var overlay: some View {
        let t = theme
        if connection.state != .connected {
            VStack(spacing: 10) {
                ProgressView().controlSize(.small)
                Text(connection.state == .connecting ? "Connecting…" : "Reconnecting…")
                    .font(ClanFont.bodyMedium)
                    .foregroundStyle(t.text)
                if case let .reconnecting(attempt) = connection.state, attempt > 1 {
                    Button { connection.reconnectNow() } label: {
                        Label("Retry now", systemImage: "arrow.clockwise")
                    }
                    .buttonStyle(ClanButtonStyle(.secondary))
                }
            }
            .padding(20)
            .background(RoundedRectangle(cornerRadius: 12, style: .continuous).fill(t.surface))
            .overlay(RoundedRectangle(cornerRadius: 12, style: .continuous).strokeBorder(t.border.opacity(0.6)))
            .shadow(color: t.shadow, radius: 18, y: 6)
            .transition(.opacity)
        }
    }
}

@MainActor
final class PTYTerminalCoordinator: NSObject, TerminalViewDelegate {
    let connection: PTYConnection
    var applied: TerminalAppearance?
    #if os(macOS)
    let scroll = TerminalScrollRouter()
    #endif

    init(connection: PTYConnection) {
        self.connection = connection
    }

    func sizeChanged(source: TerminalView, newCols: Int, newRows: Int) {
        connection.resize(cols: newCols, rows: newRows)
    }

    func send(source: TerminalView, data: ArraySlice<UInt8>) {
        connection.send(data)
    }

    func setTerminalTitle(source: TerminalView, title: String) {}
    func hostCurrentDirectoryUpdate(source: TerminalView, directory: String?) {}
    func scrolled(source: TerminalView, position: Double) {}
    func rangeChanged(source: TerminalView, startY: Int, endY: Int) {}

    func clipboardCopy(source: TerminalView, content: Data) {
        if let text = String(data: content, encoding: .utf8) { copyToClipboard(text) }
    }
}

#if os(macOS)
private struct PTYTerminalRepresentable: NSViewRepresentable {
    let connection: PTYConnection
    let appearance: TerminalAppearance

    func makeCoordinator() -> PTYTerminalCoordinator { PTYTerminalCoordinator(connection: connection) }

    func makeNSView(context: Context) -> TerminalView {
        let term = TerminalView(frame: .zero)
        term.terminalDelegate = context.coordinator
        appearance.apply(to: term, previous: nil)
        context.coordinator.applied = appearance
        context.coordinator.scroll.install(for: term)
        connection.terminal = term
        return term
    }

    func updateNSView(_ nsView: TerminalView, context: Context) {
        guard context.coordinator.applied != appearance else { return }
        appearance.apply(to: nsView, previous: context.coordinator.applied)
        context.coordinator.applied = appearance
    }

    static func dismantleNSView(_ nsView: TerminalView, coordinator: PTYTerminalCoordinator) {
        coordinator.scroll.remove()
        coordinator.connection.stop()
    }
}
#else
private struct PTYTerminalRepresentable: UIViewRepresentable {
    let connection: PTYConnection
    let appearance: TerminalAppearance

    func makeCoordinator() -> PTYTerminalCoordinator { PTYTerminalCoordinator(connection: connection) }

    func makeUIView(context: Context) -> TerminalView {
        // One-finger drags already become wheel reports while tmux tracks the mouse.
        let term = TerminalView(frame: .zero)
        term.terminalDelegate = context.coordinator
        appearance.apply(to: term, previous: nil)
        context.coordinator.applied = appearance
        connection.terminal = term
        return term
    }

    func updateUIView(_ uiView: TerminalView, context: Context) {
        guard context.coordinator.applied != appearance else { return }
        appearance.apply(to: uiView, previous: context.coordinator.applied)
        context.coordinator.applied = appearance
    }

    static func dismantleUIView(_ uiView: TerminalView, coordinator: PTYTerminalCoordinator) {
        coordinator.connection.stop()
    }
}
#endif
