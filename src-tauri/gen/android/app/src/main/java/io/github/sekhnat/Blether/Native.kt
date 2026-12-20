package io.github.sekhnat.Blether

import android.content.Context
import android.net.ConnectivityManager
import android.net.Network

/**
 * The JNI bridge with Rust (src-tauri/src/mobile.rs, `bridge`), both ways, from any thread and
 * also while Blether runs in the background with no activity (swiped away from Recents, the
 * connection kept by [ConnectionService]): unlike the plugin's calls, these use the
 * application's context.
 *
 * [register] binds the `external fun`s below and checks that Rust finds every `@JvmStatic fun`
 * it calls: a mismatch is logged as "bridge: …" when Blether starts. Change a name or a
 * signature here and in mobile.rs together.
 */
object Native {
  private lateinit var context: Context

  @Synchronized fun init(context: Context) {
    if (this::context.isInitialized) return
    this.context = context.applicationContext
    System.loadLibrary("blether_lib")
    register()
    watchNetwork()
  }

  @JvmStatic private external fun register()

  /** The phone moved to another network, or has one again after none: for Rust to reconnect
   *  now instead of noticing the old connection is dead a minute later. */
  @JvmStatic private external fun networkChanged()

  private var network: Network? = null
  private var lost = false

  private fun watchNetwork() {
    val connectivity = context.getSystemService(ConnectivityManager::class.java) ?: return
    connectivity.registerDefaultNetworkCallback(object : ConnectivityManager.NetworkCallback() {
      override fun onAvailable(n: Network) {
        // The first call reports the network there already is.
        val changed = lost || (network != null && network != n)
        network = n
        lost = false
        if (changed) networkChanged()
      }

      override fun onLost(n: Network) {
        if (n == network) lost = true
      }
    })
  }

  /** Back with something open in the page (MainActivity): the page closes it. */
  @JvmStatic external fun backPressed()

  /** The app lock was opened (MainActivity): what waited for it is taken (Rust). */
  @JvmStatic external fun unlocked()

  /** Connect when the phone starts ([BootReceiver]): start Blether's core and connect, with
   *  no activity; false if nothing connects. */
  @JvmStatic external fun bootConnect(config: String, data: String, cache: String): Boolean

  /** The "Disconnected" notification's Reconnect; false if nothing connects. */
  @JvmStatic external fun reconnect(config: String, data: String, cache: String): Boolean

  /** A push woke Blether ([WakeWorker]): connect briefly, notify what arrived, disconnect.
   *  [WAKE_NEEDS_PASSWORD] if nothing can connect without a password prompt. */
  @JvmStatic external fun wake(config: String, data: String, cache: String): Int

  const val WAKE_NEEDS_PASSWORD = 1

  /** The push distributor gave a new address ([PushService]): WeeChat's trigger is set up
   *  with it if Blether is connected; false if it is not. Not on the main thread. */
  @JvmStatic external fun pushEndpointChanged(id: String, endpoint: String): Boolean

  /** Quit: close the connection and write the local history, before the process ends. */
  @JvmStatic external fun quit()

  /** A reply typed into a notification: null if it was sent, else why not. */
  @JvmStatic external fun reply(buffer: String, text: String): String?

  /** A notification's Mark read. */
  @JvmStatic external fun markRead(buffer: String)

  /** Android's font size changed (MainActivity). */
  @JvmStatic external fun fontScaleChanged(scale: Float)

  // Called from Rust.

  /** "Show highlights in the connection notification", from Rust (`android_config`). */
  @JvmStatic fun serviceHighlights(on: Boolean) = Notifications.highlightsInService(context, on)

  @JvmStatic fun notifyMessage(buffer: String, title: String, body: String, nick: String?, reply: Boolean) =
    Notifications.message(context, buffer, title, body, nick, reply)

  /** These buffers were read: their notifications go. */
  @JvmStatic fun cancelMessages(buffers: Array<String>) = Notifications.cancel(context, buffers)

  /** A connection's WeeChat synced: only these of its buffers have anything unread. */
  @JvmStatic fun keepMessages(profile: String, buffers: Array<String>) = Notifications.keepOnly(context, profile, buffers)

  /** Start the background service, or update its notification (`level`: its status light);
   *  false if Android refused. */
  @JvmStatic fun serviceStart(text: String, level: Int): Boolean = ConnectionService.start(context, text, level)

  @JvmStatic fun serviceStop() = ConnectionService.stop(context)

  @JvmStatic fun problem(title: String, text: String) = Notifications.problem(context, title, text)

  @JvmStatic fun clearProblem() = Notifications.clearProblem(context)

  /** Android's font size (1 = default). */
  @JvmStatic fun fontScale(): Float = context.resources.configuration.fontScale

  /** Connect when the phone starts ([BootReceiver]) and Reconnect: whether to connect on
   *  boot, and the app's directories as Tauri gives them (both start Blether before Tauri).
   *  Written by Rust. */
  fun bootPrefs(context: Context) = context.getSharedPreferences("boot", Context.MODE_PRIVATE)

  @JvmStatic fun bootConfig(on: Boolean, config: String, data: String, cache: String) {
    bootPrefs(context).edit().putBoolean("on", on).putString("config", config).putString("data", data).putString("cache", cache).apply()
  }

  /** The app lock (MainActivity): after how many seconds off screen Blether locks, -1 for
   *  never. Written by Rust (Settings → Connection → Lock Blether); read before Rust starts. */
  fun lockPrefs(context: Context) = context.getSharedPreferences("lock", Context.MODE_PRIVATE)

  @JvmStatic fun appLock(after: Int) {
    lockPrefs(context).edit().putInt("after", after).apply()
    MainActivity.lockChanged()
  }

  /** Push notifications on or off (Settings → Notifications; off by default): off, a push is
   *  ignored ([PushService.wake]). Written by Rust. */
  @JvmStatic fun pushEnabled(on: Boolean) {
    PushService.prefs(context).edit().putBoolean("enabled", on).apply()
  }

  /** "id endpoint" when the distributor's address has not reached every connection's WeeChat
   *  yet (it changed while some were not connected: [PushService.onNewEndpoint]), else null.
   *  Rust sets the trigger up as each connects, then calls [pushConfigured]. */
  @JvmStatic fun pushPending(): String? {
    val p = PushService.prefs(context)
    val id = p.getString("id", null)
    val endpoint = p.getString("endpoint", null)
    val configured = p.getString("configured", null)
    val pending = p.getBoolean("enabled", false) && id != null && endpoint != null && configured != null && configured != endpoint
    return if (pending) "$id $endpoint" else null
  }

  /** Every connection's WeeChat pings [endpoint]. */
  @JvmStatic fun pushConfigured(endpoint: String) {
    PushService.prefs(context).edit().putString("configured", endpoint).apply()
  }

  @JvmStatic fun secretGet(account: String): String? = Secrets.get(context, account)

  @JvmStatic fun secretSet(account: String, value: String): Boolean =
    try {
      Secrets.set(context, account, value)
      true
    } catch (e: Exception) {
      false
    }

  @JvmStatic fun secretDelete(account: String) = Secrets.delete(context, account)
}
