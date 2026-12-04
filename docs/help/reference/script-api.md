# Script API

A **Script** part runs a short Python function of your own while the
simulation runs: a hybrid's control strategy, a custom recuperation rule,
signal math. This page says what the function gets and what it must give
back. The P2 Hybrid Car example's *Hybrid Control Unit* is a complete
script to learn from.

## The function

The script must define `step`:

```python
def step(t, dt, inputs, state, params):
    speed = inputs.get("speed", 0.0)          # an input port named speed
    return {"brake_cmd": 1.0 if speed > 120 else 0.0}
```

| Argument | What it holds |
|---|---|
| `t` | The simulated time, in s |
| `dt` | The time between calls, in s: the block's *Sample Time*, or 0.01 s when that is 0 |
| `inputs` | A dict of the input ports' values, by port name. An input with no source reads 0 |
| `state` | A dict that keeps what you store in it from one call to the next; empty on the first call |
| `params` | A dict of the block's own parameters (its code and *Sample Time*) |

`step` returns a dict of output values by port name, numbers only. A key
that is not one of the block's output ports is ignored with a warning in
*Messages*. Return an empty dict, or nothing, to set no output at that
call.

Code outside `step` runs once, at the start of each run: put constants and
tables there.

## Ports

A new Script has no ports. In its *Properties*, under *Signal Ports*, click
**+ input** or **+ output**, then type the name in the new field. A name is
made lowercase with underscores (`Motor Speed` becomes `motor_speed`), and
that is the key in `inputs` or in the returned dict. Renaming a port
removes its links. Link the ports in *Data Bus Connections*
([how](../how-to/wire-control-signals.md)).

## When it runs

`step` is called at the start of the run (t = 0) and then every *Sample
Time*, or every 10 ms when the *Sample Time* is 0. Any Sample Time above 0
is used as it is, one shorter than 10 ms too. Its outputs hold between
calls. Inputs are the values at the moment of the call.

## What a script can use

- `math`, which needs no import (`import math` also works; no other import
  does);
- `clamp(x, lo, hi)`, which limits `x` to the range lo to hi;
- `interp(table, x)` and `interp(table, x, y)`, which read a 1D table
  `{x: value}` or a 2D table `{x: {y: value}}` in a straight line between
  its points, holding the edge values outside them;
- plain Python: numbers, strings, lists, dicts, `if`, `for`, `while`,
  functions, and builtins such as `abs`, `min`, `max`, `round`, `sum`,
  `len`, `range` and `sorted`.

A script cannot open files, start programs, reach the network or define
classes, and cannot use Python's internals: names that start with two
underscores, attributes that start with one, and `.format` fields that read
an attribute or an item (`'{0.x}'`, `'{0[k]}'`; `.format` works on a string
written in the script, such as `'{:.2f}'.format(x)`). Data Checks compile the code
(they never run it) and report what is not allowed.

## Limits

- One call must return within 2 s, or the run fails with a message that
  names the script and the time.
- An error in the script fails the run; *Messages* names the script, the
  time and the error.
- A script may hold at most 512 MB.

## Where a script runs

- **On LightSim's own Script runner**, inside the engine, when it uses
  only plain Python: numbers, strings, lists, dicts, `if`, `for`, `while`,
  functions, `abs`, `min`, `max`, `round`, `len`, `range`, `clamp`,
  `interp`, and the `math` functions whose results are the same on every
  computer (`math.sqrt`, `math.floor`, `math.pi` and a few more). This
  runner gives the same numbers as Python to the last digit, needs no
  process of its own, and has no way to name a file, a program or the
  network. The P2 Hybrid Car's script and the
  [Script cookbook](script-cookbook.md)'s recipes run there.
- **In Python**, in a separate, locked-down process, when it uses more:
  `math.sin`, `math.exp`, a power of a decimal number (`x ** 0.5`), `sum`,
  `sorted`, `str`, string formatting, `try` and `except`. A script that
  meets such a thing part-way through a run (a whole number beyond 64
  bits, say) moves to Python there, and the run starts again from 0 s. A
  run with a script in Python takes longer: on Windows a second or two
  more, to set up the Windows sandbox it runs in (an AppContainer, with no
  network and no access to your files); where that sandbox cannot be set
  up, the run is refused with the code `sandbox_unavailable`.

The results are the same on both. *Messages* names a script that ran in
Python and what it uses; replace that (`x ** 0.5` with `math.sqrt(x)`,
say) to keep the script on LightSim's own runner. What the Python process
may reach on each system: see [Known issues](../../KNOWN-LIMITS.md).

Scripts that came with a project from another computer run in the app,
on either, only after you approve them: see
[Open a project that has scripts from someone else](../how-to/open-a-project-with-scripts.md).
The command-line tool (`lightsim run`) and AI apps ask for no approval: a
script that needs Python runs in the OS sandbox, or the run is refused
where that sandbox cannot be set up (see [Command line](command-line.md)).
