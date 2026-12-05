# Project file

A LightSim project is one JSON file: the parts on the diagram, the wires
and signal links between them, the cases to run and the parameter studies
run so far. The app keeps your projects in its projects folder (see
*Where your work is saved* in the README), one `<project id>.json` each;
the examples are in `backend/projects/` of the repository. The JSON Schema
is [`schemas/project.schema.json`](schemas/project.schema.json).

```json
{
  "id": "bev-car",
  "name": "Battery Electric Car",
  "schemaVersion": 1,
  "systems": [{ "id": "sys-root", "name": "Battery Electric Car", "parentId": null,
                "elements": [ … ], "connections": [ … ] }],
  "dataBusConnections": [ … ],
  "cases": [ … ],
  "studies": [ … ]
}
```

A reader must ignore fields it does not know: the app stores a few of its
own (and future versions add more), and keeps them when it saves.

## Project

| Field | Type | Meaning |
|---|---|---|
| `id` | text, required | The project's id. In the projects folder it is also the file name. Letters, digits, `-`, `_` and `.`, at most 128 characters |
| `name` | text, required | The name shown in the app |
| `schemaVersion` | whole number, default 1 | The version of this format the file was written in |
| `description` | text or null | A short summary, shown in the Open menu (the examples have one) |
| `systems` | list of [System](#system), required | The diagram: the top system (its `parentId` is null) and any sub-systems |
| `dataBusConnections` | list of [Signal link](#signal-link) | The signal links (the *Data Bus* panel) |
| `cases` | list of [Case](#case) | The cases to run |
| `savedWith` | text or null | The LightSim version that last saved the file |
| `card` | [Example card](#example-card) or null | What an example answers and what to expect from it; your own projects may have one too |
| `attachments` | list of [Attached file](#attached-file) | Files kept with the project, such as FMUs or measured data |
| `cycles` | list of [Drive cycle of the project's own](#drive-cycle-of-the-projects-own) | Drive cycles imported into this project from the user's files; left out of the file when there are none |
| `noAi` | true or false, default false | true hides the project from AI tools, whatever folders they may see (see AI access in the [command-line reference](../help/reference/command-line.md#ai-access)) |

Parameter studies are not in the project file: they are kept with the
project's runs (see [Study](#study)). A file from before 0.3.0 may still
carry a `studies` list; LightSim moves it to the runs when it opens the file.

### Example card

| Field | Type | Meaning |
|---|---|---|
| `question` | text | The question the example answers |
| `tags` | list of text | Words to find it by |
| `difficulty` | `beginner`, `intermediate` or `advanced` | For whom it is written |
| `runTimeS` | number, s, or null | About how long its cases take to run |
| `learn` | list of text | What you will learn |
| `status` | `demo`, `plausibility-checked` or `validated` | *demo*: shows the workflow only; *plausibility-checked*: its results fall in bands from real cars; *validated*: compared with measurements of that car |
| `features` | list of text | The parts and features it uses |
| `author`, `version`, `licence` | text | Who made it, for which LightSim version, and on what terms |
| `narrative` | list of text | What happens when, step by step |

### Attached file

| Field | Type | Meaning |
|---|---|---|
| `path` | text | Where it is, relative to the project: `resources/<name>` |
| `sha256` | text, 64 hex digits | Its SHA-256 hash when it was attached, so a changed file is noticed |
| `bytes` | whole number | Its size |

### Drive cycle of the project's own

A drive cycle imported from the user's own file (CSV or Excel), kept in the
project file so the project carries it wherever it goes. A Driving Task or
Road Profile names it in its `cycle` parameter by `id`, as it names a
bundled cycle. Its points are given column by column: `x`, and `speed`
and/or `grade` with one value per point.

| Field | Type | Meaning |
|---|---|---|
| `id` | text, required | `own:` followed by 1 to 64 letters, digits, `.`, `_` or `-` (`own:my-commute`). The prefix keeps it apart from the bundled cycles' ids, now and in later versions |
| `name` | text, required | The name shown in the Drive Cycle lists |
| `axis` | `time` or `distance`, default `time` | What `x` is: the time since the run started, in s, or the distance the vehicle has driven, in m |
| `x` | list of numbers, required | The points' time (s) or distance (m), never decreasing; a repeated value is a step. At most 100,000 points |
| `speed` | list of numbers, or null | The target speed at each point, km/h, 0 or more. Required when `axis` is `time` |
| `grade` | list of numbers, or null | The road's grade at each point, % (uphill positive). A Road Profile can take it |
| `source` | text | Where the data came from, such as the file it was imported from |
| `note` | text | A note of the user's |

A cycle against time is driven like a bundled one; its grade, if it has
one, is placed along the distance its speed covers. A Driving Task on a
cycle against distance reads its speed against the distance the car has
driven, whatever its Profile Axis (`mode`) says; a Road Profile takes a
grade against distance as it is. A cycle with a grade but no speed can
only serve a Road Profile. A reader that does not know `cycles` keeps
the list when it saves the file, like any field it does not know; since
no bundled id starts with `own:`, it then reports a part that names one
as using a cycle it does not include, rather than driving another.

## System

The diagram is a tree of systems. The top system has `parentId` null; a
part with `isSubSystem` opens the system named by its `subSystemId`.

| Field | Type | Meaning |
|---|---|---|
| `id` | text, required | The system's id |
| `name` | text, required | Its name |
| `parentId` | text or null | The system it sits in; null for the top one |
| `elements` | list of [Part](#part) | The parts in it |
| `connections` | list of [Wire](#wire) | The physical wires between its parts |

## Part

A part (`ElementInstance`) is one block on the diagram. Its type,
`componentDefId`, names a part of the library (`GET /api/library`, or
`lightsim parts`), which defines its ports, its parameters with their units
and limits, and their defaults. The file stores only the values that differ
from the library's defaults, in `parameterOverrides`.

| Field | Type | Meaning |
|---|---|---|
| `id` | text, required | The part's id, unique in the project. Results name channels and summary figures after it |
| `componentDefId` | text, required | Its type in the library, e.g. `motor.emotor` |
| `label` | text, required | The name shown on the diagram |
| `position` | `{x, y}`, required | Where it sits on the diagram, in diagram units |
| `parameterOverrides` | object | Parameter key → value, for the values that differ from the library's default. A number is in the parameter's unit; see [Values](#values) |
| `dynamicPorts` | list of [Port](#port) | Signal ports added to this part (Script, Monitor, FMU and Map blocks) |
| `portSides` | object | Port id → `left`, `right`, `top` or `bottom`: where a pin is drawn |
| `portOffsets` | object | Port id → 0 to 1: where along its side a pin is drawn |
| `hiddenPorts` | list of text | Ports not drawn on the diagram (unwired ones the user hid). The drawing only: the model and the run ignore it. Absent when none is hidden |
| `terminals` | list of text or null | An Electric Node's (`t1`, `t2`, …) or a Mechanical Node's (`f1`, `f2`, …) own terminals, in order, at least two; absent or null for the library's (five; four). Only these two parts take it |
| `tableOutside` | object | Table parameter key → one of `error`, `clamp`, `linear` per axis: what the run does outside the table's data, overriding the library's setting |
| `displayUnits` | object | Parameter key → `{value, axes}`: the unit the app shows and takes the value in (`value`) and each axis of a table in (`axes`, one per axis, null for the library's), one of `backend/app/dataio/units.json`'s units of the same kind. Display only: every value in `parameterOverrides` stays in the parameter's own unit. Absent when nothing was chosen |
| `size` | `{width, height}` or null | Its size on the diagram; null for the default |
| `isSubSystem` | true or false | true when the part opens a sub-system |
| `subSystemId` | text or null | The system it opens |
| `textFile` | text or null | A text component: the path (from the projects folder, or absolute) of a file inside the projects folder, links followed, holding the part as one component in the new engine's text format, with its ports and parameters; the new engine builds the part from it in the place of its built-in definition. Today's engine reads none, so such a case runs on the new engine. See [Write a part as text](../help/how-to/write-a-part-as-text.md) |

### Values

- **number**: a JSON number in the parameter's unit (`"unit"` in the
  library; `-` for none). Limits (`minimum`, `exclusiveMinimum`,
  `maximum`) are in the library too.
- **boolean**, **enum** (one of the library's `options`), **string**:
  as JSON.
- **code** (a Script block's `code`): Python source text. The function
  `step(t, dt, inputs, state, params)` is called at the start and then
  every 10 ms, or at the block's Sample Time; the
  [Script API](../help/reference/script-api.md) describes it.
- **table1d**: an object keyed by the axis value as text:
  `{"0": 300, "4000": 300, "12000": 95}`. The library's `axes` gives the
  axis's name and unit; the values are in the parameter's unit.
- **table2d**: the same, one level deeper: outer axis value → inner axis
  value → value, e.g. a motor's full-load torque by voltage, then speed.
- **table**: a table of any number of axes, one level per axis in the
  order of the library's `axes`; from three axes on, a full grid.
  `table1d` and `table2d` are the same model with one and two axes.
  [Tables and the Map block](tables.md) gives the stored form, the order
  the engine reads the values in and the per-axis lists.
- **maps** (a Map block's `maps`): output port id → that output's table
  over the block's inputs, all outputs on one shared full grid; see
  [Tables and the Map block](tables.md#the-map-block).

A Driving Task's `cycle` names a bundled drive cycle by id (`wltc-3b`,
`udds`, `hwfet`; `GET /api/cycles`) or one of the project's own
([`cycles`](#drive-cycle-of-the-projects-own), `own:…`), which it drives
instead of its typed `profile`. A `profile` is text: `time:speed` pairs in
s and km/h, separated by `;`.

## Port

The ports of a part come from the library. Script, Monitor, FMU and Map
blocks add their own in `dynamicPorts`, with the same fields; a Map
block's inputs are the axes of its tables, in their order.

| Field | Type | Meaning |
|---|---|---|
| `id` | text, required | The port's id on its part |
| `name` | text, required | The name shown on the diagram |
| `direction` | `input`, `output` or `bidirectional`, required | Which way it carries a signal (physical ports are `bidirectional`) |
| `kind` | `power`, `signal`, `mechanical`, `electrical`, `thermal` or `fluid`, required | What it carries; only ports of one kind connect |
| `unitGroup` | text or null | The quantity of a signal (`Power`, `Velocity` …); the library's `unitGroups` maps it to a unit |
| `side` | `left`, `right` or null | Where the pin is drawn by default |
| `polarity` | `positive`, `negative` or null | An electrical terminal's polarity |
| `unitText` | text or null | A Map block port's unit when the app has no unit group for it (its `unitGroup` is then `No Unit`): shown with its numbers and on its pin, never converted ([Tables and the Map block](tables.md#ports)) |

## Wire

A wire (`Connection`) joins two physical ports of parts in one system.
Which end is the source does not matter to the solver.

| Field | Type | Meaning |
|---|---|---|
| `id` | text, required | The wire's id |
| `sourceElementId`, `sourcePortId` | text, required | One end: a part's id and its port's id |
| `targetElementId`, `targetPortId` | text, required | The other end |

## Signal link

A signal link (`DataBusConnection`) takes a signal output to a signal
input, across systems. The app writes the output as end 1; readers should
accept either order.

| Field | Type | Meaning |
|---|---|---|
| `id` | text, required | The link's id |
| `element1Id`, `port1Id` | text, required | One end |
| `element2Id`, `port2Id` | text, required | The other end |

## Case

A case is one run setup: how long, what the Driver does, and its own
values for any parameter.

| Field | Type | Meaning |
|---|---|---|
| `id` | text, required | The case's id |
| `name` | text, required | The name shown in the app |
| `kind` | `cycle`, `performance`, `acceleration` or `lap`, default `cycle` | `cycle`: follow the Driving Task's speed. `performance`: full throttle until the target speed, then hold it (0-100 km/h, top speed). `acceleration`: full throttle over `endDistance` from the start line. `lap`: drive the model's Race Track |
| `duration` | number, s, default 600 | How long the run lasts (an acceleration test's time limit). Not used by lap cases |
| `timeStep` | number, s, default 1 | How often results are stored. The solver itself steps at most 10 ms |
| `outputEvery` | whole number, default 1 | Store every Nth of those points |
| `realtimeFactor` | number, default 0 | 0: run as fast as possible; N: pace the run at N times real time |
| `endDistance` | number, m, or null | Stop when the car has driven this far past the start line; null or 0: run the duration |
| `startLine` | number, m, default 0 | Distance driven before the timer starts (Formula Student: 0.30 m) |
| `referenceTime` | number, s, or null | A time to compare an acceleration test with; for a Formula Student event, the fastest team's time |
| `endLaps` | number or null | End the run after this many passes through the profile of a Driving Task whose Profile Axis is Distance; `endDistance` wins when both are set |
| `chargeBalance` | true, false or null | Run the cycle again from the charge it ended with until the battery's stored energy changes by less than 1 % of the fuel's energy (at most 5 runs). null: on for a cycle case of a hybrid (an engine, a battery and an E-Motor) that is not paced |
| `energyReport` | true or false, default true | Build the run's energy report (where the sources' energy went) |
| `mode` | `full` or `quick`, default `full` | `quick`: run a drive-cycle case on the new engine's fast mode, which gives its totals only. A case it does not run fails with its code. See [Run a cycle in quick mode](../help/how-to/run-in-quick-mode.md) |
| `fsEvent` | `acceleration`, `skidpad`, `autocross`, `endurance` or null | The Formula Student dynamic event the case stands for: the run then reports the event's time, an estimate of its points and the rule checks |
| `referenceEnergy`, `referenceEnergyTime` | number or null | The most efficient team's endurance energy (kWh) and driving time (s; null: `referenceTime`), for the efficiency points |
| `references` | list of [Expected value](#expected-value) | Values this case's runs are compared with |
| `parameterOverrides` | object | Part id → parameter key → value: this case's own values, layered over the parts' own. A Race Track's layout and laps are set here |

### Expected value

| Field | Type | Meaning |
|---|---|---|
| `kpi` | text | The summary row it is compared with, by label |
| `value` | number | The expected value, in that row's unit |
| `tolerance` | number, default 5 | How far a run may be from it and still be *within* |
| `tolerancePct` | true or false, default true | true: `tolerance` is a % of `value`; false: it is in the row's unit |
| `source` | text | Where the value comes from |

## Study

A study is a parameter sweep the app ran: the values swept on one case,
and a results table with a row per point. Studies are kept with the
project's runs, as `runs/<project id>/studies/<study id>.json`, and stay
after their runs leave the run history. Its schema is
[`schemas/study.schema.json`](schemas/study.schema.json).

| Field | Type | Meaning |
|---|---|---|
| `id` | text, required | The study's id |
| `startedAt` | whole number, ms since 1970, required | When it started |
| `caseId` | text, required | The case it ran |
| `caseName` | text | The case's name then |
| `factors` | list of factor, required | What was swept: `elementId`, `paramKey`, the labels then (`elementLabel`, `paramLabel`), `unit` and the `values` |
| `kpis` | list of `{label, unit}` | The table's columns: the runs' summary rows |
| `points` | list of point | A row per point: `values` (one per factor), `runId` (the run may since have been deleted), `status` (`success`, `warning`, `failed`, `cancelled` or `not run`), `incomplete` (why the run did not finish), `kpis` (column label → value) and `notValid` (column label → why) |

In version 1 a study's columns are keyed by the summary rows' **labels**,
not their [keys](results.md#summary-keys). A later version will key them by
key; readers should take a column's unit from `kpis`.

## Project history

Every save of a project file adds one line to `history.jsonl` in the
projects

## Project history

Every save of a project file adds one line to `history.jsonl` in the
project's backups folder: `.backups/<project id>/` in the projects folder,
or `<name>.lightsim-backups/` (`<name>.json-backups/` for a `.json` file)
beside a file elsewhere. The backups folder also keeps the versions the
saves replaced, and git ignores it. A line is one JSON object; its schema
is [`schemas/history.schema.json`](schemas/history.schema.json). The app
reads the history to show an AI agent's edits in the open window as they
happen, and to undo one of them, or a whole agent session, in one click.
Past 4 MB the file is started afresh, the old one kept as
`history.jsonl.1`; both are read (an older one is dropped). The version a
file had before an AI agent session's first save is also kept, as
`pre-session-<hash of the session>.json` (for the newest 20 sessions), so a
session that saved more often than the 20 backups go back can still be put
back to the exact earlier file. When a session's first lines have been
dropped, undoing the session undoes them from that copy (with any other
save made between them); when no line leads from it to the file as it is
(the file was changed by something else), the undo says so and names the
copy. An AI agent cannot open or write a file in a backups folder.

| Field | Type | Meaning |
|---|---|---|
| `id` | text, required | The line's id |
| `t` | whole number, ms since 1970, required | When the file was saved |
| `by` | `app` or `agent`, required | `app`: the LightSim window. `agent`: an AI agent through the MCP tool `model_edit`, or the `lightsim edit` command |
| `tool` | text, required | `save` (the app), `model_edit`, `lightsim edit` or `undo` |
| `client` | text or null | The AI app, as it names itself (`claude-code`), or the command line's `AI_AGENT` |
| `session` | text or null | The agent's session: one connection of an AI app, or the command line's `LIGHTSIM_SESSION` |
| `reason` | text or null | Why, in the agent's words (`model_edit`'s `reason`, `lightsim edit --reason`) |
| `changes` | list of text | What changed, in words |
| `from` | text or null | The revision of the file before the save (`GET /api/projects/{id}` gives it); null for a new file |
| `to` | text, required | The revision of the file after it |
| `diff` | list of changes or null | The change itself; null for a new file, or one that could not be read |
| `undoes` | list of text | For an undo, the ids of the lines it undid |

A change in `diff` has a `path` to the value: the keys of objects, and
`{"id": …}` for an item of a list whose items all have an `id` (parts,
wires, signal links, cases), so a change still applies after other
changes moved items around. `old` is the value before (left out when the
value was added), `new` the value after (left out when it was removed),
and `at` the place a list item took when it was added, or a list item or
an object's key had when it was removed. Undoing a line puts back the `old` values; a value that was
changed again since stays as it is, and the app says which. A line is
undone while an undo that names it in `undoes` is not undone itself:
undoing an undo brings back what it undid.
