package io.github.sekhnat.Blether

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent

/**
 * "Connect when the phone starts" (off by default; it needs "Stay connected in the
 * background"): when the phone has started, [ConnectionService] starts Blether's core and
 * connects to the last connection, with no window. Rust keeps the choice in [Native.bootPrefs].
 */
class BootReceiver : BroadcastReceiver() {
  override fun onReceive(context: Context, intent: Intent) {
    if (intent.action != Intent.ACTION_BOOT_COMPLETED) return
    if (!Native.bootPrefs(context).getBoolean("on", false)) return
    ConnectionService.boot(context)
  }
}
