package io.github.sekhnat.Blether

import android.content.res.Configuration
import android.graphics.Color
import android.os.Bundle
import android.view.View
import android.webkit.WebView
import androidx.activity.OnBackPressedCallback
import androidx.activity.SystemBarStyle
import androidx.activity.enableEdgeToEdge
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat

class MainActivity : TauriActivity() {
  /** Back is handled here ([back]), in every activity, rather than by Wry. */
  override val handleBackNavigation: Boolean = false

  /** The page has something open that Back closes ([setBackWanted]). */
  private var backWanted = false

  /**
   * Back: with something open in the page, the page closes it ([Native.backPressed]);
   * otherwise Blether goes to the background, still running, as with Home. Android's own Back
   * would finish the activity instead (also for a task started from the launcher, on Android
   * 16), ending Blether, so this callback is always on.
   */
  private val back = object : OnBackPressedCallback(true) {
    override fun handleOnBackPressed() {
      if (backWanted) Native.backPressed() else moveTaskToBack(true)
    }
  }

  override fun onCreate(savedInstanceState: Bundle?) {
    // Before Rust starts (in super.onCreate): its startup reads secrets through Native.
    Native.init(this)
    // Android 15 and later always draw the app behind the status and navigation bars. The page
    // is kept clear of them instead: the content view is padded by the bars, the display cutout
    // and the keyboard, so the WebView is exactly the free area (and the message box stays
    // above the keyboard). The bars show the theme's background ([setBars]; Cyber's until the
    // page says), with icons that stand out on it.
    enableEdgeToEdge(barStyle(), barStyle())
    super.onCreate(savedInstanceState)
    val content = findViewById<View>(android.R.id.content)
    content.setBackgroundColor(bars)
    ViewCompat.setOnApplyWindowInsetsListener(content) { view, insets ->
      val free = insets.getInsets(
        WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout() or WindowInsetsCompat.Type.ime(),
      )
      view.setPadding(free.left, free.top, free.right, free.bottom)
      WindowInsetsCompat.CONSUMED
    }
    // In every activity of the process (Blether reopened after a swipe-away gets a new one,
    // whose Back Tauri does not handle).
    onBackPressedDispatcher.addCallback(this, back)
  }

  /** From the page (`system_bars`): the theme's background behind the status and navigation
   *  bars, and whether it is light (dark icons then). Kept for a new activity. */
  fun setBars(color: Int, light: Boolean) {
    runOnUiThread {
      bars = color
      barsLight = light
      enableEdgeToEdge(barStyle(), barStyle())
      findViewById<View>(android.R.id.content).setBackgroundColor(color)
    }
  }

  private fun barStyle() = if (barsLight) SystemBarStyle.light(bars, bars) else SystemBarStyle.dark(bars)

  /** From the page (`set_back_wanted`): whether Back has something to close there. */
  fun setBackWanted(wanted: Boolean) {
    runOnUiThread { backWanted = wanted }
  }

  override fun onWebViewCreate(webView: WebView) {
    // The page scales its text, and the columns around it, by Android's font size itself
    // (`system_font_scale`); the WebView's own text zoom would grow the text alone.
    webView.settings.textZoom = 100
    // An app, not a page: no pinch zoom (the page's viewport says so too).
    webView.settings.setSupportZoom(false)
    webView.settings.builtInZoomControls = false
    webView.settings.displayZoomControls = false
  }

  override fun onConfigurationChanged(newConfig: Configuration) {
    super.onConfigurationChanged(newConfig)
    // fontScale is in the manifest's configChanges: the page follows without a restart.
    Native.fontScaleChanged(newConfig.fontScale)
  }

  override fun onResume() {
    super.onResume()
    // Blether is on screen: the highlights listed in the connection notification are seen,
    // and a connection problem shows in the page itself.
    Notifications.seen(this)
    Notifications.clearProblem(this)
  }

  companion object {
    /** The bars' colour: at first the Cyber theme's darkest background (its top bar). */
    private var bars = Color.rgb(0x05, 0x06, 0x08)
    private var barsLight = false
  }
}
