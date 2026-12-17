import { useCallback, useEffect, useState } from "react";

import Icon from "../components/Icon";
import { formatNumber, sourceLabel } from "../lib/format";
import { api, errorMessage } from "../lib/ipc";
import type { PluginsController } from "../lib/usePlugins";
import type { SkillInfo } from "../types";

interface Props {
  plugins: PluginsController;
  onOpenSidebar: () => void;
}

function template(name: string): string {
  return `---
name: ${name}
description: 说明这个技能做什么、何时使用
---
# ${name}

1. 先确认目标与约束。
2. 使用工具收集事实，不要臆测。
3. 输出结论、依据与下一步。
`;
}

export default function SkillsView({ plugins, onOpenSidebar }: Props) {
  const [skills, setSkills] = useState<SkillInfo[]>([]);
  const [selected, setSelected] = useState<string | null>(null);
  const [content, setContent] = useState("");
  const [isNew, setIsNew] = useState(false);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const select = useCallback(async (name: string) => {
    try {
      const text = await api.readSkill(name);
      setSelected(name);
      setContent(text);
      setIsNew(false);
      setError(null);
    } catch (err) {
      setError(errorMessage(err));
    }
  }, []);

  const load = useCallback(async () => {
    try {
      const list = await api.listSkills();
      setSkills(list);
      if (list.length > 0) {
        if (!selected || !list.some((skill) => skill.name === selected)) {
          await select(list[0].name);
        }
      } else {
        setSelected(null);
        setContent("");
      }
    } catch (err) {
      setError(errorMessage(err));
    }
  }, [selected, select]);

  useEffect(() => {
    api
      .listSkills()
      .then(async (list) => {
        setSkills(list);
        if (list.length > 0) {
          await select(list[0].name);
        }
      })
      .catch((err) => setError(errorMessage(err)));
  }, [select]);

  const save = async () => {
    if (!selected) return;
    setSaving(true);
    setError(null);
    try {
      const list = await api.saveSkill(selected, content);
      setSkills(list);
      setIsNew(false);
      plugins.notify(`已保存技能 ${selected}`);
    } catch (err) {
      setError(errorMessage(err));
    } finally {
      setSaving(false);
    }
  };

  const create = () => {
    const name = window.prompt("技能名（小写字母、数字、- 或 _）", "my-skill");
    if (!name) return;
    if (!/^[a-z0-9][a-z0-9_-]{0,63}$/.test(name)) {
      setError("技能名只能包含小写字母、数字、- 和 _，且以字母或数字开头");
      return;
    }
    setSelected(name);
    setContent(template(name));
    setIsNew(true);
    setError(null);
  };

  const remove = async (name: string) => {
    if (!window.confirm(`删除技能「${name}」？`)) return;
    try {
      const list = await api.deleteSkill(name);
      setSkills(list);
      setSelected(null);
      setContent("");
      if (list.length > 0) {
        await select(list[0].name);
      }
      plugins.notify(`已删除技能 ${name}`);
    } catch (err) {
      setError(errorMessage(err));
    }
  };

  const toggle = async (skill: SkillInfo) => {
    try {
      const list = await api.setSkillEnabled(skill.name, !skill.enabled);
      setSkills(list);
    } catch (err) {
      setError(errorMessage(err));
    }
  };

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
          <strong>技能</strong>
          <small>SKILL.md 渐进披露：目录常驻，正文按需加载</small>
        </div>
        <div className="view-actions">
          <button type="button" className="btn btn-sm" onClick={create}>
            新建
          </button>
          <button
            type="button"
            className="btn btn-sm"
            onClick={() => {
              load().catch(() => undefined);
            }}
          >
            刷新
          </button>
        </div>
      </header>

      {error ? <div className="inline-error">{error}</div> : null}

      <div className="skills-layout">
        <div className="skills-list">
          {skills.length === 0 ? (
            <div className="empty-hint">还没有技能，点击“新建”创建一个。</div>
          ) : (
            skills.map((skill) => (
              <div
                key={skill.name}
                className={`skill-item ${selected === skill.name ? "active" : ""}`}
              >
                <button
                  type="button"
                  className="skill-main"
                  onClick={() => {
                    select(skill.name).catch(() => undefined);
                  }}
                >
                  <span className="skill-name">{skill.name}</span>
                  <span className="skill-desc">{skill.description}</span>
                  <span className="skill-meta">
                    {sourceLabel(skill.source)} · {formatNumber(skill.chars)} 字符
                  </span>
                </button>
                <label className="switch" title={skill.enabled ? "禁用" : "启用"}>
                  <input
                    type="checkbox"
                    checked={skill.enabled}
                    onChange={() => {
                      toggle(skill).catch(() => undefined);
                    }}
                  />
                  <span />
                </label>
                <button
                  type="button"
                  className="icon-btn danger"
                  title="删除"
                  onClick={() => {
                    remove(skill.name).catch(() => undefined);
                  }}
                >
                  <Icon name="close" size={14} />
                </button>
              </div>
            ))
          )}
        </div>

        <div className="skill-editor">
          {selected ? (
            <>
              <div className="editor-head">
                <strong>{selected}</strong>
                <span className="muted">
                  {isNew ? "尚未保存" : "SKILL.md"}
                </span>
              </div>
              <textarea
                value={content}
                onChange={(event) => setContent(event.target.value)}
                spellCheck={false}
              />
              <div className="editor-actions">
                <span className="hint">
                  frontmatter 支持 name / description / when_to_use
                </span>
                <button
                  type="button"
                  className="btn btn-primary"
                  onClick={() => {
                    save().catch(() => undefined);
                  }}
                  disabled={saving}
                >
                  {saving ? "保存中…" : "保存"}
                </button>
              </div>
            </>
          ) : (
            <div className="empty-hint">选择一个技能查看内容。</div>
          )}
        </div>
      </div>
    </section>
  );
}
