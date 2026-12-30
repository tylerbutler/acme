"""Run repository-bound Actions stages. Keep inference separate from issue writes."""

from dataclasses import asdict
from datetime import datetime, timezone
from http.client import HTTPSConnection, HTTPException
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import time
from urllib.parse import parse_qs, urlsplit

from .evidence import build_prompt, check_evidence, evidence_directory
from .executor import ExecutorConfig, Incomplete
from .github import Backend, WORKFLOW
from .inventory import Inventory, REPOSITORY, RUN_LIMITS as LIMITS, SETTINGS, digest
from .reasoning import MODEL_ID, REQUESTED_MODEL, load_json, parse_json, validate_assessment
from .reconcile import reconcile_inventory


MAX_WRITES = 20
MAX_CREDITS = 5000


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
        or env.get("INFERENCE_ENABLED") != "true"
        or event not in ("workflow_dispatch", "schedule")
        or event == "schedule" and (not SETTINGS["schedule"] or env.get("SCHEDULE_ENABLED") != "true")
        or env["APPLY"] not in ("true", "false")
        or env["APPLY"] == "true" and env.get("WRITES_ENABLED") != "true"
        or stage in ("apply", "preview") and (stage == "apply") != (env["APPLY"] == "true")
    ):
        raise ValueError("Workflow repository, event, ref or activation gates do not match")
    return {
        "repository": REPOSITORY, "repository_id": int(env["GITHUB_REPOSITORY_ID"]),
        "run_id": str(int(env["GITHUB_RUN_ID"])), "attempt": int(env["GITHUB_RUN_ATTEMPT"]),
        "revision": env["GITHUB_SHA"], "branch": ref[11:], "event": event,
        "settings": digest(SETTINGS), "apply": env["APPLY"] == "true",
        "label": label,
    }


def assess(root, inventory, prompt, remaining):
    token = os.environ["COPILOT_GITHUB_TOKEN"]
    if not token or remaining <= 10:
        raise ValueError("No approved inference credential or insufficient time for assessment")
    with tempfile.TemporaryDirectory() as directory:
        # The CLI can read its working directory. Keep its home and usage file outside.
        home = Path(directory) / "home"
        home.mkdir()
        usage_path = Path(directory) / "usage.json"
        with evidence_directory(Path(directory) / "evidence", prompt.files) as evidence:
            # The CLI ignores standard input if the command has --prompt.
            result = subprocess.run([
                str(root / "copilot"), "--model", MODEL_ID, "--context", "default",
                "--max-ai-credits", str(MAX_CREDITS),
                "--no-custom-instructions", "--no-ask-user", "--disable-builtin-mcps",
                "--disallow-temp-dir", "--available-tools=view,grep,glob", "--silent",
                "--usage-output-file", str(usage_path),
            ], input=prompt.text, capture_output=True, cwd=evidence, timeout=remaining - 10,
                env={"HOME": str(home), "PATH": os.defpath, "COPILOT_AUTO_UPDATE": "false",
                     "COPILOT_PLUGIN_DIR_ONLY": "true", "COPILOT_MODEL": MODEL_ID,
                     "COPILOT_GITHUB_TOKEN": token})
            check_evidence(evidence, prompt.files)
        if result.returncode or len(result.stdout) > LIMITS.response_bytes:
            raise ValueError("Pinned Copilot assessment failed or exceeded the output bound")
        usage = load_json(usage_path, 100_000)
        metrics = usage.get("modelMetrics")
        cost = usage.get("totalNanoAiu")
        if (not isinstance(metrics, dict) or set(metrics) != {MODEL_ID} or not metrics[MODEL_ID]
                or type(cost) is not int or not 0 <= cost <= MAX_CREDITS * 10**9):
            raise ValueError("Missing or unexpected Copilot model or credit evidence; no fallback")
        assessment = parse_json(result.stdout)
        validate_assessment(inventory, assessment, prompt.scope.assessed)
        return assessment, cost


