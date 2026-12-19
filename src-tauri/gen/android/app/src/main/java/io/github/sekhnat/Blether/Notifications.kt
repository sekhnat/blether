package io.github.sekhnat.Blether

import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.graphics.Typeface
import android.net.Uri
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.text.SpannableStringBuilder
import android.text.Spanned
import android.text.style.ForegroundColorSpan
import android.text.style.StyleSpan
import android.util.Log
import android.view.View
import android.widget.RemoteViews
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.app.RemoteInput
import androidx.core.content.ContextCompat

/**
 * Blether's notifications: highlights and private messages, the connection kept open, and
 * problems with that connection. All are drawn in Cyber's style (res/layout/notif_*.xml)
 * inside Android's own frame; the title and text are also set the usual way, for the lock
 * screen, accessibility and watches.
 *
 * A buffer's notification lists its last lines and has Reply and Mark read
 * ([NotificationActions]); it goes once the buffer is read, in Blether or elsewhere (Rust
 * tells, [cancel] and [keepOnly]).
 *
 * Android gives only the connection's notification (a foreground service's) a dark card; with
 * "Show highlights in the connection notification" it also lists the latest highlights, until
 * Blether is opened ([seen]).
 */
object Notifications {
  const val MESSAGES = "messages"
  const val CONNECTION = "connection"
  const val PROBLEMS = "problems"
  const val CONNECTION_ID = 1
  private const val PROBLEM_ID = 2
  private const val OPEN_TO_SEE_ID = 3
  const val CHECKING_ID = 4
  /** Extra of the intents a message notification sends: its buffer's key ([NoticeKeys]). */
  const val EXTRA_BUFFER = "io.github.sekhnat.Blether.BUFFER"
  /** Extra of the intent a notification opens: text for the buffer's message box (a reply
   *  that was not sent). */
  const val EXTRA_TEXT = "io.github.sekhnat.Blether.TEXT"
  /** The reply typed into a notification ([RemoteInput]). */
  const val KEY_REPLY = "reply"

