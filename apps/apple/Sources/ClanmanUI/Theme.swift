import SwiftUI

/// Full colour token set for one theme. See `docs/design-system.md` §1.
public struct ThemePalette {
    public let canvas: Color
    public let panel: Color
    public let surface: Color
    public let elevated: Color
    public let border: Color
    public let borderStrong: Color
    public let text: Color
    public let textMuted: Color
    public let textFaint: Color
    public let accent: Color
    public let onAccent: Color
    public let green: Color
    public let yellow: Color
    public let red: Color
    public let purple: Color
    public let cyan: Color

    // Derived tints (adapt automatically to every theme).
    public var accentSoft: Color { accent.opacity(0.14) }
    public var accentLine: Color { accent.opacity(0.35) }
    public var greenSoft: Color { green.opacity(0.14) }
    public var yellowSoft: Color { yellow.opacity(0.14) }
    public var redSoft: Color { red.opacity(0.14) }
    public var purpleSoft: Color { purple.opacity(0.14) }
    public var cyanSoft: Color { cyan.opacity(0.14) }
    public var redLine: Color { red.opacity(0.35) }

    /// Modal scrim and drop shadows are always black-based per spec.
    public var scrim: Color { Color.black.opacity(0.55) }
    public var shadow: Color { Color.black.opacity(0.35) }
}

/// Persisted (UserDefaults `clanman.theme`) by raw value — do not rename cases' raw values.
@dynamicMemberLookup
public enum ClanmanTheme: String, CaseIterable, Identifiable {
    case midnight = "Midnight"
    case gruvbox = "Gruvbox"
    case catppuccin = "Catppuccin"
    case tokyoNight = "Tokyo Night"
    case rosePine = "Rosé Pine"
    case nord = "Nord"

    public static let `default`: ClanmanTheme = .midnight

    public var id: String { rawValue }

    /// Id in the synced settings (`docs/settings-sync.md`).
    public var syncID: String {
        switch self {
        case .midnight: return "midnight"
        case .gruvbox: return "gruvbox"
        case .catppuccin: return "catppuccin"
        case .tokyoNight: return "tokyo-night"
        case .rosePine: return "rose-pine"
        case .nord: return "nord"
        }
    }

    public init?(syncID: String) {
        guard let match = Self.allCases.first(where: { $0.syncID == syncID.lowercased() }) else { return nil }
        self = match
    }

    public subscript(dynamicMember keyPath: KeyPath<ThemePalette, Color>) -> Color {
        palette[keyPath: keyPath]
    }

    public var palette: ThemePalette {
        switch self {
        case .midnight: return Self.midnightPalette
        case .gruvbox: return Self.gruvboxPalette
        case .catppuccin: return Self.catppuccinPalette
        case .tokyoNight: return Self.tokyoNightPalette
        case .rosePine: return Self.rosePinePalette
        case .nord: return Self.nordPalette
        }
    }

    private static let midnightPalette = ThemePalette(
        canvas: Color(hex: 0x0F1014), panel: Color(hex: 0x0B0C0F), surface: Color(hex: 0x16181D),
        elevated: Color(hex: 0x1E2128), border: Color(hex: 0x23262E), borderStrong: Color(hex: 0x2F333D),
        text: Color(hex: 0xECEDEF), textMuted: Color(hex: 0x9399A4), textFaint: Color(hex: 0x7A8190),
        accent: Color(hex: 0x7C8CFF), onAccent: Color(hex: 0x0F1014),
        green: Color(hex: 0x4ADE80), yellow: Color(hex: 0xFBBF24), red: Color(hex: 0xF87171),
        purple: Color(hex: 0xA78BFA), cyan: Color(hex: 0x22D3EE)
    )

    private static let gruvboxPalette = ThemePalette(
        canvas: Color(hex: 0x1D2021), panel: Color(hex: 0x181A1B), surface: Color(hex: 0x282828),
        elevated: Color(hex: 0x32302F), border: Color(hex: 0x32302F), borderStrong: Color(hex: 0x504945),
        text: Color(hex: 0xEBDBB2), textMuted: Color(hex: 0xA89984), textFaint: Color(hex: 0x8E8073),
        accent: Color(hex: 0xFABD2F), onAccent: Color(hex: 0x1D2021),
        green: Color(hex: 0xB8BB26), yellow: Color(hex: 0xFE8019), red: Color(hex: 0xFB4934),
        purple: Color(hex: 0xD3869B), cyan: Color(hex: 0x8EC07C)
    )

