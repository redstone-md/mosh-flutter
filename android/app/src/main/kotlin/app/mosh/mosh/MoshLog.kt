package app.mosh.mosh

import android.util.Log
import java.io.File

/**
 * Transitions and failures of the Android runner: logcat, and the core's
 * field log under the `app` kind, where repeats fold. Lines written before
 * Dart names the data dir wait in [holdIn]'s dir until a process does, so a
 * wake that never starts Flutter still leaves its lines.
 */
internal object MoshLog {
    fun holdIn(dir: File) {
        native { MoshNative.holdLogsIn(dir.path) }
    }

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
        native { MoshNative.log(level, line) }
    }

    /**
     * Logging never fails its caller, which is often a catch block: a missing
     * core library (JVM unit tests) or a JNI error leaves logcat's line only.
     */
    private inline fun native(call: () -> Unit) {
        try {
            call()
        } catch (_: LinkageError) {
        } catch (_: RuntimeException) {
        }
    }
}
