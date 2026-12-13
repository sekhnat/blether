package io.github.sekhnat.Blether

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent

/** Debug builds only: a push, as [PushService.onMessage] handles it, for the e2e tests. */
class WakeTestReceiver : BroadcastReceiver() {
  override fun onReceive(context: Context, intent: Intent) {
    PushService.wake(context)
  }
}
