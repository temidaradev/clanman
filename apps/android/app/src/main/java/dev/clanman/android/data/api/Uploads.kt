package dev.clanman.android.data.api

import okhttp3.MediaType
import okhttp3.RequestBody
import okio.BufferedSink
import java.io.InputStream

/**
 * Streams a file into an upload without loading it into memory, reporting progress as
 * bytes are written. [open] is called for each write, so OkHttp can replay the body.
 */
class StreamingBody(
    private val type: MediaType?,
    private val length: Long,
    private val open: () -> InputStream,
    private val onProgress: (sent: Long, total: Long) -> Unit,
) : RequestBody() {
    override fun contentType(): MediaType? = type
    override fun contentLength(): Long = length

    override fun writeTo(sink: BufferedSink) {
        open().use { input ->
            val buf = ByteArray(64 * 1024)
            var sent = 0L
            while (true) {
                val n = input.read(buf)
                if (n < 0) break
                sink.write(buf, 0, n)
                sent += n
                onProgress(sent, length)
            }
        }
    }
}
