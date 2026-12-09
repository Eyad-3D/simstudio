"""What the AI access page and the help say about the AI connection is true.

Connect AI → AI access, the help (*Use an AI assistant*, *Command-line tool*,
*Python API*), Known issues, the README and the skill pack all say what an
AI app can do through LightSim's MCP server today (step 6, the owner's
decision of 1 November 2026: an agent works hands-off):

- it reads, checks, compares, runs a project and saves an edit, all without
  a question — the connection never asks the user to confirm;
- a script LightSim runs itself (the engine's own runner, the owner's B + D
  of 3 December 2026, docs/SCRIPT-RUNNER-DECISION.md) cannot reach files or
  the network at all; a script that needs Python, and every FMU, runs in an
  OS sandbox (file access to the project's folder only; a Script can open no
  network connection, and an FMU's native code is held off by the OS, which
  on Linux leaves UDP open, as Known issues says; an AppContainer on
  Windows); when that sandbox cannot be set up a run of a project with
  Script blocks or FMUs is refused with the stable code
  ``sandbox_unavailable`` rather than run less safely (the connection checks
  before any such run, ``Tools.check_run_allowed``);
- an edit is saved straight away and is recoverable: the previous version is
  kept as a backup, and an example's edit is saved as a new project; each
  edit saved to a project (and each ``lightsim edit``) is one step in the
  project's history, which the open window shows at once and undoes, or the
  agent's whole session, in one click (held in test_history.py and the
  browser test e2e/ai04-live.spec.ts);
- it does NOT read the trust list that ``lightsim ai trust`` keeps: only
  Python code that goes through ``lightsim.ai_access.AgentSession`` does,
  and the plain ``lightsim`` package and ``lightsim run`` read no AI access
  setting at all;
- the command-line tool (``lightsim run``, ``lightsim-backend run``) is
  hands-off for every run, since it cannot tell an agent from a person:
  Script blocks and FMUs as above with no approval, a run refused only when
  it needs the sandbox and that cannot be set up;
  ``LIGHTSIM_STRICT_SANDBOX=0`` gives a person the app's rules (held in
  test_cli.py and test_agent_bench.py);
- LightSim's own approval of Script code (app/script_trust.py) does NOT
  apply to an AI app's run: the runner and the sandbox are the safety, so a
  brand-new script the assistant writes runs without the **Run scripts**
  approval (that approval still guards a run a person starts in the app, so
  the pages about it say "in the app": the command-line tool asks nothing);
- the AI apps' audit log has a line for each call that reaches a tool, but
  not for a run sent as a task that is refused before it starts, or a call
  LightSim cannot read (a tool it does not have, arguments that are not an
  object);
- the connection reads the settings before every tool call, and
  ``AgentSession`` reads them once, when the session starts;
- while AI access is off (the user's switch or the organisation's policy)
  every tool call is refused, but an AI app can still read the skill pack
  and the part library that come with LightSim.

The behaviour is held in test_mcp_server.py (``test_reading_asks_the_user_
nothing``, ``test_edits_are_dry_runs_and_saving_is_direct``,
``test_script_projects_run_in_the_sandbox_or_are_refused``,
``test_every_script_run_is_sandboxed_and_the_trust_list_is_not_read``,
``test_an_agents_new_script_runs_without_approval``,
``test_what_the_audit_log_leaves_out``,
``test_every_tool_call_is_refused_while_ai_access_is_off``) and in
test_agent_sandbox.py (the strict sandbox and the refusal). This file holds
the rest of the facts and the words: the page, the help and the other places
that repeat the claim must say it, must not say the old claim again (that the
trust list governs AI apps, or that the connection asks before an edit or a
run), and must not say more than the code does.

When the behaviour changes, change these tests with the page and the help.
"""
from __future__ import annotations

import functools
import json
import os
import re
from pathlib import Path

import pytest
from conftest import allow_ai

import lightsim as ls
from app.ai.access import AuditLog, Policy
from app.ai.engine import Engine
from app.ai.mcp_server import McpServer
from app.ai.tools import TOOLS
from lightsim.ai_access import AUDIT_NAME, AccessDenied, AgentSession
from lightsim.cli import main

