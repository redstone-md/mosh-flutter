package app.mosh.mosh

import android.app.KeyguardManager
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import java.security.MessageDigest

/** Reduces disclosure against current native state immediately before OS publication. */
internal class MoshWaitingNotifications(
    private val context: Context,
    private val policy: MoshWaitingPolicy,
    private val accessAllowed: () -> Boolean,
) {
    private val manager = context.getSystemService(NotificationManager::class.java)

    fun allowed(): Boolean = try {
        manager.areNotificationsEnabled() &&
            manager.getNotificationChannel(MESSAGES)?.importance != NotificationManager.IMPORTANCE_NONE
    } catch (_: RuntimeException) { false }

    fun publish(arguments: Map<*, *>): String {
        if (!allowed()) return "blocked"
        require(arguments["kind"] == "message")
        val id = arguments["id"] as? String ?: error("Missing notification id")
        require(id.matches(Regex("background-[0-9a-f]{32}")))
        val revision = integer(arguments["revision"])
        val count = integer(arguments["messageCount"]).coerceIn(1, Int.MAX_VALUE.toLong()).toInt()
        val tag = "$TAG$id"
        val existing = manager.activeNotifications.firstOrNull { it.tag == tag && it.id == MESSAGE_ID }
        // Keep one conversation entry; only a newer durable message may alert again.
        val previous = existing?.notification?.extras?.getLong(REVISION)
        if (previous != null && previous > revision) return "posted"
        return try {
            val notification = build(arguments["sender"] as? String, arguments["text"] as? String,
                count, previous == null || revision > previous)
            notification.extras.putLong(REVISION, revision)
            notification.extras.putString(CHAT, arguments["chat"] as? String)
            manager.notify(tag, MESSAGE_ID, notification)
            "posted"
        } catch (_: SecurityException) { "blocked" }
        catch (_: RuntimeException) { "failed" }
    }

    /** A message request through the contact address (ADR 0056). It names
     * no one and quotes nothing, so it reads the same on the lock screen and
     * stays out of [refreshPrivacy]; one request alerts once. */
    fun publishRequest(arguments: Map<*, *>): String {
        if (!allowed()) return "blocked"
        val id = arguments["id"] as? String ?: error("Missing notification id")
        require(id.matches(Regex("background-request-[0-9a-f]{32}")))
        val tag = "$REQUEST_TAG$id"
        if (manager.activeNotifications.any { it.tag == tag && it.id == MESSAGE_ID }) return "posted"
        return try {
            val body = context.getString(R.string.mosh_new_request)
            val notification = Notification.Builder.recoverBuilder(context,
                MoshNotificationFactory.message(context, "Mosh", body, 1, true))
                .setVisibility(Notification.VISIBILITY_PUBLIC).build()
            manager.notify(tag, MESSAGE_ID, notification)
            "posted"
        } catch (_: SecurityException) { "blocked" }
        catch (_: RuntimeException) { "failed" }
    }

    /** A message a wake push brought while Mosh was closed: the chat's latest
     * text under its name, after a group member's [author] name, counting the
     * ones before; or one "New message" for every preview that could not be
     * opened (`chat` null). Both names follow the names setting. */
    fun publishWoken(chat: String?, title: String?, author: String?, text: String?): String =
        postWoken(WOKEN + (chat?.let(::digest) ?: ""), title, author, text)

    /** A call wake that could not start Mosh: the call cannot ring, so the user
     * learns of it apart from any "New message". */
    fun publishMissedCall(): String = postWoken("${WOKEN}call", null, null, context.getString(R.string.mosh_wake_call))

    private fun postWoken(tag: String, title: String?, author: String?, text: String?): String {
        if (!allowed()) return "blocked"
        return try {
            val shown = manager.activeNotifications.firstOrNull { it.tag == tag && it.id == MESSAGE_ID }
            val notification = build(title, text, (shown?.notification?.number ?: 0) + 1, true, author)
            // The text is kept apart from its author, so turning names off hides it later too.
            notification.extras.putString(AUTHOR, author)
            notification.extras.putString(TEXT, text)
            manager.notify(tag, MESSAGE_ID, notification)
            "posted"
        } catch (_: SecurityException) { "blocked" }
        catch (_: RuntimeException) { "failed" }
    }

    /** Mosh is open: its own delivery shows the messages the pushes stood for. */
    fun clearWoken() {
        try {
            manager.activeNotifications.filter { it.tag?.startsWith(WOKEN) == true }
                .forEach { manager.cancel(it.tag, it.id) }
        } catch (_: RuntimeException) { /* Nothing shown can be reached. */ }
    }

    /** The user opened [chat] (`kind:id`, as Dart names it): what was posted
     * for it is read, whether Mosh's own delivery or a wake push showed it. */
    fun clearChat(chat: String) {
        val woken = WOKEN + digest(chat.substringAfter(':'))
        try {
            manager.activeNotifications
                .filter { it.id == MESSAGE_ID && (it.tag == woken || it.notification.extras.getString(CHAT) == chat) }
                .forEach { manager.cancel(it.tag, it.id) }
        } catch (_: RuntimeException) { /* Nothing shown can be reached. */ }
    }

    private fun digest(chat: String): String = MessageDigest.getInstance("SHA-256")
        .digest(chat.toByteArray(Charsets.UTF_8)).take(16).joinToString("") { "%02x".format(it) }

    fun refreshPrivacy() {
        try {
            for (entry in manager.activeNotifications) {
                if (entry.id != MESSAGE_ID || entry.tag?.startsWith(TAG) != true) continue
                val old = entry.notification
                val author = old.extras.getString(AUTHOR)
                val text = old.extras.getString(TEXT) ?: old.extras.getCharSequence(Notification.EXTRA_TEXT)?.toString()
                val notification = build(old.extras.getCharSequence(Notification.EXTRA_TITLE)?.toString(),
                    text, old.number, false, author)
                notification.extras.putLong(REVISION, old.extras.getLong(REVISION))
                notification.extras.putString(CHAT, old.extras.getString(CHAT))
                notification.extras.putString(AUTHOR, author)
                notification.extras.putString(TEXT, old.extras.getString(TEXT))
                manager.notify(entry.tag, entry.id, notification)
            }
        } catch (_: RuntimeException) {
            // Disclosure failure must not preserve stale protected OS fields.
            try {
                manager.activeNotifications.filter { it.tag?.startsWith(TAG) == true }
                    .forEach { manager.cancel(it.tag, it.id) }
            } catch (_: RuntimeException) { /* The OS no longer permits access/publication. */ }
        }
    }

    private fun build(sender: String?, text: String?, count: Int, alert: Boolean, author: String? = null): Notification {
        val allowed = try { accessAllowed() } catch (_: RuntimeException) { false }
        val locked = context.getSystemService(KeyguardManager::class.java).isDeviceLocked
        val names = policy.namesAllowed(allowed, locked)
        val messages = policy.textAllowed(allowed, locked)
        val body = clean(text, 8192)?.let { line -> clean(author)?.takeIf { names }?.let { "$it: $line" } ?: line }
        val generic = MoshNotificationFactory.message(context, "Mosh", context.getString(R.string.mosh_new_message), count, false)
        val notification = MoshNotificationFactory.message(context,
            if (names) clean(sender) ?: "Mosh" else "Mosh",
            if (messages) body ?: context.getString(R.string.mosh_new_message)
            else context.getString(R.string.mosh_new_message), count, alert)
        return Notification.Builder.recoverBuilder(context, notification)
            .setVisibility(if (locked && (names || messages)) Notification.VISIBILITY_PUBLIC else Notification.VISIBILITY_PRIVATE)
            .setPublicVersion(generic).build()
    }

    private fun clean(value: String?, limit: Int = 240): String? = value?.replace(Regex("[\\p{Cc}&&[^\\n\\t]]"), "")
        ?.take(limit)?.takeIf { it.isNotBlank() }

    companion object {
        const val MESSAGES = "mosh_notifications"
        const val WAITING = "mosh_waiting"
        const val FOREGROUND_ID = 1
        private const val MESSAGE_ID = 2
        private const val TAG = "mosh.delivery."
        /** Under [TAG], so [refreshPrivacy] applies the lock screen settings to them too. */
        private const val WOKEN = "${TAG}wake."
        /** Outside [TAG]: a request alert has nothing for the privacy policy to hide. */
        private const val REQUEST_TAG = "mosh.request."
        private const val REVISION = "mosh.deliveryRevision"
        private const val CHAT = "mosh.deliveryChat"
        private const val AUTHOR = "mosh.wakeAuthor"
        private const val TEXT = "mosh.wakeText"

        /** For a process that runs no Mosh, such as one a wake push started. */
        fun standalone(context: Context) = MoshWaitingNotifications(context,
            MoshWaitingPolicy(MoshWaitingPreferences(context))) { MoshAccessState(context).policy.allowed() }

        fun ongoing(context: Context, label: Int = R.string.mosh_waiting_starting): Notification {
            val manager = context.getSystemService(NotificationManager::class.java)
            manager.createNotificationChannel(NotificationChannel(WAITING,
                context.getString(R.string.mosh_waiting_channel), NotificationManager.IMPORTANCE_LOW).apply {
                setSound(null, null); enableVibration(false); setShowBadge(false)
            })
            val open = PendingIntent.getActivity(context, 0, Intent(context, MainActivity::class.java),
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE)
            val stop = PendingIntent.getService(context, 1,
                Intent(context, MoshWaitingService::class.java).setAction(MoshWaitingService.STOP),
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE)
            return Notification.Builder(context, WAITING).setSmallIcon(R.drawable.ic_stat_mosh)
                .setContentTitle("Mosh").setContentText(context.getString(label))
                .setContentIntent(open).setOngoing(true).setOnlyAlertOnce(true)
                .setCategory(Notification.CATEGORY_SERVICE).setVisibility(Notification.VISIBILITY_PUBLIC)
                .addAction(Notification.Action.Builder(null, context.getString(R.string.mosh_waiting_stop), stop).build())
                .build()
        }

        fun integer(value: Any?): Long {
            require(value is Int || value is Long)
            return (value as Number).toLong().also { require(it >= 0) }
        }
    }
}
