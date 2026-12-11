package app.mosh.mosh

import android.app.Notification
import android.app.NotificationManager
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import android.os.UserManager
import android.os.PowerManager

/** OS execution eligibility for the existing application runtime, never a second owner. */
class MoshWaitingService : Service() {
    private val startupWake by lazy {
        getSystemService(PowerManager::class.java).newWakeLock(PowerManager.PARTIAL_WAKE_LOCK,
            "mosh:waiting-startup").apply { setReferenceCounted(false) }
    }
    override fun onCreate() {
        super.onCreate()
        try {
            label = R.string.mosh_waiting_starting
            val notification = MoshWaitingNotifications.ongoing(this)
            if (Build.VERSION.SDK_INT >= 29) startForeground(MoshWaitingNotifications.FOREGROUND_ID,
                notification, if (Build.VERSION.SDK_INT >= 34) ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE else 0)
            else startForeground(MoshWaitingNotifications.FOREGROUND_ID, notification)
            current = this
            (application as MoshApplication).existingRuntime?.waiting?.serviceChanged()
        } catch (error: RuntimeException) {
            MoshLog.warn(TAG, "waiting service could not go foreground", error)
            stopSelf()
        }
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (current !== this) {
            // onCreate could not go foreground and stopped: a wake push it
            // carried is refused, so a call still leaves its missed call.
            if (intent?.action == WAKE) MoshWokenWindow.Reason.of(intent.getStringExtra(WAKE))?.let { refused(this, it) }
            return START_NOT_STICKY
        }
        val application = application as MoshApplication
        if (intent?.action == MoshCallIntents.CONTROL) {
            if (MoshCallIntents.capability(intent) == null) { finishWaiting(); return START_NOT_STICKY }
            startRuntime { it.waiting.serviceChanged(); it.waiting.callIntent(intent) }
            return START_NOT_STICKY
        }
        if (intent?.action == WAKE) {
            // A wake push: started whatever the waiting choice, which it leaves as it is.
            // wake() always names its reason; an intent without one starts nothing.
            val reason = MoshWokenWindow.Reason.of(intent.getStringExtra(WAKE))
            if (reason == null || getSystemService(UserManager::class.java).isUserUnlocked != true) {
                finishWaiting()
                return START_NOT_STICKY
            }
            startupWake.acquire(15_000)
            if (!startRuntime { it.waiting.woken(reason) }) refused(this, reason)
            return START_NOT_STICKY
        }
        if (intent?.action == STOP) {
            val owner = application.existingRuntime
            if (owner != null && owner.engine.dartExecutor.isExecutingDart) {
                try { owner.waiting.stop() }
                catch (_: RuntimeException) { /* Published storage restriction; no successful acknowledgement. */ }
            }
            else {
                try { MoshWaitingPolicy(MoshWaitingPreferences(this)).stop() }
                catch (_: RuntimeException) { /* No running owner/work to retain on storage failure. */ }
                finally { finishWaiting() }
            }
            return START_NOT_STICKY
        }
        if (!eligible()) {
            if (application.existingRuntime?.engine?.dartExecutor?.isExecutingDart != true) finishWaiting()
            else application.existingRuntime?.waiting?.serviceChanged()
            return START_NOT_STICKY
        }
        startupWake.acquire(15_000)
        return if (startRuntime { it.waiting.serviceChanged() }) START_STICKY else START_NOT_STICKY
    }

    /** Runs Mosh in the background after [prepare]; a runtime that cannot start ends the service. */
    private fun startRuntime(prepare: (MoshAndroidRuntime) -> Unit): Boolean = try {
        val runtime = (application as MoshApplication).runtime
        prepare(runtime)
        runtime.startInBackground()
        true
    } catch (error: RuntimeException) { notStarted(error) }
    catch (error: LinkageError) { notStarted(error) }

    private fun notStarted(error: Throwable): Boolean {
        MoshLog.warn(TAG, "background runtime did not start", error)
        finishWaiting()
        return false
    }

    private fun eligible(): Boolean {
        if (getSystemService(UserManager::class.java).isUserUnlocked != true) return false
        if (MoshWaitingSystemStop(this).blocked()) return false
        return MoshWaitingPolicy(MoshWaitingPreferences(this)).shouldWait()
    }

