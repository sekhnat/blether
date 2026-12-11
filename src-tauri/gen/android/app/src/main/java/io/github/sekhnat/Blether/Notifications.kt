package io.github.sekhnat.Blether

import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.os.Build
import android.view.View
import android.widget.RemoteViews
import androidx.core.app.NotificationCompat
import androidx.core.content.ContextCompat
import androidx.core.app.NotificationManagerCompat

/**
 * Blether's notifications: highlights and private messages, and the connection kept open.
 * Both are drawn in Cyber's style (res/layout/notif_*.xml) inside Android's own frame; the
 * title and text are also set the usual way, for the lock screen, accessibility and watches.
 */
object Notifications {
  const val MESSAGES = "messages"
  const val CONNECTION = "connection"
  const val CONNECTION_ID = 1
  /** Extra of the intent a message notification opens: the buffer to show. */
  const val EXTRA_BUFFER = "io.github.sekhnat.Blether.BUFFER"

  fun channels(context: Context) {
    if (Build.VERSION.SDK_INT < 26) return
    val manager = context.getSystemService(NotificationManager::class.java)
    manager.createNotificationChannel(
      NotificationChannel(MESSAGES, "Highlights and private messages", NotificationManager.IMPORTANCE_HIGH).apply {
        description = "Messages that mention you, private messages and watched nicks."
      },
    )
    manager.createNotificationChannel(
      NotificationChannel(CONNECTION, "Staying connected", NotificationManager.IMPORTANCE_LOW).apply {
        description = "Shown while Blether keeps the connection to WeeChat open in the background."
        setShowBadge(false)
      },
    )
  }

  /** Opens Blether, at `buffer` if given. */
  fun openApp(context: Context, buffer: Long?, request: Int): PendingIntent {
    val intent = Intent(context, MainActivity::class.java)
      .setFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP)
    if (buffer != null) intent.putExtra(EXTRA_BUFFER, buffer)
    return PendingIntent.getActivity(context, request, intent, PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE)
  }

  /** A highlight or private message; one notification per buffer, replaced by the next. */
  fun message(context: Context, buffer: Long, title: String, body: String) {
    if (!NotificationManagerCompat.from(context).areNotificationsEnabled()) return
    val n = NotificationCompat.Builder(context, MESSAGES)
      .setSmallIcon(R.drawable.ic_stat_blether)
      .setColor(ContextCompat.getColor(context, R.color.cy_pink))
      .setContentTitle(title)
      .setContentText(body)
      .setStyle(NotificationCompat.DecoratedCustomViewStyle())
      .setCustomContentView(panel(context, R.layout.notif_message, title, body))
      .setCustomBigContentView(panel(context, R.layout.notif_message_big, title, body))
      .setCategory(NotificationCompat.CATEGORY_MESSAGE)
      .setPriority(NotificationCompat.PRIORITY_HIGH)
      .setAutoCancel(true)
      .setContentIntent(openApp(context, buffer, buffer.toInt()))
      .build()
    try {
      NotificationManagerCompat.from(context).notify("buffer", buffer.toInt(), n)
    } catch (e: SecurityException) {
      // Notifications not allowed (Android 13+ asks first).
    }
  }

  fun connection(context: Context, text: String): android.app.Notification {
    // The status light: cyan when connected, yellow on the way, pink otherwise.
    val light = when {
      text.startsWith("Connected") -> R.color.cy_cyan
      text.startsWith("Connecting") || text.startsWith("Reconnecting") -> R.color.cy_yellow
      else -> R.color.cy_pink
    }
    val view = panel(context, R.layout.notif_connection, null, text)
    view.setInt(R.id.dot, "setColorFilter", ContextCompat.getColor(context, light))
    return NotificationCompat.Builder(context, CONNECTION)
      .setSmallIcon(R.drawable.ic_stat_blether)
      // A foreground service's notification may be coloured: the whole card goes dark.
      .setColor(ContextCompat.getColor(context, R.color.cy_bg))
      .setColorized(true)
      .setContentTitle("Blether")
      .setContentText(text)
      .setStyle(NotificationCompat.DecoratedCustomViewStyle())
      .setCustomContentView(view)
      .setOngoing(true)
      .setShowWhen(false)
      .setCategory(NotificationCompat.CATEGORY_SERVICE)
      .setContentIntent(openApp(context, null, 0))
      .addAction(0, "Quit", ConnectionService.quitIntent(context))
      .build()
  }

  /** One of the res/layout/notif_*.xml panels, with its title (if it has one) and text. */
  private fun panel(context: Context, layout: Int, title: String?, body: String): RemoteViews {
    val view = RemoteViews(context.packageName, layout)
    if (title != null) view.setTextViewText(R.id.title, title)
    view.setTextViewText(R.id.body, body)
    // A watched nick joining has no text.
    view.setViewVisibility(R.id.body, if (body.isEmpty()) View.GONE else View.VISIBLE)
    return view
  }
}
