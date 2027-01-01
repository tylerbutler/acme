const assert = require("node:assert/strict");
const crypto = require("node:crypto");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");

const sourcePath = path.join(__dirname, "..", "modules", "review", "assets", "review.md");
const source = fs.readFileSync(sourcePath, "utf8");
function loadStep(name) {
  const start = source.indexOf(`name: ${name}\n`);
  const marker = source.indexOf("script: |\n", start);
  assert(start >= 0 && marker > start, `${name} script was not found`);
  const lines = source.slice(marker).split("\n").slice(1);
  const indent = lines[0].match(/^ */)[0];
  const script = [];
  for (const line of lines) {
    if (line.trim() && !line.startsWith(indent)) break;
    script.push(line.slice(indent.length));
  }
  return new Function(
    "require",
    "github",
    "context",
    "core",
    `return (async () => {\n${script.join("\n")}\n})();`,
  );
}
const runPublisher = loadStep("Publish validated comments");
const runSnapshot = loadStep("Capture the SHA-bound review snapshot");
const runEarlierCheck = loadStep("Check earlier automatic runs");

const pullEvent = { pull_request: { number: 17 }, sender: { login: "maintainer" } };
const commentEvent = {
  issue: { number: 17 },
  comment: { user: { login: "maintainer" } },
  sender: { login: "maintainer" },
};

function fixture({
  failureAfterWrite = false,
  head = "b".repeat(40),
  permission = "write",
  invalidFinding = false,
  payload = pullEvent,
  baseGaps = [],
} = {}) {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "acme-review-publisher-"));
  const snapshot = path.join(root, "acme-review-snapshot");
  fs.mkdirSync(path.join(snapshot, "changes"), { recursive: true });
  fs.writeFileSync(path.join(snapshot, "manifest.json"), JSON.stringify({
    pull_number: 17,
    actor: "maintainer",
    base_sha: "a".repeat(40),
    head_sha: "b".repeat(40),
    diff: [{ path: "src/main.rs", file: "0.json" }],
    base_gaps: baseGaps,
  }));
  fs.writeFileSync(path.join(snapshot, "changes", "0.json"), JSON.stringify({
    path: "src/main.rs",
    patch: "@@ -0,0 +1 @@\n+let value = 1;",
    gaps: [],
  }));
  const outputPath = path.join(root, "agent-output.json");
  fs.writeFileSync(outputPath, JSON.stringify({
    items: [{
      type: "publish_review",
      findings: JSON.stringify([
        {
          path: "src/main.rs",
          line: 1,
          identity: "incorrect initial value",
          evidence: "The changed line sets value to zero.",
          details: "This breaks the expected nonzero value. Contact @reviewer at https://example.invalid.",
        },
        {
          path: invalidFinding ? "outside.rs" : "src/main.rs",
          line: 1,
          identity: "second bounded finding",
          evidence: "A second concrete issue uses the same changed line.",
          details: "This finding exceeds the configured limit.",
        },
      ]),
      summary: "One concrete finding. No other gaps.",
    }],
  }));
  process.env.RUNNER_TEMP = root;
  process.env.GH_AW_AGENT_OUTPUT = outputPath;
  process.env.MAX_FINDINGS = "1";
  let writeCalls = 0;
  let currentHead = head;
  const comments = [];
  const github = {
    rest: {
      pulls: {
        get: async () => ({ data: {
          state: "open",
          draft: false,
          base: { sha: "a".repeat(40) },
          head: { sha: currentHead, repo: { full_name: "owner/repo" } },
        } }),
      },
      repos: {
        getCollaboratorPermissionLevel: async () => ({ data: { permission } }),
      },
      issues: {
        listComments: async () => ({ data: comments }),
        createComment: async ({ body }) => {
          writeCalls++;
          comments.push({ user: { login: "github-actions[bot]" }, body });
          if (failureAfterWrite && writeCalls === 1) throw new Error("uncertain write");
          return { data: comments.at(-1) };
        },
      },
    },
    paginate: async method => (await method()).data,
  };
  const context = { repo: { owner: "owner", repo: "repo" }, payload };
  const core = { setFailed: message => { throw new Error(message); } };
  return {
    run: () => runPublisher(require, github, context, core),
    comments,
    writes: () => writeCalls,
    addComment: body => comments.push({ user: { login: "github-actions[bot]" }, body }),
    setHead: value => { currentHead = value; },
    cleanup: () => fs.rmSync(root, { recursive: true, force: true }),
  };
}

