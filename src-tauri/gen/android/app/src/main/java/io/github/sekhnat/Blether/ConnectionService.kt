package io.github.sekhnat.Blether

import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import androidx.core.app.NotificationManagerCompat
import androidx.core.app.ServiceCompat

/**
 * "Stay connected in the background" (off by default): a foreground service with a
 * persistent notification, which keeps Blether's process, and so its connection to WeeChat,
 * running while the app is not on screen. Started and updated from Rust (mobile.rs) while
 * connected; "Quit" in its notification ends Blether.
 */
class ConnectionService : Service() {
  override fun onBind(intent: Intent?): IBinder? = null

  override fun onDestroy() {
    running = false
    super.onDestroy()
  }

  override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
    if (intent?.action == ACTION_QUIT) {
      ServiceCompat.stopForeground(this, ServiceCompat.STOP_FOREGROUND_REMOVE)
      stopSelf()
      android.os.Process.killProcess(android.os.Process.myPid())
      return START_NOT_STICKY
    }
    Notifications.channels(this)
    val text = intent?.getStringExtra(EXTRA_TEXT) ?: "Connected to WeeChat"
    val type = if (Build.VERSION.SDK_INT >= 34) ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE else 0
    ServiceCompat.startForeground(this, Notifications.CONNECTION_ID, Notifications.connection(this, text), type)
    running = true
    // Not restarted if Android ends the process: the connection lived in it.
    return START_NOT_STICKY
  }

  companion object {
    private const val ACTION_QUIT = "io.github.sekhnat.Blether.QUIT"
    private const val EXTRA_TEXT = "text"

    @Volatile private var running = false

    /**
     * Start the service, or update its notification while it runs (which also works from the
     * background, where Android refuses to start one). False if Android refused.
     */
    fun start(context: Context, text: String): Boolean {
      if (running) {
        try {
          NotificationManagerCompat.from(context).notify(Notifications.CONNECTION_ID, Notifications.connection(context, text))
        } catch (e: SecurityException) {
          // Notifications not allowed: the service runs without a visible text change.
        }
        return true
      }
      val intent = Intent(context, ConnectionService::class.java).putExtra(EXTRA_TEXT, text)
      return try {
        if (Build.VERSION.SDK_INT >= 26) context.startForegroundService(intent) else context.startService(intent)
        true
      } catch (e: Exception) {
        false
      }
    }

    fun stop(context: Context) {
      context.stopService(Intent(context, ConnectionService::class.java))
    }

    fun quitIntent(context: Context): PendingIntent =
      PendingIntent.getService(
        context,
        1,
        Intent(context, ConnectionService::class.java).setAction(ACTION_QUIT),
        PendingIntent.FLAG_IMMUTABLE,
      )
  }
}