    override fun onDestroy() {
        if (startupWake.isHeld) startupWake.release()
        if (current === this) {
            current = null
            call = null
            (application as MoshApplication).existingRuntime?.waiting?.serviceChanged()
        }
        super.onDestroy()
    }

    override fun onBind(intent: Intent?): IBinder? = null

    companion object {
        const val STOP = "app.mosh.mosh.STOP_WAITING"
        private const val TAG = "MoshWaiting"
        private const val WAKE = "app.mosh.mosh.WAKE"
        private var current: MoshWaitingService? = null
        val running: Boolean get() = current != null
        /** The ongoing call notification standing in for the waiting one. */
        private var call: Notification? = null
        private var label = R.string.mosh_waiting_starting

        private fun foreground(service: MoshWaitingService): Notification =
            call ?: MoshWaitingNotifications.ongoing(service, label)

        /** An ongoing CallStyle must belong to a foreground service, as in Telegram's
         * VoIPService: it replaces this service's notification while the call lasts,
         * and null brings the waiting one back. False when no service is running. */
        fun showCall(notification: Notification?): Boolean {
            val service = current ?: return false
            call = notification
            return try {
                // The service's own id and no tag mark it as the foreground notification.
                service.getSystemService(NotificationManager::class.java)
                    .notify(MoshWaitingNotifications.FOREGROUND_ID, foreground(service))
                true
            } catch (_: RuntimeException) { false }
        }

        fun mediaTypes(microphone: Boolean, camera: Boolean): Boolean {
            val service = current ?: return !microphone && !camera
            return try {
                val base = if (Build.VERSION.SDK_INT >= 34) ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE else 0
                var types = base
                if (Build.VERSION.SDK_INT >= 30) {
                    if (microphone) types = types or ServiceInfo.FOREGROUND_SERVICE_TYPE_MICROPHONE
                    if (camera) types = types or ServiceInfo.FOREGROUND_SERVICE_TYPE_CAMERA
                }
                label = if (microphone || camera) R.string.mosh_call_active else R.string.mosh_waiting_starting
                val notification = foreground(service)
                if (Build.VERSION.SDK_INT >= 29) service.startForeground(MoshWaitingNotifications.FOREGROUND_ID, notification, types)
                else service.startForeground(MoshWaitingNotifications.FOREGROUND_ID, notification)
                true
            } catch (_: RuntimeException) { false }
        }

        /** A wake push: connect Moss for [reason]'s window, as with background
         * waiting, so the caller's offer arrives and rings, or the opener's
         * repeated message request (ADR 0056) arrives, is stored and alerts once
         * through background delivery. */
        internal fun wake(context: Context, reason: MoshWokenWindow.Reason) {
            try {
                context.startForegroundService(
                    Intent(context, MoshWaitingService::class.java).setAction(WAKE).putExtra(WAKE, reason.kind))
            } catch (error: RuntimeException) {
                MoshLog.warn(TAG, "Android refused a ${reason.kind} wake", error)
                refused(context, reason)
            }
        }

        /** Android refused the start, or Mosh could not start in it. A call
         * cannot ring, so the user learns of it through a missed call and can
         * open Mosh. A request push names nothing, so it shows nothing either;
         * the request arrives when Mosh next connects. */
        private fun refused(context: Context, reason: MoshWokenWindow.Reason) {
            if (reason == MoshWokenWindow.Reason.CALL) {
                MoshLog.info(TAG, "a call wake could not ring; showing a missed call")
                MoshWaitingNotifications.standalone(context).publishMissedCall()
            }
        }

        fun finishWaiting() {
            current?.let { service ->
                service.stopForeground(STOP_FOREGROUND_REMOVE)
                service.stopSelf()
            }
        }

        fun updateStatus(ready: Boolean, limited: Boolean, inCall: Boolean = false) {
            current?.let { service ->
                if (service.startupWake.isHeld) service.startupWake.release()
                label = when {
                    inCall -> R.string.mosh_call_active
                    limited -> R.string.mosh_waiting_limited
                    ready -> R.string.mosh_waiting_ready
                    else -> R.string.mosh_waiting_starting
                }
                val notification = foreground(service)
                try {
                    service.getSystemService(android.app.NotificationManager::class.java)
                        .notify(MoshWaitingNotifications.FOREGROUND_ID, notification)
                } catch (_: RuntimeException) { /* The execution owner still reports actual permission state. */ }
            }
        }
    }
}
