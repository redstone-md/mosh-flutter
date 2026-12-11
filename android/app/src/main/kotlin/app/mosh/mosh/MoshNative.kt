package app.mosh.mosh

import android.content.Context

/** Supplies the process-wide application context to CPAL before Dart starts. */
internal object MoshNative {
    init {
        System.loadLibrary("mosh_core")
    }

    @JvmStatic
    external fun initialize(application: Context)

    @JvmStatic
    external fun notifyNetworkChanged(): Int

    @JvmStatic
    external fun setTransferExecution(incarnation: String, id: String, generation: Long, allowed: Boolean): Int

    @JvmStatic
    external fun setTransferInteractive(interactive: Boolean): Int

    /** The dir where log lines wait until Dart names the data dir. See [MoshLog]. */
    @JvmStatic
    external fun holdLogsIn(dir: String)

    /** One field log line; [level] 0 error, 1 warn, 2 info. See [MoshLog]. */
    @JvmStatic
    external fun log(level: Int, message: String)
}
