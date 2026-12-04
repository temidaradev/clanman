import SwiftUI
import UniformTypeIdentifiers
#if os(macOS)
import AppKit
#else
import UIKit
import PhotosUI
#endif

// MARK: - Composer chips

/// Pending attachments as removable chips above the composer's text field.
struct ComposerAttachmentChips: View {
    @ObservedObject var vm: ClanmanViewModel

    var body: some View {
        let items = vm.visibleComposerAttachments
        if !items.isEmpty {
            FlowLayout(spacing: 6) {
                ForEach(items) { item in
                    ComposerAttachmentChip(
                        attachment: item,
                        onRetry: { vm.retryAttachment(item) },
                        onRemove: { withAnimation(.snappy(duration: 0.15)) { vm.removeAttachment(item) } }
                    )
                }
            }
            .padding(.horizontal, 12)
            .padding(.top, 12)
            .padding(.bottom, 2)
        }
    }
}

/// Thumbnail (or file icon) · name · size / status · retry · remove.
struct ComposerAttachmentChip: View {
    let attachment: ComposerAttachment
    let onRetry: () -> Void
    let onRemove: () -> Void
    @Environment(\.clanTheme) private var t

    private var failure: String? {
        if case let .failed(message) = attachment.state { return message }
        return nil
    }

    var body: some View {
        HStack(spacing: 8) {
            preview
            VStack(alignment: .leading, spacing: 1) {
                Text(attachment.name)
                    .font(.system(size: 11.5, weight: .medium))
                    .foregroundStyle(t.text)
                    .lineLimit(1)
                    .truncationMode(.middle)
                    .frame(maxWidth: 170, alignment: .leading)
                Group {
                    if failure != nil {
                        Text("Upload failed").foregroundStyle(t.red)
                    } else if attachment.isUploading {
                        Text("Uploading · \(formatByteCount(attachment.size))").foregroundStyle(t.textFaint)
                    } else {
                        Text(formatByteCount(attachment.size)).foregroundStyle(t.textFaint)
                    }
                }
                .font(.system(size: 10.5).monospacedDigit())
                .lineLimit(1)
            }
            if attachment.isUploading {
                ProgressView().controlSize(.mini)
                    .frame(width: 16, height: 16)
            } else if failure != nil {
                chipButton("arrow.clockwise", color: t.red, help: "Retry upload", action: onRetry)
            }
            chipButton("xmark", color: t.textFaint, help: "Remove", action: onRemove)
        }
        .padding(.leading, 4)
        .padding(.trailing, 4)
        .frame(height: 36)
        .background(RoundedRectangle(cornerRadius: 6, style: .continuous).fill(t.elevated))
        .overlay(
            RoundedRectangle(cornerRadius: 6, style: .continuous)
                .strokeBorder(failure != nil ? t.red.opacity(0.35) : .clear, lineWidth: 1)
        )
        .help(failure.map { "\(attachment.name) — \($0)" } ?? attachment.name)
        .animation(.snappy(duration: 0.15), value: attachment.state)
    }

    @ViewBuilder
    private var preview: some View {
        if let thumb = attachment.thumbnail {
            Image(decorative: thumb, scale: 2)
                .resizable()
                .scaledToFill()
                .frame(width: 28, height: 28)
                .clipShape(RoundedRectangle(cornerRadius: 5, style: .continuous))
        } else {
            Image(systemName: AttachmentRefs.icon(for: attachment.name))
                .font(.system(size: 12, weight: .medium))
                .foregroundStyle(t.textMuted)
                .frame(width: 28, height: 28)
                .background(RoundedRectangle(cornerRadius: 5, style: .continuous).fill(t.surface))
        }
    }

    private func chipButton(_ icon: String, color: Color, help: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(systemName: icon)
                .font(.system(size: 9, weight: .bold))
                .foregroundStyle(color)
                .frame(width: 18, height: 18)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .help(help)
    }
}

// MARK: - Transcript chips

/// An attachment referenced by a sent message: a thumbnail for readable local images,
/// else a chip with the file name and an icon.
struct AttachmentRefChip: View {
    /// Absolute path on the session's machine (nil for optimistic, not-yet-sent messages).
    let path: String?
    let name: String
    /// The path is on this device (the session runs on the local host).
    var localFiles = false
    @Environment(\.clanTheme) private var t
    @State private var hovering = false

    var body: some View {
        if localFiles, let path, AttachmentRefs.isImagePath(path) {
            LocalImageThumbnail(path: path) { chip }
                .help(path)
                .modifier(OpenLocalFileOnTap(path: path))
        } else {
            chip
                .help(path ?? name)
                .modifier(OpenLocalFileOnTap(path: localFiles ? path : nil))
        }
    }

