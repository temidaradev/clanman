import SwiftUI

public enum ClanmanTheme: String, CaseIterable, Identifiable {
    case gruvbox = "Gruvbox"
    case midnight = "Midnight"
    case catppuccin = "Catppuccin"
    case tokyoNight = "Tokyo Night"
    case rosePine = "Rosé Pine"
    case nord = "Nord"

    public var id: String { rawValue }

    public var bg: Color {
        switch self {
        case .gruvbox: return Color(hex: 0x1D2021)
        case .midnight: return Color(hex: 0x0B0D12)
        case .catppuccin: return Color(hex: 0x11111B)
        case .tokyoNight: return Color(hex: 0x16161E)
        case .rosePine: return Color(hex: 0x191724)
        case .nord: return Color(hex: 0x242933)
        }
    }

    public var sidebar: Color {
        switch self {
        case .gruvbox: return Color(hex: 0x282828)
        case .midnight: return Color(hex: 0x0F1118)
        case .catppuccin: return Color(hex: 0x181825)
        case .tokyoNight: return Color(hex: 0x1A1B26)
        case .rosePine: return Color(hex: 0x1F1D2E)
        case .nord: return Color(hex: 0x2E3440)
        }
    }

    public var surface: Color {
        switch self {
        case .gruvbox: return Color(hex: 0x32302F)
        case .midnight: return Color(hex: 0x141722)
        case .catppuccin: return Color(hex: 0x1E1E2E)
        case .tokyoNight: return Color(hex: 0x24283B)
        case .rosePine: return Color(hex: 0x26233A)
        case .nord: return Color(hex: 0x3B4252)
        }
    }

    public var border: Color {
        switch self {
        case .gruvbox: return Color(hex: 0x504945)
        case .midnight: return Color(hex: 0x232736)
        case .catppuccin: return Color(hex: 0x45475A)
        case .tokyoNight: return Color(hex: 0x3B4261)
        case .rosePine: return Color(hex: 0x403D52)
        case .nord: return Color(hex: 0x4C566A)
        }
    }

    public var text: Color {
        switch self {
        case .gruvbox: return Color(hex: 0xEBDBB2)
        case .midnight: return Color(hex: 0xF4F4F5)
        case .catppuccin: return Color(hex: 0xCDD6F4)
        case .tokyoNight: return Color(hex: 0xC0CAF5)
        case .rosePine: return Color(hex: 0xE0DEF4)
        case .nord: return Color(hex: 0xECEFF4)
        }
    }

    public var muted: Color {
        switch self {
        case .gruvbox: return Color(hex: 0xA89984)
        case .midnight: return Color(hex: 0x9CA3AF)
        case .catppuccin: return Color(hex: 0xA6ADC8)
        case .tokyoNight: return Color(hex: 0x9AA5CE)
        case .rosePine: return Color(hex: 0x908CAA)
        case .nord: return Color(hex: 0xD8DEE9)
        }
    }

    public var accent: Color {
        switch self {
        case .gruvbox: return Color(hex: 0xD79921)
        case .midnight: return Color(hex: 0x3B82F6)
        case .catppuccin: return Color(hex: 0x89B4FA)
        case .tokyoNight: return Color(hex: 0x7AA2F7)
        case .rosePine: return Color(hex: 0xC4A7E7)
        case .nord: return Color(hex: 0x88C0D0)
        }
    }

    public var green: Color {
        switch self {
        case .gruvbox: return Color(hex: 0xB8BB26)
        case .midnight: return Color(hex: 0x22C55E)
        case .catppuccin: return Color(hex: 0xA6E3A1)
        case .tokyoNight: return Color(hex: 0x9ECE6A)
        case .rosePine: return Color(hex: 0x9CCFD8)
        case .nord: return Color(hex: 0xA3BE8C)
        }
    }

    public var red: Color {
        switch self {
        case .gruvbox: return Color(hex: 0xFB4934)
        case .midnight: return Color(hex: 0xEF4444)
        case .catppuccin: return Color(hex: 0xF38BA8)
        case .tokyoNight: return Color(hex: 0xF7768E)
        case .rosePine: return Color(hex: 0xEB6F92)
        case .nord: return Color(hex: 0xBF616A)
        }
    }

    public var purple: Color {
        switch self {
        case .gruvbox: return Color(hex: 0xD3869B)
        case .midnight: return Color(hex: 0xA855F7)
        case .catppuccin: return Color(hex: 0xCBA6F7)
        case .tokyoNight: return Color(hex: 0xBB9AF7)
        case .rosePine: return Color(hex: 0xC4A7E7)
        case .nord: return Color(hex: 0xB48EAD)
        }
    }
}

public extension Color {
    init(hex: UInt32) {
        let r = Double((hex >> 16) & 0xFF) / 255.0
        let g = Double((hex >> 8) & 0xFF) / 255.0
        let b = Double(hex & 0xFF) / 255.0
        self.init(red: r, green: g, blue: b)
    }
}