ROOT = Path(__file__).resolve().parents[2]
PANEL = "frontend/src/components/AiAccessPanel.tsx"
HOWTO = "docs/help/how-to/use-an-ai-assistant.md"
COMMAND_LINE = "docs/help/reference/command-line.md"
PYTHON_API = "docs/help/reference/python-api.md"
KNOWN_LIMITS = "docs/KNOWN-LIMITS.md"
RELEASE_NOTES = "docs/RELEASE-NOTES.md"
README = "README.md"
DEPLOY = "docs/help/how-to/deploy-for-it.md"
CONNECT = "frontend/src/components/AiConnectDialog.tsx"
SKILL = "backend/app/ai/skills/lightsim-write-a-script-block/SKILL.md"
SKILL_LIMITS = "backend/app/ai/skills/lightsim-what-it-cannot-do/references/known-limits.md"
BENCH = "benchmarks/agent/README.md"
SCRIPT_API = "docs/help/reference/script-api.md"
OPEN_SCRIPTS = "docs/help/how-to/open-a-project-with-scripts.md"
#: the record of the bench's baseline, measured before the hands-off change:
#: it tells what the old tools did, so it keeps their words
RECORDS = {"benchmarks/agent/BASELINE.md"}


# -- the Python side, as the page and the help describe it -----------------------


def test_the_lightsim_package_and_command_read_no_ai_setting():
    # AI access is off in every test (conftest), yet the package and the
    # command work, and only AgentSession refuses
    project = ls.load("bev-car")
    assert project.check() is not None
    assert main(["check", "bev-car"]) == 0
    with pytest.raises(AccessDenied, match="off"):
        AgentSession().open("bev-car")


def test_lightsim_ai_log_lists_only_the_calls_through_agentsession(tmp_path, monkeypatch, capsys):
    projects = tmp_path / "projects"
    monkeypatch.setenv("LIGHTSIM_PROJECTS_DIR", str(projects))
    allow_ai(projects)
    server = McpServer(Engine(user_folder=projects), Policy(), AuditLog(projects))
    server.handle({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {
        "name": "lightsim_list_projects", "arguments": {},
        "_meta": {"io.modelcontextprotocol/protocolVersion": "2026-07-28"}}})
    AgentSession(client="python").list_projects()

    assert main(["ai", "log", "--json"]) == 0
    logged = json.loads(capsys.readouterr().out)
    assert [e["tool"] for e in logged] == ["list_projects"]  # AgentSession's name for it
    assert logged[0]["arguments"]["client"] == "python"
    own = (projects / ".ai" / "audit.jsonl").read_text(encoding="utf-8")
    assert "lightsim_list_projects" in own, "an AI app's calls go to the projects folder's log"
    assert AUDIT_NAME == "ai-audit.jsonl"  # the other one, beside the settings


def test_agentsession_reads_the_settings_when_the_session_starts(tmp_path, monkeypatch):
    projects = tmp_path / "projects"
    monkeypatch.setenv("LIGHTSIM_PROJECTS_DIR", str(projects))
    allow_ai(projects)
    session = AgentSession()
    Path(os.environ["LIGHTSIM_AI_SETTINGS"]).write_text(json.dumps({"version": 1, "enabled": False}),
                                                         encoding="utf-8")
    assert session.list_projects(), "a session keeps the settings it started with"
    with pytest.raises(AccessDenied, match="off"):
        AgentSession().list_projects()


def test_the_run_case_tool_tells_an_agent_what_it_will_meet():
    description = next(t for t in TOOLS if t["name"] == "run_case")["description"]
    assert "not asked to confirm" in description
    assert "cannot reach files or the network at all" in description
    assert "operating system's sandbox" in description and "sandbox_unavailable" in description
    assert "you are not asked to get it approved" in description
    assert "has not been approved" not in description  # the hands-off change
    edit = next(t for t in TOOLS if t["name"] == "model_edit")["description"]
    assert "saved straight away (you are not asked to confirm)" in edit
    assert "backup" in edit and "undo it" in edit
    assert "one step in the project's history" in edit and "with one click" in edit
    assert "reason" in next(t for t in TOOLS if t["name"] == "model_edit")["inputSchema"]["properties"]


# -- the words -------------------------------------------------------------------


def text(rel: str) -> str:
    """A file's text with every run of white space as one space and the JSX
    ``{" "}`` gone, so a sentence is found wherever the line breaks fall."""
    raw = (ROOT / rel).read_text(encoding="utf-8").replace('{" "}', " ")
    return re.sub(r"\s+", " ", raw)


