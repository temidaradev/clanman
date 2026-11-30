package dev.clanman.android.ui.components

import java.time.Duration
import java.time.Instant
import java.time.OffsetDateTime
import java.util.Locale

/** Parses the daemon's RFC 3339 timestamps (chrono `DateTime<Utc>`). */
fun parseInstant(raw: String?): Instant? {
    if (raw.isNullOrBlank()) return null
    return runCatching { OffsetDateTime.parse(raw).toInstant() }.getOrNull()
        ?: runCatching { Instant.parse(raw) }.getOrNull()
}

/** "now", "45s", "12m", "3h", "2d" — compact, like the desktop sidebar. */
fun relativeTime(raw: String?, now: Instant = Instant.now()): String {
    val t = parseInstant(raw) ?: return ""
    val s = Duration.between(t, now).seconds.coerceAtLeast(0)
    return when {
        s < 10 -> "now"
        s < 60 -> "${s}s"
        s < 3600 -> "${s / 60}m"
        s < 86_400 -> "${s / 3600}h"
        s < 86_400 * 30 -> "${s / 86_400}d"
        else -> "${s / (86_400 * 30)}mo"
    }
}

fun relativeAgo(raw: String?): String = relativeTime(raw).let { if (it.isEmpty() || it == "now") it else "$it ago" }

fun formatElapsed(seconds: Long): String = when {
    seconds < 60 -> "${seconds}s"
    seconds < 3600 -> "${seconds / 60}m ${seconds % 60}s"
    else -> "${seconds / 3600}h ${(seconds % 3600) / 60}m"
}

fun formatTokens(n: Long): String = when {
    n >= 1_000_000_000 -> String.format(Locale.US, "%.1fB", n / 1e9)
    n >= 1_000_000 -> String.format(Locale.US, "%.1fM", n / 1e6)
    n >= 1_000 -> String.format(Locale.US, "%.1fk", n / 1e3)
    else -> n.toString()
}

fun formatCost(usd: Double): String = String.format(Locale.US, "$%.2f", usd)
