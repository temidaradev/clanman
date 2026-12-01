import SwiftUI
#if os(macOS)
import AppKit
import CryptoKit
#endif

/// The running app's version (`CFBundleShortVersionString`, set by
/// `scripts/package-macos-app.sh`); nil for development builds (`swift run`, Xcode previews).
enum AppVersion {
    static var current: String? {
        guard let v = Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String else { return nil }
        let trimmed = v.trimmingCharacters(in: .whitespaces)
        return trimmed.isEmpty || trimmed == "dev" ? nil : trimmed
    }

    static var label: String { current.map { "Version \($0)" } ?? "Development build" }

    /// Numeric comparison of dotted versions ("v0.1.10" > "0.1.9"); suffixes such as
    /// "-beta" are ignored.
    static func isNewer(_ candidate: String, than installed: String) -> Bool {
        func parts(_ s: String) -> [Int] {
            var core = s.trimmingCharacters(in: .whitespaces)
            if core.hasPrefix("v") || core.hasPrefix("V") { core.removeFirst() }
            if let dash = core.firstIndex(where: { $0 == "-" || $0 == "+" }) { core = String(core[..<dash]) }
            return core.split(separator: ".").map { Int($0.prefix(while: \.isNumber)) ?? 0 }
        }
        let a = parts(candidate), b = parts(installed)
        for i in 0..<max(a.count, b.count) {
            let x = i < a.count ? a[i] : 0
            let y = i < b.count ? b[i] : 0
            if x != y { return x > y }
        }
        return false
    }
}

#if os(macOS)
/// In-app updates from GitHub releases: check (launch at most every 6h, the app menu,
/// Settings → About), show the notes, then download the universal zip, verify its SHA-256,
/// unzip with `ditto`, swap the bundle in place (rolling back on failure) and relaunch.
@MainActor
public final class AppUpdater: ObservableObject {
    public static let shared = AppUpdater()

    public struct Release: Equatable, Sendable {
        public let version: String
        public let notes: String
        public let pageURL: URL
        public let zipURL: URL?
        public let checksumURL: URL?
    }

    public enum Phase: Equatable {
        case idle
        case checking
        case upToDate
        case available
        case downloading(Double)
        case verifying
        case installing
        case failed(String)
    }

    @Published public private(set) var phase: Phase = .idle
    @Published public private(set) var release: Release?
    @Published public var showSheet = false
    /// The update banner in the sidebar was dismissed for this release.
    @Published public var bannerDismissed = false
    @Published public private(set) var lastCheckedAt: Date?

    nonisolated static let latestURL = URL(string: "https://api.github.com/repos/temidaradev/clanman/releases/latest")!
    nonisolated static let releasesPage = URL(string: "https://github.com/temidaradev/clanman/releases/latest")!
    private nonisolated static let autoCheckInterval: TimeInterval = 6 * 3600

    private var checkTask: Task<Void, Never>?

    private init() {
        let d = UserDefaults.standard
        if d.object(forKey: SettingsKey.lastUpdateCheck) != nil {
            lastCheckedAt = Date(timeIntervalSince1970: d.double(forKey: SettingsKey.lastUpdateCheck))
        }
    }

    /// Packaged builds only (`swift run` has no version to compare).
    public static var supportsUpdates: Bool { AppVersion.current != nil }

    /// Installing in place needs a real `.app` bundle in a folder we can write to;
    /// otherwise "Download" opens the release page.
    public static var canInstallInPlace: Bool {
        let bundle = Bundle.main.bundleURL
        guard bundle.pathExtension == "app" else { return false }
        return FileManager.default.isWritableFile(atPath: bundle.deletingLastPathComponent().path)
            && FileManager.default.isWritableFile(atPath: bundle.path)
    }

    public var updateAvailable: Bool {
        guard release != nil else { return false }
        switch phase {
        case .available, .downloading, .verifying, .installing: return true
        case .failed: return true
        default: return false
        }
    }

    public var isBusy: Bool {
        switch phase {
        case .checking, .downloading, .verifying, .installing: return true
        default: return false
        }
    }

    // MARK: - Checking

    /// On launch: when enabled, at most every 6 hours.
    public func checkOnLaunch() {
        guard Self.supportsUpdates else { return }
        let enabled = UserDefaults.standard.bool(forKey: SettingsKey.autoCheckUpdates, default: true)
        guard enabled else { return }
        if let last = lastCheckedAt, Date().timeIntervalSince(last) < Self.autoCheckInterval { return }
        check(userInitiated: false)
    }