#: an agent works hands-off (the page, the help, Known issues, the README)
HANDS_OFF = "an agent works hands-off"
NO_QUESTION = "the connection never asks you to confirm"
#: where a script runs: LightSim's own runner, or the sandbox; refused where it cannot be set up
OWN_RUNNER = "a script LightSim runs itself cannot reach files or the network at all"
OWN_RUNNER_ = "A" + OWN_RUNNER[1:]  # (where it starts a sentence)
SANDBOXED = "a script that needs Python, and every FMU, runs in"
REFUSED = "is refused with the code `sandbox_unavailable` rather than run less safely"
#: an edit is saved and recoverable
SAVED = "an edit is saved straight away"
RECOVER = "the previous version is kept as a backup"
#: an edit is one step of the project's history, live in the window, undone in one click
LIVE = "the open LightSim window shows it at once, and one click undoes it or the agent's whole session"
#: a brand-new script an agent writes runs, no approval asked
NO_APPROVAL = "runs straight away, with no **Run scripts** approval"
#: when the settings are read (the page, the help)
FRESH = "before every tool call"
STARTS = "reads them when it starts a session"
#: what an AI app still gets while access is off (the page, the help, the IT page)
STILL = "can still read the skill pack and the part library that come with LightSim"
#: what the AI apps' log leaves out (the help, Known issues)
UNLOGGED = "a run sent as a task that LightSim refuses before it starts"
UNREAD = "a call LightSim cannot read, such as one of a tool it does not have"


