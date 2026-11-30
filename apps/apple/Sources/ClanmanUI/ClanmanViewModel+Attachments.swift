import SwiftUI
import ImageIO
import UniformTypeIdentifiers

/// A file waiting in the composer. It uploads as soon as it's added; the send waits for it.
public struct ComposerAttachment: Identifiable, Equatable {
    public enum UploadState: Equatable {
        case uploading
        case uploaded(UploadedAttachment)
        case failed(String)
    }

    public let id: UUID
    public let sessionID: String
    public let name: String
    public let size: Int
    public let mimeType: String
    public let isImage: Bool
    /// Small preview for images.
    public let thumbnail: CGImage?
    public var state: UploadState
    /// Kept for retries.
    let data: Data

    public var isFailed: Bool {
        if case .failed = state { return true }
        return false
    }

    public var isUploading: Bool { state == .uploading }

    public static func == (a: ComposerAttachment, b: ComposerAttachment) -> Bool {
        a.id == b.id && a.state == b.state
    }
}

/// Raw file contents picked, dropped or pasted into the composer.
public struct AttachmentPayload: Sendable {
    public let name: String
    public let data: Data
    public let mimeType: String

    public init(name: String, data: Data, mimeType: String? = nil) {
        let cleaned = name.trimmingCharacters(in: .whitespacesAndNewlines)
        self.name = cleaned.isEmpty ? "file" : cleaned
        self.data = data
        self.mimeType = mimeType ?? AttachmentPayload.mimeType(forName: self.name)
    }

    /// Reads a local file (security-scoped URLs from the file importer included).
    public init?(fileURL url: URL) {
        let scoped = url.startAccessingSecurityScopedResource()
        defer { if scoped { url.stopAccessingSecurityScopedResource() } }
        guard let data = try? Data(contentsOf: url, options: .mappedIfSafe) else { return nil }
        self.init(name: url.lastPathComponent, data: data)
    }

    static func mimeType(forName name: String) -> String {
        let ext = (name as NSString).pathExtension
        return UTType(filenameExtension: ext)?.preferredMIMEType ?? "application/octet-stream"
    }

    /// "Pasted image 2026-12-01 at 14.03.22.png"
    static func pastedImageName(ext: String = "png") -> String {
        let f = DateFormatter()
        f.dateFormat = "yyyy-MM-dd 'at' HH.mm.ss"
        return "Pasted image \(f.string(from: Date())).\(ext)"
    }

    var isImage: Bool {
        mimeType.hasPrefix("image/") || UTType(filenameExtension: (name as NSString).pathExtension)?.conforms(to: .image) == true
    }
}

/// Thumbnails via ImageIO (cheap: decodes straight to the target size).
enum AttachmentThumbnails {
    static func make(from data: Data, maxPixel: Int = 160) -> CGImage? {
        guard let source = CGImageSourceCreateWithData(data as CFData, nil) else { return nil }
        return thumbnail(source, maxPixel: maxPixel)
    }

    static func make(fileAt path: String, maxPixel: Int = 320) -> CGImage? {
        guard let source = CGImageSourceCreateWithURL(URL(fileURLWithPath: path) as CFURL, nil) else { return nil }
        return thumbnail(source, maxPixel: maxPixel)
    }

    private static func thumbnail(_ source: CGImageSource, maxPixel: Int) -> CGImage? {
        let options: [CFString: Any] = [
            kCGImageSourceCreateThumbnailFromImageAlways: true,
            kCGImageSourceCreateThumbnailWithTransform: true,
            kCGImageSourceThumbnailMaxPixelSize: maxPixel,
        ]
        return CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary)
    }
}

