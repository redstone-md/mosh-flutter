package app.mosh.mosh

import android.app.KeyguardManager
import android.app.NotificationManager
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.PowerManager
import android.provider.Settings
import io.flutter.plugin.common.BinaryMessenger
import io.flutter.plugin.common.MethodChannel

/** One retained execution adapter. Native work facts never become user intent. */
internal class MoshWaiting(private val context: Context, messenger: BinaryMessenger,
    private val access: MoshAccess, ringtone: MoshRingtone) {
    private val policy = MoshWaitingPolicy(MoshWaitingPreferences(context))
    private val execution = MoshWaitingExecution()
    private val notifications = MoshWaitingNotifications(context, policy, access::disclosureAllowed)
    private val channel = MoshWaitingChannel(messenger, this)
    private val network = MoshWaitingNetwork(context) { restriction = "networkChangeUnavailable"; publish() }
    private var activity: MainActivity? = null
    private var resumed = false
    private var revision = 0L
    private var restriction: String? = null
    private var transferInteractive: Boolean? = null
    private val wakeWindow = MoshWokenWindow { execution.changed(); publish() }
    private val calls = MoshWaitingCalls(context, policy, access, ringtone, { resumed && activity != null }) {
        channel.callActionsChanged()
        publish()
    }
    private val media = MoshWaitingMedia(context, { calls.interactive }, ::start)
    val transfers = MoshUserTransfers(context, { interactive }, ::transferExecutionChanged,
        { channel.transferActionsChanged() })
    @Volatile private var delivering = false
    /** Mosh's own delivery works on screen or in the background, over Moss and
     * over a Tor some room needs, so it shows what wake pushes stand for. */
    val connected: Boolean get() = delivering && (MoshWaitingService.running || interactive)
    val interactive: Boolean get() = resumed && activity != null &&
        context.getSystemService(PowerManager::class.java).isInteractive &&
        !context.getSystemService(KeyguardManager::class.java).isDeviceLocked

    init { access.disclosureChanged = {
        execution.changed(); notifications.refreshPrivacy(); calls.refreshPrivacy(); publish()
    } }

    fun attach(value: MainActivity) { activity = value; calls.attach(value) }
    fun detach(value: MainActivity) {
        if (activity !== value) return
        activity = null
        calls.detach(value)
        paused()
    }

    fun resumed() {
        resumed = true
        execution.changed()
        if (restriction in setOf("keyUnavailable", "nativeUnavailable")) restriction = null
        if (policy.shouldWait() && !MoshWaitingService.running) start()
        publish()
    }

    fun paused() { resumed = false; media.paused(); execution.changed(); publish() }

    fun enable(): Map<String, Any?> {
        check(interactive) { "Waiting requires foreground setup" }
        policy.enable()
        restriction = null
        execution.changed()
        start()
        publish()
        return status()
    }

    fun stop(): Map<String, Any?> {
        try { policy.stop() }
        finally { execution.changed(); publish() }
        // Fresh post-intent native facts release the service after user work.
        return status()
    }

    /** A wake push: Moss stays connected for the caller's ring, or for the
     * opener's repeats to reach the contact address. */
    fun woken(reason: MoshWokenWindow.Reason) {
        wakeWindow.start(reason)
        serviceChanged()
    }

    fun serviceChanged() {
        execution.changed()
        network.observe(MoshWaitingService.running || transfers.runningCount > 0)
        media.serviceChanged()
        publish()
    }

    fun setUserWork(value: Map<*, *>): Map<String, Any?> {
        val accepted = execution.accept(MoshWaitingNotifications.integer(value["intentRevision"]),
            value["actualMode"] as? String ?: error("Missing mode"),
            count(value["currentCalls"]), count(value["currentUserTransfers"]))
        if (accepted) {
            transfers.work(value["transfers"])
            calls.work(count(value["currentCalls"]))
            if (count(value["currentCalls"]) == 0) MoshWaitingService.mediaTypes(false, false)
            val reachability = value["reachability"] as? String ?: "unavailable"
            // The quiet notification below follows Moss alone; a Tor that is
            // down shows on its chats and only brings their wake pushes back.
            delivering = value["delivering"] == true
            if (delivering && interactive) notifications.clearWoken()
            if (!policy.snapshot().waitingEnabled && !wakeWindow.open && execution.canRelease(interactive)) {
                MoshWaitingService.finishWaiting()
            } else MoshWaitingService.updateStatus(reachability == "ready",
                value["limitation"] != null || status()["restriction"] != null, count(value["currentCalls"]) > 0)
        }
        return status()
    }

    fun setNotificationPolicy(value: Map<*, *>): Map<String, Any?> {
        check(interactive)
        try {
            policy.notificationPolicy(value["showNamesWhenLocked"] as? Boolean ?: error("Invalid names policy"),
                value["showTextWhenLocked"] as? Boolean ?: error("Invalid text policy"))
        } finally { notifications.refreshPrivacy(); publish() }
        return status()
    }

    fun publishNotification(value: Map<*, *>): String =
        when (value["kind"]) {
            "call" -> calls.publish(value)
            "request" -> notifications.publishRequest(value)
            else -> notifications.publish(value)
        }

    /** Only for a chat the user can see: neither off screen nor behind the app lock. */
    fun clearChatNotifications(chat: String) {
        if (interactive && access.disclosureAllowed()) notifications.clearChat(chat)
    }

    fun callIntent(intent: Intent) = calls.accept(intent)
    fun takeCallActions() = calls.take()
    fun setMediaTypes(value: Map<*, *>, result: MethodChannel.Result) {
        if (value["microphone"] == true || value["camera"] == true) {
            execution.changed()
            publish()
        }
        media.set(value, result)
    }

    fun startupFailed(value: Map<*, *>): Map<String, Any?> {
        val reason = value["reason"] as? String
        require(reason in setOf("keyUnavailable", "nativeUnavailable"))
        if (MoshWaitingNotifications.integer(value["intentRevision"]) == execution.revision()) {
            restriction = reason
            transfers.unavailable()
            MoshWaitingService.finishWaiting()
            publish()
        }
        return status()
    }

    fun requestBatteryExemption(): Map<String, Any?> {
        val owner = activity
        check(interactive && owner != null)
        val power = context.getSystemService(PowerManager::class.java)
        if (!power.isIgnoringBatteryOptimizations(context.packageName)) {
            val first = policy.offerBatteryExemption()
            val intent = if (first) Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS,
                Uri.parse("package:${context.packageName}"))
                else Intent(Settings.ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS)
            try { owner.startActivity(intent) }
            catch (_: RuntimeException) { restriction = "batterySettingsUnavailable" }
        }
        publish()
        return status()
    }

    /** Android 14+ lets the user withhold full-screen intents; without them an
     * incoming call only shows a heads-up alert, also on the lock screen. */
    fun requestFullScreenCalls(): Map<String, Any?> {
        val owner = activity
        check(interactive && owner != null)
        if (!fullScreenCallsAllowed()) {
            try {
                owner.startActivity(Intent(Settings.ACTION_MANAGE_APP_USE_FULL_SCREEN_INTENT,
                    Uri.parse("package:${context.packageName}")))
            } catch (_: RuntimeException) { restriction = "fullScreenSettingsUnavailable" }
        }
        publish()
        return status()
    }

    private fun fullScreenCallsAllowed(): Boolean = Build.VERSION.SDK_INT < 34 ||
        context.getSystemService(NotificationManager::class.java).canUseFullScreenIntent()

    fun status(): Map<String, Any?> {
        val choice = policy.snapshot()
        val exempt = context.getSystemService(PowerManager::class.java)
            .isIgnoringBatteryOptimizations(context.packageName)
        val allowed = notifications.allowed()
        return mapOf("revision" to ++revision, "intentRevision" to execution.revision(),
            "interactive" to interactive, "waitingEnabled" to choice.waitingEnabled, "woken" to wakeWindow.open,
            "callInteractive" to calls.interactive,
            "serviceRunning" to MoshWaitingService.running, "setupComplete" to choice.setupComplete,
            "notificationsAllowed" to allowed, "batteryExempt" to exempt,
            "batteryExemptionOffered" to choice.batteryExemptionOffered,
            "fullScreenCallsAllowed" to fullScreenCallsAllowed(),
            "showNamesWhenLocked" to choice.showNamesWhenLocked, "showTextWhenLocked" to choice.showTextWhenLocked,
            "restriction" to when {
                policy.storageUnavailable() -> "storageUnavailable"
                restriction != null -> restriction
                !allowed -> "notificationsDenied"
                !exempt -> "batteryRestricted"
                else -> null
            })
    }

    private fun start() {
        if (MoshWaitingService.running) return
        try { context.startForegroundService(Intent(context, MoshWaitingService::class.java)) }
        catch (_: RuntimeException) { restriction = "serviceStartRestricted" }
    }

    private fun publish() {
        val visible = interactive && !access.callOnly && access.disclosureAllowed()
        if (visible != transferInteractive) {
            try {
                check(MoshNative.setTransferInteractive(visible) == 0)
                transferInteractive = visible
            } catch (_: RuntimeException) { restriction = "nativeUnavailable" }
            catch (_: LinkageError) { restriction = "nativeUnavailable" }
        }
        channel.publish(status())
    }

    private fun transferExecutionChanged() {
        execution.changed()
        network.observe(MoshWaitingService.running || transfers.runningCount > 0)
        channel.transferExecutionChanged()
        publish()
    }

    private fun count(value: Any?): Int = MoshWaitingNotifications.integer(value)
        .also { require(it <= Int.MAX_VALUE) }.toInt()
}
