package io.github.sekhnat.Blether

import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import androidx.core.app.NotificationManagerCompat
import androidx.core.app.ServiceCompat

/**
 * "Stay connected in the background" (off by default): a foreground service with a
 * persistent notification, which keeps Blether's process, and so its connection to WeeChat,
 * running while the app is not on screen. Started and updated from Rust (mobile.rs) while
 * connected; "Quit" in its notification ends Blether, "Reconnect" in the "Disconnected" one
 * starts it again.
 */
class ConnectionService : Service() {
  override fun onBind(intent: Intent?): IBinder? = null

  override fun onDestroy() {
    state.destroyed()
    Notifications.serviceStopped()
    super.onDestroy()
  }

  /** Become a foreground service, with the connection notification showing `text`. True if a
   *  stop was asked for meanwhile ([ServiceState.started]). */
  private fun foreground(text: String, level: Int): Boolean {
    Notifications.channels(this)
    val type = if (Build.VERSION.SDK_INT >= 34) ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE else 0
    ServiceCompat.startForeground(this, Notifications.CONNECTION_ID, Notifications.connection(this, text, level), type)
    return state.started()
  }

  /** Connect with no activity (Rust starts Blether's core if it is not running), with the
   *  app's directories Rust left in [Native.bootPrefs]; the service stops if nothing connects. */
  private fun connectInBackground(connect: (String, String, String) -> Boolean) {
    val prefs = Native.bootPrefs(this)
    val config = prefs.getString("config", null)
    val data = prefs.getString("data", null)
    val cache = prefs.getString("cache", null)
    val app = applicationContext
    if (config == null || data == null || cache == null) {
      stop(app)
      return
    }
    Thread {
      Native.init(app)
      if (!connect(config, data, cache)) stop(app)
    }.start()
  }

  override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
    when (intent?.action) {
      // The phone started with "Connect when the phone starts" on.
      ACTION_BOOT -> {
        foreground("Connecting to WeeChat…", Notifications.LEVEL_ON_THE_WAY)
        connectInBackground(Native::bootConnect)
      }
      // The "Disconnected" notification's Reconnect, through [reconnect] (a notification's
      // action may start a foreground service from the background, unlike Blether itself).
      ACTION_RECONNECT -> {
        Notifications.clearProblem(this)
        foreground("Reconnecting to WeeChat…", Notifications.LEVEL_ON_THE_WAY)
        connectInBackground(Native::reconnect)
      }
      // Quit: Rust closes the connection and writes the local history first.
      ACTION_QUIT -> {
        foreground("Quitting…", Notifications.LEVEL_ON_THE_WAY)
        val main = Handler(Looper.getMainLooper())
        Thread {
          try {
            Native.init(applicationContext)
            Native.quit()
          } finally {
            main.post {
              ServiceCompat.stopForeground(this, ServiceCompat.STOP_FOREGROUND_REMOVE)
              stopSelf()
              android.os.Process.killProcess(android.os.Process.myPid())
            }
          }
        }.start()
      }
      else -> {
        val text = intent?.getStringExtra(EXTRA_TEXT) ?: "Connected to WeeChat"
        if (foreground(text, intent?.getIntExtra(EXTRA_LEVEL, Notifications.LEVEL_CONNECTED) ?: Notifications.LEVEL_CONNECTED)) {
          // Stopped before Android started it: in the foreground (as Android requires), then gone.
          ServiceCompat.stopForeground(this, ServiceCompat.STOP_FOREGROUND_REMOVE)
          stopSelf()
        }
      }
    }
    // Not restarted if Android ends the process: the connection lived in it.
    return START_NOT_STICKY
  }

  companion object {
    private const val ACTION_QUIT = "io.github.sekhnat.Blether.QUIT"
    private const val ACTION_BOOT = "io.github.sekhnat.Blether.BOOT"
    private const val ACTION_RECONNECT = "io.github.sekhnat.Blether.RECONNECT"
    private const val EXTRA_TEXT = "text"
    private const val EXTRA_LEVEL = "level"

    private val state = ServiceState()

    /**
     * Start the service, or update its notification while it runs (which also works from the
     * background, where Android refuses to start one). False if Android refused.
     */
    fun start(context: Context, text: String, level: Int): Boolean {
      if (!state.start()) {
        try {
          NotificationManagerCompat.from(context).notify(Notifications.CONNECTION_ID, Notifications.connection(context, text, level))
        } catch (e: SecurityException) {
          // Notifications not allowed: the service runs without a visible text change.
        }
        return true
      }
      val intent = Intent(context, ConnectionService::class.java).putExtra(EXTRA_TEXT, text).putExtra(EXTRA_LEVEL, level)
      return try {
        context.startForegroundService(intent)
        true
      } catch (e: Exception) {
        state.startFailed()
        false
      }
    }

    /** Start the service when the phone has started, to connect (see [BootReceiver]). */
    fun boot(context: Context) {
      val intent = Intent(context, ConnectionService::class.java).setAction(ACTION_BOOT)
      state.starting()
      try {
        context.startForegroundService(intent)
      } catch (e: Exception) {
        state.startFailed()
        // Android refused (it may on some versions): no connection until Blether is opened.
      }
    }

    /** Stop the service; one still starting stops once in the foreground. */
    fun stop(context: Context) {
      if (state.stop()) context.stopService(Intent(context, ConnectionService::class.java))
    }

    fun quitIntent(context: Context): PendingIntent =
      PendingIntent.getService(
        context,
        1,
        Intent(context, ConnectionService::class.java).setAction(ACTION_QUIT),
        PendingIntent.FLAG_IMMUTABLE,
      )

    /** The "Disconnected" notification's Reconnect: a broadcast to [NotificationActions], which
     *  calls [reconnect], so that the start is known to [state] (a stop asked before Android has
     *  started the service then waits, see [ServiceState]). */
    fun reconnectIntent(context: Context): PendingIntent =
      PendingIntent.getBroadcast(
        context,
        2,
        Intent(context, NotificationActions::class.java).setAction(NotificationActions.ACTION_RECONNECT),
        PendingIntent.FLAG_IMMUTABLE,
      )

    /** Start the service to connect again (Reconnect, which Android lets start one from the
     *  background). If Android refuses, the notification says to open Blether. */
    fun reconnect(context: Context) {
      val intent = Intent(context, ConnectionService::class.java).setAction(ACTION_RECONNECT)
      state.starting()
      try {
        context.startForegroundService(intent)
      } catch (e: Exception) {
        state.startFailed()
        Notifications.problem(context, "Could not reconnect", "Android did not let Blether reconnect in the background: open Blether to connect.", reconnect = false)
      }
    }
  }
}
