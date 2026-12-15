#!/usr/bin/env bash
# 给 Tauri 生成的 Android 工程打补丁（src-tauri/gen/android 是生成目录，不提交）。
#
# Tauri Android 模板在 MainActivity 里调用 enableEdgeToEdge()，WebView 会绘制到
# 状态栏/导航栏下面；而 Android WebView 140 之前不会向页面提供正确的
# env(safe-area-inset-*)，光靠 CSS 无法避开状态栏。这里在原生侧用 WindowInsets
# 给内容留出状态栏、刘海、导航栏和输入法的空间，并通过 MinAgentNative JS 桥让
# 系统栏图标与留白颜色跟随应用内主题。
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
ACTIVITY="$ROOT/src-tauri/gen/android/app/src/main/java/dev/minagent/app/MainActivity.kt"

if [ ! -d "$ROOT/src-tauri/gen/android" ]; then
  echo "android 工程尚未生成，跳过补丁（先运行 CI=true pnpm tauri android init）"
  exit 0
fi

mkdir -p "$(dirname "$ACTIVITY")"
cat > "$ACTIVITY" <<'KOTLIN'
package dev.minagent.app

import android.content.res.Configuration
import android.graphics.Color
import android.os.Bundle
import android.view.View
import android.webkit.JavascriptInterface
import android.webkit.WebView
import androidx.activity.OnBackPressedCallback
import androidx.activity.enableEdgeToEdge
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat

/**
 * 由 scripts/patch-android.sh 写入（gen/android 是生成目录，不提交）。
 *
 * Tauri Android 默认启用 edge-to-edge，WebView 会绘制到状态栏和导航栏下方。
 * Android WebView 在 140 之前不会把安全区交给 CSS 的 env(safe-area-inset-*)，
 * 因此这里在原生侧按 WindowInsets 给内容留出状态栏、刘海、导航栏与输入法（IME）的
 * 空间；应用内切换主题时通过 MinAgentNative JS 桥同步系统栏图标明暗与留白颜色。
 */
class MainActivity : TauriActivity() {
  private var contentView: View? = null
  private var webView: WebView? = null
  private var darkTheme = false

  override fun onCreate(savedInstanceState: Bundle?) {
    enableEdgeToEdge()
    super.onCreate(savedInstanceState)
    darkTheme =
      (resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK) ==
        Configuration.UI_MODE_NIGHT_YES
    val root = findViewById<View>(android.R.id.content)
    contentView = root
    ViewCompat.setOnApplyWindowInsetsListener(root) { view, insets ->
      val bars =
        insets.getInsets(
          WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout()
        )
      val ime = insets.getInsets(WindowInsetsCompat.Type.ime())
      view.setPadding(bars.left, bars.top, bars.right, maxOf(bars.bottom, ime.bottom))
      WindowInsetsCompat.CONSUMED
    }
    ViewCompat.requestApplyInsets(root)
    applySystemBars()
    onBackPressedDispatcher.addCallback(
      this,
      object : OnBackPressedCallback(true) {
        override fun handleOnBackPressed() {
          val view = webView
          if (view == null) {
            isEnabled = false
            onBackPressedDispatcher.onBackPressed()
            return
          }
          // 先让页面处理（关闭侧边栏/灯箱、回到聊天页）；页面返回 exit 时再退出应用。
          view.evaluateJavascript(
            "(function(){try{return window.__minagentBack ? String(window.__minagentBack()) : 'exit';}catch(e){return 'exit';}})()"
          ) { result ->
            if (result == null || result.trim('"') != "handled") {
              isEnabled = false
              onBackPressedDispatcher.onBackPressed()
            }
          }
        }
      },
    )
  }

  override fun onWebViewCreate(webView: WebView) {
    super.onWebViewCreate(webView)
    this.webView = webView
    webView.addJavascriptInterface(Bridge(), "MinAgentNative")
  }


  private inner class Bridge {
    @JavascriptInterface
    fun applyTheme(background: String, isDark: Boolean) {
      runOnUiThread {
        darkTheme = isDark
        try {
          val color = Color.parseColor(background)
          contentView?.setBackgroundColor(color)
          window?.decorView?.setBackgroundColor(color)
        } catch (_: IllegalArgumentException) {
          // 颜色无法解析时只同步系统栏图标明暗。
        }
        applySystemBars()
      }
    }
  }

  private fun applySystemBars() {
    val window = window ?: return
    val controller = WindowInsetsControllerCompat(window, window.decorView)
    controller.isAppearanceLightStatusBars = !darkTheme
    controller.isAppearanceLightNavigationBars = !darkTheme
  }
}
KOTLIN

echo "patched: $ACTIVITY"
