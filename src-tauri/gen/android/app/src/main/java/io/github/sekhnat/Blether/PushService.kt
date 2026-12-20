package io.github.sekhnat.Blether

import android.content.Context
import android.util.Log
import androidx.work.ExistingWorkPolicy
import androidx.work.OneTimeWorkRequest
import androidx.work.OutOfQuotaPolicy
import androidx.work.WorkManager
import org.unifiedpush.android.connector.FailedReason
import org.unifiedpush.android.connector.PushService as UnifiedPushService
import org.unifiedpush.android.connector.data.PushEndpoint
import org.unifiedpush.android.connector.data.PushMessage

/**
 * Push notifications without a constant connection (A1), through UnifiedPush (ntfy, for
 * example). WeeChat's trigger (set up from Settings → Notifications) posts a fixed "wake" on
 * each highlight or private message; the push carries no text. A push starts [WakeWorker],
 * which connects briefly and notifies what arrived.
 *
 * What is kept ([prefs]): `endpoint`, the address the distributor gave; `id`, this device's
 * trigger (`blether_push_<id>`) and `configured`, the address WeeChat's trigger pings;
 * `last_push`, when the last push came (shown in Settings, for "Send test").
 */
class PushService : UnifiedPushService() {
  override fun onNewEndpoint(endpoint: PushEndpoint, instance: String) {
    val url = endpoint.url
    val p = prefs(this)
    p.edit().putString("endpoint", url).apply()
    val id = p.getString("id", null)
    val configured = p.getString("configured", null)
    Log.i(TAG, "new push address")
    if (id == null || configured == null || configured == url) return
    // WeeChat still pings the old one: set it up again in every WeeChat connected. Kept as
    // configured only once every connection open has it; the others get it as they connect
    // ([Native.pushPending]).
    val app = applicationContext
    Thread {
      Native.init(app)
      if (Native.pushEndpointChanged(id, url)) prefs(app).edit().putString("configured", url).apply()
    }.start()
  }

  override fun onMessage(message: PushMessage, instance: String) {
    Log.i(TAG, "push received")
    prefs(this).edit().putLong("last_push", System.currentTimeMillis()).apply()
    wake(this)
  }

  override fun onRegistrationFailed(reason: FailedReason, instance: String) {
    Log.w(TAG, "push registration failed: $reason")
    prefs(this).edit().putString("failed", reason.name).apply()
  }

  override fun onUnregistered(instance: String) {
    Log.i(TAG, "push unregistered")
    prefs(this).edit().remove("endpoint").remove("configured").apply()
  }

  companion object {
    private const val TAG = "blether"

    fun prefs(context: Context) = context.getSharedPreferences("push", Context.MODE_PRIVATE)

    /** Run [WakeWorker] now, as expedited work, which Android allows from the background. A
     *  push while one runs is handled after it, so none is lost. Nothing while push
     *  notifications are off (the default). */
    fun wake(context: Context) {
      if (!prefs(context).getBoolean("enabled", false)) {
        Log.i(TAG, "push ignored: push notifications are off")
        return
      }
      val work = OneTimeWorkRequest.Builder(WakeWorker::class.java).setExpedited(OutOfQuotaPolicy.RUN_AS_NON_EXPEDITED_WORK_REQUEST).build()
      WorkManager.getInstance(context).enqueueUniqueWork("wake", ExistingWorkPolicy.APPEND_OR_REPLACE, work)
    }
  }
}
