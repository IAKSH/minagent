import assert from "node:assert/strict";
import test from "node:test";

import {
  isSemver,
  normalizeTagVersion,
  resolveVersionFromInfo,
} from "./version.mjs";

const BASE = "0.1.0";
const SHA = "c8534c04364061e05244e2b26b3a45a9943c12e5";

test("normalizeTagVersion strips optional v prefix", () => {
  assert.equal(normalizeTagVersion("v0.2.0"), "0.2.0");
  assert.equal(normalizeTagVersion("0.2.0"), "0.2.0");
  assert.equal(normalizeTagVersion("v1.2.3-rc.1"), "1.2.3-rc.1");
  assert.equal(normalizeTagVersion("v1.2.3+build.5"), "1.2.3+build.5");
});

test("normalizeTagVersion rejects non-SemVer tags", () => {
  assert.throws(() => normalizeTagVersion("latest"), /SemVer/);
  assert.throws(() => normalizeTagVersion("v1.2"), /SemVer/);
  assert.throws(() => normalizeTagVersion("v01.2.3"), /SemVer/);
  assert.throws(() => normalizeTagVersion("v1.2.3-01"), /SemVer/);
  assert.throws(() => normalizeTagVersion(""), /tag 名为空/);
});

test("isSemver is strict", () => {
  assert.equal(isSemver("1.2.3"), true);
  assert.equal(isSemver("v1.2.3"), false);
  assert.equal(isSemver("1.2.3-rc.1"), true);
  assert.equal(isSemver("1.2.3+sha.abc"), true);
  assert.equal(isSemver("1.2"), false);
  assert.equal(isSemver("01.2.3"), false);
});

test("tag ref takes precedence over commit sha", () => {
  assert.equal(
    resolveVersionFromInfo({
      baseVersion: BASE,
      refType: "tag",
      refName: "v1.2.3",
      sha: SHA,
    }),
    "1.2.3",
  );
});

test("tag ref with invalid tag fails", () => {
  assert.throws(
    () =>
      resolveVersionFromInfo({
        baseVersion: BASE,
        refType: "tag",
        refName: "release-latest",
        sha: SHA,
      }),
    /SemVer/,
  );
});

test("branch/PR ref uses short commit hash", () => {
  assert.equal(
    resolveVersionFromInfo({
      baseVersion: BASE,
      refType: "branch",
      refName: "feature",
      sha: SHA,
    }),
    "0.1.0-c8534c0",
  );
  assert.equal(
    resolveVersionFromInfo({
      baseVersion: BASE,
      refType: "branch",
      sha: SHA.toUpperCase(),
    }),
    "0.1.0-c8534c0",
  );
});

test("explicit override wins and must be valid SemVer", () => {
  assert.equal(
    resolveVersionFromInfo({
      baseVersion: BASE,
      override: "1.2.3",
      refType: "tag",
      refName: "v9.9.9",
    }),
    "1.2.3",
  );
  assert.throws(
    () =>
      resolveVersionFromInfo({
        baseVersion: BASE,
        override: "v1.2.3",
      }),
    /SemVer/,
  );
  assert.throws(
    () =>
      resolveVersionFromInfo({
        baseVersion: BASE,
        override: "bad",
      }),
    /SemVer/,
  );
});

test("local exact tags choose the highest SemVer tag", () => {
  assert.equal(
    resolveVersionFromInfo({
      baseVersion: BASE,
      tags: ["v1.0.0", "v1.2.0-rc.1", "v1.2.0", "benchmark"],
      shortSha: "c8534c0",
    }),
    "1.2.0",
  );
  assert.equal(
    resolveVersionFromInfo({
      baseVersion: BASE,
      tags: ["v1.2.0-rc.1", "v1.2.0-rc.2"],
    }),
    "1.2.0-rc.2",
  );
  assert.equal(
    resolveVersionFromInfo({
      baseVersion: BASE,
      tags: ["v2.0.0-rc.1", "v1.9.9"],
    }),
    "2.0.0-rc.1",
  );
});

test("local non-SemVer-only tags fail instead of being silently ignored", () => {
  assert.throws(
    () =>
      resolveVersionFromInfo({
        baseVersion: BASE,
        tags: ["latest", "snapshot-2026"],
      }),
    /SemVer/,
  );
});

test("local without tags uses shortSha", () => {
  assert.equal(
    resolveVersionFromInfo({
      baseVersion: BASE,
      shortSha: "c8534c0",
    }),
    "0.1.0-c8534c0",
  );
});

test("dirty workspace appends -dirty to commit versions", () => {
  const dirtyBranch = resolveVersionFromInfo({
    baseVersion: BASE,
    refType: "branch",
    sha: SHA,
    dirty: true,
  });
  assert.equal(dirtyBranch, "0.1.0-c8534c0-dirty");
  assert.equal(isSemver(dirtyBranch), true);
  assert.equal(
    resolveVersionFromInfo({
      baseVersion: BASE,
      shortSha: "c8534c0",
      dirty: true,
    }),
    "0.1.0-c8534c0-dirty",
  );
});

test("dirty workspace appends -dirty to tag versions before build metadata", () => {
  assert.equal(
    resolveVersionFromInfo({
      baseVersion: BASE,
      refType: "tag",
      refName: "v1.2.3",
      dirty: true,
    }),
    "1.2.3-dirty",
  );
  assert.equal(
    resolveVersionFromInfo({
      baseVersion: BASE,
      tags: ["v1.2.0", "v1.2.0-rc.1"],
      dirty: true,
    }),
    "1.2.0-dirty",
  );
  const withBuild = resolveVersionFromInfo({
    baseVersion: BASE,
    refType: "tag",
    refName: "v1.2.3+build.5",
    dirty: true,
  });
  assert.equal(withBuild, "1.2.3-dirty+build.5");
  assert.equal(isSemver(withBuild), true);
});

test("explicit override is not modified by dirty", () => {
  assert.equal(
    resolveVersionFromInfo({
      baseVersion: BASE,
      override: "1.2.3",
      dirty: true,
    }),
    "1.2.3",
  );
});

test("invalid base version or commit hash fails", () => {
  assert.throws(
    () =>
      resolveVersionFromInfo({
        baseVersion: "v0.1.0",
        shortSha: "c8534c0",
      }),
    /SemVer/,
  );
  assert.throws(
    () =>
      resolveVersionFromInfo({
        baseVersion: BASE,
        sha: "not-a-sha",
      }),
    /commit 哈希/,
  );
  assert.throws(
    () =>
      resolveVersionFromInfo({
        baseVersion: BASE,
      }),
    /无法确定版本号/,
  );
});