/// The daemon's attachment references: `"<prompt>\n\nAttached:\n<path>\n<path>"`
/// (or `"Attached:\n…"` when the prompt was empty).
enum AttachmentRefs {
    static func split(_ content: String) -> (text: String, paths: [String]) {
        let marker = "\n\nAttached:\n"
        let text: Substring
        let list: Substring
        if let r = content.range(of: marker, options: .backwards) {
            text = content[..<r.lowerBound]
            list = content[r.upperBound...]
        } else if content.hasPrefix("Attached:\n") {
            text = ""
            list = content.dropFirst("Attached:\n".count)
        } else {
            return (content.trimmingCharacters(in: .whitespacesAndNewlines), [])
        }
        let paths = list.split(whereSeparator: \.isNewline)
            .map { $0.trimmingCharacters(in: .whitespaces) }
            .filter { !$0.isEmpty }
        // Only treat it as attachments when every line looks like an absolute path.
        guard !paths.isEmpty, paths.allSatisfy({ $0.hasPrefix("/") || $0.range(of: #"^[A-Za-z]:\\"#, options: .regularExpression) != nil }) else {
            return (content.trimmingCharacters(in: .whitespacesAndNewlines), [])
        }
        return (text.trimmingCharacters(in: .whitespacesAndNewlines), paths)
    }

    /// File name without the daemon's `YYYYMMDD-HHMMSS-xxxxxx-` prefix.
    static func displayName(_ path: String) -> String {
        let base = (path as NSString).lastPathComponent
        if let r = base.range(of: #"^\d{8}-\d{6}-[0-9a-f]{6}-"#, options: .regularExpression) {
            return String(base[r.upperBound...])
        }
        return base
    }

    static func isImagePath(_ path: String) -> Bool {
        let ext = (path as NSString).pathExtension.lowercased()
        return ["png", "jpg", "jpeg", "gif", "webp", "heic", "bmp", "tif", "tiff"].contains(ext)
    }

    static func icon(for name: String) -> String {
        let ext = (name as NSString).pathExtension.lowercased()
        if isImagePath(name) { return "photo" }
        switch ext {
        case "pdf": return "doc.richtext"
        case "zip", "gz", "tar", "tgz", "xz", "7z": return "doc.zipper"
        case "mov", "mp4", "m4v", "webm": return "film"
        case "mp3", "wav", "m4a", "aac", "flac": return "waveform"
        case "swift", "rs", "py", "js", "ts", "tsx", "go", "c", "h", "cpp", "java", "kt", "rb", "sh", "json", "toml", "yaml", "yml":
            return "chevron.left.forwardslash.chevron.right"
        case "txt", "md", "log", "csv": return "doc.text"
        default: return "doc"
        }
    }
}

func formatByteCount(_ bytes: Int) -> String {
    ByteCountFormatter.string(fromByteCount: Int64(bytes), countStyle: .file)
}

extension ClanmanViewModel {
    /// Pending attachments of the selected session.
    public var visibleComposerAttachments: [ComposerAttachment] {
        composerAttachments.filter { $0.sessionID == selectedSessionID }
    }

    /// Adds files to the selected session's composer and starts uploading them right away
    /// (to the machine that runs the session).
    public func addAttachments(_ payloads: [AttachmentPayload]) {
        guard let sid = selectedSessionID else {
            if !payloads.isEmpty { showToast("Select a session to attach files.", error: true) }
            return
        }
        for p in payloads {
            guard !p.data.isEmpty else {
                showToast("“\(p.name)” is empty.", error: true)
                continue
            }
            guard p.data.count <= ClanmanAPI.maxAttachmentBytes else {
                showToast("“\(p.name)” is larger than 25 MB.", error: true)
                continue
            }
            let attachment = ComposerAttachment(
                id: UUID(), sessionID: sid, name: p.name, size: p.data.count, mimeType: p.mimeType,
                isImage: p.isImage, thumbnail: p.isImage ? AttachmentThumbnails.make(from: p.data) : nil,
                state: .uploading, data: p.data
            )
            composerAttachments.append(attachment)
            startUpload(attachment, via: api)
        }
    }

    private func startUpload(_ attachment: ComposerAttachment, via client: ClanmanAPI) {
        let id = attachment.id
        attachmentTasks[id]?.cancel()
        let task = Task<UploadedAttachment, Error> {
            try await client.uploadAttachment(sessionID: attachment.sessionID, name: attachment.name,
                                              data: attachment.data, mimeType: attachment.mimeType)
        }
        attachmentTasks[id] = task
        Task {
            let state: ComposerAttachment.UploadState
            do {
                state = .uploaded(try await task.value)
            } catch is CancellationError {
                return
            } catch {
                state = .failed(error.localizedDescription)
            }
            guard attachmentTasks[id] == task else { return }
            if let i = composerAttachments.firstIndex(where: { $0.id == id }) {
                composerAttachments[i].state = state
            }
        }
    }

    public func retryAttachment(_ attachment: ComposerAttachment) {
        guard let i = composerAttachments.firstIndex(where: { $0.id == attachment.id }) else { return }
        composerAttachments[i].state = .uploading
        startUpload(composerAttachments[i], via: api)
    }

    public func removeAttachment(_ attachment: ComposerAttachment) {
        attachmentTasks[attachment.id]?.cancel()
        attachmentTasks[attachment.id] = nil
        composerAttachments.removeAll { $0.id == attachment.id }
    }

    /// Waits for each upload and returns the stored paths in order.
    func uploadedPaths(for attachments: [ComposerAttachment]) async throws -> [String] {
        var paths: [String] = []
        for a in attachments {
            if case let .uploaded(info) = a.state {
                paths.append(info.path)
            } else if let task = attachmentTasks[a.id] {
                do {
                    paths.append(try await task.value.path)
                } catch {
                    throw NSError(domain: "Clanman", code: 0, userInfo: [
                        NSLocalizedDescriptionKey: "“\(a.name)” didn't upload (\(error.localizedDescription))",
                    ])
                }
            } else {
                throw NSError(domain: "Clanman", code: 0, userInfo: [NSLocalizedDescriptionKey: "“\(a.name)” didn't upload"])
            }
        }
        return paths
    }

    /// Drops finished upload tasks once their message went out.
    func forgetUploads(_ attachments: [ComposerAttachment]) {
        for a in attachments { attachmentTasks[a.id] = nil }
    }

    /// Puts attachments back into the composer after a failed send (finished uploads are
    /// reused; ones still running update their chip when they finish).
    func restoreAttachments(_ attachments: [ComposerAttachment]) {
        for var a in attachments where !composerAttachments.contains(where: { $0.id == a.id }) {
            if a.state == .uploading {
                if let task = attachmentTasks[a.id] {
                    let id = a.id
                    Task {
                        let state: ComposerAttachment.UploadState
                        do { state = .uploaded(try await task.value) } catch { state = .failed(error.localizedDescription) }
                        if let i = composerAttachments.firstIndex(where: { $0.id == id }) {
                            composerAttachments[i].state = state
                        }
                    }
                } else {
                    a.state = .failed("Upload interrupted")
                }
            }
            composerAttachments.append(a)
        }
    }
}
