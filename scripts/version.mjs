#!/usr/bin/env node
// 解析 MinAgent 构建版本号：
//   - tag 构建：使用 tag 名（允许 v 前缀，去掉后必须是 SemVer）
//   - 非 tag 构建：<base>-<commit 短哈希>
//   - 本地工作区有未提交修改（或未跟踪文件）时追加 -dirty
// 版本会被注入 Tauri 配置（--config），并用于产物文件名。
import { execFileSync } from "node:child_process";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const SCRIPT_PATH = fileURLToPath(import.meta.url);
const ROOT = path.resolve(path.dirname(SCRIPT_PATH), "..");
const CONFIG_PATH = path.join(ROOT, "src-tauri", "tauri.conf.json");

const NUM = "0|[1-9]\\d*";
const PRE_ID = `(?:${NUM}|\\d*[A-Za-z-][0-9A-Za-z-]*)`;
const BUILD_ID = "[0-9A-Za-z-]+";
const SEMVER_RE = new RegExp(
  `^(${NUM})\\.(${NUM})\\.(${NUM})` +
    `(?:-(${PRE_ID}(?:\\.${PRE_ID})*))?` +
    `(?:\\+(${BUILD_ID}(?:\\.${BUILD_ID})*))?$`,
);

export function isSemver(value) {
  return typeof value === "string" && SEMVER_RE.test(value);
}

function assertSemver(value) {
  if (!isSemver(value)) {
    throw new Error(`不是合法的 SemVer 版本号：${value}`);
  }
  return value;
}

export function normalizeTagVersion(tag) {
  if (typeof tag !== "string" || tag.length === 0) {
    throw new Error("tag 名为空");
  }
  const normalized = tag.startsWith("v") ? tag.slice(1) : tag;
  if (!isSemver(normalized)) {
    throw new Error(
      `tag "${tag}" 不是合法的 SemVer（可用格式如 v0.2.0、0.2.0、v0.2.0-rc.1）`,
    );
  }
  return normalized;
}

function parseSemver(version) {
  const match = SEMVER_RE.exec(version);
  if (!match) throw new Error(`不是合法的 SemVer 版本号：${version}`);
  return {
    major: BigInt(match[1]),
    minor: BigInt(match[2]),
    patch: BigInt(match[3]),
    prerelease: match[4] ? match[4].split(".") : [],
  };
}

function compareSemver(a, b) {
  const left = parseSemver(a);
  const right = parseSemver(b);
  for (const key of ["major", "minor", "patch"]) {
    if (left[key] !== right[key]) return left[key] < right[key] ? -1 : 1;
  }
  // 无预发布标识的版本优先级更高。
  if (left.prerelease.length === 0 || right.prerelease.length === 0) {
    if (left.prerelease.length === right.prerelease.length) return 0;
    return left.prerelease.length === 0 ? 1 : -1;
  }
  const count = Math.max(left.prerelease.length, right.prerelease.length);
  for (let i = 0; i < count; i += 1) {
    const l = left.prerelease[i];
    const r = right.prerelease[i];
    if (l === undefined) return 1;
    if (r === undefined) return -1;
    if (l === r) continue;
    const lNumeric = /^\d+$/.test(l);
    const rNumeric = /^\d+$/.test(r);
    if (lNumeric && rNumeric) {
      return BigInt(l) < BigInt(r) ? -1 : 1;
    }
    if (lNumeric !== rNumeric) return lNumeric ? -1 : 1;
    return l < r ? -1 : 1;
  }
  return 0;
}

function selectHighestTag(tags) {
  let valid = [];
  for (const tag of tags) {
    try {
      valid.push(normalizeTagVersion(tag));
    } catch {
      // 同一提交可能带有非版本 tag；仅在没有任何合法 SemVer tag 时报错。
    }
  }
  if (valid.length === 0) {
    throw new Error(
      `HEAD 上的 tag 都不是合法的 SemVer：${tags.join(", ")}（可用格式如 v0.2.0、0.2.0、v0.2.0-rc.1）`,
    );
  }
  valid = [...new Set(valid)];
  valid.sort((a, b) => compareSemver(b, a));
  return valid[0];
}

function shortShaOf(value) {
  if (typeof value !== "string" || !/^[0-9a-fA-F]{7,40}$/.test(value)) {
    throw new Error(`不是合法的 commit 哈希：${value ?? "<空>"}`);
  }
  return value.slice(0, 7).toLowerCase();
}

function commitVersion(baseVersion, sha) {
  assertSemver(baseVersion);
  return `${baseVersion}-${shortShaOf(sha)}`;
}

