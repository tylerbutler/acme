"""Run repository-bound Actions stages around the gh-aw agent job."""

from dataclasses import asdict, replace
from datetime import datetime, timezone
import hashlib
import html
from http.client import HTTPSConnection, HTTPException
import json
import os
from pathlib import Path
import re
import time
from urllib.parse import parse_qs, urlsplit

from .evidence import build_evidence
from .executor import ExecutorConfig, Incomplete
from .github import Backend, PREVIOUS_WORKFLOW, WORKFLOW
from .inventory import Inventory, REPOSITORY, RUN_LIMITS as LIMITS, SETTINGS, digest
from .reasoning import MODEL_ID, REQUESTED_MODEL, load_json, parse_json, review_assessment
from .reconcile import reconcile_inventory


MAX_WRITES = 20
MAX_CREDITS = 5000
MAX_ASSESSMENT_CHARACTERS = 1_000_000
SUBMISSION = "submit_assessment"


def request(method, endpoint, payload, timeout):
    connection = HTTPSConnection("api.github.com", timeout=timeout)
    try:
        connection.request(method, "/" + endpoint, None if payload is None else json.dumps(payload), {
            "Authorization": "Bearer " + os.environ["GH_TOKEN"],
            "Accept": "application/vnd.github+json", "User-Agent": "acme-issue-management",
            "Content-Type": "application/json",
        })
        response = connection.getresponse()
        if not 200 <= response.status < 300:
            raise OSError(f"GitHub {method} {endpoint}: HTTP {response.status}")
        raw = response.read(LIMITS.response_bytes + 1)
        if len(raw) > LIMITS.response_bytes:
            raise Incomplete("GitHub response exceeded the byte limit")
        return json.loads(raw) if raw else None, response.getheader("Link")
    finally:
        connection.close()


class API:
    def __init__(self, state, write=False):
        self.state = state
        self.write = write
        self.deadline = time.monotonic() + state["started"] + LIMITS.seconds - time.time()

    def __call__(self, endpoint, method="GET", payload=None):
        root = f"repos/{REPOSITORY}"
        if endpoint != root and not endpoint.startswith(root + "/"):
            raise ValueError("Request outside the approved repository")
        if method == "GET":
            if self.state["reads"] >= LIMITS.requests:
                raise Incomplete("Shared read budget exhausted")
            self.state["reads"] += 1
        else:
            if not self.write or self.state["writes"] >= MAX_WRITES:
                raise Incomplete("Writes disabled or exhausted")
            self.state["writes"] += 1
        remaining = self.deadline - time.monotonic()
        if remaining <= 0:
            raise Incomplete("Shared deadline exhausted")
        data, link = request(method, endpoint, payload, min(remaining, 30))
        query = parse_qs(urlsplit(endpoint).query)
        if "page" not in query:
            return data
        if not isinstance(data, list) or len(data) > 100:
            raise Incomplete("Invalid GitHub page")
        page = int(query["page"][0])
        next_page = None
        if link:
            matches = re.findall(r'<([^<>]+)>;\s*rel="([^"]+)"', link)
            if not matches or len(matches) != len(link.split(",")):
                raise Incomplete("Malformed GitHub pagination")
            for url, rel in matches:
                if rel == "next":
                    if next_page is not None:
                        raise Incomplete("Repeated next page")
                    next_page = int(parse_qs(urlsplit(url).query)["page"][0])
                    if next_page != page + 1:
                        raise Incomplete("GitHub page skipped")
        return {"items": data, "next": next_page, "complete": next_page is None}


def gate(stage):
    env = os.environ
    ref = env["GITHUB_REF"]
    event = env["GITHUB_EVENT_NAME"]
    label = env.get("ISSUE_LABEL") or None
    if label and (len(label) > 50 or not label.isprintable()):
        raise ValueError("Select one existing label name")
    if (
        env["GITHUB_REPOSITORY"] != REPOSITORY or not SETTINGS["report_issue"]
        or not ref.startswith("refs/heads/")
        or env["GITHUB_WORKFLOW_REF"] != f"{REPOSITORY}/{WORKFLOW}@{ref}"
        or event not in ("workflow_dispatch", "schedule")
        or event == "schedule" and not SETTINGS["schedule"]
        or env["APPLY"] not in ("true", "false")
        or stage == "apply" and env["APPLY"] != "true"
    ):
        raise ValueError("Workflow repository, event, ref or apply mode do not match")
    return {
        "repository": REPOSITORY, "repository_id": int(env["GITHUB_REPOSITORY_ID"]),
        "run_id": str(int(env["GITHUB_RUN_ID"])), "attempt": int(env["GITHUB_RUN_ATTEMPT"]),
        "revision": env["GITHUB_SHA"], "branch": ref[11:], "event": event,
        "settings": digest(SETTINGS), "apply": env["APPLY"] == "true",
        "label": label,
    }


