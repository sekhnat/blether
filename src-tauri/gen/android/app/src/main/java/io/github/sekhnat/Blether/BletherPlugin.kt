package io.github.sekhnat.Blether

import android.Manifest
import android.app.Activity
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import android.util.Log
import android.view.HapticFeedbackConstants
import android.webkit.WebView
import androidx.core.app.ActivityCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.ContextCompat
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin

/**
 * Blether's Android calls that need the activity on screen, made from Rust (src-tauri/src/
 * mobile.rs), never from the page. Those that must also work in the background are in [Native].
 */
@InvokeArg
class BackArgs {
  var wanted: Boolean = false
}

@TauriPlugin
class BletherPlugin(private val first: Activity) : Plugin(first) {
  /** The buffer of a notification the user tapped, and text for its message box (a reply
   *  that was not sent), until Rust takes them ([takeOpenRequest]). */
  @Volatile private var openRequest: Pair<Long, String?>? = null

  /** The activity of the page that called (Blether may have been reopened in a new one). */
  private fun activityOf(invoke: Invoke): Activity = invoke.activity ?: first

  override fun load(webView: WebView) {
    Notifications.channels(first)
    take(first.intent)
  }

  override fun onNewIntent(intent: Intent) {
    take(intent)
  }

  /** A notification's intent: remember its buffer (once). */
  private fun take(intent: Intent?) {
    if (intent?.hasExtra(Notifications.EXTRA_BUFFER) != true) return
    val buffer = intent.getLongExtra(Notifications.EXTRA_BUFFER, 0)
    openRequest = buffer to intent.getStringExtra(Notifications.EXTRA_TEXT)
    intent.removeExtra(Notifications.EXTRA_BUFFER)
    intent.removeExtra(Notifications.EXTRA_TEXT)
    Log.i("blether", "notification tapped: buffer $buffer")
  }

  /** The buffer to show because a notification was tapped, once. */
  @Command
  fun takeOpenRequest(invoke: Invoke) {
    // A reopened activity's first intent (from a notification) has not reached onNewIntent.
    take(activityOf(invoke).intent)
    val request = openRequest
    openRequest = null
    invoke.resolve(JSObject().put("buffer", request?.first).put("text", request?.second))
  }

  /** Whether notifications may be shown; asks once (Android 13+) when they may not. */
  @Command
  fun requestNotifications(invoke: Invoke) {
    val activity = activityOf(invoke)
    val granted = NotificationManagerCompat.from(activity).areNotificationsEnabled()
    if (!granted && Build.VERSION.SDK_INT >= 33 &&
      ContextCompat.checkSelfPermission(activity, Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
    ) {
      ActivityCompat.requestPermissions(activity, arrayOf(Manifest.permission.POST_NOTIFICATIONS), 1)
    }
    invoke.resolve(JSObject().put("granted", granted))
  }

  /** A menu opened with a long press: the vibration Android gives its own long presses
   *  (following the system's haptics setting; no permission needed). */
  @Command
  fun haptic(invoke: Invoke) {
    val activity = activityOf(invoke)
    activity.runOnUiThread {
      activity.window.decorView.performHapticFeedback(HapticFeedbackConstants.LONG_PRESS)
    }
    invoke.resolve()
  }

  /** Whether Back has something to close in the page ([MainActivity.setBackWanted]). */
  @Command
  fun setBackWanted(invoke: Invoke) {
    val args = invoke.parseArgs(BackArgs::class.java)
    (activityOf(invoke) as? MainActivity)?.setBackWanted(args.wanted)
    invoke.resolve()
  }

  /** Back with nothing left to close: leave Blether as Home does, keeping it running. */
  @Command
  fun moveTaskToBack(invoke: Invoke) {
    activityOf(invoke).moveTaskToBack(true)
    invoke.resolve()
  }
}
