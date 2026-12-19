package io.github.sekhnat.Blether

import android.Manifest
import android.app.Activity
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.provider.OpenableColumns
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
import app.tauri.plugin.JSArray
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import java.io.File
import org.unifiedpush.android.connector.UnifiedPush

/**
 * Blether's Android calls that need the activity on screen, made from Rust (src-tauri/src/
 * mobile.rs), never from the page. Those that must also work in the background are in [Native].
 */
@InvokeArg
class PushRegisterArgs {
  var distributor: String = ""
}

@InvokeArg
class PushConfiguredArgs {
  var id: String = ""
  var endpoint: String = ""
}

@InvokeArg
class BackArgs {
  var wanted: Boolean = false
}

@InvokeArg
class BarsArgs {
  /** `#rrggbb`. */
  var color: String = "#050608"
  var light: Boolean = false
}

/** Upload's limit (up1::MAX_BYTES): a shared file is copied up to one byte past it. */
private const val SHARE_LIMIT = 50_000_000L

@TauriPlugin
class BletherPlugin(private val first: Activity) : Plugin(first) {
  /** The buffer of a notification the user tapped, and text for its message box (a reply
   *  that was not sent), until Rust takes them ([takeOpenRequest]). */
  @Volatile private var openRequest: Pair<String, String?>? = null

  /** Text or a file shared into Blether from another app (Share → Blether), until Rust takes
   *  it ([takeShareRequest]). */
  @Volatile private var shareRequest: Share? = null

  private class Share(val text: String?, val uri: Uri?)

  /** The activity of the page that called (Blether may have been reopened in a new one). */
  private fun activityOf(invoke: Invoke): Activity = invoke.activity ?: first

  override fun load(webView: WebView) {
    Notifications.channels(first)
    take(first.intent)
  }

  override fun onNewIntent(intent: Intent) {
    take(intent)
  }

  /** A notification's intent: remember its buffer (once). A share: remember what was shared. */
  private fun take(intent: Intent?) {
    if (intent?.action == Intent.ACTION_SEND) {
      @Suppress("DEPRECATION")
      val uri = if (Build.VERSION.SDK_INT >= 33) intent.getParcelableExtra(Intent.EXTRA_STREAM, Uri::class.java)
      else intent.getParcelableExtra(Intent.EXTRA_STREAM) as? Uri
      val text = intent.getStringExtra(Intent.EXTRA_TEXT)
      if (uri != null || !text.isNullOrBlank()) shareRequest = Share(if (uri == null) text else null, uri)
      // Taken once: a reopened activity keeps its intent.
      intent.action = Intent.ACTION_MAIN
      intent.removeExtra(Intent.EXTRA_STREAM)
      intent.removeExtra(Intent.EXTRA_TEXT)
      Log.i("blether", "shared into Blether: ${if (uri != null) "a file" else "text"}")
      return
    }
    if (intent?.hasExtra(Notifications.EXTRA_BUFFER) != true) return
    // A notification of an earlier version (a number) opens Blether where it was.
    val buffer = intent.getStringExtra(Notifications.EXTRA_BUFFER)
    if (buffer != null) openRequest = buffer to intent.getStringExtra(Notifications.EXTRA_TEXT)
    intent.removeExtra(Notifications.EXTRA_BUFFER)
    intent.removeExtra(Notifications.EXTRA_TEXT)
    Log.i("blether", "notification tapped: buffer $buffer")
  }

  /** The buffer to show because a notification was tapped, once. */
  @Command
  fun takeOpenRequest(invoke: Invoke) {
    // A reopened activity's first intent (from a notification) has not reached onNewIntent.
    take(activityOf(invoke).intent)
    // Shut: kept until the lock opens (MainActivity.unlock).
    if ((activityOf(invoke) as? MainActivity)?.locked == true) return invoke.resolve(JSObject())
    val request = openRequest
    openRequest = null
    invoke.resolve(JSObject().put("buffer", request?.first).put("text", request?.second))
  }