    private var chip: some View {
        HStack(spacing: 6) {
            Image(systemName: AttachmentRefs.icon(for: name))
                .font(.system(size: 10.5, weight: .medium))
                .foregroundStyle(t.textFaint)
            Text(name)
                .font(.system(size: 11.5))
                .foregroundStyle(hovering ? t.text : t.textMuted)
                .lineLimit(1)
                .truncationMode(.middle)
                .frame(maxWidth: 220, alignment: .leading)
                .fixedSize(horizontal: true, vertical: false)
        }
        .padding(.horizontal, 9)
        .frame(height: 26)
        .background(RoundedRectangle(cornerRadius: 6, style: .continuous).fill(t.elevated))
        .onHover { hovering = $0 }
    }
}

/// Opens a local file in its default app on click (macOS).
private struct OpenLocalFileOnTap: ViewModifier {
    let path: String?

    func body(content: Content) -> some View {
        #if os(macOS)
        if let path {
            content
                .contentShape(Rectangle())
                .onTapGesture { NSWorkspace.shared.open(URL(fileURLWithPath: path)) }
        } else {
            content
        }
        #else
        content
        #endif
    }
}

/// Decoded thumbnails of local attachment files, by path.
@MainActor
private enum ThumbnailCache {
    static let images = NSCache<NSString, CGImage>()
    static var missing = Set<String>()
}

/// Small preview of a readable local image; `fallback` when it can't be read.
struct LocalImageThumbnail<Fallback: View>: View {
    let path: String
    @ViewBuilder let fallback: () -> Fallback
    @Environment(\.clanTheme) private var t
    @State private var image: CGImage?
    @State private var failed = false

    var body: some View {
        Group {
            if let image {
                Image(decorative: image, scale: 2)
                    .resizable()
                    .scaledToFit()
                    .frame(maxWidth: 220, maxHeight: 160)
                    .clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))
                    .overlay(RoundedRectangle(cornerRadius: 10, style: .continuous).strokeBorder(t.border.opacity(0.6)))
            } else if failed {
                fallback()
            } else {
                RoundedRectangle(cornerRadius: 10, style: .continuous)
                    .fill(t.surface)
                    .frame(width: 120, height: 80)
            }
        }
        .task(id: path) { await load() }
    }

    private func load() async {
        if let cached = ThumbnailCache.images.object(forKey: path as NSString) {
            image = cached
            return
        }
        guard !ThumbnailCache.missing.contains(path) else {
            failed = true
            return
        }
        let p = path
        let loaded = await Task.detached(priority: .utility) { () -> CGImage? in
            guard FileManager.default.isReadableFile(atPath: p) else { return nil }
            return AttachmentThumbnails.make(fileAt: p)
        }.value
        if let loaded {
            ThumbnailCache.images.setObject(loaded, forKey: p as NSString)
            image = loaded
        } else {
            ThumbnailCache.missing.insert(p)
            failed = true
        }
    }
}

// MARK: - Attach button

/// Paperclip in the composer: files on macOS; files, photos and pasted images on iOS.
struct AttachButton: View {
    @ObservedObject var vm: ClanmanViewModel
    @Environment(\.clanTheme) private var t
    @State private var hovering = false
    @State private var showImporter = false
    #if os(iOS)
    @State private var showPhotos = false
    @State private var photoItems: [PhotosPickerItem] = []
    #endif

    var body: some View {
        content
            .fileImporter(isPresented: $showImporter, allowedContentTypes: [.item], allowsMultipleSelection: true) { result in
                if case let .success(urls) = result { vm.addAttachments(fileURLs: urls) }
            }
            #if os(iOS)
            .photosPicker(isPresented: $showPhotos, selection: $photoItems, maxSelectionCount: 10, matching: .images)
            .onChange(of: photoItems) { _, items in
                guard !items.isEmpty else { return }
                photoItems = []
                Task { vm.addAttachments(await PhotoLoader.load(items)) }
            }
            #endif
    }

    private var label: some View {
        Image(systemName: "paperclip")
            .font(.system(size: 12.5, weight: .medium))
            .foregroundStyle(hovering ? t.text : t.textFaint)
            .frame(width: 26, height: 26)
            .background(
                RoundedRectangle(cornerRadius: 7, style: .continuous)
                    .fill(hovering ? t.elevated.opacity(0.7) : .clear)
            )
            .contentShape(Rectangle())
    }