#: sentences each place must keep saying (after text())
MUST_SAY = {
    PANEL: [
        "An AI app you connected reads these settings " + FRESH + ".",
        "Python code that uses <code>lightsim.ai_access.AgentSession</code> " + STARTS + ".",
        "A connected AI app can read, check, run and edit projects, without asking you.",
        "It sees the projects in the folders you add here, and the examples if ticked.",
        "Scripts and FMUs it runs are sandboxed, or the run is refused.",
        "Every edit it saves can be undone with one click, or the whole session at once.",
        "Off: every tool call from an AI tool is refused.",
        "While AI access is off, a connected AI app " + STILL + ".",
        "An AI agent works hands-off: the connection never asks you to confirm.",
        "saved straight away. An example is saved as a new project, and the previous version is kept as a backup",
        "Each edit saved to a project is one step in the project's history, with the AI app's reason: " + LIVE,
        OWN_RUNNER,
        SANDBOXED + " an OS sandbox with access to the project's folder only, and no network — a "
        "Script can open none, and an FMU's native code is held off by the OS",
        "a run of a project with Script blocks or FMUs is refused with the code <code>sandbox_unavailable</code> "
        "rather than run less safely",
        "A brand-new script an assistant writes runs straight away, with no <b>Run scripts</b> approval",
        "A run you start yourself in LightSim still asks you to approve new script code",
        "The command-line tool (<code>lightsim run</code>) runs every project the same way, with no approval: "
        "it cannot tell an agent from a person.",
        "Only Python code that uses <code>lightsim.ai_access.AgentSession</code> reads it",
        "The connection for AI apps does not read this list.",
    ],
    HOWTO: [
        "AI agent works hands-off: the connection never asks you to confirm",
        "and run a project, with no question to you",
        "an edit is saved straight away, and is recoverable",
        "Each edit it saves to a project is one step in the project's history, with the reason the "
        "assistant gives, which AI app made it and in which session: " + LIVE,
        "your next Save keeps both: neither overwrites the other",
        OWN_RUNNER_,
        "and every FMU, runs in an OS sandbox: access to the project's folder only, and no network — "
        "a Script can open none, and an FMU's native code is held off by the OS",
        "a run of a project with Script blocks or FMUs is refused with the code `sandbox_unavailable` "
        "rather than run less safely",
        "A brand-new Script block the assistant writes " + NO_APPROVAL,
        "A run you start yourself in LightSim still asks you to approve new script code",
        "The command-line tool (`lightsim run`) runs every project the same way, with no approval: it "
        "cannot tell an agent from a person",
        UNLOGGED, UNREAD,
        "An AI app you connected reads them " + FRESH + ", and Python code that goes through "
        "`lightsim.ai_access.AgentSession` " + STARTS + ".",
        "Off, every tool call from an AI tool is refused; a connected AI app " + STILL + ".",
        "an assistant already connected can use none of LightSim's tools",
        "**Trusted projects (Python package only)**",
        "Only Python code that uses `AgentSession` reads this list",
        "The connection for AI apps does not read it",
    ],
    COMMAND_LINE: [
        "Two things read these settings",
        "(`lightsim-backend mcp`, the MCP server) " + FRESH + ", and Python code that goes through "
        "`lightsim.ai_access.AgentSession`, when it starts a session",
        "The connection for AI apps does not read the list.",
        "An agent works hands-off: the connection never asks you to confirm",
        OWN_RUNNER_,
        SANDBOXED + " an OS sandbox: access to the project's folder only",
        "refused with the code `sandbox_unavailable`",
        "a brand-new script the assistant writes runs without the app's **Run scripts** approval",
        "The last calls made through `AgentSession`",
        # the command-line tool is hands-off for every run (it cannot tell who runs it)
        "The tool cannot tell an AI agent from a person, and an agent must never wait on a person, "
        "so this holds for every run.",
        "set the environment variable `LIGHTSIM_STRICT_SANDBOX=0`",
        "The command-line tool is hands-off as well: `lightsim run`, and the engine program's "
        "`lightsim-backend run`, hold every run to the same rules, with no **Run scripts** approval",
        "In place it keeps each version it replaces in `<file>-backups`",
        "The save is one step in the project's history, with `--reason`: the open LightSim window shows "
        "it at once, and one click undoes it or the whole session",
        "Each edit it saves to a project is one step in the project's history, with the `reason` it "
        "gives: the open LightSim window shows it at once, and one click undoes it or the agent's whole "
        "session",
        # the command line's own paragraph: no network for a Script, the OS for
        # an FMU, and where the per-platform detail is (Linux lets UDP out)
        "with access to the project's folder only and the network held off — a Script can open no "
        "connection, and an FMU's native code is held off by the OS ([Known issues](../../KNOWN-LIMITS.md) "
        "has the per-platform detail)",
    ],
    # the approval of scripts from elsewhere is the app's; the command line asks nothing
    SCRIPT_API: [
        "Scripts that came with a project from another computer run in the app, on either, only after "
        "you approve them",
        "The command-line tool (`lightsim run`) and AI apps ask for no approval: a script that needs "
        "Python runs in the OS sandbox, or the run is refused where that sandbox cannot be set up",
    ],
    OPEN_SCRIPTS: [
        "so the LightSim app shows it to you and asks before it runs",
        "The command-line tool (`lightsim run`) and AI apps do not ask: a script runs on LightSim's own "
        "Script runner, which cannot reach a file or the network, or, when it needs Python, in an OS "
        "sandbox with access to the project's folder only; where that sandbox cannot be set up, the "
        "run is refused",
    ],
    PYTHON_API: [
        "the `lightsim` package does not read the AI access settings",
        "reads the same settings (all but the trust list) before every tool call, and does not use "
        "`AgentSession`",
        "It reads the settings when you create it, so a change takes effect in the next session.",
        "The connection for AI apps works hands-off: it never asks you to confirm",
        # (9) AgentSession is the one agent door not yet hands-off; the page says so and why
        "`AgentSession`, the Python-library door, is **not** hands-off yet: it still raises "
        "`ConfirmationRequired` before it saves or runs",
        "The owner has not yet decided this door, so it keeps today's confirmation and trust list",
        "the command-line tool (`lightsim run`, and the engine program's `lightsim-backend run`), "
        "which holds every run to them",
        "A run from Python (`project.run()`) keeps the app's rules",
    ],
    KNOWN_LIMITS: [
        "**AI apps work hands-off; the trust list is not used.**",
        "The connection for AI apps (the MCP server) never asks you to confirm",
        OWN_RUNNER_,
        SANDBOXED + " an OS sandbox — file access to the project's folder only, and the network "
        "held off as the *Scripts* and *FMU* entries above set out",
        "the connection checks before such a run, so it refuses one there even when its scripts need "
        "no Python",
        "an FMU's native code is stopped by the OS, which on Linux blocks TCP from kernel 6.7 on "
        "but not UDP or local sockets, so attach only FMUs you trust",
        "a run of a project with Script blocks or FMUs is refused with the code `sandbox_unavailable` "
        "rather than run less safely",
        "edit it saves is recoverable (the previous version kept as a backup, an example saved "
        "as a new project)",
        "Each edit it saves to a project, and each `lightsim edit`, is one step in the project's "
        "history: " + LIVE,
        "A change made to the file by anything else (a text editor, a git pull, an agent writing the "
        "file directly) is not in the history",
        "`lightsim run` and the `lightsim` package read no AI access setting at all",
        "The command-line tool (`lightsim run`, `lightsim-backend run`) is hands-off too: it cannot "
        "tell an agent from a person, so every run of it holds FMUs, and Script blocks that need "
        "Python, to the same sandbox with no approval, or is refused; `LIGHTSIM_STRICT_SANDBOX=0` "
        "gives a person the app's rules instead.",
        "a brand-new script the assistant writes runs without the **Run scripts** approval",
        "`lightsim ai log` lists only the calls made through `AgentSession`",
        "That log leaves out " + UNLOGGED + ", and " + UNREAD + ".",
    ],
    README: [
        "it works hands-off (it never asks you to confirm); " + OWN_RUNNER + ", and " + SANDBOXED
        + " an OS sandbox or the run is refused when that sandbox cannot be set up",
        "it does not read the `lightsim ai trust` list",
        "each edit it saves (and each `lightsim edit`) is one step in the project's history, with its "
        "reason: the open window shows it at once, and one click undoes it or the agent's whole session",
        "the trust list that only Python code using `AgentSession` reads",
        "Script blocks keep today's rules: approved code only in a run started in the app, no approval "
        "for the command-line tool and AI apps",
    ],
    RELEASE_NOTES: [
        "the connection for AI apps does not read that list",
        "it works hands-off: it never asks you to confirm",
        "the engine itself refuses to run such code in a run started in the app or from Python (the "
        "command-line tool and AI apps run it with no approval, on LightSim's own runner or, when it "
        "needs Python, in the OS sandbox",
        OWN_RUNNER + ", and " + SANDBOXED + " an OS sandbox (an AppContainer on Windows), or the run "
        "is refused where that sandbox cannot be set up",
        "its tool calls go into a local log, `.ai/audit.jsonl` in the projects folder (*Known issues* "
        "lists the calls it leaves out)",
    ],
    DEPLOY: [
        "`off`: AI apps get none of your projects from LightSim. Every tool call from a connected "
        "assistant is refused (it " + STILL + ")",
        # scriptTrust is the app's prompt
        "This is for runs started in the app: the command-line tool and AI apps ask nothing: "
        + OWN_RUNNER + ", and a script that needs Python runs only in the OS sandbox",
    ],
    CONNECT: [
        "It works hands-off: it does not ask you to confirm.",
        "A script LightSim runs itself cannot reach files or the network at all; " + SANDBOXED
        + " a sandbox, and the run is refused where that sandbox cannot be set up.",
    ],
    SKILL: [
        "The `lightsim ai trust` list plays no part",
        OWN_RUNNER,
        "a script that needs Python, and every FMU, runs in the operating system's sandbox",
        "the connection refuses a run of any project with Script blocks or FMUs, with the code "
        "`sandbox_unavailable`",
        "A script you write or change with `model_edit` runs straight away",
        "the connection for AI apps asks nobody to approve it",
        "The connection does not ask the user to confirm a run.",
    ],
    SKILL_LIMITS: [  # only the first sentence of the entry reaches the skill pack
        "**AI apps work hands-off; the trust list is not used.**",
        "The connection for AI apps (the MCP server) never asks you to confirm",
    ],
    BENCH: [  # what an agent meets in a try, after the hands-off change
        "During a try nobody answers questions, and LightSim asks none: it works hands-off",
        "`lightsim edit` saves in `cli` mode the same way",
        "the MCP server and the `lightsim` command run a project's Script blocks and FMUs with no "
        "approval: " + OWN_RUNNER,
        "An agent that still stops to ask its user has chosen to",
    ],
}