    private static let catppuccinPalette = ThemePalette(
        canvas: Color(hex: 0x1E1E2E), panel: Color(hex: 0x181825), surface: Color(hex: 0x252536),
        elevated: Color(hex: 0x313244), border: Color(hex: 0x2C2C3E), borderStrong: Color(hex: 0x45475A),
        text: Color(hex: 0xCDD6F4), textMuted: Color(hex: 0xA6ADC8), textFaint: Color(hex: 0x8B90A8),
        accent: Color(hex: 0x89B4FA), onAccent: Color(hex: 0x11111B),
        green: Color(hex: 0xA6E3A1), yellow: Color(hex: 0xF9E2AF), red: Color(hex: 0xF38BA8),
        purple: Color(hex: 0xCBA6F7), cyan: Color(hex: 0x94E2D5)
    )

    private static let tokyoNightPalette = ThemePalette(
        canvas: Color(hex: 0x1A1B26), panel: Color(hex: 0x16161E), surface: Color(hex: 0x1F2335),
        elevated: Color(hex: 0x292E42), border: Color(hex: 0x24283B), borderStrong: Color(hex: 0x3B4261),
        text: Color(hex: 0xC0CAF5), textMuted: Color(hex: 0x9AA5CE), textFaint: Color(hex: 0x737CA6),
        accent: Color(hex: 0x7AA2F7), onAccent: Color(hex: 0x16161E),
        green: Color(hex: 0x9ECE6A), yellow: Color(hex: 0xE0AF68), red: Color(hex: 0xF7768E),
        purple: Color(hex: 0xBB9AF7), cyan: Color(hex: 0x7DCFFF)
    )

    private static let rosePinePalette = ThemePalette(
        canvas: Color(hex: 0x191724), panel: Color(hex: 0x16141F), surface: Color(hex: 0x1F1D2E),
        elevated: Color(hex: 0x26233A), border: Color(hex: 0x26233A), borderStrong: Color(hex: 0x403D52),
        text: Color(hex: 0xE0DEF4), textMuted: Color(hex: 0x908CAA), textFaint: Color(hex: 0x827D9C),
        accent: Color(hex: 0xC4A7E7), onAccent: Color(hex: 0x191724),
        green: Color(hex: 0x9CCFD8), yellow: Color(hex: 0xF6C177), red: Color(hex: 0xEB6F92),
        purple: Color(hex: 0xEBBCBA), cyan: Color(hex: 0x31748F)
    )

    private static let nordPalette = ThemePalette(
        canvas: Color(hex: 0x2E3440), panel: Color(hex: 0x292E39), surface: Color(hex: 0x353C4A),
        elevated: Color(hex: 0x3B4252), border: Color(hex: 0x3B4252), borderStrong: Color(hex: 0x4C566A),
        text: Color(hex: 0xECEFF4), textMuted: Color(hex: 0xC2C9D6), textFaint: Color(hex: 0x8F9DB5),
        accent: Color(hex: 0x88C0D0), onAccent: Color(hex: 0x2E3440),
        green: Color(hex: 0xA3BE8C), yellow: Color(hex: 0xEBCB8B), red: Color(hex: 0xBF616A),
        purple: Color(hex: 0xB48EAD), cyan: Color(hex: 0x8FBCBB)
    )
}

public extension Color {
    init(hex: UInt32) {
        let r = Double((hex >> 16) & 0xFF) / 255.0
        let g = Double((hex >> 8) & 0xFF) / 255.0
        let b = Double(hex & 0xFF) / 255.0
        self.init(.sRGB, red: r, green: g, blue: b, opacity: 1)
    }
}

// MARK: - Environment

private struct ClanThemeKey: EnvironmentKey {
    static let defaultValue: ClanmanTheme = .default
}

public extension EnvironmentValues {
    var clanTheme: ClanmanTheme {
        get { self[ClanThemeKey.self] }
        set { self[ClanThemeKey.self] = newValue }
    }
}

// MARK: - Type scale (§2)

public enum ClanFont {
    public static let label = Font.system(size: 11, weight: .semibold)
    public static let badge = Font.system(size: 11, weight: .medium)
    public static let meta = Font.system(size: 12)
    public static let button = Font.system(size: 12, weight: .semibold)
    public static let body = Font.system(size: 13)
    public static let bodyMedium = Font.system(size: 13, weight: .medium)
    public static let chat = Font.system(size: 14)
    public static let cardTitle = Font.system(size: 15, weight: .semibold)
    public static let pageTitle = Font.system(size: 20, weight: .semibold)
    public static func mono(_ size: CGFloat = 12, weight: Font.Weight = .regular) -> Font {
        .system(size: size, weight: weight, design: .monospaced)
    }
}