def run(stage):
    root = Path(os.environ["RUNNER_TEMP"])
    folder = root / "issue-management"
    folder.mkdir(exist_ok=True)
    state_file = folder / "state.json"
    inventory_file = folder / "inventory.json"
    assessment_file = folder / "assessment.json"
    state = {"started": time.time(), "reads": 0, "writes": 0}
    report = {"status": "failed", "stage": stage}
    try:
        identity = gate(stage)
        if stage == "capture":
            state["identity"] = identity
            api = API(state)
            backend = Backend(api, identity)
            backend.authorize()
            state["workflow_id"] = backend.run.workflow_id
            inventory = Inventory(api, LIMITS).capture(datetime.now(timezone.utc).isoformat())
            inventory_file.write_text(json.dumps(inventory))
            if not inventory["complete"]:
                raise Incomplete("; ".join(inventory["gaps"]))
            if (inventory["revision"] != identity["revision"] or inventory["branch"] != identity["branch"]
                    or inventory["repository_id"] != identity["repository_id"]):
                raise Incomplete("Capture changed repository or policy revision")
            state["inventory"] = inventory["digest"]
        else:
            state = load_json(state_file)
            if state["identity"] != identity or not 0 <= time.time() - state["started"] < LIMITS.seconds:
                raise Incomplete("Mismatched or expired workflow evidence")
            inventory = load_json(inventory_file, LIMITS.bytes * 2)
            if (not inventory["complete"] or inventory["digest"] != state["inventory"]
                    or digest({k: v for k, v in inventory.items() if k != "digest"}) != state["inventory"]):
                raise Incomplete("Invalid captured inventory")
            prompt = build_prompt(inventory, identity["label"])
            report["scope"] = asdict(prompt.scope)
            if not prompt.scope.assessed:
                raise Incomplete("No selected open issue fits the prompt")
            if stage == "assess":
                assessment, cost = assess(
                    root, inventory, prompt, state["started"] + LIMITS.seconds - time.time()
                )
                assessment_file.write_text(json.dumps(assessment))
                state.update(assessment=digest(assessment), model=MODEL_ID, nano_aiu=cost)
            else:
                assessment = load_json(assessment_file)
                if state["model"] != MODEL_ID or digest(assessment) != state["assessment"]:
                    raise Incomplete("Assessment or model identity changed")
                validate_assessment(inventory, assessment, prompt.scope.assessed)
                api = API(state, write=stage == "apply")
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
                )
                report.update(reconcile_inventory(
                    inventory, lambda _: assessment, backend, config, no_write=not api.write,
                    scope=prompt.scope,
                ))
                for pending in backend.pending_creations():
                    report["recovery"].append(pending)
                    if report["status"].startswith("complete/"):
                        report["status"] = "incomplete"
        if stage in ("capture", "assess"):
            state_file.write_text(json.dumps(state))
            report["status"] = "captured" if stage == "capture" else "assessed"
    except (Incomplete, OSError, HTTPException, ValueError, KeyError, TypeError, subprocess.TimeoutExpired) as error:
        report.update(status="incomplete" if isinstance(error, Incomplete) else "failed",
                      recovery=[str(error)])
    report.update(run=state, limits=asdict(LIMITS) | {
        "writes": MAX_WRITES, "credits": MAX_CREDITS,
    }, model={"requested": REQUESTED_MODEL, "configured": MODEL_ID,
              "cli_usage_model": state.get("model"), "observed_serving_model": None})
    (folder / "report.json").write_text(json.dumps(report, indent=2))
    with Path(os.environ["GITHUB_STEP_SUMMARY"]).open("a") as stream:
        stream.write(f"### Issue management: {stage} — {report['status']}\n\n")
        stream.write(f"Reads: {state['reads']}; mutations: {state['writes']}. See `report.json` for details.\n\n")
    return int(report["status"] in ("failed", "incomplete"))
