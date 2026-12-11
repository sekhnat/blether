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
 *
 * Android gives only the connection's notification (a foreground service's) a dark card; with
 * "Show highlights in the connection notification" it also lists the latest highlights, until
 * Blether is opened ([seen]).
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
    remember(context, buffer, title, body)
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

  /** The connection notification's status (the service's text), while the service runs. */
  private var status: String? = null

  /** A highlight shown in the connection notification. */
  private class Recent(val buffer: Long, val title: String, val body: String)

  /** The latest highlights, newest first, at most [RECENT]. */
  private val recent = ArrayDeque<Recent>()
  private const val RECENT = 4
  private val ROWS = intArrayOf(R.id.row0, R.id.row1, R.id.row2, R.id.row3)
  private val ROW_TITLES = intArrayOf(R.id.row0_title, R.id.row1_title, R.id.row2_title, R.id.row3_title)
  private val ROW_BODIES = intArrayOf(R.id.row0_body, R.id.row1_body, R.id.row2_body, R.id.row3_body)

  private fun prefs(context: Context) = context.getSharedPreferences("notifications", Context.MODE_PRIVATE)

  /** "Show highlights in the connection notification" (written by Rust, `android_config`). */
  fun highlightsInService(context: Context, on: Boolean) {
    prefs(context).edit().putBoolean("in_service", on).apply()
    if (!on) seen(context)
  }

  /** A highlight, for the connection notification if it lists them and is showing. */
  @Synchronized private fun remember(context: Context, buffer: Long, title: String, body: String) {
    if (status == null || !prefs(context).getBoolean("in_service", false)) return
    recent.removeAll { it.buffer == buffer }
    recent.addFirst(Recent(buffer, title, body))
    while (recent.size > RECENT) recent.removeLast()
    refresh(context)
  }

  /** Blether is on screen, or the list was turned off: the listed highlights are gone. */
  @Synchronized fun seen(context: Context) {
    if (recent.isEmpty()) return
    recent.clear()
    refresh(context)
  }

  /** The service stopped: its notification is gone. */
  @Synchronized fun serviceStopped() {
    status = null
    recent.clear()
  }

  private fun refresh(context: Context) {
    val text = status ?: return
    try {
      NotificationManagerCompat.from(context).notify(CONNECTION_ID, connection(context, text))
    } catch (e: SecurityException) {
      // Notifications not allowed.
    }
  }

  @Synchronized fun connection(context: Context, text: String): android.app.Notification {
    status = text
    // The status light: cyan when connected, yellow on the way, pink otherwise.
    val light = ContextCompat.getColor(
      context,
      when {
        text.startsWith("Connected") -> R.color.cy_cyan
        text.startsWith("Connecting") || text.startsWith("Reconnecting") -> R.color.cy_yellow
        else -> R.color.cy_pink
      },
    )
    val count = recent.size
    val line = when (count) {
      0 -> text
      1 -> "$text · 1 highlight"
      else -> "$text · $count highlights"
    }
    val view = panel(context, R.layout.notif_connection, null, line)
    view.setInt(R.id.dot, "setColorFilter", light)
    val builder = NotificationCompat.Builder(context, CONNECTION)
      .setSmallIcon(R.drawable.ic_stat_blether)
      // A foreground service's notification may be coloured: the whole card goes dark.
      .setColor(ContextCompat.getColor(context, R.color.cy_bg))
      .setColorized(true)
      .setContentTitle("Blether")
      .setContentText(line)
      .setStyle(NotificationCompat.DecoratedCustomViewStyle())
      .setCustomContentView(view)
      .setOngoing(true)
      .setShowWhen(false)
      .setOnlyAlertOnce(true)
      .setCategory(NotificationCompat.CATEGORY_SERVICE)
      .setContentIntent(openApp(context, null, 0))
      .addAction(0, "Quit", ConnectionService.quitIntent(context))
    if (count > 0) {
      // Expanded: the status, then the highlights; each opens its buffer.
      val big = panel(context, R.layout.notif_connection_big, null, text)
      big.setInt(R.id.dot, "setColorFilter", light)
      for (i in ROWS.indices) {
        val r = recent.elementAtOrNull(i)
        big.setViewVisibility(ROWS[i], if (r == null) View.GONE else View.VISIBLE)
        if (r == null) continue
        big.setTextViewText(ROW_TITLES[i], r.title)
        big.setTextViewText(ROW_BODIES[i], r.body)
        big.setViewVisibility(ROW_BODIES[i], if (r.body.isEmpty()) View.GONE else View.VISIBLE)
        big.setOnClickPendingIntent(ROWS[i], openApp(context, r.buffer, r.buffer.toInt()))
      }
      builder.setCustomBigContentView(big)
    }
    return builder.build()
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
