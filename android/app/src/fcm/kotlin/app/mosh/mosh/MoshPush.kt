package app.mosh.mosh

import android.content.Context
import com.google.android.gms.common.ConnectionResult
import com.google.android.gms.common.GoogleApiAvailability
import com.google.firebase.installations.FirebaseInstallations
import com.google.firebase.messaging.FirebaseMessaging

/**
 * The push service this build is woken through: Firebase Cloud Messaging
 * (ADR 0055), which reaches this phone by its Firebase installation id once
 * it is registered. The id is null on a phone without Google Play services,
 * or until registration succeeds; [MoshFcmService] says when it changes.
 */
internal object MoshPush {
    const val wakeable = true

    /** Whether FCM can reach this phone: not without Google Play services,
     * which the same build also installs on. */
    fun reachesPhone(context: Context) =
        GoogleApiAvailability.getInstance().isGooglePlayServicesAvailable(context) == ConnectionResult.SUCCESS

    fun token(done: (String?) -> Unit) {
        try {
            FirebaseMessaging.getInstance().register().addOnCompleteListener { registered ->
                if (!registered.isSuccessful) return@addOnCompleteListener done(null)
                FirebaseInstallations.getInstance().id.addOnCompleteListener { id ->
                    done(if (id.isSuccessful) id.result else null)
                }
            }
        } catch (_: IllegalStateException) {
            // Firebase did not start: the build has no project settings.
            done(null)
        }
    }
}
