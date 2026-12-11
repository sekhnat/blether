package io.github.sekhnat.Blether

import android.content.Context
import android.net.ConnectivityManager
import android.net.Network

/**
 * Calls Rust makes from any thread, also while Blether runs in the background with no activity
 * (swiped away from Recents, the connection kept by [ConnectionService]): unlike the plugin's,
 * these use the application's context. Registered with Rust before the app starts
 * (`Java_io_github_sekhnat_Blether_Native_register` in src-tauri/src/mobile.rs).
 */
object Native {
  private lateinit var context: Context

  fun init(context: Context) {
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

  /** Back in an activity Tauri's app plugin does not handle (MainActivity): for the page. */
  @JvmStatic external fun backPressed()

  private var activities = 0

  /** How many activities this process has created, this one included. */
  fun activityCreated(): Int = ++activities

  @JvmStatic fun notifyMessage(buffer: Long, title: String, body: String) = Notifications.message(context, buffer, title, body)

  /** Start the background service, or update its notification; false if Android refused. */
  @JvmStatic fun serviceStart(text: String): Boolean = ConnectionService.start(context, text)

  @JvmStatic fun serviceStop() = ConnectionService.stop(context)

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