def test_the_mcp_bundle_tells_an_ai_app_what_the_connection_does():
    # The .mcpb bundle's manifest is what an AI app shows when it installs
    # LightSim's connection; it used to say the connection asks before it saves
    # or runs a project with Script blocks.
    import importlib.util

    spec = importlib.util.spec_from_file_location("build_mcpb", ROOT / "scripts" / "mcp" / "build-mcpb.py")
    builder = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(builder)
    long = builder.manifest("0.0.0")["long_description"]
    assert "works hands-off: it never asks you to confirm" in long
    assert ("a script LightSim runs itself cannot reach files or the network at all; a script that "
            "needs Python, and every FMU, runs in the operating system's sandbox, and the run is "
            "refused where that sandbox cannot be set up") in long
    assert "recoverable from the project's backups" in long
    assert "one step in the project's history that the open app shows and undoes in one click" in long
    assert not [c for c in OVERSTATED if c in long.lower()]


@pytest.mark.parametrize("rel", MUST_SAY)
def test_every_place_says_what_the_connection_does_today(rel):
    page = text(rel)
    missing = [s for s in MUST_SAY[rel] if s not in page]
    assert not missing, f"{rel} no longer says: {missing}"


#: the claim these places used to make: the trust list decides what an AI
#: app may run. It is false (the connection never reads the list).
OLD_CLAIMS = [
    "only once you trust it",
    "enforced by the engine for every ai tool",
    "hold for every ai tool",
    "runs only after you trust it",
    "lets ai tools run this project's script blocks",
    "projects whose script blocks ai tools may run",
    "a project file whose script blocks ai tools may run",
    "a run of a trusted project with script blocks",
    "go through `lightsim.ai_access.agentsession` instead, which keeps",
    "reach projects only through :class:`agentsession`",
    "replaces this with a per-project",
    "untrust a project's script blocks",
    "trusting a project's script blocks (`lightsim ai trust <file>`) and hiding",
    "let ai tools run this project's script blocks (after you confirm)",
    "rules every ai tool works under",
    "the trusted script projects",
]
#: the confirmation the connection no longer asks for; and claims stronger
#: than the code. (--trust-scripts is no longer forbidden as a bare token: the
#: server now accepts and ignores it for an old connection config — app/ai/
#: cli.py names it in that back-compat note — so only the old instruction to
#: ADD it is forbidden, below.)
OVERSTATED = [
    # the MCP connection's removed confirmation claims (the Python AgentSession
    # still confirms, so a generic "needs confirmation" is not forbidden)
    "asks you before it saves",
    "asks you before it runs",
    "lightsim asks you first",
    "a yes sent again",
    "an answer the ai app sends again",
    "sends your answer again",
    "cannot tell who answered",
    "does not show the code",
    "cannot ask you is refused",
    "does not check whether the app can ask",
    "add --trust-scripts",
    "add `--trust-scripts`",
    "pass --trust-scripts",
    "input_required",
    "elicitation",
    "asks you each time",
    "before each run",
    "confirm each run",
    "confirm each change",
    "every call is logged",
    "every tool call an ai app makes, allowed or refused",
    "every call from an ai tool is refused",
    "get nothing from lightsim",
    # the command line's old rules: a plain run asked about new script code, and
    # only an agent runner's LIGHTSIM_STRICT_SANDBOX=1 made it hands-off
    "is for people and keeps today's behaviour",
    "asks about script code it does not know",
    "lightsim_strict_sandbox=1",
    # the Windows sandbox is built (an AppContainer with no capabilities, not
    # the stricter LPAC), and lightsim edit saves, keeping every version
    "today, on windows",
    "where the appcontainer is not built yet",
    "where that sandbox is not built yet",
    "low-privilege appcontainer",
    "has no command that saves",
    "previous version as `<file>.bak`",
    # scripts from elsewhere wait for an approval only in the app: the
    # command-line tool and AI apps run them in the sandbox, asking nothing
    "from another computer run only after you approve them",
    "so lightsim shows it to you and asks before it runs",
    "refuses to run such code, for every kind of run",
    "script blocks keep today's checks (approved code only",
    # "no network" flat, for a sandbox that holds FMUs too: on Linux an FMU's
    # native code can still send UDP (Known issues), so each place says a
    # Script opens no connection and the OS holds an FMU off
    "with access to the project's folder only and no network",
    "fmus runs in an os sandbox (no network",
    "(no network, no file access outside the project), which needs landlock",
    "fmu '{spec.label}' cannot be run os-confined (no network",
    "must run os-confined (no network, file access to the project only)",
    "os-confined (no network, no file access outside the project), and the run",
    "strict os sandbox (no network, project-only files)",
    "strict agent sandbox (file-confined, no network)",
    # an agent's edit is live in the window and undone in one click (step 6)
    "until a live one-click undo lands",
    "reopen it there to see the change",
    "until an agent's change is a live",
]
#: a mention of the trust command must say, near it, who reads the list
WHO_READS = ("AgentSession", "does not read", "is not read", "plays no part", "not used")