    /// Checks now. A user-initiated check opens the sheet (update or "up to date").
    public func check(userInitiated: Bool) {
        guard Self.supportsUpdates, !isBusy else {
            if userInitiated, release != nil { showSheet = true }
            return
        }
        checkTask?.cancel()
        phase = .checking
        checkTask = Task {
            await AppUpdater.shared.performCheck(userInitiated: userInitiated)
        }
    }

    private func performCheck(userInitiated: Bool) async {
        do {
            let latest = try await Self.fetchLatest()
            lastCheckedAt = Date()
            UserDefaults.standard.set(Date().timeIntervalSince1970, forKey: SettingsKey.lastUpdateCheck)
            guard let installed = AppVersion.current else { return }
            if AppVersion.isNewer(latest.version, than: installed) {
                if release?.version != latest.version { bannerDismissed = false }
                release = latest
                phase = .available
                if userInitiated { showSheet = true }
            } else {
                release = nil
                phase = .upToDate
                if userInitiated { showSheet = true }
            }
        } catch {
            phase = .failed("Couldn't check for updates: \(error.localizedDescription)")
            if userInitiated { showSheet = true }
        }
    }

    private struct GitHubRelease: Decodable {
        let tag_name: String
        let body: String?
        let html_url: String?
        let assets: [Asset]

        struct Asset: Decodable {
            let name: String
            let browser_download_url: String
        }
    }

    private nonisolated static func fetchLatest() async throws -> Release {
        var req = URLRequest(url: latestURL)
        req.timeoutInterval = 15
        req.setValue("application/vnd.github+json", forHTTPHeaderField: "Accept")
        req.setValue("Clanman-Updater", forHTTPHeaderField: "User-Agent")
        let (data, resp) = try await URLSession.shared.data(for: req)
        if let http = resp as? HTTPURLResponse, !(200..<300).contains(http.statusCode) {
            throw NSError(domain: "Clanman", code: http.statusCode,
                          userInfo: [NSLocalizedDescriptionKey: "GitHub answered HTTP \(http.statusCode)"])
        }
        let gh = try JSONDecoder().decode(GitHubRelease.self, from: data)
        var version = gh.tag_name.trimmingCharacters(in: .whitespaces)
        if version.hasPrefix("v") { version.removeFirst() }
        let zipName = "Clanman-\(version)-macos-universal.zip"
        let zip = gh.assets.first { $0.name == zipName }
        let sum = gh.assets.first { $0.name == zipName + ".sha256" }
        return Release(
            version: version,
            notes: gh.body ?? "",
            pageURL: gh.html_url.flatMap(URL.init(string:)) ?? releasesPage,
            zipURL: zip.flatMap { URL(string: $0.browser_download_url) },
            checksumURL: sum.flatMap { URL(string: $0.browser_download_url) }
        )
    }

    // MARK: - Installing

    /// Opens the release page (when the app can't replace itself).
    public func openReleasePage() {
        NSWorkspace.shared.open(release?.pageURL ?? Self.releasesPage)
    }

    /// Download → verify → unzip → swap the bundle → relaunch.
    public func installAndRelaunch() {
        guard let release, !isBusy else { return }
        guard Self.canInstallInPlace else {
            openReleasePage()
            return
        }
        guard let zipURL = release.zipURL, let checksumURL = release.checksumURL else {
            phase = .failed("This release has no macOS download with a checksum. Use Download instead.")
            return
        }
        phase = .downloading(0)
        Task {
            await AppUpdater.shared.install(zipURL: zipURL, checksumURL: checksumURL)
        }
    }

    private func install(zipURL: URL, checksumURL: URL) async {
        let bundle = Bundle.main.bundleURL
        do {
            // A scratch folder on the bundle's volume, so the final moves are renames.
            let staging = try FileManager.default.url(for: .itemReplacementDirectory, in: .userDomainMask,
                                                      appropriateFor: bundle, create: true)
            let zipFile = staging.appendingPathComponent(zipURL.lastPathComponent)

            let expected = try await Self.fetchChecksum(checksumURL)
            try await Self.download(zipURL, to: zipFile) { fraction in
                Task { @MainActor in
                    if case .downloading = AppUpdater.shared.phase {
                        AppUpdater.shared.phase = .downloading(fraction)
                    }
                }
            }

            phase = .verifying
            let actual = try await Task.detached(priority: .userInitiated) { try AppUpdater.sha256(of: zipFile) }.value
            guard actual == expected else {
                throw Self.error("The download's checksum doesn't match (expected \(expected.prefix(12))…, got \(actual.prefix(12))…).")
            }

            phase = .installing
            let unpacked = staging.appendingPathComponent("unpacked", isDirectory: true)
            let newApp = try await Task.detached(priority: .userInitiated) {
                try AppUpdater.unzip(zipFile, into: unpacked)
            }.value
            try Self.replaceBundle(at: bundle, with: newApp, backupIn: staging)
            relaunch(bundle, cleanup: staging)
        } catch {
            phase = .failed(error.localizedDescription)
        }
    }

