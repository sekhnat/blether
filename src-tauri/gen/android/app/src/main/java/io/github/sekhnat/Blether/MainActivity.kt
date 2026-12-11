package io.github.sekhnat.Blether

import android.graphics.Color
import android.os.Bundle
import android.view.View
import androidx.activity.OnBackPressedCallback
import androidx.activity.SystemBarStyle
import androidx.activity.enableEdgeToEdge
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat

class MainActivity : TauriActivity() {
  override fun onCreate(savedInstanceState: Bundle?) {
    // Before Rust starts (in super.onCreate): its startup reads secrets through Native.
    Native.init(this)
    // Android 15 and later always draw the app behind the status and navigation bars. The page
    // is kept clear of them instead: the content view is padded by the bars, the display cutout
    // and the keyboard, so the WebView is exactly the free area (and the message box stays
    // above the keyboard). The bars show Cyber's background, with light icons.
    enableEdgeToEdge(SystemBarStyle.dark(BARS), SystemBarStyle.dark(BARS))
    super.onCreate(savedInstanceState)
    val content = findViewById<View>(android.R.id.content)
    content.setBackgroundColor(BARS)
    ViewCompat.setOnApplyWindowInsetsListener(content) { view, insets ->
      val free = insets.getInsets(
        WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout() or WindowInsetsCompat.Type.ime(),
      )
      view.setPadding(free.left, free.top, free.right, free.bottom)
      WindowInsetsCompat.CONSUMED
    }
    // Tauri's Back handling (its app plugin) belongs to the process's first activity. Opened
    // again in a process that kept running (swiped away while staying connected), this one
    // hands Back to the page itself: otherwise Android would close it.
    if (Native.activityCreated() > 1) {
      onBackPressedDispatcher.addCallback(this, object : OnBackPressedCallback(true) {
        override fun handleOnBackPressed() = Native.backPressed()
      })
    }
  }

  override fun onResume() {
    super.onResume()
    // Blether is on screen: the highlights listed in the connection notification are seen.
    Notifications.seen(this)
  }

  companion object {
    /** The Cyber theme's darkest background (its top bar). */
    private val BARS = Color.rgb(0x05, 0x06, 0x08)
  }
}
