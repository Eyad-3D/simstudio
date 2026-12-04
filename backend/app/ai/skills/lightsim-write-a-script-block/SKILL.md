---
name: lightsim-write-a-script-block
description: Write or fix the Python step() function of a LightSim Script block (control strategies, custom logic, signal math), within what LightSim's script sandbox allows. Use when a model needs control logic, or a run fails with a script error.
license: See README.md of the LightSim skill pack
metadata:
  version: "0.3.0"
  app: LightSim 0.3.0
---

# Write a Script block

A Script block (`signal.script`) runs a short Python function every solver
step (10 ms) or at its `sample_time_s` if that is longer.

## The function

```python
SOC_TARGET = 55.0  # code outside step runs once per run: constants, tables


def step(t, dt, inputs, state, params):
    soc = inputs.get("soc", SOC_TARGET)   # an input port named soc
    if not state:
        state["on"] = 0.0                 # state keeps values between calls
    return {"engine_on": 1.0 if soc < SOC_TARGET else 0.0}
```

- `t`: simulated time, s; `dt`: time since the last call, s.
- `inputs`: input port values by port name; an unlinked input reads 0.
- `state`: a dict kept from call to call; empty on the first call.
- `params`: the block's own parameters.
- Return a dict of output values by port name, numbers only. A key that
  is not an output port is ignored with a warning.

## Ports

A new Script has no ports. Add them with `model_edit`:
`{"op": "add_port", "element": "HCU", "name": "soc", "direction": "input"}`.
Names become lowercase with underscores; that is the key in `inputs` and
in the returned dict. Then `connect` them (`"HCU:soc"`).

## What a script can use

`math` (no import needed), `clamp(x, lo, hi)`, `interp(table, x)` and
`interp(table, x, y)` for 1D `{x: v}` and 2D tables, and plain Python:
numbers, strings, lists, dicts, `if`, `for`, `while`, functions, `abs`,
`min`, `max`, `round`, `sum`, `len`, `range`, `sorted`.

It cannot import other modules, open files, start programs, reach the
network, define classes, or use names starting with two underscores or
attributes starting with one. Data Checks compile the code (never run it)
and report what is not allowed: run `run_checks` after every change.

## Limits and good habits

- One call must return within 2 s, or the run fails; a script may hold at
  most 512 MB.
- LightSim runs a script itself when it uses plain Python (numbers,
  strings, lists, dicts, `if`, `for`, `while`, functions, `abs`, `min`,
  `max`, `round`, `len`, `range`, `clamp`, `interp`, and the math
  functions sqrt and floor). A script that uses more (math sin or exp,
  `x ** 0.5`, `sum`, `sorted`, `str`, string formatting, `try`) runs in
  Python in a separate process, which is slower; *Script API* in the help
  lists it under *Where a script runs*.
- Signal units are not checked: a Battery's `sig_soc` is in % (0-100).
- Keep switching decisions steady: minimum on/off times and hysteresis
  stop a decision from flickering every step.
- Running a project over MCP: a script LightSim runs itself cannot reach
  files or the network at all; a script that needs Python, and every FMU,
  runs in the operating system's sandbox, with file access to the
  project's folder only and no network (Script code cannot open a
  connection — it has only `math` and the basic functions above). The
  connection does not ask the user to confirm a run. Where that sandbox
  cannot be set up (Linux older than 5.13, or a Windows computer that
  cannot make its AppContainer) the connection refuses a run of any
  project with Script blocks or FMUs, with the code `sandbox_unavailable`,
  rather than run less safely. The `lightsim run` command follows the same
  rules, and refuses only a run that needs the sandbox. The `lightsim ai
  trust` list plays no part (only `AgentSession` reads it).
- A script you write or change with `model_edit` runs straight away: the
  connection for AI apps asks nobody to approve it (LightSim's own runner
  and the sandbox are the safety). Save it with `model_edit` (`dry_run: false`), then
  run the case with `run_case`.
- Help page: *Script API* in LightSim's Help.