  /** The connection notification's status light: cyan when connected, yellow on the way. */
  const val LEVEL_ON_THE_WAY = 0
  const val LEVEL_CONNECTED = 1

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
    manager.createNotificationChannel(
      NotificationChannel(PROBLEMS, "Connection problems", NotificationManager.IMPORTANCE_DEFAULT).apply {
        description = "When Blether, staying connected in the background, loses the connection to WeeChat."
      },
    )
  }

  /** Each buffer's intents are told apart by this (extras do not count). */
  private fun bufferUri(key: String): Uri = Uri.Builder().scheme("blether").authority("buffer").appendPath(key).build()

  private fun tag(key: String) = "buffer:$key"

  /** Opens Blether, at `buffer` if given, with `text` in its message box if given. */
  fun openApp(context: Context, buffer: String?, text: String? = null): PendingIntent {
    val intent = Intent(context, MainActivity::class.java)
      .setFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP)
    if (buffer != null) intent.putExtra(EXTRA_BUFFER, buffer).setData(bufferUri(buffer))
    if (text != null) intent.putExtra(EXTRA_TEXT, text)
    return PendingIntent.getActivity(context, 0, intent, PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE)
  }

  /** A line of a buffer's notification. */
  private class Line(val nick: String?, val text: String)

  /** What a buffer's notification shows: its title, its last lines, whether it has Reply. */
  private class Chat(var title: String, var reply: Boolean) {
    val lines = ArrayDeque<Line>()
  }

  /** The buffers with a notification (empty again when the process restarts). */
  private val chats = HashMap<String, Chat>()
  private const val LINES = 5
  /** About what the expanded panel's 8 lines hold: older lines are left out past it. */
  private const val LINES_CHARS = 360

  private fun enabled(context: Context) = NotificationManagerCompat.from(context).areNotificationsEnabled()

  private fun post(context: Context, id: Int, tag: String?, n: android.app.Notification) {
    try {
      NotificationManagerCompat.from(context).notify(tag, id, n)
    } catch (e: SecurityException) {
      // Notifications not allowed (Android 13+ asks first).
    }
  }

  /** A highlight or private message: its buffer's notification, with the new line. */
  @Synchronized fun message(context: Context, buffer: String, title: String, body: String, nick: String?, reply: Boolean) {
    if (!enabled(context)) return
    remember(context, buffer, title, body)
    val chat = chats.getOrPut(buffer) { Chat(title, reply) }
    chat.title = title
    chat.reply = chat.reply || reply
    // A watched nick joining has no text: the title says it.
    if (body.isNotEmpty()) {
      chat.lines.addLast(Line(nick, body))
      while (chat.lines.size > LINES) chat.lines.removeFirst()
    }
    show(context, buffer, chat, null, null)
  }

  /**
   * A reply from the notification was sent: it goes. Android keeps a notification replied to
   * from the shade ("lifetime extended") and ignores the app's cancel until the app updates it,
   * so it is posted once more, quietly, with the reply, and then cancelled. Returns the posted
   * notification's `when`, which tells it from a later one ([cancelReplied]).
   */
  @Synchronized fun replied(context: Context, buffer: String, text: String): Long? {
    val chat = chats[buffer]
    val posted = if (chat != null) {
      chat.lines.addLast(Line("you", text))
      show(context, buffer, chat, null, null, quiet = true).`when`
    } else {
      // Its lines went already (Rust saw the buffer read): what is shown, once more.
      repost(context, buffer)
    }
    cancel(context, arrayOf(buffer))
    return posted
  }

  /** Posts a buffer's notification again as it is shown, quietly; returns its `when`. */
  private fun repost(context: Context, buffer: String): Long? {
    val shown = context.getSystemService(NotificationManager::class.java).activeNotifications.firstOrNull { it.tag == tag(buffer) } ?: return null
    val n = shown.notification
    n.flags = n.flags or android.app.Notification.FLAG_ONLY_ALERT_ONCE
    post(context, 0, tag(buffer), n)
    return n.`when`
  }

  /**
   * After [replied]: Android handles a post and a cancel made together in either order, and
   * may drop the update, so the notification replied to (or the update posted there, whose
   * `when` is `posted`) can stay after its cancel. While one from then or before is still
   * shown, it is posted and cancelled again, after 1, 2, 4, 8 and 15 s (the shade may stay open
   * a while; on the main thread, nothing if Blether's process ends). A notification of a newer
   * message for the buffer is from later, and stays.
   */
  fun cancelReplied(context: Context, buffer: String, posted: Long?) {
    if (posted == null) return
    val handler = Handler(Looper.getMainLooper())
    for (delay in longArrayOf(1000, 2000, 4000, 8000, 15000)) {
      handler.postDelayed({
        synchronized(this) {
          val shown = context.getSystemService(NotificationManager::class.java).activeNotifications.firstOrNull { it.tag == tag(buffer) }
          val at = shown?.notification?.`when`
          if (at != null && at <= posted) {
            Log.i("blether", "replied-to notification still shown: posting and cancelling it again")
            repost(context, buffer)
            cancel(context, arrayOf(buffer))
          }
        }
      }, delay)
    }
  }

  /** A reply from the notification could not be sent: said in it, and tapping it opens the
   *  buffer with the text in its message box. */
  @Synchronized fun notSent(context: Context, buffer: String, text: String, why: String) {
    val chat = chats.getOrPut(buffer) { Chat("Blether", true) }
    show(context, buffer, chat, "Not sent: $why", text)
  }

  /** Posts a buffer's notification; returns it. */
  private fun show(context: Context, buffer: String, chat: Chat, note: String?, unsent: String?, quiet: Boolean = note != null): android.app.Notification {
    val newest = note ?: chat.lines.lastOrNull()?.text ?: ""
    val pink = ContextCompat.getColor(context, R.color.cy_pink)
    val builder = NotificationCompat.Builder(context, MESSAGES)
      .setSmallIcon(R.drawable.ic_stat_blether)
      .setColor(pink)
      .setContentTitle(chat.title)
      .setContentText(newest)
      .setStyle(NotificationCompat.DecoratedCustomViewStyle())
      .setCustomContentView(panel(context, R.layout.notif_message, chat.title, newest))
      .setCustomBigContentView(panel(context, R.layout.notif_message_big, chat.title, transcript(context, chat, note)))
      .setCategory(NotificationCompat.CATEGORY_MESSAGE)
      .setPriority(NotificationCompat.PRIORITY_HIGH)
      .setAutoCancel(true)
      // Saying a reply was or was not sent is no new message.
      .setSilent(quiet)
      .setContentIntent(openApp(context, buffer, unsent))
    if (chat.reply) builder.addAction(replyAction(context, buffer))
    builder.addAction(
      NotificationCompat.Action.Builder(0, "Mark read", action(context, NotificationActions.ACTION_MARK_READ, buffer, 1, PendingIntent.FLAG_IMMUTABLE))
        .setSemanticAction(NotificationCompat.Action.SEMANTIC_ACTION_MARK_AS_READ)
        .setShowsUserInterface(false)
        .build(),
    )
    val n = builder.build()
    post(context, 0, tag(buffer), n)
    return n
  }

  /** The buffer's last lines, oldest first, each after its nick (unless the title is that
   *  nick: a private message), as many as the expanded panel holds; then `note`. */
  private fun transcript(context: Context, chat: Chat, note: String?): CharSequence {
    var budget = LINES_CHARS
    val shown = ArrayDeque<Line>()
    for (line in chat.lines.reversed()) {
      if (shown.isNotEmpty() && budget - line.text.length < 0) break
      budget -= line.text.length + (line.nick?.length ?: 0)
      shown.addFirst(line)
    }
    val yellow = ContextCompat.getColor(context, R.color.cy_yellow)
    val out = SpannableStringBuilder()
    for (line in shown) {
      if (out.isNotEmpty()) out.append('\n')
      if (line.nick != null && line.nick != chat.title) {
        val start = out.length
        out.append(line.nick)
        out.setSpan(ForegroundColorSpan(yellow), start, out.length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
        out.setSpan(StyleSpan(Typeface.BOLD), start, out.length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
        out.append("  ")
      }
      out.append(line.text)
    }
    if (note != null) {
      if (out.isNotEmpty()) out.append('\n')
      val start = out.length
      out.append(note)
      out.setSpan(ForegroundColorSpan(ContextCompat.getColor(context, R.color.cy_pink)), start, out.length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
    }
    return out
  }

  /** An intent for [NotificationActions], for `buffer`. */
  private fun action(context: Context, action: String, buffer: String, request: Int, mutability: Int): PendingIntent {
    val intent = Intent(context, NotificationActions::class.java)
      .setAction(action)
      .setData(bufferUri(buffer))
      .putExtra(EXTRA_BUFFER, buffer)
    return PendingIntent.getBroadcast(context, request, intent, PendingIntent.FLAG_UPDATE_CURRENT or mutability)
  }

  private fun replyAction(context: Context, buffer: String): NotificationCompat.Action {
    val input = RemoteInput.Builder(KEY_REPLY).setLabel("Reply").build()
    // The reply is added to the intent, so it must be mutable (Android 12 and later ask).
    val mutable = if (Build.VERSION.SDK_INT >= 31) PendingIntent.FLAG_MUTABLE else 0
    return NotificationCompat.Action.Builder(0, "Reply", action(context, NotificationActions.ACTION_REPLY, buffer, 0, mutable))
      .addRemoteInput(input)
      .setAllowGeneratedReplies(false)
      .setSemanticAction(NotificationCompat.Action.SEMANTIC_ACTION_REPLY)
      .setShowsUserInterface(false)
      .build()
  }

  /** These buffers (keys) were read (or closed): their notifications go. */
  @Synchronized fun cancel(context: Context, buffers: Array<String>) {
    val manager = NotificationManagerCompat.from(context)
    for (b in buffers) {
      manager.cancel(tag(b), 0)
      chats.remove(b)
    }
    if (recent.removeAll { it.buffer in buffers }) refresh(context)
  }

  /** A connection (`profile`) synced and only these of its buffers have anything unread: its
   *  others' notifications go (those of an earlier run too), and those of an earlier version;
   *  other connections' stay ([NoticeKeys.clearedBySync]). */
  @Synchronized fun keepOnly(context: Context, profile: String, buffers: Array<String>) {
    val keep = buffers.toHashSet()
    val shown = context.getSystemService(NotificationManager::class.java).activeNotifications
      .mapNotNull { it.tag?.removePrefix("buffer:")?.takeIf { t -> t != it.tag } }
    cancel(context, (shown + chats.keys).filter { NoticeKeys.clearedBySync(it, profile, keep) }.distinct().toTypedArray())
    if (recent.removeAll { NoticeKeys.clearedBySync(it.buffer, profile, keep) }) refresh(context)
  }

  /** The connection notification's status (the service's text and light), while the service
   *  runs. */
  private var status: Pair<String, Int>? = null

  /** A highlight shown in the connection notification. */
  private class Recent(val buffer: String, val title: String, val body: String)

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
  @Synchronized private fun remember(context: Context, buffer: String, title: String, body: String) {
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
    val (text, level) = status ?: return
    post(context, CONNECTION_ID, null, connection(context, text, level))
  }

  @Synchronized fun connection(context: Context, text: String, level: Int): android.app.Notification {
    status = text to level
    val light = ContextCompat.getColor(
      context,
      when (level) {
        LEVEL_CONNECTED -> R.color.cy_cyan
        LEVEL_ON_THE_WAY -> R.color.cy_yellow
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
      .setContentIntent(openApp(context, null))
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
        big.setOnClickPendingIntent(ROWS[i], openApp(context, r.buffer))
      }
      builder.setCustomBigContentView(big)
    }
    return builder.build()
  }

  /** The background connection failed, or Android would not keep it ("Stay connected in the
   *  background" is on): `title`, why, and Reconnect (unless `reconnect` is false). Gone when Blether connects or is
   *  opened ([clearProblem]). */
  fun problem(context: Context, title: String, text: String, reconnect: Boolean = true) {
    if (!enabled(context)) return
    val n = NotificationCompat.Builder(context, PROBLEMS)
      .setSmallIcon(R.drawable.ic_stat_blether)
      .setColor(ContextCompat.getColor(context, R.color.cy_pink))
      .setContentTitle(title)
      .setContentText(text)
      .setStyle(NotificationCompat.DecoratedCustomViewStyle())
      .setCustomContentView(panel(context, R.layout.notif_message, title, text))
      .setCustomBigContentView(panel(context, R.layout.notif_message_big, title, text))
      .setCategory(NotificationCompat.CATEGORY_ERROR)
      .setAutoCancel(true)
      .setContentIntent(openApp(context, null))
      .apply { if (reconnect) addAction(0, "Reconnect", ConnectionService.reconnectIntent(context)) }
      .build()
    post(context, PROBLEM_ID, null, n)
  }

  /** A push came but Blether cannot connect without asking for the password ([WakeWorker]):
   *  one notification that opens it. */
  fun openToSee(context: Context) {
    if (!enabled(context)) return
    channels(context)
    val title = "New messages in WeeChat"
    val text = "Open Blether to see them"
    val n = NotificationCompat.Builder(context, MESSAGES)
      .setSmallIcon(R.drawable.ic_stat_blether)
      .setColor(ContextCompat.getColor(context, R.color.cy_pink))
      .setContentTitle(title)
      .setContentText(text)
      .setCategory(NotificationCompat.CATEGORY_MESSAGE)
      .setOnlyAlertOnce(true)
      .setAutoCancel(true)
      .setContentIntent(openApp(context, null))
      .build()
    post(context, OPEN_TO_SEE_ID, null, n)
  }

  /** The silent notification of a push's work while it runs, where Android needs one (before
   *  Android 12, [WakeWorker.getForegroundInfo]). */
  fun checking(context: Context): android.app.Notification {
    channels(context)
    return NotificationCompat.Builder(context, CONNECTION)
      .setSmallIcon(R.drawable.ic_stat_blether)
      .setContentTitle("Checking for messages…")
      .setPriority(NotificationCompat.PRIORITY_LOW)
      .setSilent(true)
      .build()
  }

  fun clearProblem(context: Context) {
    NotificationManagerCompat.from(context).cancel(PROBLEM_ID)
  }

  /** One of the res/layout/notif_*.xml panels, with its title (if it has one) and text. */
  private fun panel(context: Context, layout: Int, title: String?, body: CharSequence): RemoteViews {
    val view = RemoteViews(context.packageName, layout)
    if (title != null) view.setTextViewText(R.id.title, title)
    view.setTextViewText(R.id.body, body)
    view.setViewVisibility(R.id.body, if (body.isEmpty()) View.GONE else View.VISIBLE)
    return view
  }
}