    @ViewBuilder
    private var content: some View {
        #if os(macOS)
        Button { showImporter = true } label: { label }
            .buttonStyle(.plain)
            .onHover { hovering = $0 }
            .help("Attach files — or drop them here, or paste an image (⌘V)")
        #else
        Menu {
            Button("Choose Files…", systemImage: "folder") { showImporter = true }
            Button("Photo Library…", systemImage: "photo.on.rectangle") { showPhotos = true }
            Button("Paste Image", systemImage: "doc.on.clipboard") {
                let imgs = PasteboardAttachments.readImages()
                if imgs.isEmpty {
                    vm.showToast("No image on clipboard.")
                } else {
                    vm.addAttachments(imgs)
                }
            }
        } label: { label }
            .menuStyle(.borderlessButton)
            .menuIndicator(.hidden)
            .fixedSize()
        #endif
    }
}

extension ClanmanViewModel {
    /// Picked / dropped / pasted files; anything over 25 MB is rejected before it's read.
    public func addAttachments(fileURLs urls: [URL]) {
        var payloads: [AttachmentPayload] = []
        for url in urls {
            let scoped = url.startAccessingSecurityScopedResource()
            defer { if scoped { url.stopAccessingSecurityScopedResource() } }
            let values = try? url.resourceValues(forKeys: [.fileSizeKey, .isDirectoryKey])
            if values?.isDirectory == true {
                showToast("“\(url.lastPathComponent)” is a folder. Attach files instead.", error: true)
                continue
            }
            if let size = values?.fileSize, size > ClanmanAPI.maxAttachmentBytes {
                showToast("“\(url.lastPathComponent)” is larger than 25 MB.", error: true)
                continue
            }
            if let p = AttachmentPayload(fileURL: url) {
                payloads.append(p)
            } else {
                showToast("Couldn't read “\(url.lastPathComponent)”.", error: true)
            }
        }
        addAttachments(payloads)
    }
}

// MARK: - Drag and drop

enum AttachmentDrop {
    static let types: [UTType] = [.fileURL, .image]

    /// Loads dropped files / images off the main thread and hands them back on it.
    static func load(_ providers: [NSItemProvider], into vm: ClanmanViewModel) -> Bool {
        var accepted = false
        for provider in providers {
            if provider.hasItemConformingToTypeIdentifier(UTType.fileURL.identifier) {
                accepted = true
                _ = provider.loadObject(ofClass: URL.self) { url, _ in
                    guard let url else { return }
                    Task { @MainActor in vm.addAttachments(fileURLs: [url]) }
                }
            } else if let type = provider.registeredTypeIdentifiers.compactMap({ UTType($0) })
                .first(where: { $0.conforms(to: .image) }) {
                accepted = true
                let suggested = provider.suggestedName
                provider.loadDataRepresentation(forTypeIdentifier: type.identifier) { data, _ in
                    guard let data else { return }
                    let payload = ImageNormalizer.payload(data: data, type: type, suggestedName: suggested)
                    Task { @MainActor in vm.addAttachments([payload]) }
                }
            }
        }
        return accepted
    }
}

/// Keeps common image formats and turns the rest (HEIC, TIFF, …) into PNG / JPEG.
enum ImageNormalizer {
    static func payload(data: Data, type: UTType, suggestedName: String?) -> AttachmentPayload {
        let keep: [UTType] = [.png, .jpeg, .gif, .webP]
        let base = suggestedName.map { ($0 as NSString).deletingPathExtension } ?? ""
        if keep.contains(where: { type.conforms(to: $0) }) {
            let ext = type.preferredFilenameExtension ?? "png"
            let name = base.isEmpty ? AttachmentPayload.pastedImageName(ext: ext) : "\(base).\(ext)"
            return AttachmentPayload(name: name, data: data, mimeType: type.preferredMIMEType)
        }
        #if os(macOS)
        if let rep = NSBitmapImageRep(data: data), let png = rep.representation(using: .png, properties: [:]) {
            let name = base.isEmpty ? AttachmentPayload.pastedImageName() : "\(base).png"
            return AttachmentPayload(name: name, data: png, mimeType: "image/png")
        }
        #else
        if let image = UIImage(data: data), let jpeg = image.jpegData(compressionQuality: 0.9) {
            let name = base.isEmpty ? AttachmentPayload.pastedImageName(ext: "jpg") : "\(base).jpg"
            return AttachmentPayload(name: name, data: jpeg, mimeType: "image/jpeg")
        }
        #endif
        let ext = type.preferredFilenameExtension ?? "img"
        return AttachmentPayload(name: base.isEmpty ? AttachmentPayload.pastedImageName(ext: ext) : "\(base).\(ext)",
                                 data: data, mimeType: type.preferredMIMEType)
    }
}

/// Dashed accent outline shown while files are dragged over the chat.
struct AttachmentDropHighlight: View {
    let sessionName: String
    @Environment(\.clanTheme) private var t