def file_digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def write_output(value):
    with Path(os.environ["GITHUB_OUTPUT"]).open("a") as stream:
        stream.write(f"digest={value}\n")


def save_submission(artifact, target):
    """Keep the raw submission before any check can fail."""
    source = artifact / "safeoutputs.jsonl"
    raw = b""
    if source.is_file():
        with source.open("rb") as stream:
            raw = stream.read(LIMITS.response_bytes + 1)
    target.write_bytes(raw)
    if len(raw) > LIMITS.response_bytes:
        raise ValueError("The submission exceeds the byte limit")


def read_submission(path):
    """Read the one submitted assessment.

    gh-aw rewrites mentions and links in agent_output.json. Exact quotes need the raw record.
    """
    entries = [parse_json(line) for line in path.read_bytes().split(b"\n") if line.strip()]
    found = submissions(entries)
    if len(found) != 1:
        raise ValueError(f"Expected one submitted assessment, found {len(found)}")
    text = found[0].get("assessment")
    if not isinstance(text, str) or len(text) > MAX_ASSESSMENT_CHARACTERS:
        raise ValueError("The submitted assessment is not a string within the length limit")
    return parse_json(text)


def submissions(entries):
    if not isinstance(entries, list) or not all(isinstance(entry, dict) for entry in entries):
        raise ValueError("Invalid agent output")
    return [entry for entry in entries if str(entry.get("type")).replace("-", "_") == SUBMISSION]


def read_usage(artifact):
    """Return the model and the AI credits that the gh-aw proxy recorded."""
    path = artifact / "agent_usage.json"
    usage = load_json(path, 100_000) if path.is_file() else {}
    model = usage.get("primary_model")
    # The proxy can add the release date to the model name.
    if model is not None and not re.fullmatch(re.escape(MODEL_ID) + r"(-\d{4}-\d{2}-\d{2})?", str(model)):
        raise ValueError("The agent used an unexpected model; no fallback")
    return {"observed_model": model, "ai_credits": usage.get("ai_credits")}


def capture(folder, evidence_folder, state, identity, report):
    state["identity"] = identity
    api = API(state)
    backend = Backend(api, identity)
    backend.authorize()
    state["workflow_id"] = backend.run.workflow_id
    inventory = Inventory(api, LIMITS).capture(datetime.now(timezone.utc).isoformat())
    (folder / "inventory.json").write_text(json.dumps(inventory))
    if not inventory["complete"]:
        raise Incomplete("; ".join(inventory["gaps"]))
    if (inventory["revision"] != identity["revision"] or inventory["branch"] != identity["branch"]
            or inventory["repository_id"] != identity["repository_id"]):
        raise Incomplete("Capture changed repository or policy revision")
    evidence = build_evidence(inventory, identity["label"])
    report["scope"] = asdict(evidence.scope)
    if not evidence.scope.assessed:
        raise Incomplete("No selected open issue fits the evidence limit")
    evidence_folder.mkdir(exist_ok=True)
    for name, content in evidence.files.items():
        (evidence_folder / name).write_bytes(content)
    state.update(inventory=inventory["digest"], evidence=evidence.digest())
    (folder / "state.json").write_text(json.dumps(state))
    write_output(file_digest(folder / "state.json"))


def load_capture(folder, identity):
    """Load the evidence from the capture job. Compare it with the digest that the job reported."""
    if file_digest(folder / "state.json") != os.environ["CAPTURE_DIGEST"]:
        raise ValueError("Captured evidence changed")
    state = load_json(folder / "state.json")
    if state["identity"] != identity or not 0 <= time.time() - state["started"] < LIMITS.seconds:
        raise Incomplete("Mismatched or expired workflow evidence")
    inventory = load_json(folder / "inventory.json", LIMITS.bytes * 2)
    if (not inventory["complete"] or inventory["digest"] != state["inventory"]
            or digest({k: v for k, v in inventory.items() if k != "digest"}) != state["inventory"]):
        raise ValueError("Captured evidence changed")
    evidence = build_evidence(inventory, identity["label"])
    if evidence.digest() != state["evidence"]:
        raise ValueError("Captured evidence changed")
    return state, inventory, evidence.scope


def review(folder, inventory, scope, report):
    """Keep the valid issue results. Report each issue without one."""
    result = review_assessment(inventory, read_submission(folder / "submission.jsonl"), scope.assessed)
    accepted = replace(
        scope, assessed=tuple(sorted(row["number"] for row in result.assessment["issues"])),
        unassessed=tuple(sorted(scope.unassessed + result.missing)),
    )
    report.update(scope=asdict(accepted), rejected_issues=list(result.rejected))
    if not accepted.assessed:
        if result.missing:
            raise Incomplete("The assessment has no valid issue result")
        raise ValueError("Every issue result was rejected")
    return result.assessment, accepted


