import { useEffect, useMemo, useRef, useState } from "react";

import Icon from "../components/Icon";
import Markdown from "../components/Markdown";
import { prettyJson } from "../lib/ipc";
import type { JsPage, PluginsController } from "../lib/usePlugins";
import type {
  FormField,
  PageSpec,
  View,
  Widget,
} from "../types";

interface Props {
  view: Extract<View, { kind: "plugin" }>;
  plugins: PluginsController;
  navigate: (view: View) => void;
  onOpenSidebar: () => void;
}

function JsPageHost({
  page,
  plugins,
}: {
  page: JsPage;
  plugins: PluginsController;
}) {
  const ref = useRef<HTMLDivElement>(null);
  const pluginsRef = useRef(plugins);
  pluginsRef.current = plugins;

  useEffect(() => {
    const element = ref.current;
    if (!element) return;
    element.innerHTML = "";
    const cleanup = page.mount(element, {
      invokeNative: (tool, args) =>
        pluginsRef.current.action(page.pluginId, tool, args),
      notify: (text, level) => pluginsRef.current.notify(text, level),
    });
    return () => {
      if (typeof cleanup === "function") cleanup();
      element.innerHTML = "";
    };
  }, [page]);

  return <div className="plugin-js-host" ref={ref} />;
}

function FormWidgetView({
  widget,
  onRun,
}: {
  widget: Extract<Widget, { type: "form" }>;
  onRun: (tool: string, args: unknown) => void;
}) {
  const initial = useMemo(() => {
    const values: Record<string, unknown> = {};
    for (const field of widget.fields) {
      values[field.name] =
        field.value ?? (field.kind === "checkbox" ? false : "");
    }
    return values;
  }, [widget]);
  const [values, setValues] = useState<Record<string, unknown>>(initial);

  const submit = () => {
    const extra =
      widget.submit.args && typeof widget.submit.args === "object"
        ? (widget.submit.args as Record<string, unknown>)
        : {};
    onRun(widget.submit.tool, { ...extra, values });
  };

  return (
    <form
      className="plugin-form"
      onSubmit={(event) => {
        event.preventDefault();
        submit();
      }}
    >
      {widget.fields.map((field) => (
        <label key={field.name} className="form-field">
          <span>{field.label}</span>
          <FieldInput
            field={field}
            value={values[field.name]}
            onChange={(value) =>
              setValues((prev) => ({ ...prev, [field.name]: value }))
            }
          />
        </label>
      ))}
      <button type="submit" className="btn btn-primary">
        {widget.submit.label}
      </button>
    </form>
  );
}

function FieldInput({
  field,
  value,
  onChange,
}: {
  field: FormField;
  value: unknown;
  onChange: (value: unknown) => void;
}) {
  if (field.kind === "textarea") {
    return (
      <textarea
        value={String(value ?? "")}
        placeholder={field.placeholder ?? ""}
        rows={3}
        onChange={(event) => onChange(event.target.value)}
      />
    );
  }
  if (field.kind === "select") {
    return (
      <select
        value={String(value ?? "")}
        onChange={(event) => onChange(event.target.value)}
      >
        <option value="">请选择</option>
        {(field.options ?? []).map((option) => (
          <option key={option.value} value={option.value}>
            {option.label}
          </option>
        ))}
      </select>
    );
  }
  if (field.kind === "checkbox") {
    return (
      <input
        type="checkbox"
        checked={Boolean(value)}
        onChange={(event) => onChange(event.target.checked)}
      />
    );
  }
  return (
    <input
      type={field.kind === "number" ? "number" : "text"}
      value={String(value ?? "")}
      placeholder={field.placeholder ?? ""}
      onChange={(event) => onChange(event.target.value)}
    />
  );
}

