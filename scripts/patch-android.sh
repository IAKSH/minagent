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
SERVICE="$ROOT/src-tauri/gen/android/app/src/main/java/dev/minagent/app/RunForegroundService.kt"
STAT_ICON="$ROOT/src-tauri/gen/android/app/src/main/res/drawable/ic_stat_minagent.xml"
MANIFEST="$ROOT/src-tauri/gen/android/app/src/main/AndroidManifest.xml"
GRADLE="$ROOT/src-tauri/gen/android/app/build.gradle.kts"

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
import android.util.Log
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
    /** PRoot 的入口与 loader 以 APK 原生库形式安装在这里。 */
    @JavascriptInterface
    fun nativeLibDir(): String = this@MainActivity.applicationInfo.nativeLibraryDir

    @JavascriptInterface
    fun setRunActive(active: Boolean) {
      runOnUiThread {
        if (active) {
          if (!RunForegroundService.isRunning) {
            try {
              RunForegroundService.start(this@MainActivity)
            } catch (error: RuntimeException) {
              Log.w("MinAgent", "无法启动后台保活服务", error)
            }
          }
        } else {
          RunForegroundService.stop(this@MainActivity)
        }
      }
    }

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

mkdir -p "$(dirname "$SERVICE")" "$(dirname "$STAT_ICON")"
cat > "$SERVICE" <<'KOTLIN'
package dev.minagent.app

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import android.os.PowerManager
import androidx.core.app.NotificationCompat
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat

/**
 * 由 scripts/patch-android.sh 写入（gen/android 是生成目录，不提交）。
 *
 * 模型回合运行期间由 JS 桥（MinAgentNative.setRunActive）启动前台服务并持有
 * PARTIAL_WAKE_LOCK，避免应用切后台/锁屏后被 Doze 挂起或回收，从而保持到
 * LLM API 的 TCP/SSE 连接。当前回合结束或应用退出时停止。
 */
class RunForegroundService : Service() {
  private var wakeLock: PowerManager.WakeLock? = null

  override fun onCreate() {
    super.onCreate()
    createNotificationChannel()
  }

  override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
    val type =
      if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
        ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC
      } else {
        0
    }
    ServiceCompat.startForeground(this, NOTIFICATION_ID, buildNotification(), type)
    isRunning = true
    acquireWakeLock()
    return START_NOT_STICKY
  }

  override fun onDestroy() {
    isRunning = false
    releaseWakeLock()
    ServiceCompat.stopForeground(this, ServiceCompat.STOP_FOREGROUND_REMOVE)
    super.onDestroy()
  }

  override fun onBind(intent: Intent?): IBinder? = null

  override fun onTaskRemoved(rootIntent: Intent?) {
    stopSelf()
    super.onTaskRemoved(rootIntent)
  }

  private fun createNotificationChannel() {
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return
    val manager = getSystemService(NotificationManager::class.java)
    val channel =
      NotificationChannel(
        CHANNEL_ID,
        "会话运行中",
        NotificationManager.IMPORTANCE_LOW,
      ).apply {
        description = "保持与模型服务的连接，直到当前回复结束"
        setShowBadge(false)
      }
    manager.createNotificationChannel(channel)
  }

  private fun buildNotification(): Notification {
    val openIntent =
      Intent(this, MainActivity::class.java).apply {
        flags = Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP
      }
    val pendingIntent =
      PendingIntent.getActivity(
        this,
        0,
        openIntent,
        PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
      )
    return NotificationCompat.Builder(this, CHANNEL_ID)
      .setSmallIcon(R.drawable.ic_stat_minagent)
      .setContentTitle("MinAgent 正在运行")
      .setContentText("保持模型连接，切到后台也会继续当前会话")
      .setOngoing(true)
      .setSilent(true)
      .setContentIntent(pendingIntent)
      .setPriority(NotificationCompat.PRIORITY_LOW)
      .setCategory(NotificationCompat.CATEGORY_SERVICE)
      .build()
  }

  private fun acquireWakeLock() {
    if (wakeLock?.isHeld == true) return
    val powerManager = getSystemService(Context.POWER_SERVICE) as PowerManager
    wakeLock =
      powerManager
        .newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "minagent:llm-run")
        .apply {
          setReferenceCounted(false)
          acquire(WAKE_LOCK_TIMEOUT_MS)
        }
  }

  private fun releaseWakeLock() {
    wakeLock?.let { lock ->
      if (lock.isHeld) lock.release()
    }
    wakeLock = null
  }

  companion object {
    @Volatile
    var isRunning = false
      private set

    private const val CHANNEL_ID = "minagent_run"
    private const val NOTIFICATION_ID = 1001
    private const val WAKE_LOCK_TIMEOUT_MS = 2 * 60 * 60 * 1000L

    fun start(context: Context) {
      ContextCompat.startForegroundService(
        context,
        Intent(context, RunForegroundService::class.java),
      )
    }

    fun stop(context: Context) {
      context.stopService(Intent(context, RunForegroundService::class.java))
    }
  }
}
KOTLIN

cat > "$STAT_ICON" <<'XML'
<?xml version="1.0" encoding="utf-8"?>
<vector xmlns:android="http://schemas.android.com/apk/res/android"
    android:width="24dp"
    android:height="24dp"
    android:viewportWidth="24"
    android:viewportHeight="24">
    <path
        android:fillColor="#FFFFFFFF"
        android:pathData="M12,2C6.48,2 2,6.48 2,12s4.48,10 10,10 10,-4.48 10,-10S17.52,2 12,2zM11,7h2v6h-2zM11,15h2v2h-2z" />
</vector>
XML

python3 - "$MANIFEST" <<'PY'
import re
import sys
from pathlib import Path

path = Path(sys.argv[1])
text = path.read_text(encoding="utf-8")
permissions = [
    "android.permission.WAKE_LOCK",
    "android.permission.FOREGROUND_SERVICE",
    "android.permission.FOREGROUND_SERVICE_DATA_SYNC",
    "android.permission.POST_NOTIFICATIONS",
]
for permission in permissions:
    if permission in text:
        continue
    text = re.sub(
        r"(<uses-permission[^>]*/>)",
        r'\1\n    <uses-permission android:name="' + permission + '" />',
        text,
        count=1,
    )
service = (
    '        <service\n'
    '            android:name=".RunForegroundService"\n'
    '            android:exported="false"\n'
    '            android:foregroundServiceType="dataSync" />\n'
)
if 'android:name=".RunForegroundService"' not in text:
    text = text.replace("    </application>", service + "    </application>", 1)
path.write_text(text, encoding="utf-8")
PY

python3 - "$GRADLE" <<'PY'
import sys
from pathlib import Path

path = Path(sys.argv[1])
text = path.read_text(encoding="utf-8")
if "libproot*.so" not in text:
    marker = "    buildFeatures {\n        buildConfig = true\n    }\n"
    if marker not in text:
        raise SystemExit(f"cannot find buildFeatures block in {path}")
    block = (
        marker
        + "\n    packaging {\n"
        + "        jniLibs {\n"
        + "            // PRoot 必须在 nativeLibraryDir 中以普通文件存在才能被 exec；\n"
        + "            // 不提取到磁盘时 Android 只允许从 APK 映射 .so。\n"
        + "            useLegacyPackaging = true\n"
        + "            keepDebugSymbols.add(\"**/libproot*.so\")\n"
        + "        }\n"
        + "    }\n"
    )
    text = text.replace(marker, block, 1)
    path.write_text(text, encoding="utf-8")
PY

echo "patched: $ACTIVITY"
echo "patched: $SERVICE"