function appendDirty(version, dirty) {
  if (!dirty) return version;
  const buildIndex = version.indexOf("+");
  if (buildIndex === -1) return `${version}-dirty`;
  return `${version.slice(0, buildIndex)}-dirty${version.slice(buildIndex)}`;
}

/**
 * 纯函数解析版本，便于测试。
 * 优先级：显式 override > tag > 传入 sha > 本地 tags/shortSha。
 * dirty 仅影响非 override 的结果；override 按调用方给出的版本原样使用。
 */
export function resolveVersionFromInfo({
  baseVersion,
  override,
  refType,
  refName,
  sha,
  tags = [],
  shortSha,
  dirty = false,
} = {}) {
  assertSemver(baseVersion);

  if (typeof override === "string" && override.trim() !== "") {
    return assertSemver(override.trim());
  }
  if (refType === "tag") {
    if (typeof refName !== "string" || refName.trim() === "") {
      throw new Error("GITHUB_REF_TYPE=tag 但缺少 tag 名");
    }
    return appendDirty(normalizeTagVersion(refName.trim()), dirty);
  }
  if (sha) return appendDirty(commitVersion(baseVersion, sha), dirty);
  if (tags.length > 0) return appendDirty(selectHighestTag(tags), dirty);
  if (shortSha) return appendDirty(commitVersion(baseVersion, shortSha), dirty);
  throw new Error("无法确定版本号：既没有 tag，也没有 commit 哈希");
}

function readBaseVersion() {
  const raw = readFileSync(CONFIG_PATH, "utf8");
  const config = JSON.parse(raw);
  const version = config.version;
  if (typeof version !== "string" || !isSemver(version)) {
    throw new Error(`${CONFIG_PATH} 中的 version 不是合法 SemVer：${version}`);
  }
  return version;
}

function git(args) {
  return execFileSync("git", args, { cwd: ROOT, encoding: "utf8" }).trim();
}

function resolveLocalFooter() {
  try {
    const dirty =
      git(["status", "--porcelain", "--untracked-files=normal"]).length > 0;
    const tags = git(["tag", "--points-at", "HEAD"])
      .split(/\r?\n/)
      .map((line) => line.trim())
      .filter(Boolean);
    if (tags.length > 0) {
      return { tags, dirty };
    }
    const sha = git(["rev-parse", "--short=7", "HEAD"]);
    return { shortSha: sha, dirty };
  } catch (error) {
    throw new Error(
      `无法通过 git 获取版本（${error.message}）。请传入 MINAGENT_BUILD_VERSION，或在完整 git 仓库中构建`,
    );
  }
}

export function resolveVersion(env = process.env) {
  const baseVersion = readBaseVersion();
  const info = {
    baseVersion,
    override: env.MINAGENT_BUILD_VERSION,
    refType: env.GITHUB_REF_TYPE,
    refName: env.GITHUB_REF_NAME,
    sha: env.GITHUB_SHA,
  };
  // 本地 git 仅在非 GitHub Actions 且未显式覆盖时调用。
  const hasOverride =
    typeof info.override === "string" && info.override.trim() !== "";
  const hasGithubSha = Boolean(info.sha);
  const hasGithubTag = info.refType === "tag" && Boolean(info.refName);
  if (!hasOverride && !hasGithubSha && !hasGithubTag) {
    Object.assign(info, resolveLocalFooter());
  }
  return resolveVersionFromInfo(info);
}

function parseCliArgs(argv) {
  let configOut = null;
  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg === "--config-out") {
      configOut = argv[i + 1];
      i += 1;
      if (!configOut || configOut.startsWith("--")) {
        throw new Error("--config-out 需要一个文件路径");
      }
    } else if (arg === "-h" || arg === "--help") {
      console.log(
        "Usage: node scripts/version.mjs [--config-out <path>]\n\n" +
          "输出构建版本号到 stdout；--config-out 额外写出 Tauri --config 使用的 JSON 文件。",
      );
      process.exit(0);
    } else {
      throw new Error(`未知参数：${arg}`);
    }
  }
  return { configOut };
}

function main() {
  const { configOut } = parseCliArgs(process.argv.slice(2));
  const version = resolveVersion(process.env);
  if (configOut) {
    const target = path.resolve(process.cwd(), configOut);
    mkdirSync(path.dirname(target), { recursive: true });
    writeFileSync(target, `${JSON.stringify({ version }, null, 2)}\n`);
  }
  process.stdout.write(`${version}\n`);
}

if (process.argv[1] && path.resolve(process.argv[1]) === SCRIPT_PATH) {
  try {
    main();
  } catch (error) {
    console.error(`[version] ${error.message}`);
    process.exit(1);
  }
}