function DeclarativePage({
  page,
  pluginId,
  plugins,
  navigate,
}: {
  page: PageSpec;
  pluginId: string;
  plugins: PluginsController;
  navigate: (view: View) => void;
}) {
  const [result, setResult] = useState<string | null>(null);
  const [running, setRunning] = useState(false);

  const onRun = async (tool: string, args: unknown) => {
    setRunning(true);
    setResult("运行中…");
    try {
      const value = await plugins.action(pluginId, tool, args);
      setResult(typeof value === "string" ? value : prettyJson(value));
    } catch (error) {
      setResult(String(error));
    } finally {
      setRunning(false);
    }
  };

  return (
    <div className="declarative-page">
      {page.widgets.map((widget, index) => (
        <div className="widget" key={`${page.id}-${index}`}>
          {widget.type === "text" ? <p>{widget.text}</p> : null}
          {widget.type === "markdown" ? <Markdown text={widget.markdown} /> : null}
          {widget.type === "table" ? (
            <div className="table-wrap">
              <table>
                <thead>
                  <tr>
                    {widget.columns.map((column) => (
                      <th key={column.key}>{column.label}</th>
                    ))}
                  </tr>
                </thead>
                <tbody>
                  {widget.rows.map((row, rowIndex) => (
                    <tr key={rowIndex}>
                      {widget.columns.map((column) => (
                        <td key={column.key}>{String(row[column.key] ?? "")}</td>
                      ))}
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          ) : null}
          {widget.type === "list" ? (
            <ul className="widget-list">
              {widget.items.map((item, itemIndex) => (
                <li key={itemIndex}>
                  <span>{item.title}</span>
                  {item.subtitle ? <small>{item.subtitle}</small> : null}
                  {item.badge ? <span className="badge">{item.badge}</span> : null}
                </li>
              ))}
            </ul>
          ) : null}
          {widget.type === "kv" ? (
            <dl className="widget-kv">
              {widget.items.map((item, itemIndex) => (
                <div key={itemIndex}>
                  <dt>{item.k}</dt>
                  <dd>{item.v}</dd>
                </div>
              ))}
            </dl>
          ) : null}
          {widget.type === "form" ? (
            <FormWidgetView
              widget={widget}
              onRun={(tool, args) => {
                onRun(tool, args).catch(() => undefined);
              }}
            />
          ) : null}
          {widget.type === "button" ? (
            <button
              type="button"
              className="btn"
              disabled={running}
              onClick={() => {
                if (widget.page) {
                  navigate({
                    kind: "plugin",
                    pluginId,
                    pageId: widget.page,
                    js: false,
                  });
                } else if (widget.tool) {
                  onRun(widget.tool, widget.args ?? {}).catch(() => undefined);
                }
              }}
            >
              {widget.label}
            </button>
          ) : null}
          {widget.type === "progress" ? (
            <div className="widget-progress">
              <div className="progress-track">
                <div
                  className="progress-fill"
                  style={{ width: `${Math.min(100, Math.max(0, widget.value))}%` }}
                />
              </div>
              <span>{widget.label ?? `${Math.round(widget.value)}%`}</span>
            </div>
          ) : null}
        </div>
      ))}
      {result !== null ? (
        <div className="plugin-result">
          <div className="section-label">结果</div>
          <pre>{result}</pre>
        </div>
      ) : null}
    </div>
  );
}

export default function PluginPageView({
  view,
  plugins,
  navigate,
  onOpenSidebar,
}: Props) {
  const state = plugins.ui[view.pluginId];
  const declarative = state?.pages.find((page) => page.id === view.pageId);
  const jsPage = plugins.jsPages.find(
    (page) => page.pluginId === view.pluginId && page.id === view.pageId,
  );
  const title = declarative?.title ?? jsPage?.title ?? view.pageId;

  return (
    <section className="view">
      <header className="view-header">
        <button
          type="button"
          className="icon-btn menu-btn"
          aria-label="打开侧边栏"
          title="打开侧边栏"
          onClick={onOpenSidebar}
        >
          <Icon name="menu" size={18} />
        </button>
        <div className="view-title">
          <strong>{title}</strong>
          <small>插件 {view.pluginId}</small>
        </div>
        <div className="view-actions">
          <button
            type="button"
            className="btn btn-sm"
            onClick={() => navigate({ kind: "plugins" })}
          >
            插件列表
          </button>
        </div>
      </header>

      {declarative ? (
        <DeclarativePage
          page={declarative}
          pluginId={view.pluginId}
          plugins={plugins}
          navigate={navigate}
        />
      ) : jsPage ? (
        <JsPageHost page={jsPage} plugins={plugins} />
      ) : (
        <div className="empty-state">
          <h2>页面不可用</h2>
          <p>插件可能尚未加载完成，或页面已被移除。</p>
          <button
            type="button"
            className="btn"
            onClick={() => {
              plugins.refresh().catch(() => undefined);
            }}
          >
            重新加载
          </button>
        </div>
      )}
    </section>
  );
}
