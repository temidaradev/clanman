package dev.clanman.android.data.update

import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable

/** The bits of `GET /repos/{owner}/{repo}/releases/latest` the updater needs. */
@Serializable
data class GhRelease(
    @SerialName("tag_name") val tagName: String = "",
    val name: String? = null,
    val body: String? = null,
    @SerialName("html_url") val htmlUrl: String? = null,
    @SerialName("published_at") val publishedAt: String? = null,
    val assets: List<GhAsset> = emptyList(),
) {
    /** `v0.1.3` → `0.1.3`. */
    val version: String get() = Semver.strip(tagName)

    /** `Clanman-<version>-android.apk`, else any Android APK on the release. */
    val apk: GhAsset?
        get() = assets.firstOrNull { it.name == "Clanman-$version-android.apk" }
            ?: assets.firstOrNull { it.name.endsWith("-android.apk") }
            ?: assets.firstOrNull { it.name.endsWith(".apk") }

    /** The `.sha256` file next to [apk]. */
    val checksum: GhAsset?
        get() = apk?.let { a -> assets.firstOrNull { it.name == a.name + ".sha256" } }
}

@Serializable
data class GhAsset(
    val name: String = "",
    @SerialName("browser_download_url") val url: String = "",
    val size: Long = 0,
)

/** Semantic versions as tagged on releases (`v1.2.3`, `1.2.3-rc.1`, `0.0.0-dev`). */
data class Semver(val major: Int, val minor: Int, val patch: Int, val pre: List<String>) : Comparable<Semver> {

    override fun compareTo(other: Semver): Int {
        compareValues(major, other.major).let { if (it != 0) return it }
        compareValues(minor, other.minor).let { if (it != 0) return it }
        compareValues(patch, other.patch).let { if (it != 0) return it }
        // A release ranks above any of its pre-releases.
        if (pre.isEmpty() || other.pre.isEmpty()) return compareValues(other.pre.size.coerceAtMost(1), pre.size.coerceAtMost(1))
        for (i in 0 until minOf(pre.size, other.pre.size)) {
            val a = pre[i]
            val b = other.pre[i]
            val an = a.toLongOrNull()
            val bn = b.toLongOrNull()
            val c = when {
                an != null && bn != null -> compareValues(an, bn)
                an != null -> -1 // numeric identifiers rank below alphanumeric ones
                bn != null -> 1
                else -> a.compareTo(b)
            }
            if (c != 0) return c
        }
        return compareValues(pre.size, other.pre.size)
    }

    override fun toString() = "$major.$minor.$patch" + if (pre.isEmpty()) "" else "-" + pre.joinToString(".")

    companion object {
        fun strip(raw: String): String = raw.trim().removePrefix("v").removePrefix("V")

        /** Parses `v1.2.3`, `1.2`, `1.2.3-beta.1+build`; null when it isn't a version. */
        fun parse(raw: String?): Semver? {
            val s = strip(raw ?: return null).substringBefore('+')
            if (s.isEmpty()) return null
            val core = s.substringBefore('-')
            val pre = if (s.contains('-')) s.substringAfter('-').split('.').filter { it.isNotEmpty() } else emptyList()
            val parts = core.split('.')
            if (parts.isEmpty() || parts.size > 3) return null
            val nums = parts.map { it.toIntOrNull() ?: return null }
            return Semver(nums[0], nums.getOrElse(1) { 0 }, nums.getOrElse(2) { 0 }, pre)
        }

        /** True when [latest] is a newer version than [current] (false if either can't be parsed). */
        fun isNewer(latest: String?, current: String?): Boolean {
            val l = parse(latest) ?: return false
            val c = parse(current) ?: return false
            return l > c
        }

        /** The hex digest from a `.sha256` file (`<hex>  <file name>`), lowercased; null if malformed. */
        fun parseChecksum(text: String): String? {
            val token = text.trim().split(Regex("\\s+")).firstOrNull()?.removePrefix("\\")?.lowercase() ?: return null
            return token.takeIf { it.length == 64 && it.all { ch -> ch in '0'..'9' || ch in 'a'..'f' } }
        }
    }
}
