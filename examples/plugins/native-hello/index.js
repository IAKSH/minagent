// Trusted UI module executed in the app WebView.
// It can register pages and slots, and call native plugin tools.
export function register(ui) {
  ui.setPage({
    id: "ui-js",
    title: "ui.js 自定义页",
    mount(el, page) {
      el.innerHTML = `
        <div class="plugin-js-page">
          <h3>由 ui.js 渲染的页面</h3>
          <p>这个页面完全由 JS 构建；按钮会调用原生插件的 <code>system_info</code> 工具。</p>
          <button class="btn btn-primary" type="button">读取系统信息</button>
          <pre class="plugin-js-output">（尚未调用）</pre>
        </div>
      `;
      const button = el.querySelector("button");
      const output = el.querySelector(".plugin-js-output");
      const onClick = async () => {
        output.textContent = "调用中…";
        try {
          const result = await page.invokeNative("system_info", {});
          output.textContent = JSON.stringify(result, null, 2);
          ui.notify("system_info 调用成功");
        } catch (error) {
          output.textContent = `调用失败: ${error}`;
          ui.notify("system_info 调用失败", "error");
        }
      };
      button.addEventListener("click", onClick);
      return () => button.removeEventListener("click", onClick);
    },
  });

  ui.addSlot("sidebar_footer", {
    id: "hello-notify",
    label: "插件通知",
    onClick: () => ui.notify("来自原生插件示例的通知"),
  });
}