(async () => {
  const recovered = fixture({ failureAfterWrite: true });
  try {
    await recovered.run();
    assert.equal(recovered.comments.length, 2);
    assert.equal(recovered.writes(), 2);
    assert(recovered.comments[0].body.includes("stale whenever the current pull request head differs"));
    assert(recovered.comments[0].body.includes("@\u200breviewer"));
    assert(recovered.comments[0].body.includes("hxxps://example.invalid"));
    assert(!recovered.comments[0].body.includes("https://example.invalid"));
    assert(recovered.comments[1].body.includes("additional findings were omitted"));
    await recovered.run();
    assert.equal(recovered.comments.length, 2);
    assert.equal(recovered.writes(), 2);
  } finally {
    recovered.cleanup();
  }

  const changedHead = fixture({ head: "c".repeat(40) });
  try {
    await assert.rejects(changedHead.run(), /no longer authorized/);
    assert.equal(changedHead.comments.length, 0);
    assert.equal(changedHead.writes(), 0);
  } finally {
    changedHead.cleanup();
  }

  const changedPermission = fixture({ permission: "read" });
  try {
    await assert.rejects(changedPermission.run(), /no longer authorized/);
    assert.equal(changedPermission.comments.length, 0);
    assert.equal(changedPermission.writes(), 0);
  } finally {
    changedPermission.cleanup();
  }

  const invalidOutput = fixture({ invalidFinding: true });
  try {
    await assert.rejects(invalidOutput.run(), /does not name a changed line/);
    assert.equal(invalidOutput.comments.length, 0);
    assert.equal(invalidOutput.writes(), 0);
  } finally {
    invalidOutput.cleanup();
  }

  const priorHead = fixture();
  try {
    const previous = "c".repeat(40);
    const key = crypto.createHash("sha256")
      .update("src/main.rs\nincorrect initial value")
      .digest("hex");
    priorHead.addComment(
      `<!-- acme-review:v1 finding head=${previous} path=${encodeURIComponent("src/main.rs")} key=${key} -->`,
    );
    await priorHead.run();
    assert(priorHead.comments.at(-1).body.includes(`${previous}: **still observed**`));
  } finally {
    priorHead.cleanup();
  }

  const unverifiedPriorHead = fixture();
  try {
    const previous = "d".repeat(40);
    const key = crypto.createHash("sha256")
      .update("src/main.rs\nprior defect")
      .digest("hex");
    unverifiedPriorHead.addComment(
      `<!-- acme-review:v1 finding head=${previous} path=${encodeURIComponent("src/main.rs")} key=${key} -->`,
    );
    await unverifiedPriorHead.run();
    assert(unverifiedPriorHead.comments.at(-1).body.includes(`${previous}: **unverified**`));
  } finally {
    unverifiedPriorHead.cleanup();
  }

  const onDemand = fixture({ payload: commentEvent });
  try {
    await onDemand.run();
    assert.equal(onDemand.comments.length, 2);
  } finally {
    onDemand.cleanup();
  }

  for (const payload of [
    { ...pullEvent, pull_request: { number: 18 } },
    { ...pullEvent, sender: { login: "other" } },
    { ...commentEvent, comment: { user: { login: "other" } } },
  ]) {
    const mismatched = fixture({ payload });
    try {
      await assert.rejects(mismatched.run(), /snapshot does not match the triggering event/);
      assert.equal(mismatched.writes(), 0);
    } finally {
      mismatched.cleanup();
    }
  }

  // GitHub sets started_at for skipped jobs.
  const earlierCheck = async conclusion => {
    process.env.PULL_NUMBER = "17";
    const actions = {
      listWorkflowRuns: async () => [{ id: 1, pull_requests: [{ number: 17 }] }],
      listJobsForWorkflowRun: async () => [
        { name: "agent", started_at: "2026-12-30T00:00:00Z", conclusion },
      ],
    };
    const failures = [];
    await runEarlierCheck(
      require,
      { rest: { actions }, paginate: async method => method() },
      { repo: { owner: "owner", repo: "repo" }, runId: 2 },
      { setFailed: message => failures.push(message) },
    );
    return failures.length;
  };
  assert.equal(await earlierCheck("skipped"), 0);
  assert.equal(await earlierCheck("failure"), 1);
  assert.equal(await earlierCheck("success"), 1);

  const links = Array.from({ length: 12 }, (_, index) => ({
    type: "symlink",
    path: `link-${String(index).padStart(2, "0")}`,
    target: "AGENTS.md",
  }));
  const linked = fixture({
    baseGaps: [...links, { type: "submodule", path: "vendor/lib", commit: "e".repeat(40) }],
  });
  try {
    await linked.run();
    const summary = linked.comments.at(-1).body;
    assert(summary.includes("base copy omits 12 symbolic links: link-00, "));
    assert(summary.includes("link-09 and 2 more"));
    assert(!summary.includes("link-10"));
    assert(summary.includes("base copy omits 1 submodules: vendor/lib"));
  } finally {
    linked.cleanup();
  }

  const root = fs.mkdtempSync(path.join(os.tmpdir(), "acme-review-snapshot-"));
  try {
    const checkout = path.join(root, "checkout");
    fs.mkdirSync(path.join(checkout, "docs"), { recursive: true });
    fs.mkdirSync(path.join(checkout, ".git"));
    fs.writeFileSync(path.join(root, "outside"), "outside secret");
    fs.writeFileSync(path.join(checkout, "AGENTS.md"), "Instructions.");
    fs.writeFileSync(path.join(checkout, "docs", "guide.md"), "Guide.");
    fs.symlinkSync("AGENTS.md", path.join(checkout, "CLAUDE.md"));
    fs.symlinkSync("../../outside", path.join(checkout, "docs", "escape"));
    fs.symlinkSync("missing", path.join(checkout, "broken"));
    fs.symlinkSync("docs", path.join(checkout, "manual"));
    fs.symlinkSync("config", path.join(checkout, ".git", "internal"));
    Object.assign(process.env, {
      RUNNER_TEMP: root,
      GITHUB_WORKSPACE: checkout,
      PULL_NUMBER: "17",
      ACTOR: "maintainer",
      BASE_SHA: "a".repeat(40),
      HEAD_SHA: "b".repeat(40),
      DEFAULT_SHA: "d".repeat(40),
    });
    const github = { rest: {
      repos: { compareCommitsWithBasehead: async () => ({ data: { files: [] } }) },
      git: {
        getTree: async () => ({ data: {
          truncated: false,
          tree: [{ path: "vendor/lib", mode: "160000", type: "commit", sha: "e".repeat(40) }],
        } }),
        getRef: async () => ({ data: { object: { sha: "d".repeat(40) } } }),
      },
      pulls: { get: async () => ({ data: {
        state: "open",
        draft: false,
        base: { sha: "a".repeat(40) },
        head: { sha: "b".repeat(40), repo: { full_name: "owner/repo" } },
      } }) },
    } };
    const outputs = {};
    await runSnapshot(
      require,
      github,
      {
        repo: { owner: "owner", repo: "repo" },
        payload: { repository: { default_branch: "main" } },
      },
      { setOutput: (name, value) => { outputs[name] = value; } },
    );
    assert.match(outputs.digest, /^[0-9a-f]{64}$/);
    const captured = path.join(root, "acme-review-snapshot");
    const manifest = JSON.parse(fs.readFileSync(path.join(captured, "manifest.json"), "utf8"));
    assert.deepEqual(manifest.base_gaps, [
      { type: "symlink", path: "CLAUDE.md", target: "AGENTS.md" },
      { type: "symlink", path: "broken", target: "missing" },
      { type: "symlink", path: "docs/escape", target: "../../outside" },
      { type: "symlink", path: "manual", target: "docs" },
      { type: "submodule", path: "vendor/lib", commit: "e".repeat(40) },
    ]);
    assert.deepEqual(
      fs.readdirSync(path.join(captured, "base"), { recursive: true }).sort(),
      ["AGENTS.md", "docs", "docs/guide.md"],
    );
  } finally {
    fs.rmSync(root, { recursive: true, force: true });
  }
})();