    private nonisolated static func error(_ message: String) -> NSError {
        NSError(domain: "Clanman", code: 1, userInfo: [NSLocalizedDescriptionKey: message])
    }

    /// `<hex>  <file name>` → lowercase hex.
    private nonisolated static func fetchChecksum(_ url: URL) async throws -> String {
        var req = URLRequest(url: url)
        req.timeoutInterval = 20
        req.setValue("Clanman-Updater", forHTTPHeaderField: "User-Agent")
        let (data, resp) = try await URLSession.shared.data(for: req)
        if let http = resp as? HTTPURLResponse, !(200..<300).contains(http.statusCode) {
            throw error("Couldn't download the checksum (HTTP \(http.statusCode)).")
        }
        let text = String(decoding: data, as: UTF8.self)
        guard let hex = text.split(whereSeparator: { $0 == " " || $0 == "\n" || $0 == "\t" }).first?.lowercased(),
              hex.count == 64, hex.allSatisfy(\.isHexDigit) else {
            throw error("The published checksum is unreadable.")
        }
        return hex
    }

    private nonisolated static func download(_ url: URL, to destination: URL,
                                             progress: @escaping @Sendable (Double) -> Void) async throws {
        let delegate = DownloadDelegate(destination: destination, onProgress: progress)
        let session = URLSession(configuration: .ephemeral, delegate: delegate, delegateQueue: nil)
        defer { session.finishTasksAndInvalidate() }
        try await withCheckedThrowingContinuation { (cont: CheckedContinuation<Void, Error>) in
            delegate.setContinuation(cont)
            var req = URLRequest(url: url)
            req.setValue("Clanman-Updater", forHTTPHeaderField: "User-Agent")
            session.downloadTask(with: req).resume()
        }
    }

    nonisolated static func sha256(of file: URL) throws -> String {
        let handle = try FileHandle(forReadingFrom: file)
        defer { try? handle.close() }
        var hasher = SHA256()
        while let chunk = try handle.read(upToCount: 1 << 20), !chunk.isEmpty {
            hasher.update(data: chunk)
        }
        return hasher.finalize().map { String(format: "%02x", $0) }.joined()
    }

    /// `ditto -x -k` into `folder`; returns the `.app` inside.
    nonisolated static func unzip(_ zip: URL, into folder: URL) throws -> URL {
        let fm = FileManager.default
        try? fm.removeItem(at: folder)
        try fm.createDirectory(at: folder, withIntermediateDirectories: true)
        let process = Process()
        process.executableURL = URL(fileURLWithPath: "/usr/bin/ditto")
        process.arguments = ["-x", "-k", zip.path, folder.path]
        try process.run()
        process.waitUntilExit()
        guard process.terminationStatus == 0 else {
            throw error("Couldn't unpack the update (ditto exited with \(process.terminationStatus)).")
        }
        let items = try fm.contentsOfDirectory(at: folder, includingPropertiesForKeys: nil)
        guard let app = items.first(where: { $0.pathExtension == "app" }) else {
            throw error("The update doesn't contain an app.")
        }
        if let expectedID = Bundle.main.bundleIdentifier,
           let newID = Bundle(url: app)?.bundleIdentifier, newID != expectedID {
            throw error("The update is a different app (\(newID)).")
        }
        return app
    }

    /// Moves the running bundle aside, moves the new one into its place, and puts the old
    /// one back if that fails.
    nonisolated static func replaceBundle(at bundle: URL, with newApp: URL, backupIn staging: URL) throws {
        let fm = FileManager.default
        let backup = staging.appendingPathComponent("previous-\(UUID().uuidString).app")
        try fm.moveItem(at: bundle, to: backup)
        do {
            try fm.moveItem(at: newApp, to: bundle)
        } catch {
            if fm.fileExists(atPath: bundle.path) { try? fm.removeItem(at: bundle) }
            do {
                try fm.moveItem(at: backup, to: bundle)
            } catch let rollback {
                throw Self.error("Couldn't install the update (\(error.localizedDescription)) and couldn't restore the previous app (\(rollback.localizedDescription)). It's at \(backup.path).")
            }
            throw Self.error("Couldn't install the update: \(error.localizedDescription)")
        }
    }

