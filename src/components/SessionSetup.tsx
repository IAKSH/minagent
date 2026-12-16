import { useEffect, useState } from "react";
import type { FormEvent } from "react";

import type { AgentController } from "../lib/useAgent";
import type { ProotController } from "../lib/useProot";
import { environmentKey } from "../lib/environment";
import { errorMessage } from "../lib/ipc";
import { pickDirectory } from "../lib/pickDirectory";
import type { SessionEnvironment, View } from "../types";

interface Props {
  agent: AgentController;
  proot: ProotController;
  navigate: (view: View) => void;
}

function parseEnvironment(value: string): SessionEnvironment {
  if (value.startsWith("proot:")) {
    return { kind: "proot", id: value.slice("proot:".length) };
  }
  return { kind: "native" };
}

export default function SessionSetup({ agent, proot, navigate }: Props) {
  const session = agent.session;
  const isAndroid = agent.appInfo?.platform === "android";
  const defaultWorkspace = agent.appInfo?.workspace ?? "";
  const [workspaceDraft, setWorkspaceDraft] = useState(session?.workspace ?? "");
  const [environmentDraft, setEnvironmentDraft] = useState<SessionEnvironment>(
    session?.environment ?? { kind: "native" },
  );
  const [saving, setSaving] = useState(false);
  const [localError, setLocalError] = useState<string | null>(null);

  const sessionEnvironmentKey = session ? environmentKey(session.environment) : "";
  useEffect(() => {
    if (!session) return;
    setWorkspaceDraft(session.workspace);
    setEnvironmentDraft(session.environment);
    setLocalError(null);
  }, [session?.id, session?.workspace, sessionEnvironmentKey]);

  if (!session) return null;
  const blocked = agent.sessionBusy;

  const applySetup = async (
    nextWorkspace: string,
    nextEnvironment: SessionEnvironment,
  ) => {
    if (saving || blocked) return;
    setSaving(true);
    setLocalError(null);
    try {
      await agent.updateSessionSetup(nextWorkspace.trim(), nextEnvironment);
    } catch (err) {
      setLocalError(errorMessage(err));
    } finally {
      setSaving(false);
    }
  };

  const chooseWorkspace = async () => {
    try {
      const picked = await pickDirectory(workspaceDraft || defaultWorkspace);
      if (!picked) return;
      setWorkspaceDraft(picked);
      await applySetup(picked, environmentDraft);
    } catch (err) {
      setLocalError(errorMessage(err));
    }
  };

  const useDefault = async () => {
    if (!defaultWorkspace) return;
    setWorkspaceDraft(defaultWorkspace);
    await applySetup(defaultWorkspace, environmentDraft);
  };

  const apply = (event: FormEvent) => {
    event.preventDefault();
    applySetup(workspaceDraft, environmentDraft).catch(() => undefined);
  };

  const installed = proot.status?.environments.filter((item) => item.installed) ?? [];
  const selectedEnvironment = environmentKey(environmentDraft);
  const selectedInstalled =
    environmentDraft.kind === "native" ||
    installed.some((item) => item.id === environmentDraft.id);
  const dirty =
    workspaceDraft.trim() !== session.workspace ||
    environmentKey(environmentDraft) !== sessionEnvironmentKey;

  return (
    <div className="session-setup">
      <div className="session-setup-head">
        <div>
          <strong>会话设置</strong>
          <span>仅对当前会话生效，发送第一条消息后锁定</span>
        </div>
        {dirty && !saving ? <span className="session-setup-dirty">未应用</span> : null}
      </div>
      <form className="session-setup-form" onSubmit={apply}>
        <label className="setup-field setup-workspace">
          <span>工作区</span>
          <div className="setup-workspace-row">
            <input
              value={workspaceDraft}
              onChange={(event) => setWorkspaceDraft(event.target.value)}
              placeholder={defaultWorkspace}
              spellCheck={false}
              disabled={saving || blocked}
              aria-label="会话工作区"
            />
            {!isAndroid ? (
              <button
                type="button"
                className="btn btn-sm"
                onClick={() => {
                  chooseWorkspace().catch(() => undefined);
                }}
                disabled={saving || blocked}
              >
                选择目录
              </button>
            ) : null}
            <button
              type="button"
              className="btn btn-sm"
              onClick={() => {
                useDefault().catch(() => undefined);
              }}
              disabled={saving || blocked || !defaultWorkspace}
            >
              默认
            </button>
          </div>
        </label>

        {isAndroid ? (
          <label className="setup-field setup-runtime">
            <span>运行环境</span>
            {proot.status?.supported ? (
              <select
                value={selectedEnvironment}
                onChange={(event) => {
                  const next = parseEnvironment(event.target.value);
                  setEnvironmentDraft(next);
                  applySetup(workspaceDraft, next).catch(() => undefined);
                }}
                disabled={saving || blocked}
                aria-label="会话运行环境"
              >
                <option value="native">Android 原生</option>
                {installed.map((item) => (
                  <option key={item.id} value={`proot:${item.id}`}>
                    PRoot · {item.name}
                  </option>
                ))}
                {selectedInstalled ? null : (
                  <option value={selectedEnvironment} disabled>
                    PRoot · {environmentDraft.kind === "proot" ? environmentDraft.id : ""}
                  </option>
                )}
              </select>
            ) : (
              <span className="setup-runtime-note">
                {proot.status?.reason ??
                  (proot.loading ? "正在检查 PRoot 运行时…" : "PRoot 环境不可用")}
              </span>
            )}
          </label>
        ) : null}

        <button
          type="submit"
          className="btn btn-sm btn-primary setup-apply"
          disabled={saving || blocked || (!dirty && !localError)}
        >
          {saving ? "应用中…" : "应用"}
        </button>
      </form>
      {blocked ? (
        <div className="inline-warning">
          当前会话正在运行，完成或停止后才能修改会话设置。
        </div>
      ) : null}
      <div className="session-setup-foot">
        {isAndroid
          ? "Android 仅支持应用私有目录，不存在的路径会创建；PRoot 只替换 run_command 的 Linux 用户态，文件与附件仍使用该工作区，不是沙盒。"
          : "可选择任意宿主目录，不存在的路径会创建；设置页中的默认工作区只影响之后新建的会话。"}
        {isAndroid ? (
          <button
            type="button"
            className="text-link"
            onClick={() => navigate({ kind: "settings" })}
          >
            管理 Linux 环境
          </button>
        ) : null}
      </div>
      {isAndroid && proot.status?.supported && installed.length === 0 ? (
        <div className="session-setup-note">
          还没有安装 PRoot 环境。可继续使用 Android 原生环境，或前往设置安装 Debian / Alpine。
        </div>
      ) : null}
      {localError ? <div className="inline-error">{localError}</div> : null}
    </div>
  );
}
