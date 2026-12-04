package dev.clanman.android.ui.theme

import androidx.compose.material3.ColorScheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.ReadOnlyComposable
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/**
 * The six palettes from `docs/design-system.md`; Midnight is the default. [syncId] is the
 * id used in synced settings (`docs/settings-sync.md`) and by the desktop apps.
 */
enum class ThemeId(val label: String, val syncId: String) {
    Midnight("Midnight", "midnight"),
    Gruvbox("Gruvbox", "gruvbox"),
    Catppuccin("Catppuccin", "catppuccin"),
    TokyoNight("Tokyo Night", "tokyo-night"),
    RosePine("Rosé Pine", "rose-pine"),
    Nord("Nord", "nord"),
    ;

    companion object {
        fun fromSyncId(id: String?): ThemeId? = entries.firstOrNull { it.syncId == id?.trim()?.lowercase() }
    }
}

/** Every colour on screen comes from here. Never hard-code a hex value in a view. */
@Immutable
data class ClanColors(
    val canvas: Color,
    val panel: Color,
    val surface: Color,
    val elevated: Color,
    val border: Color,
    val borderStrong: Color,
    val text: Color,
    val textMuted: Color,
    val textFaint: Color,
    val accent: Color,
    val onAccent: Color,
    val green: Color,
    val yellow: Color,
    val red: Color,
    val purple: Color,
    val cyan: Color,
) {
    val accentSoft get() = accent.copy(alpha = 0.14f)
    val accentLine get() = accent.copy(alpha = 0.35f)
    val greenSoft get() = green.copy(alpha = 0.14f)
    val yellowSoft get() = yellow.copy(alpha = 0.14f)
    val redSoft get() = red.copy(alpha = 0.14f)
    val purpleSoft get() = purple.copy(alpha = 0.14f)
    val cyanSoft get() = cyan.copy(alpha = 0.14f)
    val hairline get() = border.copy(alpha = 0.5f)
    val cardOutline get() = border.copy(alpha = 0.6f)
    val scrim get() = Color.Black.copy(alpha = 0.55f)

    companion object {
        fun of(id: ThemeId): ClanColors = when (id) {
            ThemeId.Midnight -> palette(
                0x0F1014, 0x0B0C0F, 0x16181D, 0x1E2128, 0x23262E, 0x2F333D, 0xECEDEF, 0x9399A4,
                0x7A8190, 0x7C8CFF, 0x0F1014, 0x4ADE80, 0xFBBF24, 0xF87171, 0xA78BFA, 0x22D3EE,
            )
            ThemeId.Gruvbox -> palette(
                0x1D2021, 0x181A1B, 0x282828, 0x32302F, 0x32302F, 0x504945, 0xEBDBB2, 0xA89984,
                0x8E8073, 0xFABD2F, 0x1D2021, 0xB8BB26, 0xFE8019, 0xFB4934, 0xD3869B, 0x8EC07C,
            )
            ThemeId.Catppuccin -> palette(
                0x1E1E2E, 0x181825, 0x252536, 0x313244, 0x2C2C3E, 0x45475A, 0xCDD6F4, 0xA6ADC8,
                0x8B90A8, 0x89B4FA, 0x11111B, 0xA6E3A1, 0xF9E2AF, 0xF38BA8, 0xCBA6F7, 0x94E2D5,
            )
            ThemeId.TokyoNight -> palette(
                0x1A1B26, 0x16161E, 0x1F2335, 0x292E42, 0x24283B, 0x3B4261, 0xC0CAF5, 0x9AA5CE,
                0x737CA6, 0x7AA2F7, 0x16161E, 0x9ECE6A, 0xE0AF68, 0xF7768E, 0xBB9AF7, 0x7DCFFF,
            )
            ThemeId.RosePine -> palette(
                0x191724, 0x16141F, 0x1F1D2E, 0x26233A, 0x26233A, 0x403D52, 0xE0DEF4, 0x908CAA,
                0x827D9C, 0xC4A7E7, 0x191724, 0x9CCFD8, 0xF6C177, 0xEB6F92, 0xEBBCBA, 0x31748F,
            )
            ThemeId.Nord -> palette(
                0x2E3440, 0x292E39, 0x353C4A, 0x3B4252, 0x3B4252, 0x4C566A, 0xECEFF4, 0xC2C9D6,
                0x8F9DB5, 0x88C0D0, 0x2E3440, 0xA3BE8C, 0xEBCB8B, 0xBF616A, 0xB48EAD, 0x8FBCBB,
            )
        }

        @Suppress("LongParameterList")
        private fun palette(
            canvas: Long, panel: Long, surface: Long, elevated: Long, border: Long, borderStrong: Long,
            text: Long, textMuted: Long, textFaint: Long, accent: Long, onAccent: Long,
            green: Long, yellow: Long, red: Long, purple: Long, cyan: Long,
        ) = ClanColors(
            canvas = rgb(canvas), panel = rgb(panel), surface = rgb(surface), elevated = rgb(elevated),
            border = rgb(border), borderStrong = rgb(borderStrong), text = rgb(text),
            textMuted = rgb(textMuted), textFaint = rgb(textFaint), accent = rgb(accent),
            onAccent = rgb(onAccent), green = rgb(green), yellow = rgb(yellow), red = rgb(red),
            purple = rgb(purple), cyan = rgb(cyan),
        )

        private fun rgb(hex: Long) = Color(0xFF000000 or hex)
    }
}

