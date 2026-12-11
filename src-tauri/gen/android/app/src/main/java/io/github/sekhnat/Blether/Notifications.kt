package io.github.sekhnat.Blether

import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.os.Build
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat

/** Blether's notifications: highlights and private messages, and the connection kept open. */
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
      .setContentTitle(title)
      .setContentText(body)
      .setStyle(NotificationCompat.BigTextStyle().bigText(body))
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

  fun connection(context: Context, text: String) =
    NotificationCompat.Builder(context, CONNECTION)
      .setSmallIcon(R.drawable.ic_stat_blether)
      .setContentTitle("Blether")
      .setContentText(text)
      .setOngoing(true)
      .setShowWhen(false)
      .setCategory(NotificationCompat.CATEGORY_SERVICE)
      .setContentIntent(openApp(context, null, 0))
      .addAction(0, "Quit", ConnectionService.quitIntent(context))
      .build()
}
