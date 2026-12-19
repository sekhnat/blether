package io.github.sekhnat.Blether

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.util.Log
import androidx.core.app.RemoteInput

/**
 * A message notification's Reply and Mark read ([Notifications]), and the "Disconnected" one's
 * Reconnect ([ConnectionService.reconnect]). Reply and Mark read are done by Blether's core in
 * Rust ([Native.reply], [Native.markRead]). Blether may not be running: its library is then
 * loaded, with no connection, and a reply is kept for when the notification is tapped.
 */
class NotificationActions : BroadcastReceiver() {
  override fun onReceive(context: Context, intent: Intent) {
    if (intent.action == ACTION_RECONNECT) {
      ConnectionService.reconnect(context.applicationContext)
      return
    }
    // Null for a notification of an earlier version (a number): its buffer is not known.
    val buffer = intent.getStringExtra(Notifications.EXTRA_BUFFER) ?: return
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
                // Sent: the buffer is read, which removes the notification. Android keeps one
                // replied to until the app updates it, and may then handle the update after the
                // cancel: while that update is still shown, it is cancelled again (for 15 s).
                val posted = Notifications.replied(app, buffer, text)
                Notifications.cancelReplied(app, buffer, posted)
              } else {
                Notifications.notSent(app, buffer, text, why)
              }
            }
          }
          ACTION_MARK_READ -> {
            Native.markRead(buffer)
            Notifications.cancel(app, arrayOf(buffer))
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
    /** The "Disconnected" notification's Reconnect ([ConnectionService.reconnect]). */
    const val ACTION_RECONNECT = "io.github.sekhnat.Blether.RECONNECT_TAPPED"
  }
}