  /** What was shared into Blether, once: its text, or a copy of its file in the cache (read
   *  now, as the permission to read a shared file lasts only as long as the activity). The copy
   *  stops just past the upload limit; Rust refuses a file that big. */
  @Command
  fun takeShareRequest(invoke: Invoke) {
    take(activityOf(invoke).intent)
    if ((activityOf(invoke) as? MainActivity)?.locked == true) return invoke.resolve(JSObject())
    val share = shareRequest
    shareRequest = null
    val uri = share?.uri
    if (uri == null) {
      invoke.resolve(JSObject().put("text", share?.text))
      return
    }
    val context = activityOf(invoke).applicationContext
    Thread {
      try {
        val dir = File(context.cacheDir, "shared").apply { deleteRecursively(); mkdirs() }
        val file = File(dir, sharedName(context, uri))
        context.contentResolver.openInputStream(uri).use { input ->
          requireNotNull(input) { "nothing to read" }
          file.outputStream().use { out ->
            val buf = ByteArray(64 * 1024)
            var total = 0L
            while (total <= SHARE_LIMIT) {
              val n = input.read(buf)
              if (n < 0) break
              out.write(buf, 0, n)
              total += n
            }
          }
        }
        invoke.resolve(JSObject().put("path", file.absolutePath))
      } catch (e: Exception) {
        Log.w("blether", "reading a shared file: $e")
        invoke.reject("The shared file could not be read.")
      }
    }.start()
  }

  /** A shared file's name, as its app gives it (a safe file name: no folders). */
  private fun sharedName(context: Context, uri: Uri): String {
    val name = try {
      context.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use {
        if (it.moveToFirst()) it.getString(0) else null
      }
    } catch (e: Exception) {
      null
    }
    return name?.substringAfterLast('/')?.takeIf { it.isNotBlank() && it != "." && it != ".." } ?: "shared"
  }

  /** Whether the app lock can be turned on: the phone has a screen lock. */
  @Command
  fun appLockAvailable(invoke: Invoke) {
    val activity = activityOf(invoke) as? MainActivity
    invoke.resolve(JSObject().put("available", activity?.canLock() == true))
  }

  /** Push notifications (A1, [PushService]): the distributors installed (package and name),
   *  the one used, its address for Blether, the trigger set up in WeeChat, the last push. */
  @Command
  fun pushState(invoke: Invoke) {
    val context = activityOf(invoke).applicationContext
    val pm = context.packageManager
    val distributors = JSArray()
    for (pkg in UnifiedPush.getDistributors(context)) {
      val name = try {
        pm.getApplicationLabel(pm.getApplicationInfo(pkg, 0)).toString()
      } catch (e: PackageManager.NameNotFoundException) {
        pkg
      }
      distributors.put(JSObject().put("id", pkg).put("name", name))
    }
    val p = PushService.prefs(context)
    val result = JSObject()
      .put("distributors", distributors)
      .put("distributor", UnifiedPush.getAckDistributor(context))
      .put("endpoint", p.getString("endpoint", null))
      .put("id", p.getString("id", null))
      .put("configured", p.getString("configured", null))
      .put("failed", p.getString("failed", null))
    if (p.contains("last_push")) result.put("last_push", p.getLong("last_push", 0))
    invoke.resolve(result)
  }

  /** Use a distributor; its address comes shortly ([PushService.onNewEndpoint]). */
  @Command
  fun pushRegister(invoke: Invoke) {
    val args = invoke.parseArgs(PushRegisterArgs::class.java)
    val context = activityOf(invoke).applicationContext
    PushService.prefs(context).edit().remove("failed").apply()
    UnifiedPush.saveDistributor(context, args.distributor)
    UnifiedPush.register(context, messageForDistributor = "Blether: new messages in WeeChat")
    invoke.resolve()
  }

  /** WeeChat's trigger was set up (Rust, `push_setup`): its id and the address it pings. */
  @Command
  fun pushConfigured(invoke: Invoke) {
    val args = invoke.parseArgs(PushConfiguredArgs::class.java)
    PushService.prefs(activityOf(invoke)).edit().putString("id", args.id).putString("configured", args.endpoint).apply()
    invoke.resolve()
  }

  /** Push off: the distributor forgets Blether. */
  @Command
  fun pushUnregister(invoke: Invoke) {
    val context = activityOf(invoke).applicationContext
    UnifiedPush.unregister(context)
    UnifiedPush.removeDistributor(context)
    PushService.prefs(context).edit().remove("endpoint").remove("configured").remove("last_push").remove("failed").apply()
    invoke.resolve()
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

  /** The theme's background behind the system bars ([MainActivity.setBars]). */
  @Command
  fun setBars(invoke: Invoke) {
    val args = invoke.parseArgs(BarsArgs::class.java)
    val color = try {
      android.graphics.Color.parseColor(args.color)
    } catch (e: IllegalArgumentException) {
      invoke.reject("not a colour: ${args.color}")
      return
    }
    (activityOf(invoke) as? MainActivity)?.setBars(color, args.light)
    invoke.resolve()
  }

  /** Back with nothing left to close: leave Blether as Home does, keeping it running. */
  @Command
  fun moveTaskToBack(invoke: Invoke) {
    activityOf(invoke).moveTaskToBack(true)
    invoke.resolve()
  }
}
