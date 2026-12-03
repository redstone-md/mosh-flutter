package app.mosh.mosh

import android.os.Handler
import android.os.Looper
import android.os.SystemClock

/**
 * How long a wake push keeps Moss connected (ADR 0055): a call's long enough
 * for the caller's 30 s ring, a message request's (ADR 0056) long enough for
 * the opener's repeats, which start again at the wake. Then [ended] lets the
 * waiting choice decide again. A call that rings keeps Mosh connected by
 * itself.
 */
internal class MoshWokenWindow(ended: () -> Unit) {
    private val main = Handler(Looper.getMainLooper())
    private val end = Runnable(ended)
    private var until = 0L

    val open: Boolean get() = SystemClock.elapsedRealtime() < until

    /** Keeps the window open at least [lengthMs] from now; a longer one stays. */
    fun start(lengthMs: Long) {
        val now = SystemClock.elapsedRealtime()
        if (now + lengthMs <= until) return
        until = now + lengthMs
        main.removeCallbacks(end)
        main.postDelayed(end, lengthMs)
    }

    companion object {
        const val CALL_MS = 45_000L
        const val REQUEST_MS = 90_000L
    }
}
