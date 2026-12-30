const assert = require("node:assert/strict");
const crypto = require("node:crypto");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");

const sourcePath = path.join(__dirname, "..", "modules", "review", "assets", "review.md");
const source = fs.readFileSync(sourcePath, "utf8");
const scriptStart = source.indexOf("name: Publish validated comments");
const scriptMarker = source.indexOf("script: |", scriptStart);
assert(scriptStart >= 0 && scriptMarker > scriptStart, "publisher script was not found");
const lines = source.slice(scriptMarker).split(/\r?\n/).slice(1);
const scriptLines = [];
for (const line of lines) {
  if (line === "---") break;
  assert(!line.trim() || line.startsWith("              "), "publisher script indentation changed");
  scriptLines.push(line.slice(14));
}
const runPublisher = new Function(
  "require",
  "github",
  "context",
  "core",
  `return (async () => {\n${scriptLines.join("\n")}\n})();`,
);

function fixture({
  failureAfterWrite = false,
  head = "b".repeat(40),
  permission = "write",
  invalidFinding = false,
} = {}) {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "acme-review-publisher-"));
  const snapshot = path.join(root, "acme-review-snapshot");
  fs.mkdirSync(path.join(snapshot, "changes"), { recursive: true });
  fs.writeFileSync(path.join(snapshot, "manifest.json"), JSON.stringify({
    base_sha: "a".repeat(40),
    head_sha: "b".repeat(40),
    diff: [{ path: "src/main.rs", file: "0.json" }],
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
  process.env.PULL_NUMBER = "17";
  process.env.REVIEW_ACTOR = "maintainer";
  process.env.REVIEW_BASE_SHA = "a".repeat(40);
  process.env.REVIEW_HEAD_SHA = "b".repeat(40);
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
  const context = { repo: { owner: "owner", repo: "repo" } };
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
})();
