package io.github.sekhnat.Blether

import android.content.Context
import androidx.work.ForegroundInfo
import androidx.work.Worker
import androidx.work.WorkerParameters

/**
 * A push came ([PushService]): Rust connects briefly with no window (or with the app's core
 * if it runs), notifies what arrived while disconnected, and disconnects again
 * (`mobile.rs`, `wake`). Without a remembered password, one notification asks to open Blether.
 */
class WakeWorker(context: Context, params: WorkerParameters) : Worker(context, params) {
  override fun doWork(): Result {
    val prefs = Native.bootPrefs(applicationContext)
    val config = prefs.getString("config", null)
    val data = prefs.getString("data", null)
    val cache = prefs.getString("cache", null)
    // Blether never ran on this phone: nothing to connect to.
    if (config == null || data == null || cache == null) return Result.success()
    Native.init(applicationContext)
    if (Native.wake(config, data, cache) == Native.WAKE_NEEDS_PASSWORD) Notifications.openToSee(applicationContext)
    return Result.success()
  }

  /** Before Android 12 expedited work runs as a foreground service, with this notification. */
  override fun getForegroundInfo(): ForegroundInfo = ForegroundInfo(Notifications.CHECKING_ID, Notifications.checking(applicationContext))
}