    /// Starts a detached `sleep 1; open -n <bundle>` and quits; the helper also removes the
    /// scratch folder (old bundle included) once we're gone.
    private func relaunch(_ bundle: URL, cleanup staging: URL) {
        let process = Process()
        process.executableURL = URL(fileURLWithPath: "/bin/sh")
        process.arguments = ["-c", "sleep 1; /usr/bin/open -n \"$1\"; rm -rf \"$2\"", "clanman-relaunch",
                             bundle.path, staging.path]
        do {
            try process.run()
        } catch {
            phase = .failed("Installed, but couldn't relaunch: \(error.localizedDescription). Quit and reopen Clanman.")
            return
        }
        NSApp.terminate(nil)
    }
}

/// Download delegate: reports progress and moves the finished file into place.
private final class DownloadDelegate: NSObject, URLSessionDownloadDelegate, @unchecked Sendable {
    private let destination: URL
    private let onProgress: @Sendable (Double) -> Void
    private let lock = NSLock()
    private var continuation: CheckedContinuation<Void, Error>?
    private var lastReported = -1.0

    init(destination: URL, onProgress: @escaping @Sendable (Double) -> Void) {
        self.destination = destination
        self.onProgress = onProgress
    }

    func setContinuation(_ cont: CheckedContinuation<Void, Error>) {
        lock.lock()
        continuation = cont
        lock.unlock()
    }

    private func finish(_ result: Result<Void, Error>) {
        lock.lock()
        let cont = continuation
        continuation = nil
        lock.unlock()
        cont?.resume(with: result)
    }

    func urlSession(_ session: URLSession, downloadTask: URLSessionDownloadTask, didWriteData bytesWritten: Int64,
                    totalBytesWritten: Int64, totalBytesExpectedToWrite: Int64) {
        guard totalBytesExpectedToWrite > 0 else { return }
        let fraction = Double(totalBytesWritten) / Double(totalBytesExpectedToWrite)
        lock.lock()
        let report = fraction - lastReported >= 0.01 || fraction >= 1
        if report { lastReported = fraction }
        lock.unlock()
        if report { onProgress(fraction) }
    }

    func urlSession(_ session: URLSession, downloadTask: URLSessionDownloadTask, didFinishDownloadingTo location: URL) {
        if let http = downloadTask.response as? HTTPURLResponse, !(200..<300).contains(http.statusCode) {
            finish(.failure(NSError(domain: "Clanman", code: http.statusCode,
                                    userInfo: [NSLocalizedDescriptionKey: "Download failed (HTTP \(http.statusCode))."])))
            return
        }
        do {
            // The temporary file is deleted when this returns, so move it now.
            try? FileManager.default.removeItem(at: destination)
            try FileManager.default.moveItem(at: location, to: destination)
            finish(.success(()))
        } catch {
            finish(.failure(error))
        }
    }

    func urlSession(_ session: URLSession, task: URLSessionTask, didCompleteWithError error: Error?) {
        if let error { finish(.failure(error)) }
    }
}

// MARK: - UI

