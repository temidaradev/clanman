package dev.clanman.android.data.api

import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import okhttp3.Request
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import okio.ByteString
import okio.ByteString.Companion.toByteString
import kotlin.math.min

/**
 * The daemon's PTY WebSocket: raw terminal bytes in Binary frames both ways, resize as a
 * Text frame `{"type":"resize","cols":N,"rows":M}`. Reconnects with exponential backoff.
 * [url] is asked again before every attempt (attempt 0 first), so a reconnect can pick a
 * different route (e.g. relay instead of direct) for Clanman Connect machines.
 */
class PtyConnection(
    private val url: suspend (attempt: Int) -> String,
    private val scope: CoroutineScope,
    private val onBytes: (ByteArray) -> Unit,
) {
    sealed interface State {
        data object Connecting : State
        data object Connected : State
        data class Reconnecting(val attempt: Int, val error: String?) : State
        data object Closed : State
    }

    private val _state = MutableStateFlow<State>(State.Connecting)
    val state: StateFlow<State> = _state.asStateFlow()

    @Volatile private var socket: WebSocket? = null
    @Volatile private var size: Pair<Int, Int>? = null
    @Volatile private var isClosed = false
    private val attemptCounter = java.util.concurrent.atomic.AtomicInteger(0)
    private var loop: Job? = null
    private val wake = Channel<Unit>(Channel.CONFLATED)

    fun start() {
        isClosed = false
        if (loop != null) return
        loop = scope.launch {
            attemptCounter.set(0)
            while (!isClosed) {
                val curAttempt = attemptCounter.get()
                _state.value = if (curAttempt == 0) State.Connecting else _state.value
                val closed = Channel<String?>(1)
                val target = try {
                    url(curAttempt)
                } catch (e: CancellationException) {
                    throw e
                } catch (e: Exception) {
                    closed.trySend(e.message ?: "no route to this computer")
                    null
                }
                if (isClosed) break
                val req = target?.let { runCatching { Request.Builder().url(it).build() }.getOrNull() }
                if (target != null && req == null) closed.trySend("invalid URL")
                if (req != null && !isClosed) {
                    val ws = Http.wsClient.newWebSocket(req, object : WebSocketListener() {
                        override fun onOpen(webSocket: WebSocket, response: Response) {
                            attemptCounter.set(0)
                            _state.value = State.Connected
                            sendResize(webSocket)
                        }

                        override fun onMessage(webSocket: WebSocket, bytes: ByteString) {
                            if (!isClosed) onBytes(bytes.toByteArray())
                        }

                        override fun onMessage(webSocket: WebSocket, text: String) {
                            // Skip JSON control frames (e.g. PtyControlMessage::Pong).
                            if (!isClosed && !text.trimStart().startsWith("{\"type\"")) {
                                onBytes(text.toByteArray())
                            }
                        }

                        override fun onClosing(webSocket: WebSocket, code: Int, reason: String) {
                            webSocket.close(1000, null)
                            closed.trySend(reason.ifBlank { null })
                        }

                        override fun onClosed(webSocket: WebSocket, code: Int, reason: String) {
                            closed.trySend(reason.ifBlank { null })
                        }

                        override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) {
                            val msg = response?.let { "HTTP ${it.code}" } ?: t.message
                            closed.trySend(msg ?: "connection failed")
                        }
                    })
                    if (isClosed) {
                        ws.close(1000, null)
                        break
                    }
                    socket = ws
                }
                val error = closed.receive()
                socket = null
                if (isClosed) break
                val nextAttempt = attemptCounter.incrementAndGet()
                _state.value = State.Reconnecting(nextAttempt, error)
                // 0.5s, 1s, 2s, 4s … capped at 15s; reconnectNow() skips the wait.
                val wait = min(15_000L, 500L shl min(nextAttempt - 1, 5))
                kotlinx.coroutines.withTimeoutOrNull(wait) { wake.receive() }
            }
        }
    }

    fun pause() {
        isClosed = true
        loop?.cancel()
        loop = null
        socket?.close(1000, null)
        socket = null
    }

    fun resume() {
        start()
    }

    fun reconnectNow() {
        socket?.cancel()
        wake.trySend(Unit)
    }

    fun send(bytes: ByteArray) {
        socket?.send(bytes.toByteString())
    }

    fun resize(cols: Int, rows: Int) {
        if (cols <= 0 || rows <= 0) return
        if (size == cols to rows) return
        size = cols to rows
        socket?.let(::sendResize)
    }

    private fun sendResize(ws: WebSocket) {
        val (c, r) = size ?: return
        ws.send("{\"type\":\"resize\",\"cols\":$c,\"rows\":$r}")
    }

    fun close() {
        isClosed = true
        loop?.cancel()
        loop = null
        socket?.close(1000, null)
        socket = null
        _state.value = State.Closed
    }
}