#: folders the scan does not enter: tests (they quote the old claims to forbid
#: them), installed packages, build output and caches
_NOT_SCANNED = {"tests", "node_modules", "dist", "build", "target", "__pycache__", "venv"}
_TEXT = (".md", ".py", ".ts", ".tsx", ".js", ".mjs", ".cjs", ".toml", ".yml", ".yaml", ".html")


@functools.lru_cache(maxsize=1)
def _places() -> tuple[Path, ...]:
    """Every text file of the repository that could repeat a claim, wherever
    it is: the docs, the help, the page, the engine's and the package's words,
    the scripts, the bench, the workflows. A list of folders missed the MCP
    bundle's manifest (scripts/) and the bench's README. Left out: the tests,
    unit tests beside the code (``*.test.*``), what is installed or built, and
    the records of the past (RECORDS)."""
    found = []
    for folder, subs, names in os.walk(ROOT):
        subs[:] = [s for s in subs if s not in _NOT_SCANNED and (s == ".github" or not s.startswith("."))]
        for name in names:
            f = Path(folder) / name
            if (f.suffix in _TEXT and ".test." not in name
                    and f.relative_to(ROOT).as_posix() not in RECORDS):
                found.append(f)
    return tuple(sorted(found))


#: a comment marker at the start of a line (``//``, ``#``, ``/**``, `` * ``)
_MARKER = re.compile(r"^[ \t]*(?://+|#+|/\*+|\*/|\*(?=\s))[ \t]?", re.M)


