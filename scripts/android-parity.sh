#!/usr/bin/env bash
# Apply MARKT's Android-only native chrome to the generated Tauri project.
# Run after `cargo tauri android init` and before an Android build. The
# generated project is gitignored; this script is the tracked source of truth
# for edge-to-edge black system bars and sheet-first back handling.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
gen="$root/src-tauri/gen/android"
main="$gen/app/src/main/java/com/markt/terminal/MainActivity.kt"
manifest="$gen/app/src/main/AndroidManifest.xml"
if [ ! -f "$manifest" ] || [ ! -d "$(dirname "$main")" ]; then
  echo "Android project missing. Run: cargo tauri android init" >&2
  exit 2
fi

cat > "$main" <<'KOTLIN'
package com.markt.terminal

import android.graphics.Color
import android.os.Build
import android.os.Bundle
import android.view.ViewGroup
import android.webkit.WebView
import androidx.activity.OnBackPressedCallback
import androidx.activity.SystemBarStyle
import androidx.activity.enableEdgeToEdge
import androidx.core.view.ViewCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat

class MainActivity : TauriActivity() {
  private var webView: WebView? = null

  override fun onWebViewCreate(webView: WebView) {
    this.webView = webView
  }

  override fun onCreate(savedInstanceState: Bundle?) {
    enableEdgeToEdge(
      statusBarStyle = SystemBarStyle.dark(Color.TRANSPARENT),
      navigationBarStyle = SystemBarStyle.dark(Color.TRANSPARENT),
    )
    super.onCreate(savedInstanceState)

    // The page is OLED black; keep both system bars black and their icons light.
    window.statusBarColor = Color.TRANSPARENT
    window.navigationBarColor = Color.TRANSPARENT
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
      window.isStatusBarContrastEnforced = false
      window.isNavigationBarContrastEnforced = false
    }
    WindowCompat.getInsetsController(window, window.decorView).apply {
      isAppearanceLightStatusBars = false
      isAppearanceLightNavigationBars = false
    }

    // Android WebView does not populate CSS safe-area-inset values for the
    // status/navigation bars. Pad the WebView container by the system bars
    // (and IME) so the MARKT top ticker and bottom nav land in exactly the
    // same place as the iOS safe-area layout.
    val root = findViewById<ViewGroup>(android.R.id.content)
    root.setBackgroundColor(Color.BLACK)
    ViewCompat.setOnApplyWindowInsetsListener(root) { view, insets ->
      val bars = insets.getInsets(
        WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout()
      )
      val ime = insets.getInsets(WindowInsetsCompat.Type.ime())
      view.setPadding(bars.left, bars.top, bars.right, maxOf(bars.bottom, ime.bottom))
      WindowInsetsCompat.CONSUMED
    }
    ViewCompat.requestApplyInsets(root)

    // The Rust/WASM hook closes an open sheet and returns true. When nothing
    // is open it returns false and the normal Tauri/WebView back handling runs.
    onBackPressedDispatcher.addCallback(this, object : OnBackPressedCallback(true) {
      override fun handleOnBackPressed() {
        val view = webView
        if (view == null) {
          isEnabled = false
          onBackPressedDispatcher.onBackPressed()
          isEnabled = true
          return
        }
        view.evaluateJavascript(
          "(function(){try{return !!(window.__MARKT_BACK__ && window.__MARKT_BACK__());}catch(e){return false;}})()"
        ) { result ->
          if (result == "true") return@evaluateJavascript
          isEnabled = false
          onBackPressedDispatcher.onBackPressed()
          isEnabled = true
        }
      }
    })
  }
}
KOTLIN

for dir in values values-night; do
  mkdir -p "$gen/app/src/main/res/$dir"
  cat > "$gen/app/src/main/res/$dir/themes.xml" <<'XML'
<resources xmlns:tools="http://schemas.android.com/tools">
    <style name="Theme.markt_tauri" parent="Theme.Material3.Dark.NoActionBar">
        <item name="android:windowBackground">@android:color/black</item>
        <item name="android:colorBackground">@android:color/black</item>
        <item name="android:statusBarColor">@android:color/transparent</item>
        <item name="android:navigationBarColor">@android:color/transparent</item>
        <item name="android:windowLightStatusBar">false</item>
        <item name="android:windowLightNavigationBar">false</item>
        <item name="android:windowDrawsSystemBarBackgrounds">true</item>
        <item name="android:windowLayoutInDisplayCutoutMode">shortEdges</item>
        <item name="android:forceDarkAllowed">false</item>
        <item name="android:windowActionModeOverlay">true</item>
        <item name="android:enforceStatusBarContrast" tools:targetApi="q">false</item>
        <item name="android:enforceNavigationBarContrast" tools:targetApi="q">false</item>
    </style>
</resources>
XML
done

python3 - "$manifest" <<'PY'
from pathlib import Path
import sys
path = Path(sys.argv[1])
text = path.read_text()
text = text.replace(
    'android:usesCleartextTraffic="${usesCleartextTraffic}"',
    'android:usesCleartextTraffic="true"',
)
if 'android:enableOnBackInvokedCallback=' not in text:
    text = text.replace(
        'android:theme="@style/Theme.markt_tauri"',
        'android:theme="@style/Theme.markt_tauri"\n        android:enableOnBackInvokedCallback="true"',
    )
if 'android:windowSoftInputMode=' not in text:
    text = text.replace(
        'android:name=".MainActivity"\n            android:exported="true"',
        'android:name=".MainActivity"\n            android:exported="true"\n            android:windowSoftInputMode="adjustResize"',
    )
path.write_text(text)
PY
echo "Applied MARKT Android edge-to-edge, back and cleartext configuration."