/// Version, release notes and "Install & Relaunch" (or "Download").
struct UpdateSheet: View {
    @ObservedObject var updater: AppUpdater
    @Environment(\.clanTheme) private var t

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: 12) {
                IconTile("arrow.down.circle", color: t.accent, size: 32)
                VStack(alignment: .leading, spacing: 2) {
                    Text(title).font(ClanFont.cardTitle).foregroundStyle(t.text)
                    Text(subtitle).font(ClanFont.meta).foregroundStyle(t.textMuted)
                }
                Spacer()
            }
            .padding(.horizontal, 20)
            .padding(.vertical, 14)
            Rectangle().fill(t.border.opacity(0.6)).frame(height: 1)

            if let release = updater.release, updater.updateAvailable {
                ScrollView {
                    if release.notes.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                        Text("No release notes.")
                            .font(ClanFont.body)
                            .foregroundStyle(t.textFaint)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .padding(20)
                    } else {
                        MarkdownText(content: release.notes, theme: t, fontSize: 13)
                            .padding(20)
                    }
                }
                .frame(minHeight: 160, maxHeight: 360)
                .scrollContentBackground(.hidden)
            } else if case let .failed(message) = updater.phase {
                errorLine(message).padding(20)
            }

            if updater.updateAvailable, case let .failed(message) = updater.phase {
                errorLine(message)
                    .padding(.horizontal, 20)
                    .padding(.bottom, 10)
            }

            Rectangle().fill(t.border.opacity(0.6)).frame(height: 1)
            footer
                .padding(.horizontal, 20)
                .padding(.vertical, 12)
        }
        .frame(width: 520)
        .background(t.surface)
        .presentationBackground(t.surface)
    }

    private var title: String {
        if let release = updater.release, updater.updateAvailable { return "Clanman \(release.version) is available" }
        switch updater.phase {
        case .checking: return "Checking for updates…"
        case .upToDate: return "Clanman is up to date"
        case .failed: return "Couldn't check for updates"
        default: return "Updates"
        }
    }

    private var subtitle: String {
        "You have \(AppVersion.current ?? "a development build")."
    }

    private func errorLine(_ message: String) -> some View {
        HStack(alignment: .top, spacing: 8) {
            Image(systemName: "exclamationmark.triangle.fill")
                .font(.system(size: 12, weight: .semibold))
                .foregroundStyle(t.red)
            Text(message)
                .font(ClanFont.body)
                .foregroundStyle(t.red)
                .fixedSize(horizontal: false, vertical: true)
                .textSelection(.enabled)
        }
    }

    @ViewBuilder
    private var footer: some View {
        HStack(spacing: 10) {
            switch updater.phase {
            case let .downloading(fraction):
                Text("Downloading… \(Int(fraction * 100))%")
                    .font(ClanFont.meta.monospacedDigit())
                    .foregroundStyle(t.textMuted)
                CapsuleProgress(value: fraction, color: t.accent, height: 4)
                    .frame(maxWidth: .infinity)
            case .verifying:
                ProgressView().controlSize(.small)
                Text("Verifying…").font(ClanFont.meta).foregroundStyle(t.textMuted)
                Spacer()
            case .installing:
                ProgressView().controlSize(.small)
                Text("Installing…").font(ClanFont.meta).foregroundStyle(t.textMuted)
                Spacer()
            case .checking:
                ProgressView().controlSize(.small)
                Spacer()
            default:
                if updater.updateAvailable, !AppUpdater.canInstallInPlace {
                    Text("Clanman can't replace itself from this folder.")
                        .font(.system(size: 11))
                        .foregroundStyle(t.textFaint)
                }
                Spacer()
            }
            Button(updater.updateAvailable ? "Later" : "Close") {
                updater.showSheet = false
            }
            .buttonStyle(ClanButtonStyle(.secondary))
            .keyboardShortcut(.cancelAction)
            .disabled(updater.phase == .installing)
            if updater.updateAvailable {
                if AppUpdater.canInstallInPlace {
                    Button { updater.installAndRelaunch() } label: {
                        Label("Install & Relaunch", systemImage: "arrow.down.circle")
                    }
                    .buttonStyle(ClanButtonStyle(.primary))
                    .keyboardShortcut(.defaultAction)
                    .disabled(updater.isBusy)
                } else {
                    Button { updater.openReleasePage() } label: {
                        Label("Download", systemImage: "arrow.up.right.square")
                    }
                    .buttonStyle(ClanButtonStyle(.primary))
                    .keyboardShortcut(.defaultAction)
                }
            }
        }
        .frame(minHeight: 28)
    }
}

/// Sidebar strip shown when an automatic check found an update.
struct UpdateBanner: View {
    @ObservedObject var updater: AppUpdater = .shared
    @Environment(\.clanTheme) private var t
    @State private var hovering = false

    var body: some View {
        if let release = updater.release, updater.updateAvailable, !updater.bannerDismissed {
            HStack(spacing: 8) {
                Image(systemName: "arrow.down.circle.fill")
                    .font(.system(size: 13, weight: .semibold))
                    .foregroundStyle(t.accent)
                VStack(alignment: .leading, spacing: 0) {
                    Text("Clanman \(release.version)")
                        .font(.system(size: 12, weight: .medium))
                        .foregroundStyle(t.text)
                    Text("Update available")
                        .font(.system(size: 10.5))
                        .foregroundStyle(t.textFaint)
                }
                Spacer(minLength: 4)
                Button {
                    updater.bannerDismissed = true
                } label: {
                    Image(systemName: "xmark")
                        .font(.system(size: 9, weight: .bold))
                        .foregroundStyle(t.textFaint)
                        .frame(width: 18, height: 18)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .help("Dismiss")
            }
            .padding(.horizontal, 10)
            .frame(height: 40)
            .background(RoundedRectangle(cornerRadius: 8, style: .continuous).fill(hovering ? t.elevated : t.surface))
            .contentShape(RoundedRectangle(cornerRadius: 8))
            .onTapGesture { updater.showSheet = true }
            .onHover { hovering = $0 }
            .help("See what's new and install")
            .padding(.horizontal, 8)
            .padding(.bottom, 8)
            .transition(.opacity)
        }
    }
}
#endif
