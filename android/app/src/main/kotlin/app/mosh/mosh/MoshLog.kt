package app.mosh.mosh

import android.util.Log

/**
 * Transitions and failures of the Android runner: logcat, and the core's
 * field log under the `app` kind, where repeats fold. Lines written before
 * Dart names the data dir wait in the core until it does.
 */
internal object MoshLog {
    fun error(tag: String, message: String, cause: Throwable? = null) {
        Log.e(tag, message, cause)
        write(0, tag, message, cause)
    }

    fun warn(tag: String, message: String, cause: Throwable? = null) {
        Log.w(tag, message, cause)
        write(1, tag, message, cause)
    }

    fun info(tag: String, message: String) {
        Log.i(tag, message)
        write(2, tag, message, null)
    }

    /** The cause goes by its class: its message may carry what the log must not. */
    private fun write(level: Int, tag: String, message: String, cause: Throwable?) {
        val line = if (cause == null) "$tag: $message" else "$tag: $message (${cause.javaClass.simpleName})"
        try {
            MoshNative.log(level, line)
        } catch (_: LinkageError) {
            // The core library is missing, as in JVM unit tests; logcat has the line.
        }
    }
}