    var body: some View {
        RoundedRectangle(cornerRadius: 16, style: .continuous)
            .fill(t.canvas.opacity(0.78))
            .overlay(
                RoundedRectangle(cornerRadius: 16, style: .continuous)
                    .strokeBorder(t.accent, style: StrokeStyle(lineWidth: 1.5, dash: [7, 5]))
            )
            .overlay {
                VStack(spacing: 10) {
                    Image(systemName: "paperclip")
                        .font(.system(size: 22, weight: .regular))
                        .foregroundStyle(t.accent)
                        .frame(width: 52, height: 52)
                        .background(Circle().fill(t.surface))
                    Text("Drop to attach")
                        .font(ClanFont.cardTitle)
                        .foregroundStyle(t.text)
                    Text("Files and images are stored in \(sessionName)'s workspace.")
                        .font(ClanFont.meta)
                        .foregroundStyle(t.textMuted)
                }
            }
            .padding(12)
            .allowsHitTesting(false)
            .transition(.opacity)
    }
}

// MARK: - Pasteboard

enum PasteboardAttachments {
    #if os(macOS)
    /// Copied files (Finder) on the pasteboard.
    static func fileURLs(_ pb: NSPasteboard = .general) -> [URL] {
        (pb.readObjects(forClasses: [NSURL.self], options: [.urlReadingFileURLsOnly: true]) as? [URL]) ?? []
    }

    /// Image data on the pasteboard as PNG; empty when it should paste as text instead.
    static func images(_ pb: NSPasteboard = .general) -> [AttachmentPayload] {
        // Rich-text copies (Word, Pages, …) also carry a picture of the text: keep those as text.
        if let text = pb.string(forType: .string)?.trimmingCharacters(in: .whitespacesAndNewlines), !text.isEmpty,
           URL(string: text)?.scheme == nil {
            return []
        }
        if let png = pb.data(forType: .png) {
            return [AttachmentPayload(name: AttachmentPayload.pastedImageName(), data: png, mimeType: "image/png")]
        }
        if let tiff = pb.data(forType: .tiff), let rep = NSBitmapImageRep(data: tiff),
           let png = rep.representation(using: .png, properties: [:]) {
            return [AttachmentPayload(name: AttachmentPayload.pastedImageName(), data: png, mimeType: "image/png")]
        }
        if pb.canReadObject(forClasses: [NSImage.self], options: nil), let image = NSImage(pasteboard: pb),
           let tiff = image.tiffRepresentation, let rep = NSBitmapImageRep(data: tiff),
           let png = rep.representation(using: .png, properties: [:]) {
            return [AttachmentPayload(name: AttachmentPayload.pastedImageName(), data: png, mimeType: "image/png")]
        }
        return []
    }
    #else
    /// Images on the iOS pasteboard, as PNG.
    static func readImages() -> [AttachmentPayload] {
        (UIPasteboard.general.images ?? []).compactMap { image in
            image.pngData().map { AttachmentPayload(name: AttachmentPayload.pastedImageName(), data: $0, mimeType: "image/png") }
        }
    }
    #endif
}

#if os(macOS)
/// Intercepts ⌘V while the composer is focused when the pasteboard holds files or an image;
/// text pastes pass through to the field untouched.
@MainActor
final class ComposerPasteMonitor {
    private var monitor: Any?

    func install(onFiles: @escaping @MainActor ([URL]) -> Void, onImages: @escaping @MainActor ([AttachmentPayload]) -> Void) {
        guard monitor == nil else { return }
        monitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { event in
            let flags = event.modifierFlags.intersection(.deviceIndependentFlagsMask)
            guard flags == .command, event.charactersIgnoringModifiers?.lowercased() == "v" else { return event }
            let handled = MainActor.assumeIsolated { () -> Bool in
                let urls = PasteboardAttachments.fileURLs()
                if !urls.isEmpty {
                    onFiles(urls)
                    return true
                }
                let images = PasteboardAttachments.images()
                guard !images.isEmpty else { return false }
                onImages(images)
                return true
            }
            return handled ? nil : event
        }
    }

    func remove() {
        if let monitor { NSEvent.removeMonitor(monitor) }
        monitor = nil
    }
}
#endif

#if os(iOS)
enum PhotoLoader {
    static func load(_ items: [PhotosPickerItem]) async -> [AttachmentPayload] {
        var out: [AttachmentPayload] = []
        for (i, item) in items.enumerated() {
            guard let data = try? await item.loadTransferable(type: Data.self) else { continue }
            let type = item.supportedContentTypes.first { $0.conforms(to: .image) } ?? .jpeg
            let name = items.count > 1 ? "Photo \(i + 1)" : "Photo"
            out.append(ImageNormalizer.payload(data: data, type: type, suggestedName: name))
        }
        return out
    }
}
#endif