def flat(f: Path) -> str:
    """A file's words as one line: comment markers at line starts gone and
    every run of white space one space, so a sentence is found across the
    lines of a comment too."""
    return _flat(f.read_text(encoding="utf-8"))


def _flat(raw: str) -> str:
    return re.sub(r"\s+", " ", _MARKER.sub("", raw))


def test_the_places_to_check_are_found():
    names = {f.name for f in _places()}
    assert _flat("// the rules every AI tool\n// works under") == "the rules every AI tool works under"
    assert _flat("/** Trust:\n *  only here */") == "Trust: only here */"
    assert {"AiAccessPanel.tsx", "AiConnectDialog.tsx", "use-an-ai-assistant.md", "command-line.md",
            "deploy-for-it.md", "KNOWN-LIMITS.md", "README.md", "ai_access.py", "mcp_server.py",
            "ai01-access.spec.ts", "SKILL.md", "known-limits.md", "tools.py", "policy.js",
            "build-mcpb.py", "run.py", "guard.py", "ci.yml", "write-speed-limiter.toml"} <= names
    rel = {f.relative_to(ROOT).as_posix() for f in _places()}
    assert BENCH in rel and "scripts/mcp/build-mcpb.py" in rel
    assert not RECORDS & rel and not any(r.startswith("backend/tests/") for r in rel)


def test_no_place_repeats_the_old_claim():
    found = []
    for f in _places():
        page = flat(f).lower()
        found += [f"{f.relative_to(ROOT)}: {claim}" for claim in OLD_CLAIMS if claim in page]
    assert not found, "these still say the trust list governs AI apps:\n" + "\n".join(found)


def test_no_place_says_more_than_the_connection_does():
    found = []
    for f in _places():
        page = flat(f).lower()
        found += [f"{f.relative_to(ROOT)}: {claim}" for claim in OVERSTATED if claim in page]
    assert not found, "these say more than the AI connection does:\n" + "\n".join(found)


def test_every_mention_of_the_trust_command_says_who_reads_the_list():
    lonely = []
    for f in _places():
        page = flat(f)
        for m in re.finditer(r"lightsim ai trust", page):
            near = page[max(0, m.start() - 500): m.end() + 500]
            if not any(w in near for w in WHO_READS):
                lonely.append(f"{f.relative_to(ROOT)}: …{page[max(0, m.start() - 60): m.end() + 60]}…")
    assert not lonely, "a mention of `lightsim ai trust` that does not say who reads the list:\n" + "\n".join(lonely)
