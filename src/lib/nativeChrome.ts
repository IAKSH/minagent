interface NativeChromeBridge {
  applyTheme?: (background: string, isDark: boolean) => void;
  setRunActive?: (active: boolean) => void;
  nativeLibDir?: () => string;
}

declare global {
  interface Window {
    MinAgentNative?: NativeChromeBridge;
    /** Android 返回键回调：返回 "handled" 表示页面已处理，否则原生层退出应用。 */
    __minagentBack?: () => "handled" | "exit";
  }
}

const FALLBACK_BACKGROUND: Record<"light" | "dark", string> = {
  light: "#f4f1e7",
  dark: "#151915",
};

type BackHandler = () => boolean;

const backHandlers: BackHandler[] = [];

function dispatchBack(): "handled" | "exit" {
  for (let index = backHandlers.length - 1; index >= 0; index -= 1) {
    try {
      if (backHandlers[index]()) return "handled";
    } catch {
      // 单个处理器出错不影响其它处理器。
    }
  }
  return "exit";
}

/**
 * 注册 Android 返回键处理器（后注册的优先）。返回 true 表示页面已消费这次返回键；
 * 所有处理器都返回 false 时原生层退出应用。返回值是注销函数。
 */
export function registerBackHandler(handler: BackHandler): () => void {
  backHandlers.push(handler);
  if (typeof window !== "undefined") {
    window.__minagentBack = dispatchBack;
  }
  return () => {
    const index = backHandlers.lastIndexOf(handler);
    if (index >= 0) backHandlers.splice(index, 1);
  };
}

/**
 * Android 端的状态栏/导航栏适配（见 scripts/patch-android.sh 写入的 MainActivity）：
 * 应用内主题变化时，把页面背景色和明暗同步给原生层，让系统栏图标颜色与安全区留白
 * 跟随应用内的日间/夜间切换。桌面端与浏览器没有这个 JS 桥，直接忽略。
 */
export function syncNativeChrome(theme: "light" | "dark"): void {
  const bridge = typeof window !== "undefined" ? window.MinAgentNative : undefined;
  if (!bridge?.applyTheme) return;

  let background = "";
  try {
    background = getComputedStyle(document.documentElement)
      .getPropertyValue("--bg")
      .trim();
  } catch {
    background = "";
  }
  if (!/^#[0-9a-fA-F]{6}$/.test(background)) {
    background = FALLBACK_BACKGROUND[theme];
  }

  try {
    bridge.applyTheme(background, theme === "dark");
  } catch {
    // 原生桥不可用时不影响页面渲染。
  }
}

/**
 * 通知 Android 原生层当前是否有模型回合在运行：运行期间由前台服务 + WakeLock
 * 保持进程和网络，避免切后台/锁屏时断流。桌面端没有这个桥，直接忽略。
 */
export function syncNativeRunActive(active: boolean): void {
  const bridge = typeof window !== "undefined" ? window.MinAgentNative : undefined;
  if (!bridge?.setRunActive) return;
  try {
    bridge.setRunActive(active);
  } catch {
    // 原生桥不可用时不影响页面渲染。
  }
}

/**
 * Android 原生库目录。PRoot 的入口程序、loader 及动态库以 lib*.so 形式随 APK
 * 的 jniLibs 安装在这里；其它平台没有该桥。
 */
export function getAndroidNativeLibDir(): string | null {
  const bridge = typeof window !== "undefined" ? window.MinAgentNative : undefined;
  if (!bridge?.nativeLibDir) return null;
  try {
    const value = bridge.nativeLibDir();
    return typeof value === "string" && value.trim() ? value : null;
  } catch {
    return null;
  }
}
