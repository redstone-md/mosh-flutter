package app.mosh.mosh

import android.os.Handler
import android.os.Looper
import android.os.SystemClock

/**
 * How long a wake push keeps Moss connected (ADR 0055): its [Reason]'s
 * length, after which [ended] lets the waiting choice decide again. A call
 * that rings keeps Mosh connected by itself.
 */
internal class MoshWokenWindow(ended: () -> Unit) {
    private val main = Handler(Looper.getMainLooper())
    private val end = Runnable(ended)
    private var until = 0L

    val open: Boolean get() = SystemClock.elapsedRealtime() < until

    /** Keeps the window open at least [reason]'s length from now; a longer one stays. */
    fun start(reason: Reason) {
        val now = SystemClock.elapsedRealtime()
        if (now + reason.lengthMs <= until) return
        until = now + reason.lengthMs
        main.removeCallbacks(end)
        main.postDelayed(end, reason.lengthMs)
    }

    /**
     * What a wake push that starts Mosh is for, by the push's `kind`
     * (mosh-wake/README.md): a call, long enough for the caller's 30 s ring,
     * or a message request (ADR 0056), long enough for the opener's repeats,
     * which start again at the wake.
     */
    enum class Reason(val kind: String, val lengthMs: Long) {
        CALL("call", 45_000L),
        REQUEST("request", 90_000L);

        companion object {
            /** Null for any other kind, which stands for a message. */
            fun of(kind: String?): Reason? = entries.firstOrNull { it.kind == kind }
        }
    }
}
