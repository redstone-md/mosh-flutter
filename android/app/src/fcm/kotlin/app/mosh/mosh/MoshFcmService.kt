package app.mosh.mosh

import com.google.firebase.messaging.FirebaseMessagingService
import java.io.IOException
import java.security.GeneralSecurityException
import com.google.firebase.messaging.RemoteMessage

/**
 * Wake pushes through FCM (mosh-wake/README.md, ADR 0055). A call starts Mosh
 * in the background to take the caller's offer, which rings as with background
 * waiting. A message request to the contact address (ADR 0056) starts it the
 * same way to host the address, so the request arrives, is stored and alerts
 * once through background delivery. A message shows the chat's name and text
 * opened from its sealed preview, or "New message", under the lock screen
 * settings. While Mosh is connected its own delivery shows the message, so the
 * push shows nothing; a request push still opens its window then, as the
 * address is hosted over Tor, which a connected phone may not run. Every
 * other push ends in a notification, as FCM expects of high priority.
 */
class MoshFcmService : FirebaseMessagingService() {
    override fun onRegistered(installationId: String) {
        (application as MoshApplication).existingRuntime?.wake?.tokensChanged(installationId)
    }

    override fun onMessageReceived(message: RemoteMessage) {
        val connected = connected()
        val reason = MoshWokenWindow.Reason.starting(message.data["kind"], connected)
        if (reason != null) return MoshWaitingService.wake(this, reason)
        if (connected) return
        // Anything else stands for a message, so no push ends without a notice.
        val shown = opened(message.data["preview"])
        MoshWaitingNotifications.standalone(this).publishWoken(shown?.chat, shown?.title, shown?.author, shown?.text)
    }

    private fun opened(preview: String?): MoshPreviewBook.Shown? {
        if (preview == null) return null
        // An unreadable vault opens nothing: the push stays "New message". Keystore
        // failures surface as RuntimeExceptions too (ProviderException).
        val chats = try { MoshWake.previews(this) }
            catch (_: GeneralSecurityException) { null }
            catch (_: IOException) { null }
            catch (_: RuntimeException) { null } ?: return null
        return MoshPreviewBook.parse(chats)?.open(preview)
    }

    /** Mosh runs with Moss reachable, on screen or waiting in the background. */
    private fun connected(): Boolean {
        val runtime = (application as MoshApplication).existingRuntime ?: return false
        return runtime.engine.dartExecutor.isExecutingDart && runtime.waiting.connected
    }
}
