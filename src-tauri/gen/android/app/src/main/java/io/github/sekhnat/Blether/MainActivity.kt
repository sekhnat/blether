package io.github.sekhnat.Blether

import android.content.Intent
import android.content.res.Configuration
import android.graphics.Color
import android.os.Build
import android.os.Bundle
import android.os.SystemClock
import android.util.Log
import android.util.TypedValue
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.WindowManager
import android.webkit.WebView
import android.widget.Button
import android.widget.LinearLayout
import android.widget.TextView
import androidx.activity.OnBackPressedCallback
import androidx.activity.SystemBarStyle
import androidx.activity.enableEdgeToEdge
import androidx.biometric.BiometricManager
import androidx.biometric.BiometricPrompt
import androidx.core.content.ContextCompat
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import java.lang.ref.WeakReference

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
    current = WeakReference(this)
    applyRecents()
  }

  // ---- The app lock (Settings → Connection → Lock Blether) ----

  /** The cover over the page while Blether is locked ([lock]). */
  private var cover: View? = null

  /** Shut: the page is covered, and notifications tapped or shares wait ([BletherPlugin]). */
  val locked: Boolean get() = cover != null

  private fun lockAfter() = Native.lockPrefs(this).getInt("after", -1)

  /** Fingerprint or face, or the phone's PIN, pattern or password. */
  private val authenticators =
    if (Build.VERSION.SDK_INT >= 30) BiometricManager.Authenticators.BIOMETRIC_WEAK or BiometricManager.Authenticators.DEVICE_CREDENTIAL
    else BiometricManager.Authenticators.BIOMETRIC_WEAK

  /** Whether the phone can unlock Blether: it has a screen lock. */
  fun canLock(): Boolean =
    if (Build.VERSION.SDK_INT >= 30) BiometricManager.from(this).canAuthenticate(authenticators) == BiometricManager.BIOMETRIC_SUCCESS
    else getSystemService(android.app.KeyguardManager::class.java).isDeviceSecure

  /** Back on screen: locked if it was off screen as long as the setting says (or Blether just
   *  started). Not after a pause alone (the shade, a permission dialog). */
  private fun maybeLock() {
    val after = lockAfter()
    val since = stoppedAt
    stoppedAt = -1
    if (after < 0 || locked || since < 0) return
    if (SystemClock.elapsedRealtime() - since >= after * 1000L) lock()
  }

  private fun lock() {
    if (!canLock()) {
      // No screen lock any more: Blether would stay shut for good.
      Log.w("blether", "app lock: the phone has no screen lock; not locking")
      return
    }
    val dp = { v: Float -> TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_DIP, v, resources.displayMetrics).toInt() }
    val c = LinearLayout(this).apply {
      orientation = LinearLayout.VERTICAL
      gravity = Gravity.CENTER
      setBackgroundColor(bars)
      // Touches stop here, not on the page under it.
      isClickable = true
      contentDescription = "Blether is locked"
      addView(TextView(context).apply {
        text = "Blether is locked"
        setTextColor(if (barsLight) Color.BLACK else Color.WHITE)
        textSize = 18f
        gravity = Gravity.CENTER
      })
      addView(Button(context).apply {
        text = "Unlock"
        setOnClickListener { prompt() }
      }, LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = dp(16f) })
    }
    addContentView(c, ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT))
    cover = c
    prompt()
  }

  private fun prompt() {
    val info = BiometricPrompt.PromptInfo.Builder().setTitle("Unlock Blether")
    if (Build.VERSION.SDK_INT >= 30) {
      info.setAllowedAuthenticators(authenticators)
    } else {
      @Suppress("DEPRECATION")
      info.setDeviceCredentialAllowed(true)
    }
    BiometricPrompt(this, ContextCompat.getMainExecutor(this), object : BiometricPrompt.AuthenticationCallback() {
      override fun onAuthenticationSucceeded(result: BiometricPrompt.AuthenticationResult) = unlock()

      // Cancelled or failed: the cover stays, with Unlock to try again.
      override fun onAuthenticationError(code: Int, message: CharSequence) {
        Log.i("blether", "app lock: $message")
      }
    }).authenticate(info.build())
  }

  private fun unlock() {
    cover?.let { (it.parent as? ViewGroup)?.removeView(it) }
    cover = null
    Native.unlocked()
  }

  /** While the lock is on, Recents shows no picture of Blether. */
  fun applyRecents() {
    val on = lockAfter() >= 0
    if (Build.VERSION.SDK_INT >= 33) {
      setRecentsScreenshotEnabled(!on)
    } else if (on) {
      window.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
    } else {
      window.clearFlags(WindowManager.LayoutParams.FLAG_SECURE)
    }
  }

  override fun onStop() {
    super.onStop()
    // Leaving for the PIN screen while locked does not count.
    if (!locked) stoppedAt = SystemClock.elapsedRealtime()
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

  override fun onNewIntent(intent: Intent) {
    super.onNewIntent(intent)
    // Kept as the activity's intent: when Android restarts Blether's process into the task it
    // had, the activity is created with its first intent and the one tapped (a notification)
    // comes here, before the plugin that takes it has loaded; it reads this one then
    // (BletherPlugin.takeOpenRequest).
    setIntent(intent)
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
    maybeLock()
  }

  companion object {
    /** The bars' colour: at first the Cyber theme's darkest background (its top bar). */
    private var bars = Color.rgb(0x05, 0x06, 0x08)
    private var barsLight = false

    /** When Blether last left the screen ([SystemClock.elapsedRealtime]); 0 when it has just
     *  started, -1 once checked ([maybeLock]). */
    private var stoppedAt = 0L

    private var current: WeakReference<MainActivity>? = null

    /** The lock setting changed ([Native.appLock]). */
    fun lockChanged() {
      current?.get()?.let { a -> a.runOnUiThread { a.applyRecents() } }
    }
  }
}
