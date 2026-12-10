package app.mosh.mosh

import android.app.Activity
import android.app.NotificationManager
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.PowerManager
import android.provider.Settings

/**
 * Android's own settings that decide whether Mosh hears messages in the
 * background, and the screens that change them. Each `open` returns the
 * restriction to show when Android has no such screen, or null.
 */
internal class MoshSystemSettings(private val context: Context, private val policy: MoshWaitingPolicy) {
    private val app = Uri.parse("package:${context.packageName}")

    fun batteryExempt(): Boolean = context.getSystemService(PowerManager::class.java)
        .isIgnoringBatteryOptimizations(context.packageName)

    /** Android 14+ lets the user withhold full-screen intents; without them an
     * incoming call only shows a heads-up alert, also on the lock screen. */
    fun fullScreenCallsAllowed(): Boolean = Build.VERSION.SDK_INT < 34 ||
        context.getSystemService(NotificationManager::class.java).canUseFullScreenIntent()

    /** Android asks once in its own dialog; after that only its list is left. */
    fun openBatteryExemption(owner: Activity): String? {
        if (batteryExempt()) return null
        val intent = if (policy.offerBatteryExemption()) Intent(Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS, app)
            else Intent(Settings.ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS)
        return open(owner, intent, "batterySettingsUnavailable")
    }

    fun openFullScreenCalls(owner: Activity): String? =
        if (fullScreenCallsAllowed()) null
        else open(owner, Intent(Settings.ACTION_MANAGE_APP_USE_FULL_SCREEN_INTENT, app), "fullScreenSettingsUnavailable")

    /** Where notifications are turned back on once Android stops asking. */
    fun openNotifications(owner: Activity): String? = open(owner,
        Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS).putExtra(Settings.EXTRA_APP_PACKAGE, context.packageName),
        "notificationSettingsUnavailable")

    private fun open(owner: Activity, intent: Intent, unavailable: String): String? =
        try { owner.startActivity(intent); null } catch (_: RuntimeException) { unavailable }
}
