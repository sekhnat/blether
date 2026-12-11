package io.github.sekhnat.Blether

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.util.Log
import androidx.core.app.RemoteInput

/**
 * A message notification's Reply and Mark read ([Notifications]), done by Blether's core in
 * Rust ([Native.reply], [Native.markRead]). Blether may not be running: its library is then
 * loaded, with no connection, and a reply is kept for when the notification is tapped.
 */
class NotificationActions : BroadcastReceiver() {
  override fun onReceive(context: Context, intent: Intent) {
    val buffer = intent.getLongExtra(Notifications.EXTRA_BUFFER, 0)
    val app = context.applicationContext
    // Sending waits for the relay: off the main thread, which Android allows about 10 s.
    val pending = goAsync()
    Thread {
      try {
        Native.init(app)
        when (intent.action) {
          ACTION_REPLY -> {
            val text = RemoteInput.getResultsFromIntent(intent)?.getCharSequence(Notifications.KEY_REPLY)?.toString()?.trim()
            if (!text.isNullOrEmpty()) {
              val why = Native.reply(buffer, text)
              if (why == null) {
                // Sent: the buffer is read, which removes the notification. Android handles the
                // update that ends its "replied" state after a cancel sent with it, so once more.
                Notifications.replied(app, buffer, text)
                Thread.sleep(1000)
                Notifications.cancel(app, longArrayOf(buffer))
              } else {
                Notifications.notSent(app, buffer, text, why)
              }
            }
          }
          ACTION_MARK_READ -> {
            Native.markRead(buffer)
            Notifications.cancel(app, longArrayOf(buffer))
          }
        }
      } catch (e: Exception) {
        Log.w("blether", "notification action: $e")
      } finally {
        pending.finish()
      }
    }.start()
  }

  companion object {
    const val ACTION_REPLY = "io.github.sekhnat.Blether.REPLY"
    const val ACTION_MARK_READ = "io.github.sekhnat.Blether.MARK_READ"
  }
}