/** Radii from the spec (dp). */
object ClanRadius {
    val control = 6.dp
    val row = 7.dp
    val segmented = 8.dp
    val panelBox = 10.dp
    val code = 10.dp
    val card = 12.dp
    val approval = 16.dp
    val bubble = 18.dp
    val composer = 20.dp
}

/** Type scale: 11 · 12 · 13 · 14 · 15 · 20. Phones get +1sp on body sizes for legibility. */
object ClanType {
    val mono = FontFamily.Monospace
    val label = TextStyle(fontSize = 11.sp, fontWeight = FontWeight.Medium)
    val meta = TextStyle(fontSize = 12.sp)
    val body = TextStyle(fontSize = 14.sp, lineHeight = 20.sp)
    val chat = TextStyle(fontSize = 15.sp, lineHeight = 22.sp)
    val cardTitle = TextStyle(fontSize = 15.sp, fontWeight = FontWeight.SemiBold)
    val pageTitle = TextStyle(fontSize = 20.sp, fontWeight = FontWeight.SemiBold)
    fun monoStyle(size: Int) = TextStyle(fontFamily = mono, fontSize = size.sp)
}

val LocalClanColors = staticCompositionLocalOf { ClanColors.of(ThemeId.Midnight) }

/** Shorthand used by every view: `Clan.colors.accent`. */
object Clan {
    val colors: ClanColors
        @Composable @ReadOnlyComposable get() = LocalClanColors.current
}

private fun ClanColors.toMaterial(): ColorScheme = darkColorScheme(
    primary = accent,
    onPrimary = onAccent,
    primaryContainer = elevated,
    onPrimaryContainer = text,
    secondary = textMuted,
    onSecondary = canvas,
    secondaryContainer = elevated,
    onSecondaryContainer = text,
    tertiary = cyan,
    onTertiary = canvas,
    background = canvas,
    onBackground = text,
    surface = canvas,
    onSurface = text,
    surfaceVariant = surface,
    onSurfaceVariant = textMuted,
    surfaceTint = Color.Transparent,
    surfaceContainerLowest = panel,
    surfaceContainerLow = panel,
    surfaceContainer = surface,
    surfaceContainerHigh = surface,
    surfaceContainerHighest = elevated,
    inverseSurface = text,
    inverseOnSurface = canvas,
    inversePrimary = accent,
    error = red,
    onError = canvas,
    errorContainer = redSoft,
    onErrorContainer = red,
    outline = borderStrong,
    outlineVariant = border,
    scrim = Color.Black,
)

private val clanTypography = Typography().let { base ->
    base.copy(
        titleLarge = base.titleLarge.copy(fontSize = 20.sp, fontWeight = FontWeight.SemiBold),
        titleMedium = base.titleMedium.copy(fontSize = 15.sp, fontWeight = FontWeight.SemiBold),
        titleSmall = base.titleSmall.copy(fontSize = 13.sp, fontWeight = FontWeight.Medium),
        bodyLarge = base.bodyLarge.copy(fontSize = 15.sp),
        bodyMedium = base.bodyMedium.copy(fontSize = 14.sp),
        bodySmall = base.bodySmall.copy(fontSize = 12.sp),
        labelLarge = base.labelLarge.copy(fontSize = 13.sp, fontWeight = FontWeight.SemiBold),
        labelMedium = base.labelMedium.copy(fontSize = 12.sp),
        labelSmall = base.labelSmall.copy(fontSize = 11.sp),
    )
}

@Composable
fun ClanmanTheme(themeId: ThemeId, content: @Composable () -> Unit) {
    val colors = ClanColors.of(themeId)
    CompositionLocalProvider(LocalClanColors provides colors) {
        MaterialTheme(colorScheme = colors.toMaterial(), typography = clanTypography, content = content)
    }
}