def execute(state, identity, inventory, assessment, scope, report, write):
    api = API(state, write=write)
    backend = Backend(api, identity)
    backend.authorize()
    if backend.run.workflow_id != state["workflow_id"]:
        raise Incomplete("Workflow identity changed")
    backend.prepare(inventory, assessment)
    if (state["reads"] >= LIMITS.requests or inventory["counts"]["records"] >= LIMITS.records
            or len(inventory["pages"]) >= LIMITS.pages or api.deadline - time.monotonic() <= 10):
        raise Incomplete("Insufficient shared budget for execution")
    config = ExecutorConfig(
        REPOSITORY, SETTINGS["report_issue"], backend.run.workflow_id, WORKFLOW,
        LIMITS.requests - state["reads"], MAX_WRITES,
        api.deadline - time.monotonic(), 20, 100, LIMITS.records - inventory["counts"]["records"],
        LIMITS.open_issues, 5000, LIMITS.specs, LIMITS.pages - len(inventory["pages"]), 200_000,
        previous_workflow_path=PREVIOUS_WORKFLOW,
    )
    report.update(reconcile_inventory(
        inventory, lambda _: assessment, backend, config, no_write=not write, scope=scope,
    ))
    recovery = [f"#{item['number']} was rejected: {item['reason']}" for item in report["rejected_issues"]]
    recovery += backend.pending_creations()
    report["recovery"] += recovery
    if recovery and report["status"].startswith("complete/"):
        report["status"] = "incomplete"


def write_summary(stage, state, report):
    with Path(os.environ["GITHUB_STEP_SUMMARY"]).open("a") as stream:
        stream.write(f"### Issue management: {stage} — {report['status']}\n\n")
        stream.write(f"Reads: {state['reads']}; mutations: {state['writes']}. See `report.json` for details.\n\n")
        if report.get("rejected_issues"):
            # GitHub does not interpret Markdown in a pre element.
            stream.write("Rejected issue results:\n\n<pre>\n")
            for item in report["rejected_issues"]:
                stream.write(html.escape(f"#{item['number']}: {item['reason']}\n", quote=False))
                if "quote" in item:
                    quoted = json.dumps(item["quote"][:500], ensure_ascii=False)
                    stream.write(html.escape(f"  {item['url']}\n  {quoted}\n", quote=False))
            stream.write("</pre>\n\n")


def run(stage):
    root = Path(os.environ["RUNNER_TEMP"])
    folder = root / "issue-management"
    folder.mkdir(exist_ok=True)
    submission_file = folder / "submission.jsonl"
    checked_file = folder / "checked.json"
    state = {"started": time.time(), "reads": 0, "writes": 0}
    usage = {}
    report = {"status": "failed", "stage": stage}
    try:
        if stage == "check":
            save_submission(root / "agent", submission_file)
        identity = gate(stage)
        if stage == "capture":
            capture(folder, root / "evidence", state, identity, report)
            report["status"] = "captured"
        else:
            state, inventory, scope = load_capture(folder, identity)
            if stage == "check":
                usage = read_usage(root / "agent")
                output = load_json(root / "agent" / "agent_output.json")
                # Detection reads this file. It must have the same number of submissions.
                if len(submissions(output.get("items"))) != 1:
                    raise ValueError("Expected one submitted assessment in the scanned output")
            else:
                if file_digest(checked_file) != os.environ["CHECK_DIGEST"]:
                    raise ValueError("Checked submission changed")
                checked = load_json(checked_file)
                if (checked["capture"] != os.environ["CAPTURE_DIGEST"]
                        or checked["submission"] != file_digest(submission_file)):
                    raise ValueError("Checked submission changed")
                usage = checked["usage"]
            assessment, scope = review(folder, inventory, scope, report)
            if stage == "check":
                checked_file.write_text(json.dumps({
                    "capture": os.environ["CAPTURE_DIGEST"], "submission": file_digest(submission_file),
                    "usage": usage,
                }))
                write_output(file_digest(checked_file))
            if stage == "check" and identity["apply"]:
                # The apply job does the same fresh reads. Do not use the read budget two times.
                report["status"] = "checked"
            else:
                execute(state, identity, inventory, assessment, scope, report, write=stage == "apply")
    except (Incomplete, OSError, HTTPException, ValueError, KeyError, TypeError, AttributeError) as error:
        report.update(status="incomplete" if isinstance(error, Incomplete) else "failed",
                      recovery=[str(error)])
    report.update(run=state, limits=asdict(LIMITS) | {
        "writes": MAX_WRITES, "credits": MAX_CREDITS,
    }, model={"requested": REQUESTED_MODEL, "configured": MODEL_ID,
              "ai_credits": usage.get("ai_credits"), "observed_serving_model": usage.get("observed_model")})
    (folder / "report.json").write_text(json.dumps(report, indent=2))
    write_summary(stage, state, report)
    return int(report["status"] in ("failed", "incomplete"))
