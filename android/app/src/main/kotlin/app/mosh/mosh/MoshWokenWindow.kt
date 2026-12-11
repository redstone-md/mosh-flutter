package app.mosh.mosh

import android.os.Handler
import android.os.Looper
import android.os.SystemClock

/**
 * How long a wake push keeps Moss connected (ADR 0055): its [Reason]'s
 * length, after which [ended] lets the waiting choice decide again. A call
 * that rings keeps Mosh connected by itself.
 */
internal class MoshWokenWindow(private val now: () -> Long, private val endIn: (Long) -> Unit) {
    /** On the main thread by the uptime clock; [ended] runs as the window closes. */
    constructor(ended: () -> Unit) : this(SystemClock::elapsedRealtime, mainDelay(Runnable(ended)))

    private var until = 0L

    val open: Boolean get() = now() < until

    /** Keeps the window open at least [reason]'s length from now; a longer one stays. */
    fun start(reason: Reason) {
        val at = now()
        if (at + reason.lengthMs <= until) return
        until = at + reason.lengthMs
        endIn(reason.lengthMs)
    }

    /**
     * What a wake push that starts Mosh is for, by the push's `kind`
     * (mosh-wake/README.md): a call, long enough for the caller's 30 s ring,
     * or a message request (ADR 0056), long enough for the opener's repeats,
     * which start again at the wake.
     */
    enum class Reason(val kind: String, val lengthMs: Long, val whileConnected: Boolean) {
        CALL("call", 45_000L, false),
        /** Also while Mosh is connected: a contact address is hosted over Tor,
         * which a phone waiting only for trusted chats does not run. */
        REQUEST("request", 90_000L, true);

        companion object {
            /** Null for any other kind, which stands for a message. */
            fun of(kind: String?): Reason? = entries.firstOrNull { it.kind == kind }

            /** What a push of `kind` starts Mosh for; null when it starts
             * nothing, as Mosh's own delivery brings a call's offer in while
             * [connected]. */
            fun starting(kind: String?, connected: Boolean): Reason? =
                of(kind)?.takeIf { !connected || it.whileConnected }
        }
    }

    private companion object {
        /** Runs [end] once after the delay on the main thread, in place of a run still pending. */
        fun mainDelay(end: Runnable): (Long) -> Unit {
            val main = Handler(Looper.getMainLooper())
            return { delay ->
                main.removeCallbacks(end)
                main.postDelayed(end, delay)
            }
        }
    }
}
