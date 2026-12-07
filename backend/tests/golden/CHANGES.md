# Golden fixture changes

The fixtures in this folder freeze the bundled examples' results: the BEV
City Cycle and the hybrid Mixed Cycle, each at the shipped case step (a
10 ms solver step) and at a 5 ms solver step (the `__fine` files), both
recorded every second. `tests/test_golden.py` compares new runs with them:

- status and messages must be the same;
- each headline (summary) number must stay within 0.2 % of its value, and
  never less than a few steps of the summary's rounding (percentages such as
  SOC: ±0.02 points);
- each channel must pass through a tube around its stored curve: every
  stored point within 0.5 % of the channel's range of a new point at most
  one recorded step away;
- the shipped step's headline numbers must agree with the 5 ms step's
  within the same bands (the shipped step is converged).

A failing test prints a diff report: what moved, old → new, by how much and
against which band. `LIGHTSIM_GOLDEN_EXACT=1` demands identical results
instead (to 1e-6): use it for refactors that must not change anything. In
CI the reports of every run go to the job summary.

These tests ask whether behaviour changed, not whether it is right: that is
the plausibility tests' job (`tests/test_examples_plausible.py`).

## How to regenerate

Only for an intended behaviour change:

    cd backend
    python tests/update_golden.py                   # the diff report; writes nothing
    python tests/update_golden.py --reason "Title"  # rewrites every fixture

`--reason` is required. It becomes a new `## Title` entry at the end of
this file, with the headline numbers that moved (old → new) filled in:
write under it why they moved. Each fixture records its entry's title, and
`test_golden` fails when the entry is missing.

# Changes

## Recorded times match the state they hold (ENG-03)

Before, each recorded point held the state one case step after its time
stamp (distance read 9.95 m at "t = 0" when driving at 10 m/s), and every
run integrated one extra step (601 steps for a 600 s case). Now point 0 is
the initial state at t = 0, every later point is stored under the end time
of its step, and the run stops exactly at the case duration. Scripts also
see the battery's real initial SOC on their first step instead of 0.

- Every channel shifts one point later in time; point 0 now holds initial
  values (for example 0 A battery current, 0 m distance).
- bev-car City Cycle: energy delivered 1.552 -> 1.551 kWh, consumption
  20.39 -> 20.38 kWh/100 km; distance 7.292 km and final SOC 87.5 %
  unchanged.
- hybrid-car Mixed Cycle: fuel 19.34 -> 19.21 l/100 km, final SOC 51.71 ->
  51.46 %, distance 8.984 -> 8.979 km. The hybrid numbers are still
  dominated by the 1 s control rate.

## Controllers run every solver step (ENG-01)

Before, the Driving Task target, Script, PID, Lookup and Road Profile
blocks and gear selection were evaluated once per case step (1 s in both
demos) and held in between, and scripts read battery SOC, engine speed and
other state signals only once per case step. The demo results depended on
the case step (hybrid 19.34 l/100 km at 1 s vs 12.28 at 0.1 s). Now all of
them run at every solver step (10 ms), state signals are refreshed after
every solver step, and scripts and the PID get the solver step as dt. The
case step only sets how often results are stored; both demos give the same
numbers at 1 s as at 0.02 s.

- bev-car City Cycle: energy delivered 1.551 -> 1.479 kWh, recuperated
  0.066 -> 0.029 kWh, consumption 20.38 -> 19.88 kWh/100 km, final SOC
  87.50 -> 87.56 %; distance 7.292 km unchanged.
- hybrid-car Mixed Cycle: fuel 19.21 -> 7.76 l/100 km (0.553 kg), final
  SOC 51.46 -> 52.92 %, distance 8.979 -> 9.556 km (the car now follows the
  cycle). The drop against the earlier fine-step figure of 12.28 l/100 km
  comes from the entry above: the supervisory script no longer reads SOC 0
  on its first step, so it does not start the engine at t = 0 to charge the
  battery to 62 %; the engine now first starts at 268 s, when SOC falls
  below 48 %.

## E-Motor spin losses counted once (MOD-04)

The motor's loss map ("Power Loss (Motor + Inverter)") already holds the
losses of a motor spinning at zero torque, yet the drag table was also
subtracted from the shaft torque at all times, so a powered motor paid its
spin losses twice. Now the loss map covers every loss while the inverter is
powered, and the drag table applies only when the motor coasts unpowered
(a command of exactly 0, or no live supply), when it draws nothing. The
recorded Shaft Torque and Mechanical Power are now the net shaft values
(before: the torque before drag), and Losses is always electrical minus
shaft power.

- bev-car City Cycle: energy delivered 1.479 -> 1.361 kWh, recuperated
  0.029 -> 0.036 kWh, consumption 19.88 -> 18.16 kWh/100 km, final SOC
  87.56 -> 87.78 %; distance 7.292 km unchanged.
- hybrid-car Mixed Cycle: fuel 0.553 -> 0.540 kg, 7.76 -> 7.58 l/100 km,
  final SOC 52.92 -> 53.00 %, battery consumption row 2.49 -> 2.39
  kWh/100 km; distance 9.556 km unchanged.

## Source-limit handshake (ENG-02 / MOD-01)

Motors could draw power their source did not have (an empty battery, a
battery past its maximum-power point, a fuel cell over its maximum), and
recuperated power could vanish into a full battery, a charge limit or a
one-way DC-DC. Every solver step now starts with a handshake: each bus
states what its source can deliver and absorb, consumers and DC-DC
setpoints are served first, and motor torque is cut so the motors fit what
is left. A new summary row, "Electrical energy balance error", reports the
energy no source covered as a share of all energy through the buses.

- Neither demo reaches a source limit, so every channel and number is
  unchanged; both fixtures gain "Electrical energy balance error 0.0 %".

## Engine: brake-torque maps, fuel cut-off, rev limiter and CO₂ (MOD-05)

The engine subtracted its drag (friction) table even while fired, so it
fell 28 % short of its own full-load curve (59 kW peak instead of 82 kW),
burned map(speed, 0) with the pedal lifted, and ran on past the curve's
last speed with its torque held flat. The full-load curve and fuel map are
now brake (net) maps: fired, the engine gives throttle × full-load torque
and burns map(speed, torque); drag applies only when it is not fired. Zero
throttle above the new Fuel Cut-Off Re-Entry Speed (default 1,100 1/min)
cuts the fuel, the idle governor trims the fuel down to the drag torque
above idle, and above the full-load curve's last speed a rev limiter cuts
fuel and torque. Engine Torque now records the net shaft torque. The run
summary gains "CO₂ emissions" (g/km) from the fuel burnt and the tank's
new CO₂ factor (default 3.17 kg per kg, petrol).

- bev-car City Cycle: unchanged (no engine).
- hybrid-car Mixed Cycle: fuel 0.540 -> 0.459 kg, 7.58 -> 6.45 l/100 km,
  new CO₂ emissions 152.3 g/km; final SOC 53.00 -> 55.83 % (from 55 %),
  recuperated 0.606 -> 0.949 kWh, internal losses 0.0118 -> 0.0164 kWh;
  the battery "Consumption" row (2.39 kWh/100 km) is gone because the
  battery now ends above its start. Status success -> warning: from 544 s
  the car stops with the engine on and the clutch open, and the example's
  Hybrid Control Unit script holds throttle 0.3 there, which now revs the
  engine to its 6,000 1/min limiter (before, the drag held it near 4,900).
  That is 0.087 kg of the fuel. The script belongs to the example (CON-02
  rewrites it to stop the engine free-revving).

## Run verdict (VAL-02)

Both fixtures are unchanged: both demos follow their cycles, so the new
verdict adds no message. The status rules changed for other runs: a run
whose speed leaves the ±2 km/h, ±1 s band for more than 1 % of its
duration is at best "warning" ("Cycle not followed: ..."), and one that
covers under 5 % of the cycle's distance or records NaN "failed". Summary
values carry an optional notValid reason, which the fixtures do not store.

## E-Motor default loss and drag tables (MOD-04, review round 1)

With the spin losses counted once, the library's default E-Motor still
lost 2.6 kW at zero torque near 8,000 1/min, so the BEV example turned only
79.8 % of its battery power (net of the 2.5 kW auxiliary load) into road
load at a steady 100 km/h. The zero-torque column of "Power Loss (Motor +
Inverter)" is now 0.1 / 0.35 / 0.7 / 1.2 / 1.9 kW at 0 / 3,000 / 6,000 /
9,000 / 12,000 1/min (was 0.2 / 0.8 / 1.8 / 3.0 / 4.6), about 1.0 kW near
8,000 1/min; the loaded columns (100 N·m and up) are unchanged. "Drag Torque
(unpowered)" is now 0.7 / 0.8 / 1.0 / 1.2 N·m at 3,000 / 6,000 / 9,000 /
12,000 1/min (was 1.2 / 2.6 / 4.2 / 6.0), so a coasting, unpowered motor
never loses more than a powered one at zero torque (before, 7.5 kW against
4.6 kW at 12,000 1/min). These are generic values for a motor of this size
(background knowledge, not from a datasheet); the sourced maps of the
example rework (CON-03) and the library defaults (CON-14) replace them. The
BEV example at a steady 100 km/h is now 86.0 % battery-to-wheel.

- bev-car City Cycle: energy delivered 1.361 -> 1.279 kWh, recuperated
  0.036 -> 0.041 kWh, internal losses 0.0098 -> 0.0088 kWh, consumption
  18.16 -> 16.97 kWh/100 km, final SOC 87.78 -> 87.92 %; distance and
  status unchanged.
- hybrid-car Mixed Cycle: fuel 0.459 -> 0.450 kg, 6.45 -> 6.32 l/100 km,
  CO₂ emissions 152.3 -> 149.3 g/km, final SOC 55.83 -> 55.84 %,
  recuperated 0.949 -> 0.951 kWh; status still warning (rev limiter, see
  MOD-05).
- Any user model that keeps the default E-Motor maps moves the same way;
  models with their own loss or drag table are unchanged.

## Net effect of the engine-lane step 2 on the demos

| Demo | Number | Before step 2 | After |
|---|---|---|---|
| bev-car City Cycle | Consumption | 19.88 kWh/100 km | 16.97 kWh/100 km (MOD-04 18.16, default maps 16.97) |
| | energy delivered / recuperated | 1.479 / 0.029 kWh | 1.279 / 0.041 kWh |
| | final SOC | 87.56 % | 87.92 % |
| | status | success | success |
| hybrid-car Mixed Cycle | Fuel consumption | 7.76 l/100 km | 6.32 l/100 km (MOD-04 7.58, MOD-05 6.45, default maps 6.32) |
| | fuel used | 0.553 kg | 0.450 kg |
| | CO₂ emissions | — | 149.3 g/km (new) |
| | final SOC (starts at 55 %) | 52.92 % | 55.84 % |
| | battery Consumption row | 2.49 kWh/100 km | gone (the battery ends above its start) |
| | status | success | warning (rev limiter, see MOD-05) |
| both | Electrical energy balance error | — | 0.0 % (new) |

## Battery Electric Car rebuilt on the 2021 Cupra Born (CON-03)

The example is now a named compact electric car with FASTSim's values for
the 2021 Cupra Born 58 kWh (docs/data-register.csv DR-01): 1,927 kg (was
1,800), Cd 0.27 x 2.31 m² (0.28 x 2.2), rolling resistance 0.011 (0.012),
61 % of the weight on the driven axle (55 %), 0.25 kW auxiliaries (2.5 kW),
wheel radius 0.3488 m (0.33), a 62 kWh battery with a 4 % floor (60 kWh,
10 %), 98 % transmission efficiency (97 % x 98 %) and 98 % recuperation
weight (80 %). The motor has its own maps: 150 kW, 310 N·m, falling to zero
torque at its 16,000 1/min maximum speed, and a loss map calibrated to
FASTSim's motor efficiency curve (about 95 % peak). The final drive is 12.8
(9.7), so that the motor's maximum speed is reached at the car's 160 km/h.
The City Cycle case and its speed profile are unchanged; new cases "WLTC
Class 3b" and "WLTC, heating/air-con on" are not fixtures (their numbers are
checked by test_examples_plausible.py).

- bev-car City Cycle: consumption 16.97 -> 11.11 kWh/100 km, energy
  delivered 1.279 -> 0.881 kWh, recuperated 0.041 -> 0.071 kWh, internal
  losses 0.0088 -> 0.0057 kWh, final SOC 87.92 -> 88.68 % (of a larger
  battery, from the same 90 %); distance 7.292 km and status unchanged.
  The auxiliary load alone accounts for 5.14 of the 5.86 kWh/100 km drop
  (2.25 kW less for 600 s over 7.29 km); the higher driveline efficiency,
  the lower rolling resistance and the higher recuperation weight save more
  than the extra 127 kg costs.
- New headline numbers (1 s case step, verified converged: controllers run
  every 10 ms): WLTC class 3b 14.04 kWh/100 km at the battery, 18.88 with
  2.5 kW heating/air-con; full power 0-100 km/h 7.16 s, 0-60 mph 6.74 s,
  top speed 160.2 km/h at 15,723 1/min.

## P2 Hybrid Car rebuilt as a charge-sustaining hybrid (CON-02)

The example is now sized after the Hyundai Ioniq Hybrid Blue
(docs/data-register.csv DR-02): EPA test mass 1,474 kg and road load
(rolling resistance 0.0064, Cd·A 0.70 m², fitted to the EPA 2022 Test Car
List coefficients), final drive 3.38 from EPA's N/V ratio, a 77 kW engine
with a generic Atkinson-cycle fuel map (best 220 g/kWh, was 274-331 g/kWh
everywhere), a 32 kW / 170 N·m motor, a 1.56 kWh 240 V battery (was 12 kWh
at the library's 300-376 V) and a new 0.5 kW "12 V Loads" consumer. The
Hybrid Control Unit script is rewritten: electric launch, engine off at
standstill, when coasting and at low demand (minimum on/off times 8 / 4 s),
engine started by bringing it up to the input-shaft speed before the clutch
closes, load-point shifting around 55 % SOC (engine forced on below 51 %),
and a shift map with 6 km/h hysteresis. It reads two new inputs (engine and input-shaft speed, links
db-19 and db-20). Each case starts at the SOC the cycle ends with, as a
preconditioning drive would leave it (Mixed Cycle 52.5 %).

- hybrid-car Mixed Cycle: fuel 0.450 -> 0.198 kg, 6.32 -> 2.79 l/100 km,
  CO₂ 149.3 -> 65.8 g/km; SOC 55 -> 55.84 % before, 52.5 -> 52.5 % now;
  battery energy delivered 0.834 -> 0.202 kWh, recuperated 0.951 -> 0.205
  kWh, internal losses 0.0165 -> 0.0030 kWh; distance 9.556 km unchanged.
  Status warning -> success: the engine no longer runs declutched at the
  rev limiter at standstill (it is off whenever the car stops). One new
  channel, the 12 V Loads' power (60 -> 61 channels).
- New headline numbers (charge balanced, not fixtures; checked by
  test_examples_plausible.py): EPA city (UDDS) 2.67 l/100 km, EPA highway
  (HWFET) 3.13 l/100 km, against the real car's 2.91 and 2.94 in EPA's
  tests.

## Golden fixtures v2: tolerance bands, a 5 ms variant, readable diffs (VAL-18)

No behaviour change: the solver is the same, and the shipped-step fixtures
hold exactly the numbers of the previous ones (status, messages, every
summary value and every stored channel point). What changed is how they are
stored and compared (see the top of this file):

- The fixtures are now one line per message, summary row and channel, with
  one shared time grid, so a regeneration's diff shows what moved (the BEV
  file went from 106 to 28 KB, the hybrid's from 144 to 36 KB). Each names
  the entry here that produced it.
- New `__fine` fixtures run each case at a 5 ms solver step (case step
  5 ms, stored every 200th step, so on the same 1 s grid). Every headline
  number equals the shipped step's (10 ms solver step) except the hybrid's
  final SOC, 52.50 % against 52.49 %: the examples are converged, and a
  test keeps them so.
- The tests compare with tolerance bands instead of 1e-6 everywhere, and
  print a diff report when they fail; `update_golden.py` prints the same
  report and needs `--reason` to write.

## Recuperation held to what the supply takes, the rest reported (MOD-02)

- A motor whose regeneration command asks for more than its bus can take
  (a full or charge-limited battery, a fuel-cell-only bus, a bus behind a
  one-way DC-DC) was already held to what the bus takes (ENG-02); what it
  asked for beyond that is now reported in a new summary row, "<motor> —
  regeneration not recovered" (kWh). Neither example reaches such a limit,
  so the fixtures do not have the row.
- The Driver's blending checks the recuperation command it sends against
  what the motors' buses can take this step, on the motors' own loss maps,
  and reflects motor torque to the wheels through the drivetrain in the
  generating direction, as the mechanics do. Before, it multiplied by the
  efficiency, so regeneration braked 1/η² harder than planned (4 % in the
  BEV). The recuperation weight now applies to the motors' capability
  only, so a charge limit is used in full (before, 80 % of it by default).

- bev-car City Cycle: no headline number moved (consumption 11.11
  kWh/100 km, recuperated 0.071 kWh). The brake pedal is slightly lower
  while braking (0.0259 → 0.0247 at 320 s) and the friction torque holding
  the car at the end slightly higher (11.0 → 11.4 N·m per brake at
  600 s): 6 channels (8 at 5 ms) left their tubes.
- hybrid-car Mixed Cycle: identical. Its motor sits on its segment's
  reference axis, so its drivetrain efficiency factor is 1 and the new
  reflection changes nothing (its gearbox and final-drive losses are not
  applied to any torque: a separate, older issue).

| Fixture | Number | Old | New | Change |
|---|---|---|---|---|
| bev-car City Cycle (shipped step) | channels that moved | | 37 | 6 outside their tube |
| bev-car City Cycle (fine step) | channels that moved | | 39 | 8 outside their tube |

## Gear losses act on the power through each gear, wherever the driveline walk starts

The solver walks each rigid section of a driveline from whichever port a
joint asks for first, and applied gear, final-drive and shaft efficiencies
only to motor and engine torque on its way from the motor or engine to that
port. In the P2 Hybrid Car the clutch asks first, at the E-Motor's node, so
the gearbox (97 %) and final-drive (98 %) losses reached no torque: not the
motor's, and not the engine's, which comes in through the clutch and was
never charged a gear or differential loss at all. The BEV's walk starts at
the differential, so its final-drive loss was applied.

Now each rigid section is oriented towards its output (the input of the
differential or transfer case it drives, else a wheel, propeller or brake,
else a clutch), and every gear on the way passes on its efficiency times
the net torque through it, or asks 1/efficiency times when the power flows
back (recuperation, an engine dragged in fuel cut-off). Motor torque,
engine torque and the torque a clutch passes on all go through it, so the
losses act on the net power through each gear: when the engine charges
the battery through the motor, that power crosses no gear and loses
nothing there (the phantom braking of MOD-03). Gears between a
differential's output and its wheels now count too. The differential's
Torque A/B channels now show the torque through it, the engine's share
included (before: the motor's alone, with the differential's efficiency
counted twice).

- bev-car City Cycle: identical (the fixtures only name this entry).
- hybrid-car Mixed Cycle: fuel 2.79 -> 2.89 l/100 km (+3.6 %), final SOC
  52.5 -> 51.79 %: the case starts at the charge the cycle used to end with
  (the next entry balances it again). The battery now gives out more than
  it takes back, so a Consumption row appears (0.08 kWh/100 km). The
  differential's Torque A/B include the engine's torque (t = 10 s, engine
  driving and motor charging: -170 -> +190 N·m); the clutch, wheel and
  battery channels move with the engine's start times.
- Not fixtures, same start SOCs: EPA city (UDDS) 2.67 -> 2.96 l/100 km,
  EPA highway (HWFET) 3.13 -> 3.29 l/100 km. The city cycle rises most
  because the losses now apply both ways: to the traction energy and to
  the recuperated energy.

| Fixture | Number | Old | New | Change |
|---|---|---|---|---|
| hybrid-car Mixed Cycle (shipped step) | HV Battery — final SOC | 52.5 % | 51.79 % | -0.71 (-1.35 %) |
| hybrid-car Mixed Cycle (shipped step) | HV Battery — energy delivered | 0.202 kWh | 0.21 kWh | +0.008 (+3.96 %) |
| hybrid-car Mixed Cycle (shipped step) | HV Battery — energy recuperated | 0.205 kWh | 0.201 kWh | -0.004 (-1.95 %) |
| hybrid-car Mixed Cycle (shipped step) | HV Battery — internal losses | 0.003 kWh | 0.0031 kWh | +0.0001 (+3.33 %) |
| hybrid-car Mixed Cycle (shipped step) | Engine — fuel used | 0.198 kg | 0.206 kg | +0.008 (+4.04 %) |
| hybrid-car Mixed Cycle (shipped step) | Fuel consumption | 2.79 l/100km | 2.89 l/100km | +0.1 (+3.58 %) |
| hybrid-car Mixed Cycle (shipped step) | CO₂ emissions | 65.8 g/km | 68.2 g/km | +2.4 (+3.65 %) |
| hybrid-car Mixed Cycle (shipped step) | Consumption | — | 0.08 kWh/100km | new row |
| hybrid-car Mixed Cycle (shipped step) | channels that moved | | 55 | 39 outside their tube |
| hybrid-car Mixed Cycle (fine step) | HV Battery — final SOC | 52.49 % | 51.79 % | -0.7 (-1.33 %) |
| hybrid-car Mixed Cycle (fine step) | HV Battery — energy delivered | 0.202 kWh | 0.21 kWh | +0.008 (+3.96 %) |
| hybrid-car Mixed Cycle (fine step) | HV Battery — energy recuperated | 0.205 kWh | 0.201 kWh | -0.004 (-1.95 %) |
| hybrid-car Mixed Cycle (fine step) | HV Battery — internal losses | 0.003 kWh | 0.0031 kWh | +0.0001 (+3.33 %) |
| hybrid-car Mixed Cycle (fine step) | Engine — fuel used | 0.198 kg | 0.205 kg | +0.007 (+3.54 %) |
| hybrid-car Mixed Cycle (fine step) | Fuel consumption | 2.79 l/100km | 2.88 l/100km | +0.09 (+3.23 %) |
| hybrid-car Mixed Cycle (fine step) | CO₂ emissions | 65.8 g/km | 68.1 g/km | +2.3 (+3.50 %) |
| hybrid-car Mixed Cycle (fine step) | Consumption | — | 0.08 kWh/100km | new row |
| hybrid-car Mixed Cycle (fine step) | channels that moved | | 55 | 46 outside their tube |

## The hybrid's cases start at the charge they end with again

With the gear losses above, the P2 Hybrid Car's cycles no longer end at the
charge they start with, which its example card and the fuel figures assume.
Each case again starts at the charge the cycle ends with, as a
preconditioning drive would leave it: EPA city (UDDS) 56.42 -> 56.7 %, EPA
highway (HWFET) 59.14 -> 58.9 %, Mixed Cycle and its live copy 52.5 ->
51.79 % (found by running each case from the charge it last ended at
until the two agree within 0.01 %). The example card's figures follow.

- hybrid-car Mixed Cycle: fuel 2.89 -> 2.93 l/100 km, final SOC 51.79 %
  unchanged (the strategy holds it wherever the cycle starts); the battery
  again takes back what it gives out, so the Consumption row is gone.
- Charge-balanced headline numbers (not fixtures), against the 0.2.0
  figures before both entries: EPA city (UDDS) 2.67 -> 2.95 l/100 km
  (Ioniq Blue, EPA: 2.91), EPA highway (HWFET) 3.13 -> 3.30 l/100 km
  (EPA: 2.94), Mixed Cycle 2.79 -> 2.93 l/100 km; 32 engine starts on UDDS
  (was 31).

| Fixture | Number | Old | New | Change |
|---|---|---|---|---|
| hybrid-car Mixed Cycle (shipped step) | HV Battery — energy delivered | 0.21 kWh | 0.207 kWh | -0.003 (-1.43 %) |
| hybrid-car Mixed Cycle (shipped step) | HV Battery — energy recuperated | 0.201 kWh | 0.21 kWh | +0.009 (+4.48 %) |
| hybrid-car Mixed Cycle (shipped step) | HV Battery — internal losses | 0.0031 kWh | 0.0032 kWh | +0.0001 (+3.23 %) |
| hybrid-car Mixed Cycle (shipped step) | Engine — fuel used | 0.206 kg | 0.208 kg | +0.002 (+0.97 %) |
| hybrid-car Mixed Cycle (shipped step) | Consumption | 0.08 kWh/100km | — | row gone |
| hybrid-car Mixed Cycle (shipped step) | Fuel consumption | 2.89 l/100km | 2.93 l/100km | +0.04 (+1.38 %) |
| hybrid-car Mixed Cycle (shipped step) | CO₂ emissions | 68.2 g/km | 69.1 g/km | +0.9 (+1.32 %) |
| hybrid-car Mixed Cycle (shipped step) | channels that moved | | 49 | 20 outside their tube |
| hybrid-car Mixed Cycle (fine step) | HV Battery — energy delivered | 0.21 kWh | 0.207 kWh | -0.003 (-1.43 %) |
| hybrid-car Mixed Cycle (fine step) | HV Battery — energy recuperated | 0.201 kWh | 0.21 kWh | +0.009 (+4.48 %) |
| hybrid-car Mixed Cycle (fine step) | HV Battery — internal losses | 0.0031 kWh | 0.0032 kWh | +0.0001 (+3.23 %) |
| hybrid-car Mixed Cycle (fine step) | Engine — fuel used | 0.205 kg | 0.208 kg | +0.003 (+1.46 %) |
| hybrid-car Mixed Cycle (fine step) | Consumption | 0.08 kWh/100km | — | row gone |
| hybrid-car Mixed Cycle (fine step) | Fuel consumption | 2.88 l/100km | 2.92 l/100km | +0.04 (+1.39 %) |
| hybrid-car Mixed Cycle (fine step) | CO₂ emissions | 68.1 g/km | 69 g/km | +0.9 (+1.32 %) |
| hybrid-car Mixed Cycle (fine step) | channels that moved | | 49 | 20 outside their tube |

## Battery state of charge counts amp-hours (MOD-38)

Before, the battery's SOC was an energy count (OCV × I × dt over the
capacity in Wh), so a pack whose voltage falls as it empties reached 0 %
late: a 1C discharge took 3,611 s on the library OCV table instead of
3,600 s. Now the SOC counts the charge that flows (I × dt over the
capacity in Ah), as battery management systems and datasheets do, and the
OCV table is read at that SOC. A battery with no Charge Capacity (both
examples, and every project from 0.2.0) gets its amp-hours from its Usable
Capacity divided by the OCV table's SOC-weighted mean voltage (62 kWh /
345.0 V = 179.7 Ah for the BEV, 1.56 kWh / 238.6 V = 6.54 Ah for the
hybrid), so a full-to-empty discharge still gives out exactly the Usable
Capacity. Coulombic efficiency defaults to 100 %, so charging stores all
of its current as before.

- bev-car City Cycle: final SOC 88.68 -> 88.77 %; energy delivered,
  recuperated, internal losses and consumption (11.11 kWh/100 km)
  unchanged. Only the SOC and the terminal voltage it sets move.
- hybrid-car Mixed Cycle: final SOC 51.79 -> 51.84 % (from a 51.79 %
  start), fuel 0.208 -> 0.209 kg, 2.93 l/100 km unchanged, CO₂ 69.1 ->
  69.2 g/km. The engine switches off about 1 s later near t = 90 s,
  because the control script's thresholds now read the charge-based SOC;
  the other channels that left their tube follow the script's
  SOC-dependent torque split (most at t = 130 s).
- Headline numbers that are not fixtures: BEV WLTC final SOC 84.61 ->
  84.93 %, 14.04 kWh/100 km unchanged; hybrid EPA city (UDDS) 2.95 and
  highway (HWFET) 3.30 l/100 km unchanged, final SOC 56.70 -> 56.68 % and
  58.90 -> 58.84 % from their 56.7 and 58.9 % starts. The hybrid's cases
  now end within 0.06 points of the charge they start at (under 0.001 l of
  fuel), so their start SOCs are not re-balanced here; MOD-11 re-tunes
  the hybrid and re-balances them.

| Fixture | Number | Old | New | Change |
|---|---|---|---|---|
| bev-car City Cycle (shipped step) | HV Battery Pack — final SOC | 88.68 % | 88.77 % | +0.09 (+0.10 %) |
| bev-car City Cycle (shipped step) | channels that moved | | 3 | 2 outside their tube |
| bev-car City Cycle (fine step) | HV Battery Pack — final SOC | 88.68 % | 88.77 % | +0.09 (+0.10 %) |
| bev-car City Cycle (fine step) | channels that moved | | 3 | 2 outside their tube |
| hybrid-car Mixed Cycle (shipped step) | HV Battery — final SOC | 51.79 % | 51.84 % | +0.05 (+0.10 %) |
| hybrid-car Mixed Cycle (shipped step) | HV Battery — energy delivered | 0.207 kWh | 0.206 kWh | -0.001 (-0.48 %) |
| hybrid-car Mixed Cycle (shipped step) | Engine — fuel used | 0.208 kg | 0.209 kg | +0.001 (+0.48 %) |
| hybrid-car Mixed Cycle (shipped step) | CO₂ emissions | 69.1 g/km | 69.2 g/km | +0.1 (+0.14 %) |
| hybrid-car Mixed Cycle (shipped step) | channels that moved | | 49 | 16 outside their tube |
| hybrid-car Mixed Cycle (fine step) | HV Battery — final SOC | 51.79 % | 51.84 % | +0.05 (+0.10 %) |
| hybrid-car Mixed Cycle (fine step) | HV Battery — energy delivered | 0.207 kWh | 0.206 kWh | -0.001 (-0.48 %) |
| hybrid-car Mixed Cycle (fine step) | CO₂ emissions | 69 g/km | 69.1 g/km | +0.1 (+0.14 %) |
| hybrid-car Mixed Cycle (fine step) | channels that moved | | 46 | 13 outside their tube |

## Brake inertia 0.18 kg·m², motor maximum speed and map edges (MOD-18)

Before, the library's friction brake had a rotational inertia of 0.6 kg·m²,
three to four times that of a real 330 mm disc: a 10 kg disc gives
0.14 kg·m² solid and 0.18 as a ring from 100 to 165 mm radius (a background
estimate). Both examples use four default brakes, so each car carried
1.68 kg·m² too much at its wheels: when accelerating and braking, as if the
BEV were 14 kg and the hybrid 17 kg heavier (1.68 / r², r = 0.349 and
0.31 m). Now the default is 0.18 kg·m², the ring value, since a disc's mass
sits mostly in its friction ring. (With the solid-disc 0.14, at the
shipped 10 ms step only, the hybrid example's engine started once more at
9.7 s and its start at 71.8 s moved to 82.7 s; at the 5 ms step it did not,
so the two steps no longer agreed: energy delivered 0.210 against
0.206 kWh. From 0.15 kg·m² up both steps start it at the same times: the
example's start rule sits on a knife-edge there.) Less energy goes
into spinning the brakes up, and less comes back when braking:

- bev-car City Cycle: energy delivered 0.881 -> 0.880 kWh, recuperated
  0.071 -> 0.070 kWh; consumption 11.11 kWh/100 km and final SOC 88.77 %
  unchanged. The channels that left their tube are the wheel torque, force
  and slip and the brake torque, which no longer carry the brakes' extra
  inertia torque.
- hybrid-car Mixed Cycle: final SOC 51.84 -> 51.76 %, recuperated 0.210 ->
  0.209 kWh, fuel 0.209 -> 0.208 kg, CO₂ 69.2 -> 69.1 g/km at the shipped
  step; 2.93 l/100 km unchanged. The engine starts 0.3 s later near t = 72 s
  (72.1 instead of 71.8 s), which moves most of the channels that left
  their tube. At the 5 ms step: CO₂ 69.1 -> 68.9 g/km.
- Headline numbers that are not fixtures: BEV WLTC 14.04 -> 14.03 kWh/100 km
  (energy delivered 4.381 -> 4.368 kWh), with heating/air-con 18.88 ->
  18.87 kWh/100 km; hybrid EPA city (UDDS) 2.95 -> 2.94 and highway
  (HWFET) 3.30 -> 3.29 l/100 km, final SOC 56.68 -> 56.65 % and 58.84 ->
  58.79 %; BEV full power 0-100 km/h 7.16 -> 7.11 s and 0-60 mph 6.74 ->
  6.70 s. Every example case is still a success.

The rest of MOD-18 changes nothing in the examples: with the old brake
inertia every fixture is identical to 1e-6 (`LIGHTSIM_GOLDEN_EXACT=1`). An
E-Motor now has a maximum speed (the last speed point of its full-load curve
unless set) and each table axis an outside-the-data setting (Error, Clamp or
Linear). The examples' motors stay below their maximum speed and no table is
read outside its data: the hybrid's engine fires below its full-load curve's
first speed (800 1/min) while it starts, and the new start-up rule reads that
point, which the flat hold did before. They use no voltage source, DC-DC
converter, fuel cell or default engine, whose defaults also changed (350 V,
350 V, a 396-250 V polarization curve, a 175 N·m peak and an 800 1/min
fuel-map row). No summary row or message is added: the rows for time
outside a table or above a maximum speed appear only when that happens.

| Fixture | Number | Old | New | Change |
|---|---|---|---|---|
| bev-car City Cycle (shipped step) | HV Battery Pack — energy delivered | 0.881 kWh | 0.88 kWh | -0.001 (-0.11 %) |
| bev-car City Cycle (shipped step) | HV Battery Pack — energy recuperated | 0.071 kWh | 0.07 kWh | -0.001 (-1.41 %) |
| bev-car City Cycle (shipped step) | channels that moved | | 43 | 12 outside their tube |
| bev-car City Cycle (fine step) | HV Battery Pack — energy delivered | 0.881 kWh | 0.88 kWh | -0.001 (-0.11 %) |
| bev-car City Cycle (fine step) | HV Battery Pack — energy recuperated | 0.071 kWh | 0.07 kWh | -0.001 (-1.41 %) |
| bev-car City Cycle (fine step) | channels that moved | | 43 | 12 outside their tube |
| hybrid-car Mixed Cycle (shipped step) | HV Battery — final SOC | 51.84 % | 51.76 % | -0.08 (-0.15 %) |
| hybrid-car Mixed Cycle (shipped step) | HV Battery — energy recuperated | 0.21 kWh | 0.209 kWh | -0.001 (-0.48 %) |
| hybrid-car Mixed Cycle (shipped step) | Engine — fuel used | 0.209 kg | 0.208 kg | -0.001 (-0.48 %) |
| hybrid-car Mixed Cycle (shipped step) | CO₂ emissions | 69.2 g/km | 69.1 g/km | -0.1 (-0.14 %) |
| hybrid-car Mixed Cycle (shipped step) | channels that moved | | 55 | 31 outside their tube |
| hybrid-car Mixed Cycle (fine step) | HV Battery — final SOC | 51.84 % | 51.76 % | -0.08 (-0.15 %) |
| hybrid-car Mixed Cycle (fine step) | HV Battery — energy recuperated | 0.21 kWh | 0.209 kWh | -0.001 (-0.48 %) |
| hybrid-car Mixed Cycle (fine step) | CO₂ emissions | 69.1 g/km | 68.9 g/km | -0.2 (-0.29 %) |
| hybrid-car Mixed Cycle (fine step) | channels that moved | | 55 | 31 outside their tube |

## Road load: real air density, exact slopes, EPA coefficients for the P2 hybrid (MOD-11)

Three changes, of which two reach the fixtures:

- Air drag now uses the density the Ambient block's temperature and
  pressure give, rho = p / (R · T). Neither example has an Ambient, and
  without one the density is that of 20 °C and 101.325 kPa, 1.2041 kg/m³
  instead of 1.2: 0.34 % more drag. BEV City: energy delivered 0.880 ->
  0.881 kWh, consumption 11.11 -> 11.12 kWh/100 km, final SOC 88.77 ->
  88.76 %; the channels that moved stay inside their tubes.
- The P2 Hybrid Car takes its road load as EPA's own target coefficients
  (A 68.64 N, B 0.9093 N/(km/h), C 0.025078 N/(km/h)², the Test Car List's
  15.431 lbf, 0.32897 lbf/mph, 0.014602 lbf/mph²) instead of the fit to
  them (rolling resistance 0.0064 and Cd · A 0.70 m², which had no B
  term), with *Coefficients Include Driveline Losses* ticked. A coast-down
  already holds the drag of the axle the wheels turn, so the final drive
  (98 %) now runs lossless; the differential was already at 100 % and the
  gearbox keeps its 97 %. The coefficients alone change little: with the
  tick off the charge-balanced figures are UDDS 2.94, HWFET 3.30 and Mixed
  2.93 l/100 km, within 0.01 l/100 km of the fit's 2.93, 3.30 and 2.94 (it
  matched their road-load energy within 0.3 %). Not counting the axle's drag twice gives the rest.
- Each hybrid case again starts at the charge it ends with: EPA city
  (UDDS) 56.7 -> 56.74 %, EPA highway (HWFET) 58.9 -> 58.87 %, Mixed Cycle
  and its live copy 51.79 -> 51.92 % (found by running each case from the
  charge it last ended at until the two agree within 0.01 %).

Slopes are now exact (the weight pulls back with m·g·sin of the slope
angle and presses on the road, for rolling resistance and tyre grip, with
m·g·cos), but neither fixture has a grade. With the density held at 1.2
and the 0.2.0 hybrid, every fixture is identical to 1e-6
(`LIGHTSIM_GOLDEN_EXACT=1`), so the new slope and coefficient code changes
nothing on a flat road.

- hybrid-car Mixed Cycle: fuel 0.208 -> 0.205 kg, 2.93 -> 2.88 l/100 km,
  CO₂ 69.1 -> 68.0 g/km; final SOC 51.76 -> 51.92 %, now its start. With
  less driveline drag the friction brakes do more of the braking (22.1
  instead of 20.8 N·m each as the car brakes to a stop at t = 570 s), and
  where the engine drives (t = 150 s) more of its output is left over to
  charge the battery (motor -2.7 -> -5.4 N·m); these and the channels that
  follow them left their tubes. The engine still starts and stops three
  times; its start near 72 s moves from 72.1 to 71.9 s. At the 5 ms step: 2.87 l/100 km
  and 67.9 g/km, so the shipped step still agrees.
- Headline numbers that are not fixtures: BEV WLTC 14.03 -> 14.05 kWh/100 km
  (energy delivered 4.368 -> 4.372 kWh), with heating/air-con 18.87 ->
  18.89 kWh/100 km; hybrid charge-balanced EPA city (UDDS) 2.94 -> 2.84
  and highway (HWFET) 3.29 -> 3.23 l/100 km, against EPA's 2.91 and 2.94.
  The city figure is now below EPA's, whose city test starts cold (this
  model has no cold start); the highway figure is 9.9 % above EPA's
  instead of 11.9 %. Engine starts unchanged: 32 on UDDS, 21 on HWFET.

| Fixture | Number | Old | New | Change |
|---|---|---|---|---|
| bev-car City Cycle (shipped step) | HV Battery Pack — final SOC | 88.77 % | 88.76 % | -0.01 (-0.01 %) |
| bev-car City Cycle (shipped step) | HV Battery Pack — energy delivered | 0.88 kWh | 0.881 kWh | +0.001 (+0.11 %) |
| bev-car City Cycle (shipped step) | Consumption | 11.11 kWh/100km | 11.12 kWh/100km | +0.01 (+0.09 %) |
| bev-car City Cycle (shipped step) | channels that moved | | 36 | 0 outside their tube |
| bev-car City Cycle (fine step) | HV Battery Pack — final SOC | 88.77 % | 88.76 % | -0.01 (-0.01 %) |
| bev-car City Cycle (fine step) | HV Battery Pack — energy delivered | 0.88 kWh | 0.881 kWh | +0.001 (+0.11 %) |
| bev-car City Cycle (fine step) | Consumption | 11.11 kWh/100km | 11.12 kWh/100km | +0.01 (+0.09 %) |
| bev-car City Cycle (fine step) | channels that moved | | 39 | 0 outside their tube |
| hybrid-car Mixed Cycle (shipped step) | HV Battery — final SOC | 51.76 % | 51.92 % | +0.16 (+0.31 %) |
| hybrid-car Mixed Cycle (shipped step) | HV Battery — energy delivered | 0.206 kWh | 0.207 kWh | +0.001 (+0.49 %) |
| hybrid-car Mixed Cycle (shipped step) | HV Battery — energy recuperated | 0.209 kWh | 0.21 kWh | +0.001 (+0.48 %) |
| hybrid-car Mixed Cycle (shipped step) | Engine — fuel used | 0.208 kg | 0.205 kg | -0.003 (-1.44 %) |
| hybrid-car Mixed Cycle (shipped step) | Fuel consumption | 2.93 l/100km | 2.88 l/100km | -0.05 (-1.71 %) |
| hybrid-car Mixed Cycle (shipped step) | CO₂ emissions | 69.1 g/km | 68 g/km | -1.1 (-1.59 %) |
| hybrid-car Mixed Cycle (shipped step) | channels that moved | | 55 | 38 outside their tube |
| hybrid-car Mixed Cycle (fine step) | HV Battery — final SOC | 51.76 % | 51.92 % | +0.16 (+0.31 %) |
| hybrid-car Mixed Cycle (fine step) | HV Battery — energy delivered | 0.206 kWh | 0.207 kWh | +0.001 (+0.49 %) |
| hybrid-car Mixed Cycle (fine step) | HV Battery — energy recuperated | 0.209 kWh | 0.21 kWh | +0.001 (+0.48 %) |
| hybrid-car Mixed Cycle (fine step) | Engine — fuel used | 0.208 kg | 0.205 kg | -0.003 (-1.44 %) |
| hybrid-car Mixed Cycle (fine step) | Fuel consumption | 2.92 l/100km | 2.87 l/100km | -0.05 (-1.71 %) |
| hybrid-car Mixed Cycle (fine step) | CO₂ emissions | 68.9 g/km | 67.9 g/km | -1 (-1.45 %) |
| hybrid-car Mixed Cycle (fine step) | channels that moved | | 55 | 40 outside their tube |

## The hybrid's engine starts and stops on a request held for 0.2 s (MOD-18)

In MOD-18 the solid-disc brake inertia (0.14 kg·m²) made the hybrid's
engine start once more at 9.7 s, at the shipped step only. The start rule
was not the cause. The engine started at 5.3 s either way; as its clutch
closed 0.3 s later with 70 1/min of slip, the input shaft rang by up to
770 1/min from one 10 ms step to the next, and one trough reached
969 1/min. The Hybrid Control Unit stops the engine below 1000 1/min, with
no minimum on-time, so it stopped on that one reading and restarted when
its 4 s minimum off-time ran out. How deep the ring swings depends on the
step and the inertias: from 0.15 kg·m² up it stayed above 1000 1/min.
(The ring is the solver's: while a clutch slips by more than 0.5 rad/s it
passes its full torque for the whole step, and at 10 ms that overshoots
the lock-up. It is left for a change of its own, since it moves every
model with a clutch.)

Now the script acts on a start or stop only once it has been asked for
0.2 s in a row (`HOLD`); at standstill the engine still stops at once. A
ringing shaft asks and stops asking from one step to the next, so it no
longer decides, and neither does a demand that crosses the start or stop
threshold for less than 0.2 s. The hold and the minimum on and off times
are measured to within half a step: t is a sum of float steps that rounds
differently with each case step, and a time compared exactly with 0.2 s
or 8 s tips over a step later at some case steps only (the hold did on
UDDS, which then read 2.834 at a 1 s and 2.837 l/100 km at a 0.01 s case
step). At case steps of 1, 0.1, 0.02 and 0.01 s every case now switches
at the same solver steps and burns the same fuel to 1e-15 kg, and
`test_control_rate` checks this on the first 120 s of UDDS.

Run with the example as MOD-18 left it, every brake inertia from 0.10 to
0.20 kg·m² now gives the same three starts and 0.206 kWh delivered at 10,
5 and 2.5 ms (before: four starts and 0.210 kWh at 0.14 kg·m² and below,
at 10 ms). MOD-11 had already moved the example off that edge (its first
clutch closes at 1680 1/min, where the ring stays above 1000): with the
old script, brake inertias from 0.02 to 0.60 kg·m² and start charges
0.3 % either side gave the same starts at 10 and 5 ms. With the hold,
from 0.10 to 0.20 kg·m² at 10, 5 and 2.5 ms, every case keeps its starts
(30 on UDDS, 21 on HWFET, 3 on the Mixed Cycle) and its fuel figure stays
within 0.004 l/100 km at 10 ms (UDDS 2.834-2.837, HWFET 3.236-3.237,
Mixed 2.877-2.880) and within 0.003 at 5 and 2.5 ms; at 0.18 kg·m² the
shipped step is within 0.005 l/100 km of 5 ms on the Mixed Cycle and
0.015 of 2.5 ms on UDDS (the ring, see Known issues and limits). The
brake default stays at 0.18 kg·m², the value of a disc whose mass sits in
its friction ring: it no longer stands in for a margin in the script.

- hybrid-car Mixed Cycle: the engine starts at 5.8, 73.2 and 120.4 s
  instead of 5.6, 71.9 and 120.2 s; fuel 0.205 kg, 2.88 l/100 km and
  68.0 g/km unchanged. The case starts at 51.96 % instead of 51.92 % and
  ends at 51.95 %. The second run starts 1.3 s later and stops 1.6 s
  later (91.9 instead of 90.3 s), both slow crossings of the thresholds,
  which follow the SOC: the SOC channel is 0.23 % lower around 80 s and
  0.12 % higher around 110 s, so at 130 s the engine charges a little
  less; these channels left their tubes. At the 5 ms step 2.87 -> 2.88
  l/100 km (2.8749 -> 2.8751: the rounding tips).
- Not fixtures, charge-balanced: EPA city (UDDS) 2.84 l/100 km unchanged
  (2.840 -> 2.837) with 30 engine starts instead of 32 (the hold drops a
  start at 1298.9 s that a demand peak shorter than 0.2 s had asked for,
  and a stop at 231.0 s on a demand dip shorter than 0.05 s, whose restart
  followed 4 s later); highway (HWFET) 3.23 -> 3.24 l/100 km (3.234 ->
  3.237), 21 starts unchanged. Start charges, found as in MOD-11 (each
  case now ends within 0.006 points of its start): UDDS 56.74 -> 56.34 %,
  HWFET 58.87 -> 58.92 %, Mixed Cycle and its live copy 51.92 -> 51.96 %.

| Fixture | Number | Old | New | Change |
|---|---|---|---|---|
| hybrid-car Mixed Cycle (shipped step) | HV Battery — final SOC | 51.92 % | 51.95 % | +0.03 (+0.06 %) |
| hybrid-car Mixed Cycle (shipped step) | channels that moved | | 47 | 10 outside their tube |
| hybrid-car Mixed Cycle (fine step) | HV Battery — final SOC | 51.92 % | 51.95 % | +0.03 (+0.06 %) |
| hybrid-car Mixed Cycle (fine step) | Fuel consumption | 2.87 l/100km | 2.88 l/100km | +0.01 (+0.35 %) |
| hybrid-car Mixed Cycle (fine step) | channels that moved | | 45 | 11 outside their tube |

## Speeds, clutch slip and battery voltage recorded at their own time (ENG-03)

ENG-03 stored every point under the end time of its step, but four
channels still held the state the step started from, one solver step
(10 ms) old: the E-Motor's and the Engine's Speed, the clutch's Slip Speed
and the battery's Terminal Voltage. At t = 0.01 s of a 100 A discharge the
voltage already read the open-circuit voltage minus the R0 drop, but
without the RC branch's part or the OCV's fall with SOC; a motor spun up
from rest read 0 1/min at 0.01 s and its 0.01 s speed at 0.02 s. Now they
hold the state at their own time, as the wheel, shaft and vehicle speeds
and the SOC already did: the speeds and the slip the step left, and the
voltage from this step's current on the SOC and RC voltage it left. A
clutch that starts open with slip (a car given an initial speed, its
engine at rest) shows that slip from point 0 on, instead of 0. The
clutch's Torque is the torque that acted over the step, now with the part
the implicit solve adds as the clutch locks (before: the part set at the
step's start only). Torques, powers, currents and fuel rates are
unchanged: they are what acted over the step, as before.

Scripts and PIDs that read these signals now get the value at the step
they run in instead of one step earlier, and the next step's motor maps
read the battery voltage at that step's start. That is why the physics
moves at all.

- bev-car City Cycle: only the motor speed moved, by one solver step of
  the car's acceleration (1631.76 -> 1633.40 1/min at t = 10 s; 1633.40
  -> 1634.22 at the 5 ms step). Its battery voltage moved by at most
  0.06 mV, under the fixtures' 1e-6. Its City, WLTC and WLTC with HVAC
  consumption are unchanged to 1e-5 kWh/100 km.
- hybrid-car Mixed Cycle: its Hybrid Control Unit reads the engine and
  motor speed, so its commands and what follows them moved (motor command
  -0.27695 -> -0.27662 at t = 10 s, SOC 53.740 -> 53.738 % at t = 90 s and
  at most 0.011 points apart, at 140 s), all inside their tubes. The
  engine starts at 5.82, 73.18 and 120.39 s (5.83 before); fuel 2.8795 ->
  2.8777 l/100 km and the final SOC, 51.955 %, keep their headline values.
- Not fixtures, charge-balanced: EPA city (UDDS) 2.84 l/100 km unchanged
  (2.837 -> 2.838), 30 engine starts unchanged; highway (HWFET) 3.24
  l/100 km unchanged (3.237 -> 3.236), 21 starts. Each case still ends
  near where it starts (UDDS -0.016, HWFET +0.002, Mixed Cycle -0.005
  points), so the start charges stay. After 27 of UDDS's 30 engine starts
  the HCU, which now sees the engine's speed as it is, closes the clutch
  one step later, and how long the solver's ring then lasts at the 10 ms
  step (see the MOD-18 entry) follows such small differences; the engine
  burns 0.14 g more (253.39 -> 253.53 g). At 5 ms (2.8245 -> 2.8233) and
  2.5 ms (2.8214 unchanged) UDDS hardly moves, so the shipped step is now
  0.017 l/100 km above 2.5 ms instead of 0.015.
- test_numerics now catches a channel one step late: the clutch's energy
  (the held torque times the slip's trapezoid, now within 1e-8 of the
  kinetic energy lost, against 0.62 % with the old channels) and the RC
  branch's step response (0.035 %, against 0.20 %) are held to 0.1 %, and
  the clutch's slip must equal the motor's speed minus the load's at every
  point. Below its capacity the clutch's torque must be capacity / band ×
  that slip, which holds the implicit part (without it 0.598 instead of
  0.403 N·m, while the energy sum moves by only 7e-6 of the loss).

| Fixture | Number | Old | New | Change |
|---|---|---|---|---|
| bev-car City Cycle (shipped step) | channels that moved | | 1 | 0 outside their tube |
| bev-car City Cycle (fine step) | channels that moved | | 1 | 0 outside their tube |
| hybrid-car Mixed Cycle (shipped step) | channels that moved | | 47 | 0 outside their tube |
| hybrid-car Mixed Cycle (fine step) | channels that moved | | 44 | 0 outside their tube |

## Wheel and axle normal loads are recorded (MOD-40)

Wheel loads now shift with acceleration, braking, the road's slope and
downforce, set by the Vehicle's new Centre of Gravity Height, Wheelbase,
Downforce Area (CzA) and Aero Balance (Front) and each Wheel's new Axle
setting. The examples keep a CG height and a downforce area of 0, which
adds exactly 0.0 to each wheel's share of m·g·cos θ, so their results do
not move; their wheels are now tagged Front (FL, FR) and Rear (RL, RR) by
their labels.

The fixtures were regenerated only because every run records six new
channels: each Wheel's Normal Load (four per example) and the Vehicle's
Front Axle Load and Rear Axle Load (bev-car 45 -> 51 channels, hybrid-car
61 -> 67), so the first message's channel count changes with them. Before
regenerating, `LIGHTSIM_GOLDEN_EXACT=1 python tests/update_golden.py`
reported, for all four fixtures, the new channels and the changed count
and nothing else: 0 channels moved and 0 headline numbers changed at 1e-6,
and every stored channel is byte-identical in the new files. The loads are
constant (bev-car 5,765.68 N on each front wheel and 3,686.25 N on each
rear one; hybrid-car 30/30/20/20 % of its weight).

No headline number or channel moved.

## Every part reports its energy in, out and lost; Final Drive power is its own (MOD-10, MOD-41)

Every run now books each part's energy in, out, lost and stored (MOD-10).
That adds channels (bev-car 51 -> 67, hybrid-car 67 -> 88: Losses on the
battery, engine and gears, Transmitted/Input Power on gearboxes and
differentials, Fuel Power on the engine, Braking Power on brakes, Slip
Losses on wheels and the clutch, and the Vehicle's air drag, rolling
resistance, climbing and acceleration powers) and a summary row, *Energy
balance residual*, so the first message's channel count changes.

The only stored channel that moved is the Final Drive's *Transmitted
Power* in the hybrid: it was the total of every motor and engine on the
driveline and is now the power through the Final Drive itself, after the
clutch's and gearbox's losses (18.54 -> 17.68 kW at t = 20 s). The BEV's
Final Drive has only its motor before it and did not move. Before
regenerating, `LIGHTSIM_GOLDEN_EXACT=1` reported nothing else: no headline
number or other channel moved at 1e-6 (MOD-41's Climate Control is a new
part the examples do not use).

| Fixture | Number | Old | New | Change |
|---|---|---|---|---|
| bev-car City Cycle (shipped step) | Energy balance residual | — | 0.0111 % | new row |
| bev-car City Cycle (fine step) | Energy balance residual | — | 0.0056 % | new row |
| hybrid-car Mixed Cycle (shipped step) | Energy balance residual | — | 0.0187 % | new row |
| hybrid-car Mixed Cycle (shipped step) | channels that moved | | 1 | 1 outside their tube |
| hybrid-car Mixed Cycle (fine step) | Energy balance residual | — | 0.0048 % | new row |
| hybrid-car Mixed Cycle (fine step) | channels that moved | | 1 | 1 outside their tube |
## Full precision, peaks between points, step check and charge balancing (ENG-16, ENG-14, ENG-33)

No physics changed. ENG-16: stored values and summary numbers are no longer
rounded (0.2.0 kept 5 decimals, and the summary 1 Wh, 1 g and 0.01 per
100 km), so every "Old → New" change above is the old rounding, all well
inside the bands. ENG-33: the hybrid's cycle cases run charge-balanced;
its Mixed Cycle already starts at the charge it ends with, so it settles in
one run with the same figures, and its summary gains three rows (the start
SOC it found, the battery's energy change as a share of the fuel's, the
number of runs) and Messages one line. ENG-14: the step check leaves both
examples at the 10 ms step.

| Fixture | Number | Old | New | Change |
|---|---|---|---|---|
| bev-car City Cycle (shipped step) | HV Battery Pack — final SOC | 88.76 % | 88.764 % | +0.004001 (+0.00 %) |
| bev-car City Cycle (shipped step) | HV Battery Pack — energy delivered | 0.881 kWh | 0.880865 kWh | -0.000135 (-0.02 %) |
| bev-car City Cycle (shipped step) | HV Battery Pack — energy recuperated | 0.07 kWh | 0.069976 kWh | -2.4e-05 (-0.03 %) |
| bev-car City Cycle (shipped step) | HV Battery Pack — internal losses | 0.0057 kWh | 0.005695 kWh | -5e-06 (-0.09 %) |
| bev-car City Cycle (shipped step) | Distance driven | 7.292 km | 7.29169 km | -0.000306 (-0.00 %) |
| bev-car City Cycle (shipped step) | Consumption | 11.12 kWh/100km | 11.1207 kWh/100km | +0.000713 (+0.01 %) |
| bev-car City Cycle (shipped step) | channels that moved | | 36 | 0 outside their tube |
| bev-car City Cycle (fine step) | HV Battery Pack — final SOC | 88.76 % | 88.7639 % | +0.003897 (+0.00 %) |
| bev-car City Cycle (fine step) | HV Battery Pack — energy delivered | 0.881 kWh | 0.880911 kWh | -8.9e-05 (-0.01 %) |
| bev-car City Cycle (fine step) | HV Battery Pack — energy recuperated | 0.07 kWh | 0.069954 kWh | -4.6e-05 (-0.07 %) |
| bev-car City Cycle (fine step) | HV Battery Pack — internal losses | 0.0057 kWh | 0.005696 kWh | -4e-06 (-0.07 %) |
| bev-car City Cycle (fine step) | Distance driven | 7.292 km | 7.29169 km | -0.000308 (-0.00 %) |
| bev-car City Cycle (fine step) | Consumption | 11.12 kWh/100km | 11.1217 kWh/100km | +0.001654 (+0.01 %) |
| bev-car City Cycle (fine step) | channels that moved | | 34 | 0 outside their tube |
| hybrid-car Mixed Cycle (shipped step) | HV Battery — final SOC | 51.95 % | 51.9546 % | +0.00456 (+0.01 %) |
| hybrid-car Mixed Cycle (shipped step) | HV Battery — energy delivered | 0.207 kWh | 0.206872 kWh | -0.000128 (-0.06 %) |
| hybrid-car Mixed Cycle (shipped step) | HV Battery — energy recuperated | 0.21 kWh | 0.210003 kWh | +3e-06 (+0.00 %) |
| hybrid-car Mixed Cycle (shipped step) | HV Battery — internal losses | 0.0032 kWh | 0.003217 kWh | +1.7e-05 (+0.53 %) |
| hybrid-car Mixed Cycle (shipped step) | Engine — fuel used | 0.205 kg | 0.204862 kg | -0.000138 (-0.07 %) |
| hybrid-car Mixed Cycle (shipped step) | Distance driven | 9.556 km | 9.55561 km | -0.00039 (-0.00 %) |
| hybrid-car Mixed Cycle (shipped step) | Fuel consumption | 2.88 l/100km | 2.87771 l/100km | -0.002291 (-0.08 %) |
| hybrid-car Mixed Cycle (shipped step) | CO₂ emissions | 68 g/km | 67.9614 g/km | -0.03859 (-0.06 %) |
| hybrid-car Mixed Cycle (shipped step) | HV Battery — charge-balanced start SOC | — | 51.96 % | new row |
| hybrid-car Mixed Cycle (shipped step) | Battery energy change, share of fuel energy | — | -0.003499 % | new row |
| hybrid-car Mixed Cycle (shipped step) | Charge balance runs | — | 1 - | new row |
| hybrid-car Mixed Cycle (shipped step) | channels that moved | | 38 | 0 outside their tube |
| hybrid-car Mixed Cycle (fine step) | HV Battery — final SOC | 51.95 % | 51.9533 % | +0.003313 (+0.01 %) |
| hybrid-car Mixed Cycle (fine step) | HV Battery — energy delivered | 0.207 kWh | 0.206864 kWh | -0.000136 (-0.07 %) |
| hybrid-car Mixed Cycle (fine step) | HV Battery — energy recuperated | 0.21 kWh | 0.209975 kWh | -2.5e-05 (-0.01 %) |
| hybrid-car Mixed Cycle (fine step) | HV Battery — internal losses | 0.0032 kWh | 0.003216 kWh | +1.6e-05 (+0.50 %) |
| hybrid-car Mixed Cycle (fine step) | Engine — fuel used | 0.205 kg | 0.204675 kg | -0.000325 (-0.16 %) |
| hybrid-car Mixed Cycle (fine step) | Distance driven | 9.556 km | 9.55561 km | -0.00039 (-0.00 %) |
| hybrid-car Mixed Cycle (fine step) | Fuel consumption | 2.88 l/100km | 2.87509 l/100km | -0.004914 (-0.17 %) |
| hybrid-car Mixed Cycle (fine step) | CO₂ emissions | 67.9 g/km | 67.8995 g/km | -0.00053 (-0.00 %) |
| hybrid-car Mixed Cycle (fine step) | HV Battery — charge-balanced start SOC | — | 51.96 % | new row |
| hybrid-car Mixed Cycle (fine step) | Battery energy change, share of fuel energy | — | -0.004304 % | new row |
| hybrid-car Mixed Cycle (fine step) | Charge balance runs | — | 1 - | new row |
| hybrid-car Mixed Cycle (fine step) | channels that moved | | 38 | 0 outside their tube |
## CON-26: a run on a typed profile says it is not a standard drive cycle; example monitor ports carry units

A run of kind *Cycle* whose Driving Task follows a typed profile instead of
a bundled drive cycle now starts with an info message saying its figures
cannot be compared with published ones. The City Cycle and Mixed Cycle are
such profiles (9 hand-made points), so the four fixtures gained that
message. The examples' Monitor and Hybrid Control Unit ports now carry the
unit of the signal they are wired to (Velocity, Torque, Percent, Voltage,
Current, Rotational Speed) instead of "No Unit", which changes only the
unit shown with those monitors' channels.

No headline number or channel moved.

## CON-05: lab-style consumption rows (socket energy, MPGe, range, charge-corrected fuel)

The run summary gained rows worked out from the existing totals: for the
Battery Electric Car's City Cycle the energy at the socket (12.93
kWh/100 km with the 86 % default charger efficiency), MPGe (161.9) and the
range at that consumption (537.8 km); for the hybrid's Mixed Cycle the
battery's energy change as a share of the fuel energy (-0.13 %) and the
charge-corrected fuel consumption (2.87 l/100 km shipped, 2.86 fine). The
City and Mixed Cycles have no phases, so no per-phase rows appear. Engines
now also add up their brake work (for the correction); nothing they do
changed.

| Fixture | Number | Old | New | Change |
|---|---|---|---|---|
| bev-car City Cycle (shipped step) | Consumption at the socket (AC) | — | 12.93 kWh/100km | new row |
| bev-car City Cycle (shipped step) | Fuel-economy equivalent (MPGe, AC) | — | 162 MPGe | new row |
| bev-car City Cycle (shipped step) | Range at this consumption | — | 537.9 km | new row |
| bev-car City Cycle (fine step) | Consumption at the socket (AC) | — | 12.93 kWh/100km | new row |
| bev-car City Cycle (fine step) | Fuel-economy equivalent (MPGe, AC) | — | 161.9 MPGe | new row |
| bev-car City Cycle (fine step) | Range at this consumption | — | 537.8 km | new row |
| hybrid-car Mixed Cycle (shipped step) | Battery energy change, share of fuel energy | — | -0.13 % | new row |
| hybrid-car Mixed Cycle (shipped step) | Fuel consumption, charge-corrected | — | 2.87 l/100km | new row |
| hybrid-car Mixed Cycle (fine step) | Battery energy change, share of fuel energy | — | -0.13 % | new row |
| hybrid-car Mixed Cycle (fine step) | Fuel consumption, charge-corrected | — | 2.86 l/100km | new row |
## Store the examples' reference results (CON-15)

Nothing changed in the solver. `update_golden.py` now also writes each
example's stored reference results (`backend/projects/reference/`), which
the app shows when an example opens; this entry is the note they carry. The
fixtures were rewritten only to name it.

No headline number or channel moved.

## The 0.3 lanes combined: part energy books, full precision, charge balancing, sourced defaults, lab figures, keys and reports

The fixtures regenerated once over the 0.3 stack's, after the fifteen 0.3
lanes were combined. Each change is one the lanes' own entries above
explain; together they give:

- Full precision (ENG-16): the summary and stored values are no longer
  rounded, so every "Old → New" headline number below is the old rounding,
  well inside its band.
- Part energy books (MOD-10): 21 new channels on the hybrid and 16 on the
  BEV (losses, braking power, the Vehicle's road-load powers) and the
  *Energy balance residual* row. The hybrid's Final Drive *Transmitted
  Power* is now the power through the Final Drive itself, after the
  clutch's and gearbox's losses (18.53 → 17.67 kW at t = 20 s); no other
  channel moved outside its tube.
- Charge balancing (ENG-33): the hybrid's Mixed Cycle settles in one run,
  with three new rows and one message.
- The lab-style rows (CON-05) appear only where they apply: the BEV's City
  Cycle gets *Consumption at the socket (AC)*, *MPGe* and *Range*; the
  hybrid's cases are charge-balanced, so their correction comes from the
  balancing, not from those rows.
- A typed profile now says it is not a standard cycle (CON-26).
- The library's sourced defaults (CON-14) do not reach these fixtures: the
  examples set their own values.

The stored reference results of the four examples (projects/reference/,
CON-15) were written with the same note; aero-bev's are new.

| Fixture | Number | Old | New | Change |
|---|---|---|---|---|
| bev-car City Cycle (shipped step) | HV Battery Pack — final SOC | 88.76 % | 88.764 % | +0.004001 (+0.00 %) |
| bev-car City Cycle (shipped step) | HV Battery Pack — energy delivered | 0.881 kWh | 0.880865 kWh | -0.000135 (-0.02 %) |
| bev-car City Cycle (shipped step) | HV Battery Pack — energy recuperated | 0.07 kWh | 0.069976 kWh | -2.4e-05 (-0.03 %) |
| bev-car City Cycle (shipped step) | HV Battery Pack — internal losses | 0.0057 kWh | 0.005695 kWh | -5e-06 (-0.09 %) |
| bev-car City Cycle (shipped step) | Distance driven | 7.292 km | 7.29169 km | -0.000306 (-0.00 %) |
| bev-car City Cycle (shipped step) | Consumption | 11.12 kWh/100km | 11.1207 kWh/100km | +0.000713 (+0.01 %) |
| bev-car City Cycle (shipped step) | Consumption at the socket (AC) | — | 12.9311 kWh/100km | new row |
| bev-car City Cycle (shipped step) | Fuel-economy equivalent (MPGe, AC) | — | 161.961 MPGe | new row |
| bev-car City Cycle (shipped step) | Range at this consumption | — | 537.894 km | new row |
| bev-car City Cycle (shipped step) | Energy balance residual | — | 0.011097 % | new row |
| bev-car City Cycle (shipped step) | channels that moved | | 36 | 0 outside their tube |
| bev-car City Cycle (fine step) | HV Battery Pack — final SOC | 88.76 % | 88.7639 % | +0.003897 (+0.00 %) |
| bev-car City Cycle (fine step) | HV Battery Pack — energy delivered | 0.881 kWh | 0.880911 kWh | -8.9e-05 (-0.01 %) |
| bev-car City Cycle (fine step) | HV Battery Pack — energy recuperated | 0.07 kWh | 0.069954 kWh | -4.6e-05 (-0.07 %) |
| bev-car City Cycle (fine step) | HV Battery Pack — internal losses | 0.0057 kWh | 0.005696 kWh | -4e-06 (-0.07 %) |
| bev-car City Cycle (fine step) | Distance driven | 7.292 km | 7.29169 km | -0.000308 (-0.00 %) |
| bev-car City Cycle (fine step) | Consumption | 11.12 kWh/100km | 11.1217 kWh/100km | +0.001654 (+0.01 %) |
| bev-car City Cycle (fine step) | Consumption at the socket (AC) | — | 12.9322 kWh/100km | new row |
| bev-car City Cycle (fine step) | Fuel-economy equivalent (MPGe, AC) | — | 161.948 MPGe | new row |
| bev-car City Cycle (fine step) | Range at this consumption | — | 537.848 km | new row |
| bev-car City Cycle (fine step) | Energy balance residual | — | 0.005551 % | new row |
| bev-car City Cycle (fine step) | channels that moved | | 34 | 0 outside their tube |
| hybrid-car Mixed Cycle (shipped step) | HV Battery — final SOC | 51.95 % | 51.9546 % | +0.00456 (+0.01 %) |
| hybrid-car Mixed Cycle (shipped step) | HV Battery — energy delivered | 0.207 kWh | 0.206872 kWh | -0.000128 (-0.06 %) |
| hybrid-car Mixed Cycle (shipped step) | HV Battery — energy recuperated | 0.21 kWh | 0.210003 kWh | +3e-06 (+0.00 %) |
| hybrid-car Mixed Cycle (shipped step) | HV Battery — internal losses | 0.0032 kWh | 0.003217 kWh | +1.7e-05 (+0.53 %) |
| hybrid-car Mixed Cycle (shipped step) | Engine — fuel used | 0.205 kg | 0.204862 kg | -0.000138 (-0.07 %) |
| hybrid-car Mixed Cycle (shipped step) | Distance driven | 9.556 km | 9.55561 km | -0.00039 (-0.00 %) |
| hybrid-car Mixed Cycle (shipped step) | Fuel consumption | 2.88 l/100km | 2.87771 l/100km | -0.002291 (-0.08 %) |
| hybrid-car Mixed Cycle (shipped step) | CO₂ emissions | 68 g/km | 67.9614 g/km | -0.03859 (-0.06 %) |
| hybrid-car Mixed Cycle (shipped step) | Energy balance residual | — | 0.018651 % | new row |
| hybrid-car Mixed Cycle (shipped step) | HV Battery — charge-balanced start SOC | — | 51.96 % | new row |
| hybrid-car Mixed Cycle (shipped step) | Battery energy change, share of fuel energy | — | -0.003507 % | new row |
| hybrid-car Mixed Cycle (shipped step) | Charge balance runs | — | 1 - | new row |
| hybrid-car Mixed Cycle (shipped step) | channels that moved | | 38 | 1 outside their tube |
| hybrid-car Mixed Cycle (fine step) | HV Battery — final SOC | 51.95 % | 51.9533 % | +0.003313 (+0.01 %) |
| hybrid-car Mixed Cycle (fine step) | HV Battery — energy delivered | 0.207 kWh | 0.206864 kWh | -0.000136 (-0.07 %) |
| hybrid-car Mixed Cycle (fine step) | HV Battery — energy recuperated | 0.21 kWh | 0.209975 kWh | -2.5e-05 (-0.01 %) |
| hybrid-car Mixed Cycle (fine step) | HV Battery — internal losses | 0.0032 kWh | 0.003216 kWh | +1.6e-05 (+0.50 %) |
| hybrid-car Mixed Cycle (fine step) | Engine — fuel used | 0.205 kg | 0.204675 kg | -0.000325 (-0.16 %) |
| hybrid-car Mixed Cycle (fine step) | Distance driven | 9.556 km | 9.55561 km | -0.00039 (-0.00 %) |
| hybrid-car Mixed Cycle (fine step) | Fuel consumption | 2.88 l/100km | 2.87509 l/100km | -0.004914 (-0.17 %) |
| hybrid-car Mixed Cycle (fine step) | CO₂ emissions | 67.9 g/km | 67.8995 g/km | -0.00053 (-0.00 %) |
| hybrid-car Mixed Cycle (fine step) | Energy balance residual | — | 0.004763 % | new row |
| hybrid-car Mixed Cycle (fine step) | HV Battery — charge-balanced start SOC | — | 51.96 % | new row |
| hybrid-car Mixed Cycle (fine step) | Battery energy change, share of fuel energy | — | -0.004314 % | new row |
| hybrid-car Mixed Cycle (fine step) | Charge balance runs | — | 1 - | new row |
| hybrid-car Mixed Cycle (fine step) | channels that moved | | 38 | 1 outside their tube |

## The Battery Electric Car's winter and hot-day cases heat and cool with a Climate Control (MOD-41 merge)

The Battery Electric Car gets a Climate Control part (MOD-41) on its HV
Bus: a PTC heater with the library's demand table, cabin set point,
compressor quality and blower power, each recorded in the example as a
library-default estimate (the table is DR-104, a copy of DR-47). Its WLTC
winter (−7 °C) and hot-day (35 °C) cases no longer set the Power Consumer
to a fixed 2.5 kW: the consumer keeps its 0.25 kW and the Climate Control
heats or cools from the Ambient's temperature. Their expected values are
new hand calculations from the WLTC case's 14.05 kWh/100 km (the cases'
*source* texts give the arithmetic):

- Winter: + 9.13 kWh/100 km of heating (4.05 kW of heat from the demand
  table at −7 °C, a PTC heater's 1 kW per kW, plus the 0.2 kW blower:
  4.25 kW for 1,800 s over 23.27 km) + 0.54 for the 10.1 % denser air
  (on 5.37 kWh/100 km of air drag, ½·ρ·Cd·A·Σv³·Δt over the WLTC trace)
  = 23.73. The run gives 23.7631 (was 19.4651 with the fixed load).
- Hot day: + 2.99 kWh/100 km of air-conditioning (2.65 kW of cooling at a
  COP of 0.35 × 279.15 / 44 = 2.22, plus the blower: 1.39 kW) − 0.26 for
  the 4.9 % thinner air = 16.78. The run gives 16.7710 (was 18.6118).

At the Ambient's usual 20 °C the Climate Control asks for nothing, so no
other case moves: the City Cycle fixtures only gain its three channels
(*Drawn Power*, *Heat to Cabin*, *COP*, all 0), its *energy used* row
(0 kWh) and three more result channels in the solve message (67 → 70).
The hybrid's fixtures and the other examples' stored results are
unchanged except for this note and their commit. The *WLTC,
heating/air-con on* case keeps its fixed 2.5 kW load (at 20 °C a
demand-driven climate control would draw nothing).

The Energy view is now drawn from every part's own books (RES-22, MOD-10
merge), and propeller-type loads book themselves; neither is in these
fixtures, and no example has a propeller.

| Fixture | Number | Old | New | Change |
|---|---|---|---|---|
| bev-car City Cycle (shipped step) | Climate Control — energy used | — | 0 kWh | new row |
| bev-car City Cycle (fine step) | Climate Control — energy used | — | 0 kWh | new row |

## Gear shifts keep the driveline's momentum and book what they lose

A gear shift changed the ratio and then set the new speeds from one part's
speed: a wheel's when the driveline had one (else a motor's or a load's),
the others following from the new ratio. That made or destroyed kinetic
energy at every shift, and the books did not see it: an upshift dropped
the gearbox input side (the P2 Hybrid Car's E-Motor, 0.045 kg·m², and the
gearbox's input, 0.015) from i1·ω to i2·ω with its energy gone, a
downshift spun it up from nothing. Over the Mixed Cycle (5 up- and 5
downshifts) the rotating parts' books ended at +1,176 J for a car that
ends at rest; over EPA city (52 and 52) at +18,871 J.

A shift is now a rigid, instantaneous engagement (RunContext.carry_over):
the speeds jump to the new ratio while the angular momentum of everything
the gears tie together is kept, and through every tyre that grips (its
slip velocity is kept) the Vehicle's and the other drivelines' momentum
too. Like a perfectly inelastic collision it only loses kinetic energy,
½ Σ J (u⁻ − u⁺)², booked as the gearbox's loss (its new *gear shifts*
term); the rotating parts' and the Vehicle's books now hold what their
speeds hold (0 J at the end of both cycles). An upshift hands the input
side's momentum to the car (it gains about 0.3 km/h at the first upshift,
the input side drops to the new ratio at once), so the energy the old
rule threw away now drives the car. A clutch passes no impulse (its
torque is limited): the engine behind the closed clutch keeps its speed
at the shift and the clutch slips, as before. The Mixed Cycle's 10 shifts
lose 943 J, EPA city's 104 lose 12.7 kJ.

The hybrid uses about 0.1 % less fuel in the Mixed Cycle (2.8777 →
2.8748 l/100 km) and 0.3 % less in EPA city (2.8382 → 2.8292; highway
3.2357 → 3.2347): the momentum the old rule destroyed at each upshift
now drives the car. The battery ends a little lower (Mixed 51.95 →
51.91 %, still within 1 % of the fuel's energy, so no charge correction). The energy balance residual of EPA city falls from 0.237 to
0.227 % (the rest is the solver step's own interface error and the
closing clutch's ringing). The Battery Electric Car has no gearbox: its
results do not change. The 5 channels outside their tube are the friction
brakes' power at t = 560 s (5 mW) and the battery's SOC.

| Fixture | Number | Old | New | Change |
|---|---|---|---|---|
| hybrid-car Mixed Cycle (shipped step) | HV Battery — final SOC | 51.9546 % | 51.9125 % | -0.04209 (-0.08 %) |
| hybrid-car Mixed Cycle (shipped step) | HV Battery — energy delivered | 0.206872 kWh | 0.207201 kWh | +0.000329 (+0.16 %) |
| hybrid-car Mixed Cycle (shipped step) | HV Battery — energy recuperated | 0.210003 kWh | 0.209671 kWh | -0.000332 (-0.16 %) |
| hybrid-car Mixed Cycle (shipped step) | Engine — fuel used | 0.204862 kg | 0.204651 kg | -0.000211 (-0.10 %) |
| hybrid-car Mixed Cycle (shipped step) | Fuel consumption | 2.87771 l/100km | 2.87475 l/100km | -0.002962 (-0.10 %) |
| hybrid-car Mixed Cycle (shipped step) | CO₂ emissions | 67.9614 g/km | 67.8915 g/km | -0.06995 (-0.10 %) |
| hybrid-car Mixed Cycle (shipped step) | Energy balance residual | 0.018651 % | 0.018447 % | -0.000204 (-1.09 %) |
| hybrid-car Mixed Cycle (shipped step) | Battery energy change, share of fuel energy | -0.003507 % | -0.030668 % | -0.02716 (+774.48 %) |
| hybrid-car Mixed Cycle (shipped step) | channels that moved | | 71 | 5 outside their tube |
| hybrid-car Mixed Cycle (fine step) | HV Battery — final SOC | 51.9533 % | 51.9114 % | -0.04193 (-0.08 %) |
| hybrid-car Mixed Cycle (fine step) | HV Battery — energy delivered | 0.206864 kWh | 0.207162 kWh | +0.000298 (+0.14 %) |
| hybrid-car Mixed Cycle (fine step) | HV Battery — energy recuperated | 0.209975 kWh | 0.209613 kWh | -0.000362 (-0.17 %) |
| hybrid-car Mixed Cycle (fine step) | Engine — fuel used | 0.204675 kg | 0.204461 kg | -0.000214 (-0.10 %) |
| hybrid-car Mixed Cycle (fine step) | Fuel consumption | 2.87509 l/100km | 2.87208 l/100km | -0.003008 (-0.10 %) |
| hybrid-car Mixed Cycle (fine step) | CO₂ emissions | 67.8995 g/km | 67.8284 g/km | -0.07105 (-0.10 %) |
| hybrid-car Mixed Cycle (fine step) | Energy balance residual | 0.004763 % | 0.004824 % | +6.1e-05 (+1.28 %) |
| hybrid-car Mixed Cycle (fine step) | Battery energy change, share of fuel energy | -0.004314 % | -0.031397 % | -0.02708 (+627.79 %) |
| hybrid-car Mixed Cycle (fine step) | channels that moved | | 71 | 5 outside their tube |

## The energy books hold what the solver's step did

Each solver step holds every torque (a motor's, an engine's, a tyre's, a
brake's, a clutch's) for the whole step while the speeds move from their
start to their end values, so the work it does on the driveline is the
torque × the step's mean speed: ½ J (ω₁² − ω₀²) = T (ω₀ + ω₁)/2 · dt. The
books read the motors' and engines' shaft power and the clutches' power at
the step's start speed, and the tyres' force × the axle's speed at the
step's end, so what the books said the parts passed on was not what the
rotating parts and the Vehicle took up: a motor spinning up an inertia gave
it T²·dt²/2J more per step than its books said (1.3 % of the energy of the
benchmarks' DC-motor spin-up). That difference was the *Energy balance
residual*.

Every part now books what the solve applied: the motors' and engines'
torque at their mean speed (book_shaft_power, after the solve), a tyre's
force on its axle with the part its implicit damping added, at the axle's
mean speed (the Vehicle keeps its own force at its mean speed: the
difference is the tyre's slip loss), a clutch's gear losses on the torque
the solve passed through the gears, and a brake that stops a shaft within
a step books the energy the stop took (the rotating parts do when no brake
is applied). No speed, current, charge or fuel figure moves; only the books
and the channels that report them do.

- The residual falls to rounding on every example and case (BEV City
  0.0111 → about 4e-11 %, WLTC 0.084 → 3e-11 %, hybrid Mixed 0.0184 →
  1e-11 %, EPA city 0.227 → 1e-11 %, the Efficient Electric Sedan's EPA
  city 0.258 → 4e-12 %, FS 75 m 0.105 → 7e-14 %).
- The E-Motor's shaft energy and loss move by the step's own error: its
  loss on the BEV City Cycle 308.36 → 308.19 kJ (−0.05 %), the Final
  Drive's 61.207 → 61.210 kJ.
- The channel outside its tube is the hybrid E-Motor's *Losses* at
  t = 10 s (0.484 → 0.489 kW): the step's mean, no longer its start.

| Fixture | Number | Old | New | Change |
|---|---|---|---|---|
| bev-car City Cycle (shipped step) | Energy balance residual | 0.011097 % | -0 % | -0.0111 (-100.00 %) |
| bev-car City Cycle (shipped step) | channels that moved | | 5 | 0 outside their tube |
| bev-car City Cycle (fine step) | Energy balance residual | 0.005551 % | 0 % | -0.005551 (-100.00 %) |
| bev-car City Cycle (fine step) | channels that moved | | 5 | 0 outside their tube |
| hybrid-car Mixed Cycle (shipped step) | Energy balance residual | 0.018447 % | -0 % | -0.01845 (-100.00 %) |
| hybrid-car Mixed Cycle (shipped step) | channels that moved | | 9 | 1 outside their tube |
| hybrid-car Mixed Cycle (fine step) | Energy balance residual | 0.004824 % | 0 % | -0.004824 (-100.00 %) |
| hybrid-car Mixed Cycle (fine step) | channels that moved | | 9 | 0 outside their tube |

## A coasting car stops, and stays stopped

The Vehicle's rolling resistance faded out below 0.3 m/s (it was scaled by
v / 0.3), so a coasting car never stopped: its speed decayed for ever (the
benchmarks' coast-down from 108 km/h had not stopped after 220 s, against
an exact stop at 193.18 s), and on a gentle downhill a car crept on where
the faded resistance met the slope's pull (0.53 km/h on 0.5 %). Now the
rolling resistance acts in full while the car rolls, to the stop. A car
whose speed would pass through zero within a solver step stops in it, at
t* = v₀ / |a|, its distance and energy books ending where the stop is; at
rest the rolling resistance holds it (static friction) until the tyres,
less the slope, push harder. The distance is the trapezoid of each step's
speeds (the speed is linear over the step, to the stop): it was the end
speed held over the step, a little ahead of the speed it integrated. The
lap solver drops the same 0.3 m/s fade.

- The Battery Electric Car stands exactly still at its stops. Before, its
  speed only crept towards 0 there, and the Driver held a tiny braking
  command that kept the inverter on: the E-Motor's spin losses (about
  60 W) while it stood, and the friction brakes held 20 N·m (now 6). City
  Cycle 11.1207 → 11.1140 kWh/100 km (−0.06 %), WLTC 14.0530 → 14.0456
  (−0.05 %, its Low phase −0.33 %), the other WLTC cases −0.03 to −0.04 %.
- The 29 channels outside their tube are the brakes' torque and power and
  the Driver's brake command at the final stop (t = 540 s on).
- The hybrid switches its engine and motor off at standstill already: its
  figures move by under 0.01 % (EPA city 2.82916 → 2.82895 l/100 km),
  the Efficient Electric Sedan's by under 0.005 %.
- FS Electric's acceleration: 75 m in 3.7511 → 3.7507 s, 0-100 km/h
  2.9468 → 2.9454 s; the Battery Electric Car's 75 m from rest (not a
  stored case) 5.527 → 5.533 s, as the trapezoid's distance no longer runs
  ahead of the speed.

| Fixture | Number | Old | New | Change |
|---|---|---|---|---|
| bev-car City Cycle (shipped step) | HV Battery Pack — final SOC | 88.764 % | 88.7647 % | +0.000745 (+0.00 %) |
| bev-car City Cycle (shipped step) | HV Battery Pack — energy delivered | 0.880865 kWh | 0.880373 kWh | -0.000492 (-0.06 %) |
| bev-car City Cycle (shipped step) | Distance driven | 7.29169 km | 7.29168 km | -1.3e-05 (-0.00 %) |
| bev-car City Cycle (shipped step) | Consumption | 11.1207 kWh/100km | 11.114 kWh/100km | -0.00672 (-0.06 %) |
| bev-car City Cycle (shipped step) | Consumption at the socket (AC) | 12.9311 kWh/100km | 12.9232 kWh/100km | -0.007813 (-0.06 %) |
| bev-car City Cycle (shipped step) | Fuel-economy equivalent (MPGe, AC) | 161.961 MPGe | 162.059 MPGe | +0.09792 (+0.06 %) |
| bev-car City Cycle (shipped step) | Range at this consumption | 537.894 km | 538.219 km | +0.3252 (+0.06 %) |
| bev-car City Cycle (shipped step) | channels that moved | | 57 | 29 outside their tube |
| bev-car City Cycle (fine step) | HV Battery Pack — final SOC | 88.7639 % | 88.7646 % | +0.000745 (+0.00 %) |
| bev-car City Cycle (fine step) | HV Battery Pack — energy delivered | 0.880911 kWh | 0.880419 kWh | -0.000492 (-0.06 %) |
| bev-car City Cycle (fine step) | Distance driven | 7.29169 km | 7.29168 km | -1.1e-05 (-0.00 %) |
| bev-car City Cycle (fine step) | Consumption | 11.1217 kWh/100km | 11.1149 kWh/100km | -0.006725 (-0.06 %) |
| bev-car City Cycle (fine step) | Consumption at the socket (AC) | 12.9322 kWh/100km | 12.9243 kWh/100km | -0.007819 (-0.06 %) |
| bev-car City Cycle (fine step) | Fuel-economy equivalent (MPGe, AC) | 161.948 MPGe | 162.046 MPGe | +0.09797 (+0.06 %) |
| bev-car City Cycle (fine step) | Range at this consumption | 537.848 km | 538.173 km | +0.3254 (+0.06 %) |
| bev-car City Cycle (fine step) | channels that moved | | 57 | 28 outside their tube |
| hybrid-car Mixed Cycle (shipped step) | HV Battery — energy delivered | 0.207201 kWh | 0.207203 kWh | +2e-06 (+0.00 %) |
| hybrid-car Mixed Cycle (shipped step) | HV Battery — energy recuperated | 0.209671 kWh | 0.209672 kWh | +1e-06 (+0.00 %) |
| hybrid-car Mixed Cycle (shipped step) | Fuel consumption | 2.87475 l/100km | 2.87475 l/100km | +3e-06 (+0.00 %) |
| hybrid-car Mixed Cycle (shipped step) | CO₂ emissions | 67.8915 g/km | 67.8915 g/km | +8.4e-05 (+0.00 %) |
| hybrid-car Mixed Cycle (shipped step) | Battery energy change, share of fuel energy | -0.030668 % | -0.030683 % | -1.5e-05 (+0.05 %) |
| hybrid-car Mixed Cycle (shipped step) | channels that moved | | 69 | 24 outside their tube |
| hybrid-car Mixed Cycle (fine step) | HV Battery — energy delivered | 0.207162 kWh | 0.207163 kWh | +1e-06 (+0.00 %) |
| hybrid-car Mixed Cycle (fine step) | HV Battery — energy recuperated | 0.209613 kWh | 0.209614 kWh | +1e-06 (+0.00 %) |
| hybrid-car Mixed Cycle (fine step) | Fuel consumption | 2.87208 l/100km | 2.87208 l/100km | +3e-06 (+0.00 %) |
| hybrid-car Mixed Cycle (fine step) | CO₂ emissions | 67.8284 g/km | 67.8285 g/km | +8.4e-05 (+0.00 %) |
| hybrid-car Mixed Cycle (fine step) | Battery energy change, share of fuel energy | -0.031397 % | -0.031412 % | -1.5e-05 (+0.05 %) |
| hybrid-car Mixed Cycle (fine step) | channels that moved | | 68 | 24 outside their tube |

## A clutch is dry friction: it slips at its torque and sticks when its sides meet

A clutch was a smooth Coulomb coupling: its torque rose with its slip over
a 0.5 rad/s band and passed its whole torque beyond it, explicitly for the
step. At the 10 ms step a slipping clutch could carry its slip through zero
and beyond the band in one step and ring from one side to the other (the
benchmarks' lock-up: its torque −100 N·m one step after locking instead of
+16, speeds 1.2 % off; in a geared car with an engine behind the clutch it
rang for good), and a locked clutch still slipped by its load / (capacity /
0.5 rad/s) and lost that slip × its torque (the P2 Hybrid Car's: about
28 W while driving on the engine).

Now it is dry friction. While its sides turn at different speeds it slips
and passes engagement × Max Torque against the slip; when its slip would
pass through zero within the step, it sticks in that step (its torque is
then the average that ends the slip); once stuck it holds its sides
together, solved as a constraint with the rest of the driveline, passing
whatever torque that takes, until that is more than it can pass: then it
slips at it. The benchmarks' lock-up is now exact at every step after it
(speeds to 2e-15, the clutch's 16 N·m exactly); only the step it locks in
shows the average torque, and the lock-up is read at that step's end.
Data Checks' note that a clutch can ring is gone, and so is the solver's
gain check for clutches.

- Mixed Cycle 2.8748 → 2.8695 l/100 km (−0.18 %), and the 5 ms fixture
  now gives the same figure to 1e-5 (it was 2.8721, 0.09 % apart): the
  ringing after each shift and engine start, and the locked clutch's
  slip loss, cost fuel that depended on the step.
- EPA city 2.8290 → 2.8273 l/100 km, highway 3.2347 → 3.2276; the EPA
  city run makes one more engine start at the 10 ms step (31, at
  1,299 s) than at 2.5 ms (30), so its battery ends higher (56.64 %
  against 56.29 % at a 56.34 % start, still within 1 % of the fuel's
  energy: no charge correction).
- The channel outside its tube is the clutch's *Losses* while locked
  (28 W → 0).

| Fixture | Number | Old | New | Change |
|---|---|---|---|---|
| hybrid-car Mixed Cycle (shipped step) | HV Battery — final SOC | 51.9124 % | 51.9121 % | -0.00033 (-0.00 %) |
| hybrid-car Mixed Cycle (shipped step) | HV Battery — energy delivered | 0.207203 kWh | 0.207182 kWh | -2.1e-05 (-0.01 %) |
| hybrid-car Mixed Cycle (shipped step) | HV Battery — energy recuperated | 0.209672 kWh | 0.209646 kWh | -2.6e-05 (-0.01 %) |
| hybrid-car Mixed Cycle (shipped step) | HV Battery — internal losses | 0.003217 kWh | 0.003218 kWh | +1e-06 (+0.03 %) |
| hybrid-car Mixed Cycle (shipped step) | Engine — fuel used | 0.204651 kg | 0.204278 kg | -0.000373 (-0.18 %) |
| hybrid-car Mixed Cycle (shipped step) | Fuel consumption | 2.87475 l/100km | 2.86951 l/100km | -0.005242 (-0.18 %) |
| hybrid-car Mixed Cycle (shipped step) | CO₂ emissions | 67.8915 g/km | 67.7677 g/km | -0.1238 (-0.18 %) |
| hybrid-car Mixed Cycle (shipped step) | Battery energy change, share of fuel energy | -0.030683 % | -0.030952 % | -0.000269 (+0.88 %) |
| hybrid-car Mixed Cycle (shipped step) | channels that moved | | 61 | 1 outside their tube |
| hybrid-car Mixed Cycle (fine step) | HV Battery — final SOC | 51.9114 % | 51.911 % | -0.00033 (-0.00 %) |
| hybrid-car Mixed Cycle (fine step) | HV Battery — energy delivered | 0.207163 kWh | 0.207167 kWh | +4e-06 (+0.00 %) |
| hybrid-car Mixed Cycle (fine step) | HV Battery — energy recuperated | 0.209614 kWh | 0.209613 kWh | -1e-06 (-0.00 %) |
| hybrid-car Mixed Cycle (fine step) | Engine — fuel used | 0.204461 kg | 0.204278 kg | -0.000183 (-0.09 %) |
| hybrid-car Mixed Cycle (fine step) | Fuel consumption | 2.87208 l/100km | 2.86951 l/100km | -0.002574 (-0.09 %) |
| hybrid-car Mixed Cycle (fine step) | CO₂ emissions | 67.8285 g/km | 67.7677 g/km | -0.06078 (-0.09 %) |
| hybrid-car Mixed Cycle (fine step) | Battery energy change, share of fuel energy | -0.031412 % | -0.031653 % | -0.000241 (+0.77 %) |
| hybrid-car Mixed Cycle (fine step) | channels that moved | | 59 | 1 outside their tube |

## FS Electric example: brakes 600/250 N·m and Recuperation Weight 40 %

The FS Electric example's brakes are 600 N·m at the front and 250 N·m at
the rear (70.6 % of the braking at the front, what its weight transfer under
braking asks for; 500/300 before, 62.5 %), and its Driver's Recuperation
Weight is 40 % (100 % before, which put up to 30 kW of regeneration on the
rear axle alone, past the rear tyres' grip, in the new engine's laps). Only
its stored results (backend/projects/reference/fs-electric.json, today's
engine) are written again: its autocross and endurance cases. No golden
fixture moved; the other examples' stored results are kept as they were.

## Stored results from the app's engine

The examples' stored results (projects/reference/, CON-15) were runs of
today's (older) engine, written with the golden fixtures; the app runs every
case on the new engine, so a Run on an unchanged example differed from what
it opened with (FS Electric's autocross 57.721 s stored, 58.98 s run). They
are now the app's engine's runs, written by tests/update_stored.py (each case
records the engine, version and solver options that made it). The golden
fixtures in this folder are not changed: they are the engines' own reference.

Why the figures move:

- Drive cycles (aero-bev, bev-car, hybrid-car): the new engine integrates
  with a variable step to rtol 1e-6 where today's took fixed steps of at
  most 10 ms; the headline figures move by 0.2 % or less, except the P2
  Hybrid's charge-balanced EPA city cycle: fuel 2.827 to 2.809 l/100 km
  (-0.65 %, of it Bag 2 -1.6 %, Bag 1 +0.1 %), the battery ending 0.06
  points below its start SOC instead of 0.30 above (both inside the
  charge-balance rule).
- FS Electric's 75 m acceleration: 3 ms slower; the energy delivered 4.3 %
  more, the tyres' slip losses, which the new engine's wheels count.
- FS Electric's autocross and endurance: lap cases on the new engine
  (DESIGN.md 10.1, docs/KNOWN-LIMITS.md, Lap mode): its brakes share the
  braking by their Max Torque, with regeneration first on the driven axle,
  where today's lap solver braked with an ideal balance; its differential is
  open; its tyres slip. Lap time 57.72 to 58.98 s (+2.2 %), the endurance's
  best lap 62.05 to 63.12 s and 21.6 % SOC left instead of 17.2 %.

| Case | Figure | Before | After | Change |
|---|---|---|---|---|
| aero-bev EPA city (UDDS) | HV Battery Pack — final SOC | 87.9772 % | 87.973 % | -0.004193 (-0.00 %) |
| aero-bev EPA city (UDDS) | HV Battery Pack — energy delivered | 1.92593 kWh | 1.92611 kWh | +0.0001869 (+0.01 %) |
| aero-bev EPA city (UDDS) | Consumption | 9.49985 kWh/100km | 9.51987 kWh/100km | +0.02002 (+0.21 %) |
| aero-bev EPA city (UDDS) | Fuel-economy equivalent (MPGe, AC) | 189.595 MPGe | 189.196 MPGe | -0.3988 (-0.21 %) |
| aero-bev EPA highway (HWFET) | HV Battery Pack — final SOC | 86.7846 % | 86.7836 % | -0.0009958 (-0.00 %) |
| aero-bev EPA highway (HWFET) | HV Battery Pack — energy delivered | 2.08794 kWh | 2.08818 kWh | +0.0002348 (+0.01 %) |
| aero-bev EPA highway (HWFET) | Consumption | 11.0611 kWh/100km | 11.0646 kWh/100km | +0.00348 (+0.03 %) |
| aero-bev EPA highway (HWFET) | Fuel-economy equivalent (MPGe, AC) | 162.834 MPGe | 162.783 MPGe | -0.05122 (-0.03 %) |
| aero-bev WLTC Class 3b | HV Battery Pack — final SOC | 85.1138 % | 85.1101 % | -0.003738 (-0.00 %) |
| aero-bev WLTC Class 3b | HV Battery Pack — energy delivered | 3.90922 kWh | 3.90938 kWh | +0.0001699 (+0.00 %) |
| aero-bev WLTC Class 3b | Consumption | 11.7773 kWh/100km | 11.7864 kWh/100km | +0.009118 (+0.08 %) |
| aero-bev WLTC Class 3b | Fuel-economy equivalent (MPGe, AC) | 152.932 MPGe | 152.814 MPGe | -0.1183 (-0.08 %) |
| bev-car City Cycle | HV Battery Pack — final SOC | 88.7647 % | 88.7649 % | +0.0001039 (+0.00 %) |
| bev-car City Cycle | HV Battery Pack — energy delivered | 0.880373 kWh | 0.880344 kWh | -2.949e-05 (-0.00 %) |
| bev-car City Cycle | Consumption | 11.114 kWh/100km | 11.113 kWh/100km | -0.0009467 (-0.01 %) |
| bev-car City Cycle | Fuel-economy equivalent (MPGe, AC) | 162.059 MPGe | 162.073 MPGe | +0.01381 (+0.01 %) |
| bev-car WLTC Class 3b | HV Battery Pack — final SOC | 84.926 % | 84.9234 % | -0.002661 (-0.00 %) |
| bev-car WLTC Class 3b | HV Battery Pack — energy delivered | 4.37041 kWh | 4.37145 kWh | +0.001043 (+0.02 %) |
| bev-car WLTC Class 3b | Consumption | 14.0456 kWh/100km | 14.0532 kWh/100km | +0.007531 (+0.05 %) |
| bev-car WLTC Class 3b | Fuel-economy equivalent (MPGe, AC) | 128.234 MPGe | 128.165 MPGe | -0.06872 (-0.05 %) |
| bev-car WLTC, heating/air-con on | HV Battery Pack — final SOC | 83.1911 % | 83.1884 % | -0.002679 (-0.00 %) |
| bev-car WLTC, heating/air-con on | HV Battery Pack — energy delivered | 5.25475 kWh | 5.25577 kWh | +0.001025 (+0.02 %) |
| bev-car WLTC, heating/air-con on | Consumption | 18.8809 kWh/100km | 18.8884 kWh/100km | +0.007531 (+0.04 %) |
| bev-car WLTC, heating/air-con on | Fuel-economy equivalent (MPGe, AC) | 95.394 MPGe | 95.3559 MPGe | -0.03804 (-0.04 %) |
| bev-car WLTC, winter day (−7 °C, heating on) | HV Battery Pack — final SOC | 81.4286 % | 81.4259 % | -0.002735 (-0.00 %) |
| bev-car WLTC, winter day (−7 °C, heating on) | HV Battery Pack — energy delivered | 6.20925 kWh | 6.21028 kWh | +0.001037 (+0.02 %) |
| bev-car WLTC, winter day (−7 °C, heating on) | Consumption | 23.7557 kWh/100km | 23.7634 kWh/100km | +0.007632 (+0.03 %) |
| bev-car WLTC, winter day (−7 °C, heating on) | Fuel-economy equivalent (MPGe, AC) | 75.8186 MPGe | 75.7942 MPGe | -0.02435 (-0.03 %) |
| bev-car WLTC, hot day (35 °C, air-con on) | HV Battery Pack — final SOC | 83.9534 % | 83.9508 % | -0.002649 (-0.00 %) |
| bev-car WLTC, hot day (35 °C, air-con on) | HV Battery Pack — energy delivered | 4.85293 kWh | 4.85395 kWh | +0.001016 (+0.02 %) |
| bev-car WLTC, hot day (35 °C, air-con on) | Consumption | 16.7637 kWh/100km | 16.7712 kWh/100km | +0.007469 (+0.04 %) |
| bev-car WLTC, hot day (35 °C, air-con on) | Fuel-economy equivalent (MPGe, AC) | 107.442 MPGe | 107.394 MPGe | -0.04785 (-0.04 %) |
| fs-electric Acceleration 75 m | Time to 75 m | 3.75066 s | 3.75372 s | +0.003057 (+0.08 %) |
| fs-electric Acceleration 75 m | Accumulator — final SOC | 98.888 % | 98.8399 % | -0.04803 (-0.05 %) |
| fs-electric Acceleration 75 m | Accumulator — energy delivered | 0.0831878 kWh | 0.0867386 kWh | +0.003551 (+4.27 %) |
| fs-electric Autocross (flying lap) | Lap time | 57.7211 s | 58.9797 s | +1.259 (+2.18 %) |
| fs-electric Autocross (flying lap) | Total time | 116.859 s | 119.35 s | +2.49 (+2.13 %) |
| fs-electric Autocross (flying lap) | Energy per lap | 0.434685 kWh | 0.418939 kWh | -0.01575 (-3.62 %) |
| fs-electric Autocross (flying lap) | Accumulator — final SOC | 88.213 % | 88.6205 % | +0.4075 (+0.46 %) |
| fs-electric Autocross (flying lap) | Accumulator — energy delivered | 0.951449 kWh | 0.929555 kWh | -0.02189 (-2.30 %) |
| fs-electric Autocross (flying lap) | Consumption | 44.4048 kWh/100km | 42.7962 kWh/100km | -1.609 (-3.62 %) |
| fs-electric Autocross (flying lap) | Fuel-economy equivalent (MPGe, AC) | 40.5615 MPGe | 42.0861 MPGe | +1.525 (+3.76 %) |
| fs-electric Endurance energy | Lap time | 62.05 s | 63.1207 s | +1.071 (+1.73 %) |
| fs-electric Endurance energy | Total time | 1428.53 s | 1453.18 s | +24.65 (+1.73 %) |
| fs-electric Endurance energy | Energy per lap | 0.25563 kWh | 0.243212 kWh | -0.01242 (-4.86 %) |
| fs-electric Endurance energy | Accumulator — final SOC | 17.2392 % | 21.5767 % | +4.338 (+25.16 %) |
| fs-electric Endurance energy | Accumulator — energy delivered | 6.4997 kWh | 6.28797 kWh | -0.2117 (-3.26 %) |
| fs-electric Endurance energy | Consumption | 26.1136 kWh/100km | 24.845 kWh/100km | -1.269 (-4.86 %) |
| fs-electric Endurance energy | Fuel-economy equivalent (MPGe, AC) | 68.9727 MPGe | 72.4943 MPGe | +3.522 (+5.11 %) |
| hybrid-car EPA city (UDDS) | HV Battery — final SOC | 56.6414 % | 56.281 % | -0.3604 (-0.64 %) |
| hybrid-car EPA city (UDDS) | HV Battery — energy delivered | 0.786001 kWh | 0.788697 kWh | +0.002696 (+0.34 %) |
| hybrid-car EPA city (UDDS) | Fuel consumption | 2.82726 l/100km | 2.80897 l/100km | -0.01829 (-0.65 %) |
| hybrid-car EPA highway (HWFET) | HV Battery — final SOC | 58.897 % | 58.8873 % | -0.00968 (-0.02 %) |
| hybrid-car EPA highway (HWFET) | HV Battery — energy delivered | 0.42958 kWh | 0.429046 kWh | -0.0005341 (-0.12 %) |
| hybrid-car EPA highway (HWFET) | Fuel consumption | 3.22761 l/100km | 3.22803 l/100km | +0.0004258 (+0.01 %) |
| hybrid-car Mixed Cycle | HV Battery — final SOC | 51.9121 % | 51.9106 % | -0.001537 (-0.00 %) |
| hybrid-car Mixed Cycle | HV Battery — energy delivered | 0.207182 kWh | 0.207155 kWh | -2.692e-05 (-0.01 %) |
| hybrid-car Mixed Cycle | Fuel consumption | 2.86951 l/100km | 2.86948 l/100km | -2.636e-05 (-0.00 %) |

## The FS Electric example: a limited-slip differential

The FS Electric example's Differential is Type Limited-slip (it was Open):
a typical clutch-pack setting, not a data sheet's, Preload 20 N·m, locking
40 % under power and 25 % off power (a real FS car has a limited-slip
differential). Only the FS example's figures move; the other three
examples' stored files are not rewritten (every row of theirs below +0).

- Autocross and endurance laps: out of a corner the inner rear wheel, its
  load moved to the outer one, no longer sets how hard the car can drive:
  the clutch passes up to its locking torque to the outer wheel. The
  flying lap 58.98 → 58.48 s (−0.85 %), the endurance's best lap 63.12 →
  62.66 s. A faster lap draws a little more energy (more speed, drag and
  power; in a lap the clutch's heat in a corner is not counted, the two
  wheels of an axle turning at one speed there): 0.4189 → 0.4240 kWh a
  lap on the autocross (+1.2 %), 0.2432 → 0.2453 on the endurance
  (+0.87 %), 22 % → 21 % SOC left.
- Acceleration 75 m: both rear wheels carry the same load and grip, so the
  clutch holds and the split is the open one; the time moves by 6.5 µs
  (3.75372 → 3.75371 s), the clutch's stick/slip being in the model now
  (the solver's steps change, not the physics).
- The autocross's expected value (LightSim's own, a regression check)
  58.98 → 58.48 s; the FS competition bands (75 m 3.5–4.5 s, endurance
  0.139–0.267 kWh a lap) are unchanged and read within.

| Case | Figure | Before | After | Change |
|---|---|---|---|---|
| aero-bev EPA city (UDDS) | HV Battery Pack — final SOC | 87.973 % | 87.973 % | +0 (+0.00 %) |
| aero-bev EPA city (UDDS) | HV Battery Pack — energy delivered | 1.92611 kWh | 1.92611 kWh | +0 (+0.00 %) |
| aero-bev EPA city (UDDS) | Consumption | 9.51987 kWh/100km | 9.51987 kWh/100km | +0 (+0.00 %) |
| aero-bev EPA city (UDDS) | Fuel-economy equivalent (MPGe, AC) | 189.196 MPGe | 189.196 MPGe | +0 (+0.00 %) |
| aero-bev EPA highway (HWFET) | HV Battery Pack — final SOC | 86.7836 % | 86.7836 % | +0 (+0.00 %) |
| aero-bev EPA highway (HWFET) | HV Battery Pack — energy delivered | 2.08818 kWh | 2.08818 kWh | +0 (+0.00 %) |
| aero-bev EPA highway (HWFET) | Consumption | 11.0646 kWh/100km | 11.0646 kWh/100km | +0 (+0.00 %) |
| aero-bev EPA highway (HWFET) | Fuel-economy equivalent (MPGe, AC) | 162.783 MPGe | 162.783 MPGe | +0 (+0.00 %) |
| aero-bev WLTC Class 3b | HV Battery Pack — final SOC | 85.1101 % | 85.1101 % | +0 (+0.00 %) |
| aero-bev WLTC Class 3b | HV Battery Pack — energy delivered | 3.90938 kWh | 3.90938 kWh | +0 (+0.00 %) |
| aero-bev WLTC Class 3b | Consumption | 11.7864 kWh/100km | 11.7864 kWh/100km | +0 (+0.00 %) |
| aero-bev WLTC Class 3b | Fuel-economy equivalent (MPGe, AC) | 152.814 MPGe | 152.814 MPGe | +0 (+0.00 %) |
| bev-car City Cycle | HV Battery Pack — final SOC | 88.7649 % | 88.7649 % | +0 (+0.00 %) |
| bev-car City Cycle | HV Battery Pack — energy delivered | 0.880344 kWh | 0.880344 kWh | +0 (+0.00 %) |
| bev-car City Cycle | Consumption | 11.113 kWh/100km | 11.113 kWh/100km | +0 (+0.00 %) |
| bev-car City Cycle | Fuel-economy equivalent (MPGe, AC) | 162.073 MPGe | 162.073 MPGe | +0 (+0.00 %) |
| bev-car WLTC Class 3b | HV Battery Pack — final SOC | 84.9234 % | 84.9234 % | +0 (+0.00 %) |
| bev-car WLTC Class 3b | HV Battery Pack — energy delivered | 4.37145 kWh | 4.37145 kWh | +0 (+0.00 %) |
| bev-car WLTC Class 3b | Consumption | 14.0532 kWh/100km | 14.0532 kWh/100km | +0 (+0.00 %) |
| bev-car WLTC Class 3b | Fuel-economy equivalent (MPGe, AC) | 128.165 MPGe | 128.165 MPGe | +0 (+0.00 %) |
| bev-car WLTC, heating/air-con on | HV Battery Pack — final SOC | 83.1884 % | 83.1884 % | +0 (+0.00 %) |
| bev-car WLTC, heating/air-con on | HV Battery Pack — energy delivered | 5.25577 kWh | 5.25577 kWh | +0 (+0.00 %) |
| bev-car WLTC, heating/air-con on | Consumption | 18.8884 kWh/100km | 18.8884 kWh/100km | +0 (+0.00 %) |
| bev-car WLTC, heating/air-con on | Fuel-economy equivalent (MPGe, AC) | 95.3559 MPGe | 95.3559 MPGe | +0 (+0.00 %) |
| bev-car WLTC, winter day (−7 °C, heating on) | HV Battery Pack — final SOC | 81.4259 % | 81.4259 % | +0 (+0.00 %) |
| bev-car WLTC, winter day (−7 °C, heating on) | HV Battery Pack — energy delivered | 6.21028 kWh | 6.21028 kWh | +0 (+0.00 %) |
| bev-car WLTC, winter day (−7 °C, heating on) | Consumption | 23.7634 kWh/100km | 23.7634 kWh/100km | +0 (+0.00 %) |
| bev-car WLTC, winter day (−7 °C, heating on) | Fuel-economy equivalent (MPGe, AC) | 75.7942 MPGe | 75.7942 MPGe | +0 (+0.00 %) |
| bev-car WLTC, hot day (35 °C, air-con on) | HV Battery Pack — final SOC | 83.9508 % | 83.9508 % | +0 (+0.00 %) |
| bev-car WLTC, hot day (35 °C, air-con on) | HV Battery Pack — energy delivered | 4.85395 kWh | 4.85395 kWh | +0 (+0.00 %) |
| bev-car WLTC, hot day (35 °C, air-con on) | Consumption | 16.7712 kWh/100km | 16.7712 kWh/100km | +0 (+0.00 %) |
| bev-car WLTC, hot day (35 °C, air-con on) | Fuel-economy equivalent (MPGe, AC) | 107.394 MPGe | 107.394 MPGe | +0 (+0.00 %) |
| fs-electric Acceleration 75 m | Time to 75 m | 3.75372 s | 3.75371 s | -6.497e-06 (-0.00 %) |
| fs-electric Acceleration 75 m | Accumulator — final SOC | 98.8399 % | 98.8399 % | +1.476e-06 (+0.00 %) |
| fs-electric Acceleration 75 m | Accumulator — energy delivered | 0.0867386 kWh | 0.0867385 kWh | -1.111e-07 (-0.00 %) |
| fs-electric Autocross (flying lap) | Lap time | 58.9797 s | 58.4772 s | -0.5026 (-0.85 %) |
| fs-electric Autocross (flying lap) | Total time | 119.35 s | 118.349 s | -1.001 (-0.84 %) |
| fs-electric Autocross (flying lap) | Energy per lap | 0.418939 kWh | 0.423966 kWh | +0.005027 (+1.20 %) |
| fs-electric Autocross (flying lap) | Accumulator — final SOC | 88.6205 % | 88.4795 % | -0.141 (-0.16 %) |
| fs-electric Autocross (flying lap) | Accumulator — energy delivered | 0.929555 kWh | 0.939403 kWh | +0.009848 (+1.06 %) |
| fs-electric Autocross (flying lap) | Consumption | 42.7962 kWh/100km | 43.3098 kWh/100km | +0.5136 (+1.20 %) |
| fs-electric Autocross (flying lap) | Fuel-economy equivalent (MPGe, AC) | 42.0861 MPGe | 41.587 MPGe | -0.4991 (-1.19 %) |
| fs-electric Endurance energy | Lap time | 63.1207 s | 62.6609 s | -0.4597 (-0.73 %) |
| fs-electric Endurance energy | Total time | 1453.18 s | 1442.62 s | -10.57 (-0.73 %) |
| fs-electric Endurance energy | Energy per lap | 0.243212 kWh | 0.245337 kWh | +0.002125 (+0.87 %) |
| fs-electric Endurance energy | Accumulator — final SOC | 21.5767 % | 20.8278 % | -0.7489 (-3.47 %) |
| fs-electric Endurance energy | Accumulator — energy delivered | 6.28797 kWh | 6.33272 kWh | +0.04475 (+0.71 %) |
| fs-electric Endurance energy | Consumption | 24.845 kWh/100km | 25.0621 kWh/100km | +0.2171 (+0.87 %) |
| fs-electric Endurance energy | Fuel-economy equivalent (MPGe, AC) | 72.4943 MPGe | 71.8665 MPGe | -0.6279 (-0.87 %) |
| hybrid-car EPA city (UDDS) | HV Battery — final SOC | 56.281 % | 56.281 % | +0 (+0.00 %) |
| hybrid-car EPA city (UDDS) | HV Battery — energy delivered | 0.788697 kWh | 0.788697 kWh | +0 (+0.00 %) |
| hybrid-car EPA city (UDDS) | Fuel consumption | 2.80897 l/100km | 2.80897 l/100km | +0 (+0.00 %) |
| hybrid-car EPA highway (HWFET) | HV Battery — final SOC | 58.8873 % | 58.8873 % | +0 (+0.00 %) |
| hybrid-car EPA highway (HWFET) | HV Battery — energy delivered | 0.429046 kWh | 0.429046 kWh | +0 (+0.00 %) |
| hybrid-car EPA highway (HWFET) | Fuel consumption | 3.22803 l/100km | 3.22803 l/100km | +0 (+0.00 %) |
| hybrid-car Mixed Cycle | HV Battery — final SOC | 51.9106 % | 51.9106 % | +0 (+0.00 %) |
| hybrid-car Mixed Cycle | HV Battery — energy delivered | 0.207155 kWh | 0.207155 kWh | +0 (+0.00 %) |
| hybrid-car Mixed Cycle | Fuel consumption | 2.86948 l/100km | 2.86948 l/100km | +0 (+0.00 %) |

## The FS limited-slip coupling starts stuck

The limited-slip differential's coupling now starts stuck when its two
outputs start at one speed (before, the shared friction rule started it
sliding forwards: on the FS launch it passed its whole capacity from one
rear wheel to the other for 1.8 ns, setting the wheels apart). Only the FS
acceleration run moves, back to the open differential's figures to the
digits shown: Time to 75 m 3.75371 → 3.75372 s (+6.6 µs; the open run's
3.75372 s), the Accumulator's energy delivered by 1e-7 kWh. Its lap cases
and the other examples do not change (every other row +0); the other
examples' stored files are not rewritten.

| Case | Figure | Before | After | Change |
|---|---|---|---|---|
| aero-bev EPA city (UDDS) | HV Battery Pack — final SOC | 87.973 % | 87.973 % | +0 (+0.00 %) |
| aero-bev EPA city (UDDS) | HV Battery Pack — energy delivered | 1.92611 kWh | 1.92611 kWh | +0 (+0.00 %) |
| aero-bev EPA city (UDDS) | Consumption | 9.51987 kWh/100km | 9.51987 kWh/100km | +0 (+0.00 %) |
| aero-bev EPA city (UDDS) | Fuel-economy equivalent (MPGe, AC) | 189.196 MPGe | 189.196 MPGe | +0 (+0.00 %) |
| aero-bev EPA highway (HWFET) | HV Battery Pack — final SOC | 86.7836 % | 86.7836 % | +0 (+0.00 %) |
| aero-bev EPA highway (HWFET) | HV Battery Pack — energy delivered | 2.08818 kWh | 2.08818 kWh | +0 (+0.00 %) |
| aero-bev EPA highway (HWFET) | Consumption | 11.0646 kWh/100km | 11.0646 kWh/100km | +0 (+0.00 %) |
| aero-bev EPA highway (HWFET) | Fuel-economy equivalent (MPGe, AC) | 162.783 MPGe | 162.783 MPGe | +0 (+0.00 %) |
| aero-bev WLTC Class 3b | HV Battery Pack — final SOC | 85.1101 % | 85.1101 % | +0 (+0.00 %) |
| aero-bev WLTC Class 3b | HV Battery Pack — energy delivered | 3.90938 kWh | 3.90938 kWh | +0 (+0.00 %) |
| aero-bev WLTC Class 3b | Consumption | 11.7864 kWh/100km | 11.7864 kWh/100km | +0 (+0.00 %) |
| aero-bev WLTC Class 3b | Fuel-economy equivalent (MPGe, AC) | 152.814 MPGe | 152.814 MPGe | +0 (+0.00 %) |
| bev-car City Cycle | HV Battery Pack — final SOC | 88.7649 % | 88.7649 % | +0 (+0.00 %) |
| bev-car City Cycle | HV Battery Pack — energy delivered | 0.880344 kWh | 0.880344 kWh | +0 (+0.00 %) |
| bev-car City Cycle | Consumption | 11.113 kWh/100km | 11.113 kWh/100km | +0 (+0.00 %) |
| bev-car City Cycle | Fuel-economy equivalent (MPGe, AC) | 162.073 MPGe | 162.073 MPGe | +0 (+0.00 %) |
| bev-car WLTC Class 3b | HV Battery Pack — final SOC | 84.9234 % | 84.9234 % | +0 (+0.00 %) |
| bev-car WLTC Class 3b | HV Battery Pack — energy delivered | 4.37145 kWh | 4.37145 kWh | +0 (+0.00 %) |
| bev-car WLTC Class 3b | Consumption | 14.0532 kWh/100km | 14.0532 kWh/100km | +0 (+0.00 %) |
| bev-car WLTC Class 3b | Fuel-economy equivalent (MPGe, AC) | 128.165 MPGe | 128.165 MPGe | +0 (+0.00 %) |
| bev-car WLTC, heating/air-con on | HV Battery Pack — final SOC | 83.1884 % | 83.1884 % | +0 (+0.00 %) |
| bev-car WLTC, heating/air-con on | HV Battery Pack — energy delivered | 5.25577 kWh | 5.25577 kWh | +0 (+0.00 %) |
| bev-car WLTC, heating/air-con on | Consumption | 18.8884 kWh/100km | 18.8884 kWh/100km | +0 (+0.00 %) |
| bev-car WLTC, heating/air-con on | Fuel-economy equivalent (MPGe, AC) | 95.3559 MPGe | 95.3559 MPGe | +0 (+0.00 %) |
| bev-car WLTC, winter day (−7 °C, heating on) | HV Battery Pack — final SOC | 81.4259 % | 81.4259 % | +0 (+0.00 %) |
| bev-car WLTC, winter day (−7 °C, heating on) | HV Battery Pack — energy delivered | 6.21028 kWh | 6.21028 kWh | +0 (+0.00 %) |
| bev-car WLTC, winter day (−7 °C, heating on) | Consumption | 23.7634 kWh/100km | 23.7634 kWh/100km | +0 (+0.00 %) |
| bev-car WLTC, winter day (−7 °C, heating on) | Fuel-economy equivalent (MPGe, AC) | 75.7942 MPGe | 75.7942 MPGe | +0 (+0.00 %) |
| bev-car WLTC, hot day (35 °C, air-con on) | HV Battery Pack — final SOC | 83.9508 % | 83.9508 % | +0 (+0.00 %) |
| bev-car WLTC, hot day (35 °C, air-con on) | HV Battery Pack — energy delivered | 4.85395 kWh | 4.85395 kWh | +0 (+0.00 %) |
| bev-car WLTC, hot day (35 °C, air-con on) | Consumption | 16.7712 kWh/100km | 16.7712 kWh/100km | +0 (+0.00 %) |
| bev-car WLTC, hot day (35 °C, air-con on) | Fuel-economy equivalent (MPGe, AC) | 107.394 MPGe | 107.394 MPGe | +0 (+0.00 %) |
| fs-electric Acceleration 75 m | Time to 75 m | 3.75371 s | 3.75372 s | +6.574e-06 (+0.00 %) |
| fs-electric Acceleration 75 m | Accumulator — final SOC | 98.8399 % | 98.8399 % | -1.503e-06 (-0.00 %) |
| fs-electric Acceleration 75 m | Accumulator — energy delivered | 0.0867385 kWh | 0.0867386 kWh | +1.127e-07 (+0.00 %) |
| fs-electric Autocross (flying lap) | Lap time | 58.4772 s | 58.4772 s | +0 (+0.00 %) |
| fs-electric Autocross (flying lap) | Total time | 118.349 s | 118.349 s | +0 (+0.00 %) |
| fs-electric Autocross (flying lap) | Energy per lap | 0.423966 kWh | 0.423966 kWh | +0 (+0.00 %) |
| fs-electric Autocross (flying lap) | Accumulator — final SOC | 88.4795 % | 88.4795 % | +0 (+0.00 %) |
| fs-electric Autocross (flying lap) | Accumulator — energy delivered | 0.939403 kWh | 0.939403 kWh | +0 (+0.00 %) |
| fs-electric Autocross (flying lap) | Consumption | 43.3098 kWh/100km | 43.3098 kWh/100km | +0 (+0.00 %) |
| fs-electric Autocross (flying lap) | Fuel-economy equivalent (MPGe, AC) | 41.587 MPGe | 41.587 MPGe | +0 (+0.00 %) |
| fs-electric Endurance energy | Lap time | 62.6609 s | 62.6609 s | +0 (+0.00 %) |
| fs-electric Endurance energy | Total time | 1442.62 s | 1442.62 s | +0 (+0.00 %) |
| fs-electric Endurance energy | Energy per lap | 0.245337 kWh | 0.245337 kWh | +0 (+0.00 %) |
| fs-electric Endurance energy | Accumulator — final SOC | 20.8278 % | 20.8278 % | +0 (+0.00 %) |
| fs-electric Endurance energy | Accumulator — energy delivered | 6.33272 kWh | 6.33272 kWh | +0 (+0.00 %) |
| fs-electric Endurance energy | Consumption | 25.0621 kWh/100km | 25.0621 kWh/100km | +0 (+0.00 %) |
| fs-electric Endurance energy | Fuel-economy equivalent (MPGe, AC) | 71.8665 MPGe | 71.8665 MPGe | +0 (+0.00 %) |
| hybrid-car EPA city (UDDS) | HV Battery — final SOC | 56.281 % | 56.281 % | +0 (+0.00 %) |
| hybrid-car EPA city (UDDS) | HV Battery — energy delivered | 0.788697 kWh | 0.788697 kWh | +0 (+0.00 %) |
| hybrid-car EPA city (UDDS) | Fuel consumption | 2.80897 l/100km | 2.80897 l/100km | +0 (+0.00 %) |
| hybrid-car EPA highway (HWFET) | HV Battery — final SOC | 58.8873 % | 58.8873 % | +0 (+0.00 %) |
| hybrid-car EPA highway (HWFET) | HV Battery — energy delivered | 0.429046 kWh | 0.429046 kWh | +0 (+0.00 %) |
| hybrid-car EPA highway (HWFET) | Fuel consumption | 3.22803 l/100km | 3.22803 l/100km | +0 (+0.00 %) |
| hybrid-car Mixed Cycle | HV Battery — final SOC | 51.9106 % | 51.9106 % | +0 (+0.00 %) |
| hybrid-car Mixed Cycle | HV Battery — energy delivered | 0.207155 kWh | 0.207155 kWh | +0 (+0.00 %) |
| hybrid-car Mixed Cycle | Fuel consumption | 2.86948 l/100km | 2.86948 l/100km | +0 (+0.00 %) |

## The friction brakes take the recuperation a motor's supply cuts

A windowed E-Motor now tells the Driver the share of its command its
supply allows, and the friction brakes take what the supply cut of the
Driver's recuperation, as the older engine's Driver did (96ebe9c9). No
example's supply cuts it, but the brakes now read the motor's share, which
changes the solver's Jacobian, so every battery case takes another step
sequence: the largest move is 3.1e-7 of the value (hybrid UDDS fuel
consumption, 2.80897 l/100 km either way), every figure the same at the
digits shown. The FS cases' file changes only its stamp. The Engine's fuel
cut (7734f86a) moved no stored figure.

| Case | Figure | Before | After | Change |
|---|---|---|---|---|
| aero-bev EPA city (UDDS) | HV Battery Pack — final SOC | 87.973 % | 87.973 % | +2.711e-07 (+0.00 %) |
| aero-bev EPA city (UDDS) | HV Battery Pack — energy delivered | 1.92611 kWh | 1.92611 kWh | -3.371e-07 (-0.00 %) |
| aero-bev EPA city (UDDS) | Consumption | 9.51987 kWh/100km | 9.51987 kWh/100km | -1.277e-06 (-0.00 %) |
| aero-bev EPA city (UDDS) | Fuel-economy equivalent (MPGe, AC) | 189.196 MPGe | 189.196 MPGe | +2.537e-05 (+0.00 %) |
| aero-bev EPA highway (HWFET) | HV Battery Pack — final SOC | 86.7836 % | 86.7836 % | +8.23e-08 (+0.00 %) |
| aero-bev EPA highway (HWFET) | HV Battery Pack — energy delivered | 2.08818 kWh | 2.08818 kWh | -4.383e-08 (-0.00 %) |
| aero-bev EPA highway (HWFET) | Consumption | 11.0646 kWh/100km | 11.0646 kWh/100km | -2.505e-07 (-0.00 %) |
| aero-bev EPA highway (HWFET) | Fuel-economy equivalent (MPGe, AC) | 162.783 MPGe | 162.783 MPGe | +3.685e-06 (+0.00 %) |
| aero-bev WLTC Class 3b | HV Battery Pack — final SOC | 85.1101 % | 85.1101 % | +1.534e-07 (+0.00 %) |
| aero-bev WLTC Class 3b | HV Battery Pack — energy delivered | 3.90938 kWh | 3.90939 kWh | +1.965e-07 (+0.00 %) |
| aero-bev WLTC Class 3b | Consumption | 11.7864 kWh/100km | 11.7864 kWh/100km | -2.609e-07 (-0.00 %) |
| aero-bev WLTC Class 3b | Fuel-economy equivalent (MPGe, AC) | 152.814 MPGe | 152.814 MPGe | +3.383e-06 (+0.00 %) |
| bev-car City Cycle | HV Battery Pack — final SOC | 88.7649 % | 88.7649 % | +5.416e-07 (+0.00 %) |
| bev-car City Cycle | HV Battery Pack — energy delivered | 0.880344 kWh | 0.880344 kWh | +1.161e-07 (+0.00 %) |
| bev-car City Cycle | Consumption | 11.113 kWh/100km | 11.113 kWh/100km | +1.535e-06 (+0.00 %) |
| bev-car City Cycle | Fuel-economy equivalent (MPGe, AC) | 162.073 MPGe | 162.073 MPGe | -2.238e-05 (-0.00 %) |
| bev-car WLTC Class 3b | HV Battery Pack — final SOC | 84.9234 % | 84.9234 % | -5.056e-07 (-0.00 %) |
| bev-car WLTC Class 3b | HV Battery Pack — energy delivered | 4.37145 kWh | 4.37145 kWh | -3.818e-08 (-0.00 %) |
| bev-car WLTC Class 3b | Consumption | 14.0532 kWh/100km | 14.0532 kWh/100km | +1.332e-06 (+0.00 %) |
| bev-car WLTC Class 3b | Fuel-economy equivalent (MPGe, AC) | 128.165 MPGe | 128.165 MPGe | -1.215e-05 (-0.00 %) |
| bev-car WLTC, heating/air-con on | HV Battery Pack — final SOC | 83.1884 % | 83.1884 % | -6.667e-07 (-0.00 %) |
| bev-car WLTC, heating/air-con on | HV Battery Pack — energy delivered | 5.25577 kWh | 5.25577 kWh | +5.565e-08 (+0.00 %) |
| bev-car WLTC, heating/air-con on | Consumption | 18.8884 kWh/100km | 18.8884 kWh/100km | +1.425e-06 (+0.00 %) |
| bev-car WLTC, heating/air-con on | Fuel-economy equivalent (MPGe, AC) | 95.3559 MPGe | 95.3559 MPGe | -7.195e-06 (-0.00 %) |
| bev-car WLTC, winter day (−7 °C, heating on) | HV Battery Pack — final SOC | 81.4259 % | 81.4259 % | -2.376e-07 (-0.00 %) |
| bev-car WLTC, winter day (−7 °C, heating on) | HV Battery Pack — energy delivered | 6.21028 kWh | 6.21029 kWh | +4.486e-07 (+0.00 %) |
| bev-car WLTC, winter day (−7 °C, heating on) | Consumption | 23.7634 kWh/100km | 23.7634 kWh/100km | +6.324e-07 (+0.00 %) |
| bev-car WLTC, winter day (−7 °C, heating on) | Fuel-economy equivalent (MPGe, AC) | 75.7942 MPGe | 75.7942 MPGe | -2.017e-06 (-0.00 %) |
| bev-car WLTC, hot day (35 °C, air-con on) | HV Battery Pack — final SOC | 83.9508 % | 83.9508 % | -3.189e-07 (-0.00 %) |
| bev-car WLTC, hot day (35 °C, air-con on) | HV Battery Pack — energy delivered | 4.85395 kWh | 4.85395 kWh | -3.084e-07 (-0.00 %) |
| bev-car WLTC, hot day (35 °C, air-con on) | Consumption | 16.7712 kWh/100km | 16.7712 kWh/100km | +1.731e-06 (+0.00 %) |
| bev-car WLTC, hot day (35 °C, air-con on) | Fuel-economy equivalent (MPGe, AC) | 107.394 MPGe | 107.394 MPGe | -1.108e-05 (-0.00 %) |
| fs-electric Acceleration 75 m | Time to 75 m | 3.75372 s | 3.75372 s | +0 (+0.00 %) |
| fs-electric Acceleration 75 m | Accumulator — final SOC | 98.8399 % | 98.8399 % | +0 (+0.00 %) |
| fs-electric Acceleration 75 m | Accumulator — energy delivered | 0.0867386 kWh | 0.0867386 kWh | +0 (+0.00 %) |
| fs-electric Autocross (flying lap) | Lap time | 58.4772 s | 58.4772 s | +0 (+0.00 %) |
| fs-electric Autocross (flying lap) | Total time | 118.349 s | 118.349 s | +0 (+0.00 %) |
| fs-electric Autocross (flying lap) | Energy per lap | 0.423966 kWh | 0.423966 kWh | +0 (+0.00 %) |
| fs-electric Autocross (flying lap) | Accumulator — final SOC | 88.4795 % | 88.4795 % | +0 (+0.00 %) |
| fs-electric Autocross (flying lap) | Accumulator — energy delivered | 0.939403 kWh | 0.939403 kWh | +0 (+0.00 %) |
| fs-electric Autocross (flying lap) | Consumption | 43.3098 kWh/100km | 43.3098 kWh/100km | +0 (+0.00 %) |
| fs-electric Autocross (flying lap) | Fuel-economy equivalent (MPGe, AC) | 41.587 MPGe | 41.587 MPGe | +0 (+0.00 %) |
| fs-electric Endurance energy | Lap time | 62.6609 s | 62.6609 s | +0 (+0.00 %) |
| fs-electric Endurance energy | Total time | 1442.62 s | 1442.62 s | +0 (+0.00 %) |
| fs-electric Endurance energy | Energy per lap | 0.245337 kWh | 0.245337 kWh | +0 (+0.00 %) |
| fs-electric Endurance energy | Accumulator — final SOC | 20.8278 % | 20.8278 % | +0 (+0.00 %) |
| fs-electric Endurance energy | Accumulator — energy delivered | 6.33272 kWh | 6.33272 kWh | +0 (+0.00 %) |
| fs-electric Endurance energy | Consumption | 25.0621 kWh/100km | 25.0621 kWh/100km | +0 (+0.00 %) |
| fs-electric Endurance energy | Fuel-economy equivalent (MPGe, AC) | 71.8665 MPGe | 71.8665 MPGe | +0 (+0.00 %) |
| hybrid-car EPA city (UDDS) | HV Battery — final SOC | 56.281 % | 56.281 % | -6.475e-06 (-0.00 %) |
| hybrid-car EPA city (UDDS) | HV Battery — energy delivered | 0.788697 kWh | 0.788697 kWh | +1.143e-07 (+0.00 %) |
| hybrid-car EPA city (UDDS) | Fuel consumption | 2.80897 l/100km | 2.80897 l/100km | +8.802e-07 (+0.00 %) |
| hybrid-car EPA highway (HWFET) | HV Battery — final SOC | 58.8873 % | 58.8873 % | +0 (+0.00 %) |
| hybrid-car EPA highway (HWFET) | HV Battery — energy delivered | 0.429046 kWh | 0.429046 kWh | +0 (+0.00 %) |
| hybrid-car EPA highway (HWFET) | Fuel consumption | 3.22803 l/100km | 3.22803 l/100km | +0 (+0.00 %) |
| hybrid-car Mixed Cycle | HV Battery — final SOC | 51.9106 % | 51.9106 % | +0 (+0.00 %) |
| hybrid-car Mixed Cycle | HV Battery — energy delivered | 0.207155 kWh | 0.207155 kWh | +0 (+0.00 %) |
| hybrid-car Mixed Cycle | Fuel consumption | 2.86948 l/100km | 2.86948 l/100km | +0 (+0.00 %) |

## The battery shut at its SOC limits

A battery's window closed exponentially over the last 10 ms of charge
before its minimum SOC (or full) and took the SOC below the solver's own
tolerance, where a 1C discharge to 1 % stopped the integrator; an event
now shuts it within 1e-9 of the limit, until the current turns and moves
the SOC twice that away. Only the FS cases move: their battery starts
full, so the run passes the event that opens it again as it leaves
100 %; the two lap cases (which the golden record does not run) by at
most 1.5e-7 of a value (the autocross consumption, 43.3098 kWh/100 km
either way), the 75 m not at all.

| Case | Figure | Before | After | Change |
|---|---|---|---|---|
| aero-bev EPA city (UDDS) | HV Battery Pack — final SOC | 87.973 % | 87.973 % | +0 (+0.00 %) |
| aero-bev EPA city (UDDS) | HV Battery Pack — energy delivered | 1.92611 kWh | 1.92611 kWh | +0 (+0.00 %) |
| aero-bev EPA city (UDDS) | Consumption | 9.51987 kWh/100km | 9.51987 kWh/100km | +0 (+0.00 %) |
| aero-bev EPA city (UDDS) | Fuel-economy equivalent (MPGe, AC) | 189.196 MPGe | 189.196 MPGe | +0 (+0.00 %) |
| aero-bev EPA highway (HWFET) | HV Battery Pack — final SOC | 86.7836 % | 86.7836 % | +0 (+0.00 %) |
| aero-bev EPA highway (HWFET) | HV Battery Pack — energy delivered | 2.08818 kWh | 2.08818 kWh | +0 (+0.00 %) |
| aero-bev EPA highway (HWFET) | Consumption | 11.0646 kWh/100km | 11.0646 kWh/100km | +0 (+0.00 %) |
| aero-bev EPA highway (HWFET) | Fuel-economy equivalent (MPGe, AC) | 162.783 MPGe | 162.783 MPGe | +0 (+0.00 %) |
| aero-bev WLTC Class 3b | HV Battery Pack — final SOC | 85.1101 % | 85.1101 % | +0 (+0.00 %) |
| aero-bev WLTC Class 3b | HV Battery Pack — energy delivered | 3.90939 kWh | 3.90939 kWh | +0 (+0.00 %) |
| aero-bev WLTC Class 3b | Consumption | 11.7864 kWh/100km | 11.7864 kWh/100km | +0 (+0.00 %) |
| aero-bev WLTC Class 3b | Fuel-economy equivalent (MPGe, AC) | 152.814 MPGe | 152.814 MPGe | +0 (+0.00 %) |
| bev-car City Cycle | HV Battery Pack — final SOC | 88.7649 % | 88.7649 % | +0 (+0.00 %) |
| bev-car City Cycle | HV Battery Pack — energy delivered | 0.880344 kWh | 0.880344 kWh | +0 (+0.00 %) |
| bev-car City Cycle | Consumption | 11.113 kWh/100km | 11.113 kWh/100km | +0 (+0.00 %) |
| bev-car City Cycle | Fuel-economy equivalent (MPGe, AC) | 162.073 MPGe | 162.073 MPGe | +0 (+0.00 %) |
| bev-car WLTC Class 3b | HV Battery Pack — final SOC | 84.9234 % | 84.9234 % | +0 (+0.00 %) |
| bev-car WLTC Class 3b | HV Battery Pack — energy delivered | 4.37145 kWh | 4.37145 kWh | +0 (+0.00 %) |
| bev-car WLTC Class 3b | Consumption | 14.0532 kWh/100km | 14.0532 kWh/100km | +0 (+0.00 %) |
| bev-car WLTC Class 3b | Fuel-economy equivalent (MPGe, AC) | 128.165 MPGe | 128.165 MPGe | +0 (+0.00 %) |
| bev-car WLTC, heating/air-con on | HV Battery Pack — final SOC | 83.1884 % | 83.1884 % | +0 (+0.00 %) |
| bev-car WLTC, heating/air-con on | HV Battery Pack — energy delivered | 5.25577 kWh | 5.25577 kWh | +0 (+0.00 %) |
| bev-car WLTC, heating/air-con on | Consumption | 18.8884 kWh/100km | 18.8884 kWh/100km | +0 (+0.00 %) |
| bev-car WLTC, heating/air-con on | Fuel-economy equivalent (MPGe, AC) | 95.3559 MPGe | 95.3559 MPGe | +0 (+0.00 %) |
| bev-car WLTC, winter day (−7 °C, heating on) | HV Battery Pack — final SOC | 81.4259 % | 81.4259 % | +0 (+0.00 %) |
| bev-car WLTC, winter day (−7 °C, heating on) | HV Battery Pack — energy delivered | 6.21029 kWh | 6.21029 kWh | +0 (+0.00 %) |
| bev-car WLTC, winter day (−7 °C, heating on) | Consumption | 23.7634 kWh/100km | 23.7634 kWh/100km | +0 (+0.00 %) |
| bev-car WLTC, winter day (−7 °C, heating on) | Fuel-economy equivalent (MPGe, AC) | 75.7942 MPGe | 75.7942 MPGe | +0 (+0.00 %) |
| bev-car WLTC, hot day (35 °C, air-con on) | HV Battery Pack — final SOC | 83.9508 % | 83.9508 % | +0 (+0.00 %) |
| bev-car WLTC, hot day (35 °C, air-con on) | HV Battery Pack — energy delivered | 4.85395 kWh | 4.85395 kWh | +0 (+0.00 %) |
| bev-car WLTC, hot day (35 °C, air-con on) | Consumption | 16.7712 kWh/100km | 16.7712 kWh/100km | +0 (+0.00 %) |
| bev-car WLTC, hot day (35 °C, air-con on) | Fuel-economy equivalent (MPGe, AC) | 107.394 MPGe | 107.394 MPGe | +0 (+0.00 %) |
| fs-electric Acceleration 75 m | Time to 75 m | 3.75372 s | 3.75372 s | +0 (+0.00 %) |
| fs-electric Acceleration 75 m | Accumulator — final SOC | 98.8399 % | 98.8399 % | +0 (+0.00 %) |
| fs-electric Acceleration 75 m | Accumulator — energy delivered | 0.0867386 kWh | 0.0867386 kWh | +0 (+0.00 %) |
| fs-electric Autocross (flying lap) | Lap time | 58.4772 s | 58.4772 s | -9.381e-11 (-0.00 %) |
| fs-electric Autocross (flying lap) | Total time | 118.349 s | 118.349 s | -9.382e-11 (-0.00 %) |
| fs-electric Autocross (flying lap) | Energy per lap | 0.423966 kWh | 0.423966 kWh | +6.384e-08 (+0.00 %) |
| fs-electric Autocross (flying lap) | Accumulator — final SOC | 88.4795 % | 88.4795 % | -1.637e-06 (-0.00 %) |
| fs-electric Autocross (flying lap) | Accumulator — energy delivered | 0.939403 kWh | 0.939403 kWh | +1.275e-07 (+0.00 %) |
| fs-electric Autocross (flying lap) | Consumption | 43.3098 kWh/100km | 43.3098 kWh/100km | +6.521e-06 (+0.00 %) |
| fs-electric Autocross (flying lap) | Fuel-economy equivalent (MPGe, AC) | 41.587 MPGe | 41.587 MPGe | -6.262e-06 (-0.00 %) |
| fs-electric Endurance energy | Lap time | 62.6609 s | 62.6609 s | -3.541e-10 (-0.00 %) |
| fs-electric Endurance energy | Total time | 1442.62 s | 1442.62 s | -1.416e-09 (-0.00 %) |
| fs-electric Endurance energy | Energy per lap | 0.245337 kWh | 0.245337 kWh | +5.573e-09 (+0.00 %) |
| fs-electric Endurance energy | Accumulator — final SOC | 20.8278 % | 20.8278 % | -1.909e-06 (-0.00 %) |
| fs-electric Endurance energy | Accumulator — energy delivered | 6.33272 kWh | 6.33272 kWh | +1.278e-07 (+0.00 %) |
| fs-electric Endurance energy | Consumption | 25.0621 kWh/100km | 25.0621 kWh/100km | +5.693e-07 (+0.00 %) |
| fs-electric Endurance energy | Fuel-economy equivalent (MPGe, AC) | 71.8665 MPGe | 71.8665 MPGe | -1.632e-06 (-0.00 %) |
| hybrid-car EPA city (UDDS) | HV Battery — final SOC | 56.281 % | 56.281 % | +0 (+0.00 %) |
| hybrid-car EPA city (UDDS) | HV Battery — energy delivered | 0.788697 kWh | 0.788697 kWh | +0 (+0.00 %) |
| hybrid-car EPA city (UDDS) | Fuel consumption | 2.80897 l/100km | 2.80897 l/100km | +0 (+0.00 %) |
| hybrid-car EPA highway (HWFET) | HV Battery — final SOC | 58.8873 % | 58.8873 % | +0 (+0.00 %) |
| hybrid-car EPA highway (HWFET) | HV Battery — energy delivered | 0.429046 kWh | 0.429046 kWh | +0 (+0.00 %) |
| hybrid-car EPA highway (HWFET) | Fuel consumption | 3.22803 l/100km | 3.22803 l/100km | +0 (+0.00 %) |
| hybrid-car Mixed Cycle | HV Battery — final SOC | 51.9106 % | 51.9106 % | +0 (+0.00 %) |
| hybrid-car Mixed Cycle | HV Battery — energy delivered | 0.207155 kWh | 0.207155 kWh | +0 (+0.00 %) |
| hybrid-car Mixed Cycle | Fuel consumption | 2.86948 l/100km | 2.86948 l/100km | +0 (+0.00 %) |

## A standing motor's command of round-off

What was booked: a car standing at its target from the start of a cycle
kept its E-Motor's inverter on for as long as it stood there (the UDDS
stands for its first 20 s, the WLTC for 11 s), drawing the
loss map's standstill loss (about 0.1 kW), where at every later stop the
inverter was off. Why it was noise: the Driver's integral picks up about
1e-11 in the start's first microseconds and holds a command of a few
1e-12, not exactly 0. Near standstill a command within 1e-9 of 0 now
counts as none. The largest moves are that loss leaving: the aero BEV's
UDDS consumption by 3.75e-4 (9.51987 → 9.5163 kWh/100 km), the hybrid's
UDDS fuel by 1.09e-4 (2.80897 → 2.80866 l/100 km); 38 of 58 rows move.
The help's figures that follow (five of them, at their last digit) are
updated with them.

| Case | Figure | Before | After | Change |
|---|---|---|---|---|
| aero-bev EPA city (UDDS) | HV Battery Pack — final SOC | 87.973 % | 87.9737 % | +0.0007455 (+0.00 %) |
| aero-bev EPA city (UDDS) | HV Battery Pack — energy delivered | 1.92611 kWh | 1.92569 kWh | -0.0004277 (-0.02 %) |
| aero-bev EPA city (UDDS) | Consumption | 9.51987 kWh/100km | 9.5163 kWh/100km | -0.003568 (-0.04 %) |
| aero-bev EPA city (UDDS) | Fuel-economy equivalent (MPGe, AC) | 189.196 MPGe | 189.267 MPGe | +0.07093 (+0.04 %) |
| aero-bev EPA highway (HWFET) | HV Battery Pack — final SOC | 86.7836 % | 86.7837 % | +7.469e-05 (+0.00 %) |
| aero-bev EPA highway (HWFET) | HV Battery Pack — energy delivered | 2.08818 kWh | 2.08813 kWh | -4.273e-05 (-0.00 %) |
| aero-bev EPA highway (HWFET) | Consumption | 11.0646 kWh/100km | 11.0643 kWh/100km | -0.0002591 (-0.00 %) |
| aero-bev EPA highway (HWFET) | Fuel-economy equivalent (MPGe, AC) | 162.783 MPGe | 162.787 MPGe | +0.003812 (+0.00 %) |
| aero-bev WLTC Class 3b | HV Battery Pack — final SOC | 85.1101 % | 85.1105 % | +0.0004118 (+0.00 %) |
| aero-bev WLTC Class 3b | HV Battery Pack — energy delivered | 3.90939 kWh | 3.90915 kWh | -0.0002355 (-0.01 %) |
| aero-bev WLTC Class 3b | Consumption | 11.7864 kWh/100km | 11.7854 kWh/100km | -0.00101 (-0.01 %) |
| aero-bev WLTC Class 3b | Fuel-economy equivalent (MPGe, AC) | 152.814 MPGe | 152.827 MPGe | +0.0131 (+0.01 %) |
| bev-car City Cycle | HV Battery Pack — final SOC | 88.7649 % | 88.7648 % | -1.531e-06 (-0.00 %) |
| bev-car City Cycle | HV Battery Pack — energy delivered | 0.880344 kWh | 0.880344 kWh | +6.58e-08 (+0.00 %) |
| bev-car City Cycle | Consumption | 11.113 kWh/100km | 11.113 kWh/100km | -9.248e-08 (-0.00 %) |
| bev-car City Cycle | Fuel-economy equivalent (MPGe, AC) | 162.073 MPGe | 162.073 MPGe | +1.349e-06 (+0.00 %) |
| bev-car WLTC Class 3b | HV Battery Pack — final SOC | 84.9234 % | 84.9236 % | +0.0002802 (+0.00 %) |
| bev-car WLTC Class 3b | HV Battery Pack — energy delivered | 4.37145 kWh | 4.37127 kWh | -0.0001834 (-0.00 %) |
| bev-car WLTC Class 3b | Consumption | 14.0532 kWh/100km | 14.0524 kWh/100km | -0.000789 (-0.01 %) |
| bev-car WLTC Class 3b | Fuel-economy equivalent (MPGe, AC) | 128.165 MPGe | 128.172 MPGe | +0.007196 (+0.01 %) |
| bev-car WLTC, heating/air-con on | HV Battery Pack — final SOC | 83.1884 % | 83.1887 % | +0.000282 (+0.00 %) |
| bev-car WLTC, heating/air-con on | HV Battery Pack — energy delivered | 5.25577 kWh | 5.25559 kWh | -0.0001838 (-0.00 %) |
| bev-car WLTC, heating/air-con on | Consumption | 18.8884 kWh/100km | 18.8877 kWh/100km | -0.0007897 (-0.00 %) |
| bev-car WLTC, heating/air-con on | Fuel-economy equivalent (MPGe, AC) | 95.3559 MPGe | 95.3599 MPGe | +0.003987 (+0.00 %) |
| bev-car WLTC, winter day (−7 °C, heating on) | HV Battery Pack — final SOC | 81.4259 % | 81.4262 % | +0.0002832 (+0.00 %) |
| bev-car WLTC, winter day (−7 °C, heating on) | HV Battery Pack — energy delivered | 6.21029 kWh | 6.2101 kWh | -0.0001839 (-0.00 %) |
| bev-car WLTC, winter day (−7 °C, heating on) | Consumption | 23.7634 kWh/100km | 23.7626 kWh/100km | -0.0007885 (-0.00 %) |
| bev-car WLTC, winter day (−7 °C, heating on) | Fuel-economy equivalent (MPGe, AC) | 75.7942 MPGe | 75.7967 MPGe | +0.002515 (+0.00 %) |
| bev-car WLTC, hot day (35 °C, air-con on) | HV Battery Pack — final SOC | 83.9508 % | 83.951 % | +0.0002811 (+0.00 %) |
| bev-car WLTC, hot day (35 °C, air-con on) | HV Battery Pack — energy delivered | 4.85395 kWh | 4.85376 kWh | -0.0001836 (-0.00 %) |
| bev-car WLTC, hot day (35 °C, air-con on) | Consumption | 16.7712 kWh/100km | 16.7704 kWh/100km | -0.0007899 (-0.00 %) |
| bev-car WLTC, hot day (35 °C, air-con on) | Fuel-economy equivalent (MPGe, AC) | 107.394 MPGe | 107.399 MPGe | +0.005059 (+0.00 %) |
| fs-electric Acceleration 75 m | Time to 75 m | 3.75372 s | 3.75372 s | +0 (+0.00 %) |
| fs-electric Acceleration 75 m | Accumulator — final SOC | 98.8399 % | 98.8399 % | +0 (+0.00 %) |
| fs-electric Acceleration 75 m | Accumulator — energy delivered | 0.0867386 kWh | 0.0867386 kWh | +0 (+0.00 %) |
| fs-electric Autocross (flying lap) | Lap time | 58.4772 s | 58.4772 s | +0 (+0.00 %) |
| fs-electric Autocross (flying lap) | Total time | 118.349 s | 118.349 s | +0 (+0.00 %) |
| fs-electric Autocross (flying lap) | Energy per lap | 0.423966 kWh | 0.423966 kWh | +0 (+0.00 %) |
| fs-electric Autocross (flying lap) | Accumulator — final SOC | 88.4795 % | 88.4795 % | +0 (+0.00 %) |
| fs-electric Autocross (flying lap) | Accumulator — energy delivered | 0.939403 kWh | 0.939403 kWh | +0 (+0.00 %) |
| fs-electric Autocross (flying lap) | Consumption | 43.3098 kWh/100km | 43.3098 kWh/100km | +0 (+0.00 %) |
| fs-electric Autocross (flying lap) | Fuel-economy equivalent (MPGe, AC) | 41.587 MPGe | 41.587 MPGe | +0 (+0.00 %) |
| fs-electric Endurance energy | Lap time | 62.6609 s | 62.6609 s | +0 (+0.00 %) |
| fs-electric Endurance energy | Total time | 1442.62 s | 1442.62 s | +0 (+0.00 %) |
| fs-electric Endurance energy | Energy per lap | 0.245337 kWh | 0.245337 kWh | +0 (+0.00 %) |
| fs-electric Endurance energy | Accumulator — final SOC | 20.8278 % | 20.8278 % | +0 (+0.00 %) |
| fs-electric Endurance energy | Accumulator — energy delivered | 6.33272 kWh | 6.33272 kWh | +0 (+0.00 %) |
| fs-electric Endurance energy | Consumption | 25.0621 kWh/100km | 25.0621 kWh/100km | +0 (+0.00 %) |
| fs-electric Endurance energy | Fuel-economy equivalent (MPGe, AC) | 71.8665 MPGe | 71.8665 MPGe | +0 (+0.00 %) |
| hybrid-car EPA city (UDDS) | HV Battery — final SOC | 56.281 % | 56.281 % | +2.727e-06 (+0.00 %) |
| hybrid-car EPA city (UDDS) | HV Battery — energy delivered | 0.788697 kWh | 0.788645 kWh | -5.208e-05 (-0.01 %) |
| hybrid-car EPA city (UDDS) | Fuel consumption | 2.80897 l/100km | 2.80866 l/100km | -0.0003073 (-0.01 %) |
| hybrid-car EPA highway (HWFET) | HV Battery — final SOC | 58.8873 % | 58.8873 % | +3.007e-06 (+0.00 %) |
| hybrid-car EPA highway (HWFET) | HV Battery — energy delivered | 0.429046 kWh | 0.429039 kWh | -6.36e-06 (-0.00 %) |
| hybrid-car EPA highway (HWFET) | Fuel consumption | 3.22803 l/100km | 3.22801 l/100km | -2.181e-05 (-0.00 %) |
| hybrid-car Mixed Cycle | HV Battery — final SOC | 51.9106 % | 51.9106 % | +0 (+0.00 %) |
| hybrid-car Mixed Cycle | HV Battery — energy delivered | 0.207155 kWh | 0.207155 kWh | +0 (+0.00 %) |
| hybrid-car Mixed Cycle | Fuel consumption | 2.86948 l/100km | 2.86948 l/100km | +0 (+0.00 %) |

## The battery's SOC hold in a full run only

The SOC hold (above: an event that shuts a battery's window within 1e-9
of its limit) belongs to a full run, whose integrator stalled in the
window's exponential tail. Fast mode and a lap flag a battery past its
limits and solve on, marking the laps not valid; held, a lap car with an
empty battery stopped instead. The hold now applies in a full run only,
and the FS lap cases go back to their figures before it, to the bit: the
same moves as above, reversed (at most 1.5e-7 of a value).

| Case | Figure | Before | After | Change |
|---|---|---|---|---|
| aero-bev EPA city (UDDS) | HV Battery Pack — final SOC | 87.9737 % | 87.9737 % | +0 (+0.00 %) |
| aero-bev EPA city (UDDS) | HV Battery Pack — energy delivered | 1.92569 kWh | 1.92569 kWh | +0 (+0.00 %) |
| aero-bev EPA city (UDDS) | Consumption | 9.5163 kWh/100km | 9.5163 kWh/100km | +0 (+0.00 %) |
| aero-bev EPA city (UDDS) | Fuel-economy equivalent (MPGe, AC) | 189.267 MPGe | 189.267 MPGe | +0 (+0.00 %) |
| aero-bev EPA highway (HWFET) | HV Battery Pack — final SOC | 86.7837 % | 86.7837 % | +0 (+0.00 %) |
| aero-bev EPA highway (HWFET) | HV Battery Pack — energy delivered | 2.08813 kWh | 2.08813 kWh | +0 (+0.00 %) |
| aero-bev EPA highway (HWFET) | Consumption | 11.0643 kWh/100km | 11.0643 kWh/100km | +0 (+0.00 %) |
| aero-bev EPA highway (HWFET) | Fuel-economy equivalent (MPGe, AC) | 162.787 MPGe | 162.787 MPGe | +0 (+0.00 %) |
| aero-bev WLTC Class 3b | HV Battery Pack — final SOC | 85.1105 % | 85.1105 % | +0 (+0.00 %) |
| aero-bev WLTC Class 3b | HV Battery Pack — energy delivered | 3.90915 kWh | 3.90915 kWh | +0 (+0.00 %) |
| aero-bev WLTC Class 3b | Consumption | 11.7854 kWh/100km | 11.7854 kWh/100km | +0 (+0.00 %) |
| aero-bev WLTC Class 3b | Fuel-economy equivalent (MPGe, AC) | 152.827 MPGe | 152.827 MPGe | +0 (+0.00 %) |
| bev-car City Cycle | HV Battery Pack — final SOC | 88.7648 % | 88.7648 % | +0 (+0.00 %) |
| bev-car City Cycle | HV Battery Pack — energy delivered | 0.880344 kWh | 0.880344 kWh | +0 (+0.00 %) |
| bev-car City Cycle | Consumption | 11.113 kWh/100km | 11.113 kWh/100km | +0 (+0.00 %) |
| bev-car City Cycle | Fuel-economy equivalent (MPGe, AC) | 162.073 MPGe | 162.073 MPGe | +0 (+0.00 %) |
| bev-car WLTC Class 3b | HV Battery Pack — final SOC | 84.9236 % | 84.9236 % | +0 (+0.00 %) |
| bev-car WLTC Class 3b | HV Battery Pack — energy delivered | 4.37127 kWh | 4.37127 kWh | +0 (+0.00 %) |
| bev-car WLTC Class 3b | Consumption | 14.0524 kWh/100km | 14.0524 kWh/100km | +0 (+0.00 %) |
| bev-car WLTC Class 3b | Fuel-economy equivalent (MPGe, AC) | 128.172 MPGe | 128.172 MPGe | +0 (+0.00 %) |
| bev-car WLTC, heating/air-con on | HV Battery Pack — final SOC | 83.1887 % | 83.1887 % | +0 (+0.00 %) |
| bev-car WLTC, heating/air-con on | HV Battery Pack — energy delivered | 5.25559 kWh | 5.25559 kWh | +0 (+0.00 %) |
| bev-car WLTC, heating/air-con on | Consumption | 18.8877 kWh/100km | 18.8877 kWh/100km | +0 (+0.00 %) |
| bev-car WLTC, heating/air-con on | Fuel-economy equivalent (MPGe, AC) | 95.3599 MPGe | 95.3599 MPGe | +0 (+0.00 %) |
| bev-car WLTC, winter day (−7 °C, heating on) | HV Battery Pack — final SOC | 81.4262 % | 81.4262 % | +0 (+0.00 %) |
| bev-car WLTC, winter day (−7 °C, heating on) | HV Battery Pack — energy delivered | 6.2101 kWh | 6.2101 kWh | +0 (+0.00 %) |
| bev-car WLTC, winter day (−7 °C, heating on) | Consumption | 23.7626 kWh/100km | 23.7626 kWh/100km | +0 (+0.00 %) |
| bev-car WLTC, winter day (−7 °C, heating on) | Fuel-economy equivalent (MPGe, AC) | 75.7967 MPGe | 75.7967 MPGe | +0 (+0.00 %) |
| bev-car WLTC, hot day (35 °C, air-con on) | HV Battery Pack — final SOC | 83.951 % | 83.951 % | +0 (+0.00 %) |
| bev-car WLTC, hot day (35 °C, air-con on) | HV Battery Pack — energy delivered | 4.85376 kWh | 4.85376 kWh | +0 (+0.00 %) |
| bev-car WLTC, hot day (35 °C, air-con on) | Consumption | 16.7704 kWh/100km | 16.7704 kWh/100km | +0 (+0.00 %) |
| bev-car WLTC, hot day (35 °C, air-con on) | Fuel-economy equivalent (MPGe, AC) | 107.399 MPGe | 107.399 MPGe | +0 (+0.00 %) |
| fs-electric Acceleration 75 m | Time to 75 m | 3.75372 s | 3.75372 s | +0 (+0.00 %) |
| fs-electric Acceleration 75 m | Accumulator — final SOC | 98.8399 % | 98.8399 % | +0 (+0.00 %) |
| fs-electric Acceleration 75 m | Accumulator — energy delivered | 0.0867386 kWh | 0.0867386 kWh | +0 (+0.00 %) |
| fs-electric Autocross (flying lap) | Lap time | 58.4772 s | 58.4772 s | +9.381e-11 (+0.00 %) |
| fs-electric Autocross (flying lap) | Total time | 118.349 s | 118.349 s | +9.382e-11 (+0.00 %) |
| fs-electric Autocross (flying lap) | Energy per lap | 0.423966 kWh | 0.423966 kWh | -6.384e-08 (-0.00 %) |
| fs-electric Autocross (flying lap) | Accumulator — final SOC | 88.4795 % | 88.4795 % | +1.637e-06 (+0.00 %) |
| fs-electric Autocross (flying lap) | Accumulator — energy delivered | 0.939403 kWh | 0.939403 kWh | -1.275e-07 (-0.00 %) |
| fs-electric Autocross (flying lap) | Consumption | 43.3098 kWh/100km | 43.3098 kWh/100km | -6.521e-06 (-0.00 %) |
| fs-electric Autocross (flying lap) | Fuel-economy equivalent (MPGe, AC) | 41.587 MPGe | 41.587 MPGe | +6.262e-06 (+0.00 %) |
| fs-electric Endurance energy | Lap time | 62.6609 s | 62.6609 s | +3.541e-10 (+0.00 %) |
| fs-electric Endurance energy | Total time | 1442.62 s | 1442.62 s | +1.416e-09 (+0.00 %) |
| fs-electric Endurance energy | Energy per lap | 0.245337 kWh | 0.245337 kWh | -5.573e-09 (-0.00 %) |
| fs-electric Endurance energy | Accumulator — final SOC | 20.8278 % | 20.8278 % | +1.909e-06 (+0.00 %) |
| fs-electric Endurance energy | Accumulator — energy delivered | 6.33272 kWh | 6.33272 kWh | -1.278e-07 (-0.00 %) |
| fs-electric Endurance energy | Consumption | 25.0621 kWh/100km | 25.0621 kWh/100km | -5.693e-07 (-0.00 %) |
| fs-electric Endurance energy | Fuel-economy equivalent (MPGe, AC) | 71.8665 MPGe | 71.8665 MPGe | +1.632e-06 (+0.00 %) |
| hybrid-car EPA city (UDDS) | HV Battery — final SOC | 56.281 % | 56.281 % | +0 (+0.00 %) |
| hybrid-car EPA city (UDDS) | HV Battery — energy delivered | 0.788645 kWh | 0.788645 kWh | +0 (+0.00 %) |
| hybrid-car EPA city (UDDS) | Fuel consumption | 2.80866 l/100km | 2.80866 l/100km | +0 (+0.00 %) |
| hybrid-car EPA highway (HWFET) | HV Battery — final SOC | 58.8873 % | 58.8873 % | +0 (+0.00 %) |
| hybrid-car EPA highway (HWFET) | HV Battery — energy delivered | 0.429039 kWh | 0.429039 kWh | +0 (+0.00 %) |
| hybrid-car EPA highway (HWFET) | Fuel consumption | 3.22801 l/100km | 3.22801 l/100km | +0 (+0.00 %) |
| hybrid-car Mixed Cycle | HV Battery — final SOC | 51.9106 % | 51.9106 % | +0 (+0.00 %) |
| hybrid-car Mixed Cycle | HV Battery — energy delivered | 0.207155 kWh | 0.207155 kWh | +0 (+0.00 %) |
| hybrid-car Mixed Cycle | Fuel consumption | 2.86948 l/100km | 2.86948 l/100km | +0 (+0.00 %) |

## a sampled block tick a few ulps from an output point runs at the point (the hybrid Hybrid Control Unit at 1 s points): final SOC by up to 6.9e-6 %, fuel by up to 4.6e-7 l/100km
The hybrid Hybrid Control Unit ticks every 10 ms; many ticks land a few ulps from its 1 s output points, which now show that tick (engine golden README, 26 November 2026). Every other example is unchanged.


| Case | Figure | Before | After | Change |
|---|---|---|---|---|
| aero-bev EPA city (UDDS) | HV Battery Pack — final SOC | 87.9737 % | 87.9737 % | +0 (+0.00 %) |
| aero-bev EPA city (UDDS) | HV Battery Pack — energy delivered | 1.92569 kWh | 1.92569 kWh | +0 (+0.00 %) |
| aero-bev EPA city (UDDS) | Consumption | 9.5163 kWh/100km | 9.5163 kWh/100km | +0 (+0.00 %) |
| aero-bev EPA city (UDDS) | Fuel-economy equivalent (MPGe, AC) | 189.267 MPGe | 189.267 MPGe | +0 (+0.00 %) |
| aero-bev EPA highway (HWFET) | HV Battery Pack — final SOC | 86.7837 % | 86.7837 % | +0 (+0.00 %) |
| aero-bev EPA highway (HWFET) | HV Battery Pack — energy delivered | 2.08813 kWh | 2.08813 kWh | +0 (+0.00 %) |
| aero-bev EPA highway (HWFET) | Consumption | 11.0643 kWh/100km | 11.0643 kWh/100km | +0 (+0.00 %) |
| aero-bev EPA highway (HWFET) | Fuel-economy equivalent (MPGe, AC) | 162.787 MPGe | 162.787 MPGe | +0 (+0.00 %) |
| aero-bev WLTC Class 3b | HV Battery Pack — final SOC | 85.1105 % | 85.1105 % | +0 (+0.00 %) |
| aero-bev WLTC Class 3b | HV Battery Pack — energy delivered | 3.90915 kWh | 3.90915 kWh | +0 (+0.00 %) |
| aero-bev WLTC Class 3b | Consumption | 11.7854 kWh/100km | 11.7854 kWh/100km | +0 (+0.00 %) |
| aero-bev WLTC Class 3b | Fuel-economy equivalent (MPGe, AC) | 152.827 MPGe | 152.827 MPGe | +0 (+0.00 %) |
| bev-car City Cycle | HV Battery Pack — final SOC | 88.7648 % | 88.7648 % | +0 (+0.00 %) |
| bev-car City Cycle | HV Battery Pack — energy delivered | 0.880344 kWh | 0.880344 kWh | +0 (+0.00 %) |
| bev-car City Cycle | Consumption | 11.113 kWh/100km | 11.113 kWh/100km | +0 (+0.00 %) |
| bev-car City Cycle | Fuel-economy equivalent (MPGe, AC) | 162.073 MPGe | 162.073 MPGe | +0 (+0.00 %) |
| bev-car WLTC Class 3b | HV Battery Pack — final SOC | 84.9236 % | 84.9236 % | +0 (+0.00 %) |
| bev-car WLTC Class 3b | HV Battery Pack — energy delivered | 4.37127 kWh | 4.37127 kWh | +0 (+0.00 %) |
| bev-car WLTC Class 3b | Consumption | 14.0524 kWh/100km | 14.0524 kWh/100km | +0 (+0.00 %) |
| bev-car WLTC Class 3b | Fuel-economy equivalent (MPGe, AC) | 128.172 MPGe | 128.172 MPGe | +0 (+0.00 %) |
| bev-car WLTC, heating/air-con on | HV Battery Pack — final SOC | 83.1887 % | 83.1887 % | +0 (+0.00 %) |
| bev-car WLTC, heating/air-con on | HV Battery Pack — energy delivered | 5.25559 kWh | 5.25559 kWh | +0 (+0.00 %) |
| bev-car WLTC, heating/air-con on | Consumption | 18.8877 kWh/100km | 18.8877 kWh/100km | +0 (+0.00 %) |
| bev-car WLTC, heating/air-con on | Fuel-economy equivalent (MPGe, AC) | 95.3599 MPGe | 95.3599 MPGe | +0 (+0.00 %) |
| bev-car WLTC, winter day (−7 °C, heating on) | HV Battery Pack — final SOC | 81.4262 % | 81.4262 % | +0 (+0.00 %) |
| bev-car WLTC, winter day (−7 °C, heating on) | HV Battery Pack — energy delivered | 6.2101 kWh | 6.2101 kWh | +0 (+0.00 %) |
| bev-car WLTC, winter day (−7 °C, heating on) | Consumption | 23.7626 kWh/100km | 23.7626 kWh/100km | +0 (+0.00 %) |
| bev-car WLTC, winter day (−7 °C, heating on) | Fuel-economy equivalent (MPGe, AC) | 75.7967 MPGe | 75.7967 MPGe | +0 (+0.00 %) |
| bev-car WLTC, hot day (35 °C, air-con on) | HV Battery Pack — final SOC | 83.951 % | 83.951 % | +0 (+0.00 %) |
| bev-car WLTC, hot day (35 °C, air-con on) | HV Battery Pack — energy delivered | 4.85376 kWh | 4.85376 kWh | +0 (+0.00 %) |
| bev-car WLTC, hot day (35 °C, air-con on) | Consumption | 16.7704 kWh/100km | 16.7704 kWh/100km | +0 (+0.00 %) |
| bev-car WLTC, hot day (35 °C, air-con on) | Fuel-economy equivalent (MPGe, AC) | 107.399 MPGe | 107.399 MPGe | +0 (+0.00 %) |
| fs-electric Acceleration 75 m | Time to 75 m | 3.75372 s | 3.75372 s | +0 (+0.00 %) |
| fs-electric Acceleration 75 m | Accumulator — final SOC | 98.8399 % | 98.8399 % | +0 (+0.00 %) |
| fs-electric Acceleration 75 m | Accumulator — energy delivered | 0.0867386 kWh | 0.0867386 kWh | +0 (+0.00 %) |
| fs-electric Autocross (flying lap) | Lap time | 58.4772 s | 58.4772 s | +0 (+0.00 %) |
| fs-electric Autocross (flying lap) | Total time | 118.349 s | 118.349 s | +0 (+0.00 %) |
| fs-electric Autocross (flying lap) | Energy per lap | 0.423966 kWh | 0.423966 kWh | +0 (+0.00 %) |
| fs-electric Autocross (flying lap) | Accumulator — final SOC | 88.4795 % | 88.4795 % | +0 (+0.00 %) |
| fs-electric Autocross (flying lap) | Accumulator — energy delivered | 0.939403 kWh | 0.939403 kWh | +0 (+0.00 %) |
| fs-electric Autocross (flying lap) | Consumption | 43.3098 kWh/100km | 43.3098 kWh/100km | +0 (+0.00 %) |
| fs-electric Autocross (flying lap) | Fuel-economy equivalent (MPGe, AC) | 41.587 MPGe | 41.587 MPGe | +0 (+0.00 %) |
| fs-electric Endurance energy | Lap time | 62.6609 s | 62.6609 s | +0 (+0.00 %) |
| fs-electric Endurance energy | Total time | 1442.62 s | 1442.62 s | +0 (+0.00 %) |
| fs-electric Endurance energy | Energy per lap | 0.245337 kWh | 0.245337 kWh | +0 (+0.00 %) |
| fs-electric Endurance energy | Accumulator — final SOC | 20.8278 % | 20.8278 % | +0 (+0.00 %) |
| fs-electric Endurance energy | Accumulator — energy delivered | 6.33272 kWh | 6.33272 kWh | +0 (+0.00 %) |
| fs-electric Endurance energy | Consumption | 25.0621 kWh/100km | 25.0621 kWh/100km | +0 (+0.00 %) |
| fs-electric Endurance energy | Fuel-economy equivalent (MPGe, AC) | 71.8665 MPGe | 71.8665 MPGe | +0 (+0.00 %) |
| hybrid-car EPA city (UDDS) | HV Battery — final SOC | 56.281 % | 56.281 % | -6.91e-06 (-0.00 %) |
| hybrid-car EPA city (UDDS) | HV Battery — energy delivered | 0.788645 kWh | 0.788645 kWh | +2.594e-08 (+0.00 %) |
| hybrid-car EPA city (UDDS) | Fuel consumption | 2.80866 l/100km | 2.80866 l/100km | +4.635e-07 (+0.00 %) |
| hybrid-car EPA highway (HWFET) | HV Battery — final SOC | 58.8873 % | 58.8873 % | -5.006e-06 (-0.00 %) |
| hybrid-car EPA highway (HWFET) | HV Battery — energy delivered | 0.429039 kWh | 0.429039 kWh | -3.04e-09 (-0.00 %) |
| hybrid-car EPA highway (HWFET) | Fuel consumption | 3.22801 l/100km | 3.22801 l/100km | +4.53e-08 (+0.00 %) |
| hybrid-car Mixed Cycle | HV Battery — final SOC | 51.9106 % | 51.9106 % | -5.256e-08 (-0.00 %) |
| hybrid-car Mixed Cycle | HV Battery — energy delivered | 0.207155 kWh | 0.207155 kWh | +1.336e-10 (+0.00 %) |
| hybrid-car Mixed Cycle | Fuel consumption | 2.86948 l/100km | 2.86948 l/100km | +1.529e-07 (+0.00 %) |

## a sampled block tick a few ulps after an output point runs at its own time, the point showing it (the run no longer depends on its output grid): the hybrid back to its values before 46f78707

46f78707 ran such a tick at the output point's time, which made a run depend on its output grid (the app's 0.1 s trace against a 1 s grid: 4e-7 apart). The tick now runs at its own time and the point shows it; the hybrid's results are those before 46f78707 again (final SOC back by up to 6.9e-6 %). Every other example is unchanged.

| Case | Figure | Before | After | Change |
|---|---|---|---|---|
| aero-bev EPA city (UDDS) | HV Battery Pack — final SOC | 87.9737 % | 87.9737 % | +0 (+0.00 %) |
| aero-bev EPA city (UDDS) | HV Battery Pack — energy delivered | 1.92569 kWh | 1.92569 kWh | +0 (+0.00 %) |
| aero-bev EPA city (UDDS) | Consumption | 9.5163 kWh/100km | 9.5163 kWh/100km | +0 (+0.00 %) |
| aero-bev EPA city (UDDS) | Fuel-economy equivalent (MPGe, AC) | 189.267 MPGe | 189.267 MPGe | +0 (+0.00 %) |
| aero-bev EPA highway (HWFET) | HV Battery Pack — final SOC | 86.7837 % | 86.7837 % | +0 (+0.00 %) |
| aero-bev EPA highway (HWFET) | HV Battery Pack — energy delivered | 2.08813 kWh | 2.08813 kWh | +0 (+0.00 %) |
| aero-bev EPA highway (HWFET) | Consumption | 11.0643 kWh/100km | 11.0643 kWh/100km | +0 (+0.00 %) |
| aero-bev EPA highway (HWFET) | Fuel-economy equivalent (MPGe, AC) | 162.787 MPGe | 162.787 MPGe | +0 (+0.00 %) |
| aero-bev WLTC Class 3b | HV Battery Pack — final SOC | 85.1105 % | 85.1105 % | +0 (+0.00 %) |
| aero-bev WLTC Class 3b | HV Battery Pack — energy delivered | 3.90915 kWh | 3.90915 kWh | +0 (+0.00 %) |
| aero-bev WLTC Class 3b | Consumption | 11.7854 kWh/100km | 11.7854 kWh/100km | +0 (+0.00 %) |
| aero-bev WLTC Class 3b | Fuel-economy equivalent (MPGe, AC) | 152.827 MPGe | 152.827 MPGe | +0 (+0.00 %) |
| bev-car City Cycle | HV Battery Pack — final SOC | 88.7648 % | 88.7648 % | +0 (+0.00 %) |
| bev-car City Cycle | HV Battery Pack — energy delivered | 0.880344 kWh | 0.880344 kWh | +0 (+0.00 %) |
| bev-car City Cycle | Consumption | 11.113 kWh/100km | 11.113 kWh/100km | +0 (+0.00 %) |
| bev-car City Cycle | Fuel-economy equivalent (MPGe, AC) | 162.073 MPGe | 162.073 MPGe | +0 (+0.00 %) |
| bev-car WLTC Class 3b | HV Battery Pack — final SOC | 84.9236 % | 84.9236 % | +0 (+0.00 %) |
| bev-car WLTC Class 3b | HV Battery Pack — energy delivered | 4.37127 kWh | 4.37127 kWh | +0 (+0.00 %) |
| bev-car WLTC Class 3b | Consumption | 14.0524 kWh/100km | 14.0524 kWh/100km | +0 (+0.00 %) |
| bev-car WLTC Class 3b | Fuel-economy equivalent (MPGe, AC) | 128.172 MPGe | 128.172 MPGe | +0 (+0.00 %) |
| bev-car WLTC, heating/air-con on | HV Battery Pack — final SOC | 83.1887 % | 83.1887 % | +0 (+0.00 %) |
| bev-car WLTC, heating/air-con on | HV Battery Pack — energy delivered | 5.25559 kWh | 5.25559 kWh | +0 (+0.00 %) |
| bev-car WLTC, heating/air-con on | Consumption | 18.8877 kWh/100km | 18.8877 kWh/100km | +0 (+0.00 %) |
| bev-car WLTC, heating/air-con on | Fuel-economy equivalent (MPGe, AC) | 95.3599 MPGe | 95.3599 MPGe | +0 (+0.00 %) |
| bev-car WLTC, winter day (−7 °C, heating on) | HV Battery Pack — final SOC | 81.4262 % | 81.4262 % | +0 (+0.00 %) |
| bev-car WLTC, winter day (−7 °C, heating on) | HV Battery Pack — energy delivered | 6.2101 kWh | 6.2101 kWh | +0 (+0.00 %) |
| bev-car WLTC, winter day (−7 °C, heating on) | Consumption | 23.7626 kWh/100km | 23.7626 kWh/100km | +0 (+0.00 %) |
| bev-car WLTC, winter day (−7 °C, heating on) | Fuel-economy equivalent (MPGe, AC) | 75.7967 MPGe | 75.7967 MPGe | +0 (+0.00 %) |
| bev-car WLTC, hot day (35 °C, air-con on) | HV Battery Pack — final SOC | 83.951 % | 83.951 % | +0 (+0.00 %) |
| bev-car WLTC, hot day (35 °C, air-con on) | HV Battery Pack — energy delivered | 4.85376 kWh | 4.85376 kWh | +0 (+0.00 %) |
| bev-car WLTC, hot day (35 °C, air-con on) | Consumption | 16.7704 kWh/100km | 16.7704 kWh/100km | +0 (+0.00 %) |
| bev-car WLTC, hot day (35 °C, air-con on) | Fuel-economy equivalent (MPGe, AC) | 107.399 MPGe | 107.399 MPGe | +0 (+0.00 %) |
| fs-electric Acceleration 75 m | Time to 75 m | 3.75372 s | 3.75372 s | +0 (+0.00 %) |
| fs-electric Acceleration 75 m | Accumulator — final SOC | 98.8399 % | 98.8399 % | +0 (+0.00 %) |
| fs-electric Acceleration 75 m | Accumulator — energy delivered | 0.0867386 kWh | 0.0867386 kWh | +0 (+0.00 %) |
| fs-electric Autocross (flying lap) | Lap time | 58.4772 s | 58.4772 s | +0 (+0.00 %) |
| fs-electric Autocross (flying lap) | Total time | 118.349 s | 118.349 s | +0 (+0.00 %) |
| fs-electric Autocross (flying lap) | Energy per lap | 0.423966 kWh | 0.423966 kWh | +0 (+0.00 %) |
| fs-electric Autocross (flying lap) | Accumulator — final SOC | 88.4795 % | 88.4795 % | +0 (+0.00 %) |
| fs-electric Autocross (flying lap) | Accumulator — energy delivered | 0.939403 kWh | 0.939403 kWh | +0 (+0.00 %) |
| fs-electric Autocross (flying lap) | Consumption | 43.3098 kWh/100km | 43.3098 kWh/100km | +0 (+0.00 %) |
| fs-electric Autocross (flying lap) | Fuel-economy equivalent (MPGe, AC) | 41.587 MPGe | 41.587 MPGe | +0 (+0.00 %) |
| fs-electric Endurance energy | Lap time | 62.6609 s | 62.6609 s | +0 (+0.00 %) |
| fs-electric Endurance energy | Total time | 1442.62 s | 1442.62 s | +0 (+0.00 %) |
| fs-electric Endurance energy | Energy per lap | 0.245337 kWh | 0.245337 kWh | +0 (+0.00 %) |
| fs-electric Endurance energy | Accumulator — final SOC | 20.8278 % | 20.8278 % | +0 (+0.00 %) |
| fs-electric Endurance energy | Accumulator — energy delivered | 6.33272 kWh | 6.33272 kWh | +0 (+0.00 %) |
| fs-electric Endurance energy | Consumption | 25.0621 kWh/100km | 25.0621 kWh/100km | +0 (+0.00 %) |
| fs-electric Endurance energy | Fuel-economy equivalent (MPGe, AC) | 71.8665 MPGe | 71.8665 MPGe | +0 (+0.00 %) |
| hybrid-car EPA city (UDDS) | HV Battery — final SOC | 56.281 % | 56.281 % | +6.91e-06 (+0.00 %) |
| hybrid-car EPA city (UDDS) | HV Battery — energy delivered | 0.788645 kWh | 0.788645 kWh | -2.594e-08 (-0.00 %) |
| hybrid-car EPA city (UDDS) | Fuel consumption | 2.80866 l/100km | 2.80866 l/100km | -4.635e-07 (-0.00 %) |
| hybrid-car EPA highway (HWFET) | HV Battery — final SOC | 58.8873 % | 58.8873 % | +5.006e-06 (+0.00 %) |
| hybrid-car EPA highway (HWFET) | HV Battery — energy delivered | 0.429039 kWh | 0.429039 kWh | +3.04e-09 (+0.00 %) |
| hybrid-car EPA highway (HWFET) | Fuel consumption | 3.22801 l/100km | 3.22801 l/100km | -4.53e-08 (-0.00 %) |
| hybrid-car Mixed Cycle | HV Battery — final SOC | 51.9106 % | 51.9106 % | +5.256e-08 (+0.00 %) |
| hybrid-car Mixed Cycle | HV Battery — energy delivered | 0.207155 kWh | 0.207155 kWh | -1.336e-10 (-0.00 %) |
| hybrid-car Mixed Cycle | Fuel consumption | 2.86948 l/100km | 2.86948 l/100km | -1.529e-07 (-0.00 %) |

## A lap's wheel turns with its slip: the FS example's lap rows

A lap case's wheel (fast mode's inverse model in a lap) turned with the road
and took its tyre's slip loss out of the force, so where the motor's full
torque held the car the force fell short by the slip (NEW-LAP-SLIP: 3.835 s
over 75 m at μ 2.5 against the time domain's 3.706 s). It now turns faster
than the road by its slip (slower braking), passes the tyre's torque, and the
motor is read at the speed it turns, as in a time-domain run (3.709 s); the
slip is held settled at each instant, and the energy its changes move in the
spinning parts is the lap books' own line, *Wheel slip settling (rotating
parts)*. Only the FS example's lap cases move: the autocross's flying lap is
0.048 s quicker, and its Energy per lap is 1.14 % higher: 0.41 % more
delivered and 6.3 % less recuperated (0.0857 kWh against 0.0915). On one
braking stretch (points 261 to 284, 113 to 50 km/h) the motor turns 7 %
slower than before: below about 85 km/h, where its torque limit holds in
both, it recuperates at the same torque and 0.925 to 0.94 of the power, and
above that, held at about 14.5 kW in both, the same power; 4.3 % less in
all. The
endurance takes 1.39 % more per lap, and 1.17 points less SOC are left. Every other
case is unchanged to the bit.

| Case | Figure | Before | After | Change |
|---|---|---|---|---|
| aero-bev EPA city (UDDS) | HV Battery Pack — final SOC | 87.9737 % | 87.9737 % | +0 (+0.00 %) |
| aero-bev EPA city (UDDS) | HV Battery Pack — energy delivered | 1.92569 kWh | 1.92569 kWh | +0 (+0.00 %) |
| aero-bev EPA city (UDDS) | Consumption | 9.5163 kWh/100km | 9.5163 kWh/100km | +0 (+0.00 %) |
| aero-bev EPA city (UDDS) | Fuel-economy equivalent (MPGe, AC) | 189.267 MPGe | 189.267 MPGe | +0 (+0.00 %) |
| aero-bev EPA highway (HWFET) | HV Battery Pack — final SOC | 86.7837 % | 86.7837 % | +0 (+0.00 %) |
| aero-bev EPA highway (HWFET) | HV Battery Pack — energy delivered | 2.08813 kWh | 2.08813 kWh | +0 (+0.00 %) |
| aero-bev EPA highway (HWFET) | Consumption | 11.0643 kWh/100km | 11.0643 kWh/100km | +0 (+0.00 %) |
| aero-bev EPA highway (HWFET) | Fuel-economy equivalent (MPGe, AC) | 162.787 MPGe | 162.787 MPGe | +0 (+0.00 %) |
| aero-bev WLTC Class 3b | HV Battery Pack — final SOC | 85.1105 % | 85.1105 % | +0 (+0.00 %) |
| aero-bev WLTC Class 3b | HV Battery Pack — energy delivered | 3.90915 kWh | 3.90915 kWh | +0 (+0.00 %) |
| aero-bev WLTC Class 3b | Consumption | 11.7854 kWh/100km | 11.7854 kWh/100km | +0 (+0.00 %) |
| aero-bev WLTC Class 3b | Fuel-economy equivalent (MPGe, AC) | 152.827 MPGe | 152.827 MPGe | +0 (+0.00 %) |
| bev-car City Cycle | HV Battery Pack — final SOC | 88.7648 % | 88.7648 % | +0 (+0.00 %) |
| bev-car City Cycle | HV Battery Pack — energy delivered | 0.880344 kWh | 0.880344 kWh | +0 (+0.00 %) |
| bev-car City Cycle | Consumption | 11.113 kWh/100km | 11.113 kWh/100km | +0 (+0.00 %) |
| bev-car City Cycle | Fuel-economy equivalent (MPGe, AC) | 162.073 MPGe | 162.073 MPGe | +0 (+0.00 %) |
| bev-car WLTC Class 3b | HV Battery Pack — final SOC | 84.9236 % | 84.9236 % | +0 (+0.00 %) |
| bev-car WLTC Class 3b | HV Battery Pack — energy delivered | 4.37127 kWh | 4.37127 kWh | +0 (+0.00 %) |
| bev-car WLTC Class 3b | Consumption | 14.0524 kWh/100km | 14.0524 kWh/100km | +0 (+0.00 %) |
| bev-car WLTC Class 3b | Fuel-economy equivalent (MPGe, AC) | 128.172 MPGe | 128.172 MPGe | +0 (+0.00 %) |
| bev-car WLTC, heating/air-con on | HV Battery Pack — final SOC | 83.1887 % | 83.1887 % | +0 (+0.00 %) |
| bev-car WLTC, heating/air-con on | HV Battery Pack — energy delivered | 5.25559 kWh | 5.25559 kWh | +0 (+0.00 %) |
| bev-car WLTC, heating/air-con on | Consumption | 18.8877 kWh/100km | 18.8877 kWh/100km | +0 (+0.00 %) |
| bev-car WLTC, heating/air-con on | Fuel-economy equivalent (MPGe, AC) | 95.3599 MPGe | 95.3599 MPGe | +0 (+0.00 %) |
| bev-car WLTC, winter day (−7 °C, heating on) | HV Battery Pack — final SOC | 81.4262 % | 81.4262 % | +0 (+0.00 %) |
| bev-car WLTC, winter day (−7 °C, heating on) | HV Battery Pack — energy delivered | 6.2101 kWh | 6.2101 kWh | +0 (+0.00 %) |
| bev-car WLTC, winter day (−7 °C, heating on) | Consumption | 23.7626 kWh/100km | 23.7626 kWh/100km | +0 (+0.00 %) |
| bev-car WLTC, winter day (−7 °C, heating on) | Fuel-economy equivalent (MPGe, AC) | 75.7967 MPGe | 75.7967 MPGe | +0 (+0.00 %) |
| bev-car WLTC, hot day (35 °C, air-con on) | HV Battery Pack — final SOC | 83.951 % | 83.951 % | +0 (+0.00 %) |
| bev-car WLTC, hot day (35 °C, air-con on) | HV Battery Pack — energy delivered | 4.85376 kWh | 4.85376 kWh | +0 (+0.00 %) |
| bev-car WLTC, hot day (35 °C, air-con on) | Consumption | 16.7704 kWh/100km | 16.7704 kWh/100km | +0 (+0.00 %) |
| bev-car WLTC, hot day (35 °C, air-con on) | Fuel-economy equivalent (MPGe, AC) | 107.399 MPGe | 107.399 MPGe | +0 (+0.00 %) |
| fs-electric Acceleration 75 m | Time to 75 m | 3.75372 s | 3.75372 s | +0 (+0.00 %) |
| fs-electric Acceleration 75 m | Accumulator — final SOC | 98.8399 % | 98.8399 % | +0 (+0.00 %) |
| fs-electric Acceleration 75 m | Accumulator — energy delivered | 0.0867386 kWh | 0.0867386 kWh | +0 (+0.00 %) |
| fs-electric Autocross (flying lap) | Lap time | 58.4772 s | 58.4295 s | -0.0477 (-0.08 %) |
| fs-electric Autocross (flying lap) | Total time | 118.349 s | 118.253 s | -0.09591 (-0.08 %) |
| fs-electric Autocross (flying lap) | Energy per lap | 0.423966 kWh | 0.428802 kWh | +0.004836 (+1.14 %) |
| fs-electric Autocross (flying lap) | Accumulator — final SOC | 88.4795 % | 88.3536 % | -0.1259 (-0.14 %) |
| fs-electric Autocross (flying lap) | Accumulator — energy delivered | 0.939403 kWh | 0.943292 kWh | +0.003889 (+0.41 %) |
| fs-electric Autocross (flying lap) | Consumption | 43.3098 kWh/100km | 43.8038 kWh/100km | +0.494 (+1.14 %) |
| fs-electric Autocross (flying lap) | Fuel-economy equivalent (MPGe, AC) | 41.587 MPGe | 41.1181 MPGe | -0.469 (-1.13 %) |
| fs-electric Endurance energy | Lap time | 62.6609 s | 62.6437 s | -0.01726 (-0.03 %) |
| fs-electric Endurance energy | Total time | 1442.62 s | 1442.2 s | -0.415 (-0.03 %) |
| fs-electric Endurance energy | Energy per lap | 0.245337 kWh | 0.248757 kWh | +0.00342 (+1.39 %) |
| fs-electric Endurance energy | Accumulator — final SOC | 20.8278 % | 19.6581 % | -1.17 (-5.62 %) |
| fs-electric Endurance energy | Accumulator — energy delivered | 6.33272 kWh | 6.36885 kWh | +0.03614 (+0.57 %) |
| fs-electric Endurance energy | Consumption | 25.0621 kWh/100km | 25.4115 kWh/100km | +0.3494 (+1.39 %) |
| fs-electric Endurance energy | Fuel-economy equivalent (MPGe, AC) | 71.8665 MPGe | 70.8784 MPGe | -0.9881 (-1.37 %) |
| hybrid-car EPA city (UDDS) | HV Battery — final SOC | 56.281 % | 56.281 % | +0 (+0.00 %) |
| hybrid-car EPA city (UDDS) | HV Battery — energy delivered | 0.788645 kWh | 0.788645 kWh | +0 (+0.00 %) |
| hybrid-car EPA city (UDDS) | Fuel consumption | 2.80866 l/100km | 2.80866 l/100km | +0 (+0.00 %) |
| hybrid-car EPA highway (HWFET) | HV Battery — final SOC | 58.8873 % | 58.8873 % | +0 (+0.00 %) |
| hybrid-car EPA highway (HWFET) | HV Battery — energy delivered | 0.429039 kWh | 0.429039 kWh | +0 (+0.00 %) |
| hybrid-car EPA highway (HWFET) | Fuel consumption | 3.22801 l/100km | 3.22801 l/100km | +0 (+0.00 %) |
| hybrid-car Mixed Cycle | HV Battery — final SOC | 51.9106 % | 51.9106 % | +0 (+0.00 %) |
| hybrid-car Mixed Cycle | HV Battery — energy delivered | 0.207155 kWh | 0.207155 kWh | +0 (+0.00 %) |
| hybrid-car Mixed Cycle | Fuel consumption | 2.86948 l/100km | 2.86948 l/100km | +0 (+0.00 %) |

## A lap follows its motors' latches past their top speed

A lap's profile held each E-Motor's latch (off past its maximum speed) as it
was at the lap's start, since the lap's point solver runs no events. A second
motor driven past its top speed ran on in the profile and was off in the
energy pass. The profile settles the latch at each point now and follows it
along the lap. The FS example's motor is never past its top speed on its laps,
but the searches probe points where it would be (braking at the cap speed in a
corner), which had it recuperate there and now have it off. That changes a
search's next guess, so the FS lap rows move in late digits: lap time at most
2.6e-7 s, total time 4.0e-7 s, energy delivered 5.2e-10 kWh, Energy per lap
1.9e-10 kWh, Consumption 1.9e-8 kWh/100km, final SOC 1.1e-8 points. Shown to
be the searches' tolerance: old and new code with the searches 1e5 times
tighter (1e-11) and the point solver's Newton at 1e-13 differ by 5.2e-14 in
lap time (4.4e-9 as they are) and 2.0e-14 in total time (2.2e-9). Not shown:
the energy differs by 2.1e-10 then (1.1e-9 as they are), and by 7.5e-11 with
the pass's Newton at 1e-13 too. One FS flag counts 350 against 351 with the
searches tight; with the pass's Newton tight as well both agree. The same run
on test_lapsim's laps is in the branch's report. Every other case is unchanged
to the bit.

| Case | Figure | Before | After | Change |
|---|---|---|---|---|
| aero-bev EPA city (UDDS) | HV Battery Pack — final SOC | 87.9737 % | 87.9737 % | +0 (+0.00 %) |
| aero-bev EPA city (UDDS) | HV Battery Pack — energy delivered | 1.92569 kWh | 1.92569 kWh | +0 (+0.00 %) |
| aero-bev EPA city (UDDS) | Consumption | 9.5163 kWh/100km | 9.5163 kWh/100km | +0 (+0.00 %) |
| aero-bev EPA city (UDDS) | Fuel-economy equivalent (MPGe, AC) | 189.267 MPGe | 189.267 MPGe | +0 (+0.00 %) |
| aero-bev EPA highway (HWFET) | HV Battery Pack — final SOC | 86.7837 % | 86.7837 % | +0 (+0.00 %) |
| aero-bev EPA highway (HWFET) | HV Battery Pack — energy delivered | 2.08813 kWh | 2.08813 kWh | +0 (+0.00 %) |
| aero-bev EPA highway (HWFET) | Consumption | 11.0643 kWh/100km | 11.0643 kWh/100km | +0 (+0.00 %) |
| aero-bev EPA highway (HWFET) | Fuel-economy equivalent (MPGe, AC) | 162.787 MPGe | 162.787 MPGe | +0 (+0.00 %) |
| aero-bev WLTC Class 3b | HV Battery Pack — final SOC | 85.1105 % | 85.1105 % | +0 (+0.00 %) |
| aero-bev WLTC Class 3b | HV Battery Pack — energy delivered | 3.90915 kWh | 3.90915 kWh | +0 (+0.00 %) |
| aero-bev WLTC Class 3b | Consumption | 11.7854 kWh/100km | 11.7854 kWh/100km | +0 (+0.00 %) |
| aero-bev WLTC Class 3b | Fuel-economy equivalent (MPGe, AC) | 152.827 MPGe | 152.827 MPGe | +0 (+0.00 %) |
| bev-car City Cycle | HV Battery Pack — final SOC | 88.7648 % | 88.7648 % | +0 (+0.00 %) |
| bev-car City Cycle | HV Battery Pack — energy delivered | 0.880344 kWh | 0.880344 kWh | +0 (+0.00 %) |
| bev-car City Cycle | Consumption | 11.113 kWh/100km | 11.113 kWh/100km | +0 (+0.00 %) |
| bev-car City Cycle | Fuel-economy equivalent (MPGe, AC) | 162.073 MPGe | 162.073 MPGe | +0 (+0.00 %) |
| bev-car WLTC Class 3b | HV Battery Pack — final SOC | 84.9236 % | 84.9236 % | +0 (+0.00 %) |
| bev-car WLTC Class 3b | HV Battery Pack — energy delivered | 4.37127 kWh | 4.37127 kWh | +0 (+0.00 %) |
| bev-car WLTC Class 3b | Consumption | 14.0524 kWh/100km | 14.0524 kWh/100km | +0 (+0.00 %) |
| bev-car WLTC Class 3b | Fuel-economy equivalent (MPGe, AC) | 128.172 MPGe | 128.172 MPGe | +0 (+0.00 %) |
| bev-car WLTC, heating/air-con on | HV Battery Pack — final SOC | 83.1887 % | 83.1887 % | +0 (+0.00 %) |
| bev-car WLTC, heating/air-con on | HV Battery Pack — energy delivered | 5.25559 kWh | 5.25559 kWh | +0 (+0.00 %) |
| bev-car WLTC, heating/air-con on | Consumption | 18.8877 kWh/100km | 18.8877 kWh/100km | +0 (+0.00 %) |
| bev-car WLTC, heating/air-con on | Fuel-economy equivalent (MPGe, AC) | 95.3599 MPGe | 95.3599 MPGe | +0 (+0.00 %) |
| bev-car WLTC, winter day (−7 °C, heating on) | HV Battery Pack — final SOC | 81.4262 % | 81.4262 % | +0 (+0.00 %) |
| bev-car WLTC, winter day (−7 °C, heating on) | HV Battery Pack — energy delivered | 6.2101 kWh | 6.2101 kWh | +0 (+0.00 %) |
| bev-car WLTC, winter day (−7 °C, heating on) | Consumption | 23.7626 kWh/100km | 23.7626 kWh/100km | +0 (+0.00 %) |
| bev-car WLTC, winter day (−7 °C, heating on) | Fuel-economy equivalent (MPGe, AC) | 75.7967 MPGe | 75.7967 MPGe | +0 (+0.00 %) |
| bev-car WLTC, hot day (35 °C, air-con on) | HV Battery Pack — final SOC | 83.951 % | 83.951 % | +0 (+0.00 %) |
| bev-car WLTC, hot day (35 °C, air-con on) | HV Battery Pack — energy delivered | 4.85376 kWh | 4.85376 kWh | +0 (+0.00 %) |
| bev-car WLTC, hot day (35 °C, air-con on) | Consumption | 16.7704 kWh/100km | 16.7704 kWh/100km | +0 (+0.00 %) |
| bev-car WLTC, hot day (35 °C, air-con on) | Fuel-economy equivalent (MPGe, AC) | 107.399 MPGe | 107.399 MPGe | +0 (+0.00 %) |
| fs-electric Acceleration 75 m | Time to 75 m | 3.75372 s | 3.75372 s | +0 (+0.00 %) |
| fs-electric Acceleration 75 m | Accumulator — final SOC | 98.8399 % | 98.8399 % | +0 (+0.00 %) |
| fs-electric Acceleration 75 m | Accumulator — energy delivered | 0.0867386 kWh | 0.0867386 kWh | +0 (+0.00 %) |
| fs-electric Autocross (flying lap) | Lap time | 58.4295 s | 58.4295 s | -1.945e-07 (-0.00 %) |
| fs-electric Autocross (flying lap) | Total time | 118.253 s | 118.253 s | -1.94e-07 (-0.00 %) |
| fs-electric Autocross (flying lap) | Energy per lap | 0.428802 kWh | 0.428802 kWh | -1.889e-10 (-0.00 %) |
| fs-electric Autocross (flying lap) | Accumulator — final SOC | 88.3536 % | 88.3536 % | +5.002e-09 (+0.00 %) |
| fs-electric Autocross (flying lap) | Accumulator — energy delivered | 0.943292 kWh | 0.943292 kWh | -4.905e-10 (-0.00 %) |
| fs-electric Autocross (flying lap) | Consumption | 43.8038 kWh/100km | 43.8038 kWh/100km | -1.93e-08 (-0.00 %) |
| fs-electric Autocross (flying lap) | Fuel-economy equivalent (MPGe, AC) | 41.1181 MPGe | 41.1181 MPGe | +1.812e-08 (+0.00 %) |
| fs-electric Endurance energy | Lap time | 62.6437 s | 62.6437 s | +2.585e-07 (+0.00 %) |
| fs-electric Endurance energy | Total time | 1442.2 s | 1442.2 s | +3.999e-07 (+0.00 %) |
| fs-electric Endurance energy | Energy per lap | 0.248757 kWh | 0.248757 kWh | -2.866e-11 (-0.00 %) |
| fs-electric Endurance energy | Accumulator — final SOC | 19.6581 % | 19.6581 % | +1.082e-08 (+0.00 %) |
| fs-electric Endurance energy | Accumulator — energy delivered | 6.36885 kWh | 6.36885 kWh | +5.168e-10 (+0.00 %) |
| fs-electric Endurance energy | Consumption | 25.4115 kWh/100km | 25.4115 kWh/100km | -2.93e-09 (-0.00 %) |
| fs-electric Endurance energy | Fuel-economy equivalent (MPGe, AC) | 70.8784 MPGe | 70.8784 MPGe | +8.173e-09 (+0.00 %) |
| hybrid-car EPA city (UDDS) | HV Battery — final SOC | 56.281 % | 56.281 % | +0 (+0.00 %) |
| hybrid-car EPA city (UDDS) | HV Battery — energy delivered | 0.788645 kWh | 0.788645 kWh | +0 (+0.00 %) |
| hybrid-car EPA city (UDDS) | Fuel consumption | 2.80866 l/100km | 2.80866 l/100km | +0 (+0.00 %) |
| hybrid-car EPA highway (HWFET) | HV Battery — final SOC | 58.8873 % | 58.8873 % | +0 (+0.00 %) |
| hybrid-car EPA highway (HWFET) | HV Battery — energy delivered | 0.429039 kWh | 0.429039 kWh | +0 (+0.00 %) |
| hybrid-car EPA highway (HWFET) | Fuel consumption | 3.22801 l/100km | 3.22801 l/100km | +0 (+0.00 %) |
| hybrid-car Mixed Cycle | HV Battery — final SOC | 51.9106 % | 51.9106 % | +0 (+0.00 %) |
| hybrid-car Mixed Cycle | HV Battery — energy delivered | 0.207155 kWh | 0.207155 kWh | +0 (+0.00 %) |
| hybrid-car Mixed Cycle | Fuel consumption | 2.86948 l/100km | 2.86948 l/100km | +0 (+0.00 %) |

## A located crossing fires

Fast mode's stepper dropped a `when` it had located where the point, solved
again, read a hair on the other side of zero; the step was then taken whole and
the clause never fired. On the FS example's laps the clauses lost were, without
exception, the Accumulator's "time it is held at its Output Power Limit" (43 of
258 located in the flying lap, 38 of 250 in the standing one, 18 to 50 of about
500 a lap in the endurance), a mode's: its value was set at the next step, up to
0.01 s late. They are found now, so a step starts where the clause crosses, and
the books' integrals are taken there. The FS lap rows move: Autocross, Lap time
-7.4e-10 s, Energy per lap +8.2e-11 kWh, final SOC -2.4e-9 points; Endurance,
Lap time -2.7e-7 s, Total time +4.3e-7 s, Energy per lap -1.2e-11 kWh, final SOC
+5.5e-9 points. The largest relative change of any other figure of those runs is
the lap energy balance error's (8.0e-5 of 1.47e-4 %) and a duty minimum's (5.1e-7).
That these clauses alone move the rows is read from what the runs lost (no other
clause is), not shown by fixing them one by one. Every other case is unchanged
to the bit: golden runs no fast mode, quick mode's runs lose none.

| Case | Figure | Before | After | Change |
|---|---|---|---|---|
| aero-bev EPA city (UDDS) | HV Battery Pack — final SOC | 87.9737 % | 87.9737 % | +0 (+0.00 %) |
| aero-bev EPA city (UDDS) | HV Battery Pack — energy delivered | 1.92569 kWh | 1.92569 kWh | +0 (+0.00 %) |
| aero-bev EPA city (UDDS) | Consumption | 9.5163 kWh/100km | 9.5163 kWh/100km | +0 (+0.00 %) |
| aero-bev EPA city (UDDS) | Fuel-economy equivalent (MPGe, AC) | 189.267 MPGe | 189.267 MPGe | +0 (+0.00 %) |
| aero-bev EPA highway (HWFET) | HV Battery Pack — final SOC | 86.7837 % | 86.7837 % | +0 (+0.00 %) |
| aero-bev EPA highway (HWFET) | HV Battery Pack — energy delivered | 2.08813 kWh | 2.08813 kWh | +0 (+0.00 %) |
| aero-bev EPA highway (HWFET) | Consumption | 11.0643 kWh/100km | 11.0643 kWh/100km | +0 (+0.00 %) |
| aero-bev EPA highway (HWFET) | Fuel-economy equivalent (MPGe, AC) | 162.787 MPGe | 162.787 MPGe | +0 (+0.00 %) |
| aero-bev WLTC Class 3b | HV Battery Pack — final SOC | 85.1105 % | 85.1105 % | +0 (+0.00 %) |
| aero-bev WLTC Class 3b | HV Battery Pack — energy delivered | 3.90915 kWh | 3.90915 kWh | +0 (+0.00 %) |
| aero-bev WLTC Class 3b | Consumption | 11.7854 kWh/100km | 11.7854 kWh/100km | +0 (+0.00 %) |
| aero-bev WLTC Class 3b | Fuel-economy equivalent (MPGe, AC) | 152.827 MPGe | 152.827 MPGe | +0 (+0.00 %) |
| bev-car City Cycle | HV Battery Pack — final SOC | 88.7648 % | 88.7648 % | +0 (+0.00 %) |
| bev-car City Cycle | HV Battery Pack — energy delivered | 0.880344 kWh | 0.880344 kWh | +0 (+0.00 %) |
| bev-car City Cycle | Consumption | 11.113 kWh/100km | 11.113 kWh/100km | +0 (+0.00 %) |
| bev-car City Cycle | Fuel-economy equivalent (MPGe, AC) | 162.073 MPGe | 162.073 MPGe | +0 (+0.00 %) |
| bev-car WLTC Class 3b | HV Battery Pack — final SOC | 84.9236 % | 84.9236 % | +0 (+0.00 %) |
| bev-car WLTC Class 3b | HV Battery Pack — energy delivered | 4.37127 kWh | 4.37127 kWh | +0 (+0.00 %) |
| bev-car WLTC Class 3b | Consumption | 14.0524 kWh/100km | 14.0524 kWh/100km | +0 (+0.00 %) |
| bev-car WLTC Class 3b | Fuel-economy equivalent (MPGe, AC) | 128.172 MPGe | 128.172 MPGe | +0 (+0.00 %) |
| bev-car WLTC, heating/air-con on | HV Battery Pack — final SOC | 83.1887 % | 83.1887 % | +0 (+0.00 %) |
| bev-car WLTC, heating/air-con on | HV Battery Pack — energy delivered | 5.25559 kWh | 5.25559 kWh | +0 (+0.00 %) |
| bev-car WLTC, heating/air-con on | Consumption | 18.8877 kWh/100km | 18.8877 kWh/100km | +0 (+0.00 %) |
| bev-car WLTC, heating/air-con on | Fuel-economy equivalent (MPGe, AC) | 95.3599 MPGe | 95.3599 MPGe | +0 (+0.00 %) |
| bev-car WLTC, winter day (−7 °C, heating on) | HV Battery Pack — final SOC | 81.4262 % | 81.4262 % | +0 (+0.00 %) |
| bev-car WLTC, winter day (−7 °C, heating on) | HV Battery Pack — energy delivered | 6.2101 kWh | 6.2101 kWh | +0 (+0.00 %) |
| bev-car WLTC, winter day (−7 °C, heating on) | Consumption | 23.7626 kWh/100km | 23.7626 kWh/100km | +0 (+0.00 %) |
| bev-car WLTC, winter day (−7 °C, heating on) | Fuel-economy equivalent (MPGe, AC) | 75.7967 MPGe | 75.7967 MPGe | +0 (+0.00 %) |
| bev-car WLTC, hot day (35 °C, air-con on) | HV Battery Pack — final SOC | 83.951 % | 83.951 % | +0 (+0.00 %) |
| bev-car WLTC, hot day (35 °C, air-con on) | HV Battery Pack — energy delivered | 4.85376 kWh | 4.85376 kWh | +0 (+0.00 %) |
| bev-car WLTC, hot day (35 °C, air-con on) | Consumption | 16.7704 kWh/100km | 16.7704 kWh/100km | +0 (+0.00 %) |
| bev-car WLTC, hot day (35 °C, air-con on) | Fuel-economy equivalent (MPGe, AC) | 107.399 MPGe | 107.399 MPGe | +0 (+0.00 %) |
| fs-electric Acceleration 75 m | Time to 75 m | 3.75372 s | 3.75372 s | +0 (+0.00 %) |
| fs-electric Acceleration 75 m | Accumulator — final SOC | 98.8399 % | 98.8399 % | +0 (+0.00 %) |
| fs-electric Acceleration 75 m | Accumulator — energy delivered | 0.0867386 kWh | 0.0867386 kWh | +0 (+0.00 %) |
| fs-electric Autocross (flying lap) | Lap time | 58.4295 s | 58.4295 s | -7.434e-10 (-0.00 %) |
| fs-electric Autocross (flying lap) | Total time | 118.253 s | 118.253 s | -7.434e-10 (-0.00 %) |
| fs-electric Autocross (flying lap) | Energy per lap | 0.428802 kWh | 0.428802 kWh | +8.207e-11 (+0.00 %) |
| fs-electric Autocross (flying lap) | Accumulator — final SOC | 88.3536 % | 88.3536 % | -2.355e-09 (-0.00 %) |
| fs-electric Autocross (flying lap) | Accumulator — energy delivered | 0.943292 kWh | 0.943292 kWh | +9.865e-11 (+0.00 %) |
| fs-electric Autocross (flying lap) | Consumption | 43.8038 kWh/100km | 43.8038 kWh/100km | +8.384e-09 (+0.00 %) |
| fs-electric Autocross (flying lap) | Fuel-economy equivalent (MPGe, AC) | 41.1181 MPGe | 41.1181 MPGe | -7.87e-09 (-0.00 %) |
| fs-electric Endurance energy | Lap time | 62.6437 s | 62.6437 s | -2.71e-07 (-0.00 %) |
| fs-electric Endurance energy | Total time | 1442.2 s | 1442.2 s | +4.29e-07 (+0.00 %) |
| fs-electric Endurance energy | Energy per lap | 0.248757 kWh | 0.248757 kWh | -1.206e-11 (-0.00 %) |
| fs-electric Endurance energy | Accumulator — final SOC | 19.6581 % | 19.6581 % | +5.494e-09 (+0.00 %) |
| fs-electric Endurance energy | Accumulator — energy delivered | 6.36885 kWh | 6.36885 kWh | +3.117e-10 (+0.00 %) |
| fs-electric Endurance energy | Consumption | 25.4115 kWh/100km | 25.4115 kWh/100km | -1.227e-09 (-0.00 %) |
| fs-electric Endurance energy | Fuel-economy equivalent (MPGe, AC) | 70.8784 MPGe | 70.8784 MPGe | +3.423e-09 (+0.00 %) |
| hybrid-car EPA city (UDDS) | HV Battery — final SOC | 56.281 % | 56.281 % | +0 (+0.00 %) |
| hybrid-car EPA city (UDDS) | HV Battery — energy delivered | 0.788645 kWh | 0.788645 kWh | +0 (+0.00 %) |
| hybrid-car EPA city (UDDS) | Fuel consumption | 2.80866 l/100km | 2.80866 l/100km | +0 (+0.00 %) |
| hybrid-car EPA highway (HWFET) | HV Battery — final SOC | 58.8873 % | 58.8873 % | +0 (+0.00 %) |
| hybrid-car EPA highway (HWFET) | HV Battery — energy delivered | 0.429039 kWh | 0.429039 kWh | +0 (+0.00 %) |
| hybrid-car EPA highway (HWFET) | Fuel consumption | 3.22801 l/100km | 3.22801 l/100km | +0 (+0.00 %) |
| hybrid-car Mixed Cycle | HV Battery — final SOC | 51.9106 % | 51.9106 % | +0 (+0.00 %) |
| hybrid-car Mixed Cycle | HV Battery — energy delivered | 0.207155 kWh | 0.207155 kWh | +0 (+0.00 %) |
| hybrid-car Mixed Cycle | Fuel consumption | 2.86948 l/100km | 2.86948 l/100km | +0 (+0.00 %) |

## A lap's points do not depend on the point before

A lap's profile takes no point from the battery's far side of its maximum-power
point, walks to a point its solver does not reach from where it stands where a
search's edge is decided, asks that edge again from the inside, and starts a lap
that goes on from the model's own start instead of the last pass's iteration
variables. On the FS example's laps no answer was on the far side. Their rows
move in late digits, nothing else does: Autocross, Lap time +1.914e-07 s,
Total time -7.333e-08 s, Energy per lap +4.449e-10 kWh, final SOC
-1.156e-08 points; Endurance, Lap time -3.091e-09 s, Total time -1.721e-07 s,
Energy per lap +1.857e-10 kWh, final SOC -6.904e-08 points. That these parts and
not others move them is read, not shown one by one.

| Case | Figure | Before | After | Change |
|---|---|---|---|---|
| aero-bev EPA city (UDDS) | HV Battery Pack — final SOC | 87.9737 % | 87.9737 % | +0 (+0.00 %) |
| aero-bev EPA city (UDDS) | HV Battery Pack — energy delivered | 1.92569 kWh | 1.92569 kWh | +0 (+0.00 %) |
| aero-bev EPA city (UDDS) | Consumption | 9.5163 kWh/100km | 9.5163 kWh/100km | +0 (+0.00 %) |
| aero-bev EPA city (UDDS) | Fuel-economy equivalent (MPGe, AC) | 189.267 MPGe | 189.267 MPGe | +0 (+0.00 %) |
| aero-bev EPA highway (HWFET) | HV Battery Pack — final SOC | 86.7837 % | 86.7837 % | +0 (+0.00 %) |
| aero-bev EPA highway (HWFET) | HV Battery Pack — energy delivered | 2.08813 kWh | 2.08813 kWh | +0 (+0.00 %) |
| aero-bev EPA highway (HWFET) | Consumption | 11.0643 kWh/100km | 11.0643 kWh/100km | +0 (+0.00 %) |
| aero-bev EPA highway (HWFET) | Fuel-economy equivalent (MPGe, AC) | 162.787 MPGe | 162.787 MPGe | +0 (+0.00 %) |
| aero-bev WLTC Class 3b | HV Battery Pack — final SOC | 85.1105 % | 85.1105 % | +0 (+0.00 %) |
| aero-bev WLTC Class 3b | HV Battery Pack — energy delivered | 3.90915 kWh | 3.90915 kWh | +0 (+0.00 %) |
| aero-bev WLTC Class 3b | Consumption | 11.7854 kWh/100km | 11.7854 kWh/100km | +0 (+0.00 %) |
| aero-bev WLTC Class 3b | Fuel-economy equivalent (MPGe, AC) | 152.827 MPGe | 152.827 MPGe | +0 (+0.00 %) |
| bev-car City Cycle | HV Battery Pack — final SOC | 88.7648 % | 88.7648 % | +0 (+0.00 %) |
| bev-car City Cycle | HV Battery Pack — energy delivered | 0.880344 kWh | 0.880344 kWh | +0 (+0.00 %) |
| bev-car City Cycle | Consumption | 11.113 kWh/100km | 11.113 kWh/100km | +0 (+0.00 %) |
| bev-car City Cycle | Fuel-economy equivalent (MPGe, AC) | 162.073 MPGe | 162.073 MPGe | +0 (+0.00 %) |
| bev-car WLTC Class 3b | HV Battery Pack — final SOC | 84.9236 % | 84.9236 % | +0 (+0.00 %) |
| bev-car WLTC Class 3b | HV Battery Pack — energy delivered | 4.37127 kWh | 4.37127 kWh | +0 (+0.00 %) |
| bev-car WLTC Class 3b | Consumption | 14.0524 kWh/100km | 14.0524 kWh/100km | +0 (+0.00 %) |
| bev-car WLTC Class 3b | Fuel-economy equivalent (MPGe, AC) | 128.172 MPGe | 128.172 MPGe | +0 (+0.00 %) |
| bev-car WLTC, heating/air-con on | HV Battery Pack — final SOC | 83.1887 % | 83.1887 % | +0 (+0.00 %) |
| bev-car WLTC, heating/air-con on | HV Battery Pack — energy delivered | 5.25559 kWh | 5.25559 kWh | +0 (+0.00 %) |
| bev-car WLTC, heating/air-con on | Consumption | 18.8877 kWh/100km | 18.8877 kWh/100km | +0 (+0.00 %) |
| bev-car WLTC, heating/air-con on | Fuel-economy equivalent (MPGe, AC) | 95.3599 MPGe | 95.3599 MPGe | +0 (+0.00 %) |
| bev-car WLTC, winter day (−7 °C, heating on) | HV Battery Pack — final SOC | 81.4262 % | 81.4262 % | +0 (+0.00 %) |
| bev-car WLTC, winter day (−7 °C, heating on) | HV Battery Pack — energy delivered | 6.2101 kWh | 6.2101 kWh | +0 (+0.00 %) |
| bev-car WLTC, winter day (−7 °C, heating on) | Consumption | 23.7626 kWh/100km | 23.7626 kWh/100km | +0 (+0.00 %) |
| bev-car WLTC, winter day (−7 °C, heating on) | Fuel-economy equivalent (MPGe, AC) | 75.7967 MPGe | 75.7967 MPGe | +0 (+0.00 %) |
| bev-car WLTC, hot day (35 °C, air-con on) | HV Battery Pack — final SOC | 83.951 % | 83.951 % | +0 (+0.00 %) |
| bev-car WLTC, hot day (35 °C, air-con on) | HV Battery Pack — energy delivered | 4.85376 kWh | 4.85376 kWh | +0 (+0.00 %) |
| bev-car WLTC, hot day (35 °C, air-con on) | Consumption | 16.7704 kWh/100km | 16.7704 kWh/100km | +0 (+0.00 %) |
| bev-car WLTC, hot day (35 °C, air-con on) | Fuel-economy equivalent (MPGe, AC) | 107.399 MPGe | 107.399 MPGe | +0 (+0.00 %) |
| fs-electric Acceleration 75 m | Time to 75 m | 3.75372 s | 3.75372 s | +0 (+0.00 %) |
| fs-electric Acceleration 75 m | Accumulator — final SOC | 98.8399 % | 98.8399 % | +0 (+0.00 %) |
| fs-electric Acceleration 75 m | Accumulator — energy delivered | 0.0867386 kWh | 0.0867386 kWh | +0 (+0.00 %) |
| fs-electric Autocross (flying lap) | Lap time | 58.4295 s | 58.4295 s | +1.914e-07 (+0.00 %) |
| fs-electric Autocross (flying lap) | Total time | 118.253 s | 118.253 s | -7.333e-08 (-0.00 %) |
| fs-electric Autocross (flying lap) | Energy per lap | 0.428802 kWh | 0.428802 kWh | +4.449e-10 (+0.00 %) |
| fs-electric Autocross (flying lap) | Accumulator — final SOC | 88.3536 % | 88.3536 % | -1.156e-08 (-0.00 %) |
| fs-electric Autocross (flying lap) | Accumulator — energy delivered | 0.943292 kWh | 0.943292 kWh | +7.706e-10 (+0.00 %) |
| fs-electric Autocross (flying lap) | Consumption | 43.8038 kWh/100km | 43.8038 kWh/100km | +4.546e-08 (+0.00 %) |
| fs-electric Autocross (flying lap) | Fuel-economy equivalent (MPGe, AC) | 41.1181 MPGe | 41.1181 MPGe | -4.267e-08 (-0.00 %) |
| fs-electric Endurance energy | Lap time | 62.6437 s | 62.6437 s | -3.091e-09 (-0.00 %) |
| fs-electric Endurance energy | Total time | 1442.2 s | 1442.2 s | -1.721e-07 (-0.00 %) |
| fs-electric Endurance energy | Energy per lap | 0.248757 kWh | 0.248757 kWh | +1.857e-10 (+0.00 %) |
| fs-electric Endurance energy | Accumulator — final SOC | 19.6581 % | 19.6581 % | -6.904e-08 (-0.00 %) |
| fs-electric Endurance energy | Accumulator — energy delivered | 6.36885 kWh | 6.36885 kWh | +3.916e-09 (+0.00 %) |
| fs-electric Endurance energy | Consumption | 25.4115 kWh/100km | 25.4115 kWh/100km | +1.897e-08 (+0.00 %) |
| fs-electric Endurance energy | Fuel-economy equivalent (MPGe, AC) | 70.8784 MPGe | 70.8784 MPGe | -5.29e-08 (-0.00 %) |
| hybrid-car EPA city (UDDS) | HV Battery — final SOC | 56.281 % | 56.281 % | +0 (+0.00 %) |
| hybrid-car EPA city (UDDS) | HV Battery — energy delivered | 0.788645 kWh | 0.788645 kWh | +0 (+0.00 %) |
| hybrid-car EPA city (UDDS) | Fuel consumption | 2.80866 l/100km | 2.80866 l/100km | +0 (+0.00 %) |
| hybrid-car EPA highway (HWFET) | HV Battery — final SOC | 58.8873 % | 58.8873 % | +0 (+0.00 %) |
| hybrid-car EPA highway (HWFET) | HV Battery — energy delivered | 0.429039 kWh | 0.429039 kWh | +0 (+0.00 %) |
| hybrid-car EPA highway (HWFET) | Fuel consumption | 3.22801 l/100km | 3.22801 l/100km | +0 (+0.00 %) |
| hybrid-car Mixed Cycle | HV Battery — final SOC | 51.9106 % | 51.9106 % | +0 (+0.00 %) |
| hybrid-car Mixed Cycle | HV Battery — energy delivered | 0.207155 kWh | 0.207155 kWh | +0 (+0.00 %) |
| hybrid-car Mixed Cycle | Fuel consumption | 2.86948 l/100km | 2.86948 l/100km | +0 (+0.00 %) |

## An E-Motor past its maximum fades to its drag

A running E-Motor driven past its maximum speed now fades its powered torque to its
drag over 0.3 % above it, where its latch goes off (engine/STATUS.md, "An E-Motor past
its maximum fades to its drag"). No stored run takes a motor past 94 % of its maximum,
so the cycle cases and the FS acceleration run are unchanged to the last digit, and so
is the engine's golden record. The FS laps (14 rows) move in late digits only: their
profile's searches probe points past the motor's maximum (610 in the autocross, 7 034
in the endurance, none on the fade, all past its top), where the running answer is now
its drag (it was 0); the next point is solved from there, and the searches converge to
their tolerance from elsewhere. Their speeds differ by at most 3.4e-7 m/s (the
searches' tolerance is 1e-6), every channel by at most 3.2e-6 of its size; the
endurance's lap time by 1.9e-8 s, its final SOC by 3.3e-6 points.

| Case | Figure | Before | After | Change |
|---|---|---|---|---|
| aero-bev EPA city (UDDS) | HV Battery Pack — final SOC | 87.9737 % | 87.9737 % | +0 (+0.00 %) |
| aero-bev EPA city (UDDS) | HV Battery Pack — energy delivered | 1.92569 kWh | 1.92569 kWh | +0 (+0.00 %) |
| aero-bev EPA city (UDDS) | Consumption | 9.5163 kWh/100km | 9.5163 kWh/100km | +0 (+0.00 %) |
| aero-bev EPA city (UDDS) | Fuel-economy equivalent (MPGe, AC) | 189.267 MPGe | 189.267 MPGe | +0 (+0.00 %) |
| aero-bev EPA highway (HWFET) | HV Battery Pack — final SOC | 86.7837 % | 86.7837 % | +0 (+0.00 %) |
| aero-bev EPA highway (HWFET) | HV Battery Pack — energy delivered | 2.08813 kWh | 2.08813 kWh | +0 (+0.00 %) |
| aero-bev EPA highway (HWFET) | Consumption | 11.0643 kWh/100km | 11.0643 kWh/100km | +0 (+0.00 %) |
| aero-bev EPA highway (HWFET) | Fuel-economy equivalent (MPGe, AC) | 162.787 MPGe | 162.787 MPGe | +0 (+0.00 %) |
| aero-bev WLTC Class 3b | HV Battery Pack — final SOC | 85.1105 % | 85.1105 % | +0 (+0.00 %) |
| aero-bev WLTC Class 3b | HV Battery Pack — energy delivered | 3.90915 kWh | 3.90915 kWh | +0 (+0.00 %) |
| aero-bev WLTC Class 3b | Consumption | 11.7854 kWh/100km | 11.7854 kWh/100km | +0 (+0.00 %) |
| aero-bev WLTC Class 3b | Fuel-economy equivalent (MPGe, AC) | 152.827 MPGe | 152.827 MPGe | +0 (+0.00 %) |
| bev-car City Cycle | HV Battery Pack — final SOC | 88.7648 % | 88.7648 % | +0 (+0.00 %) |
| bev-car City Cycle | HV Battery Pack — energy delivered | 0.880344 kWh | 0.880344 kWh | +0 (+0.00 %) |
| bev-car City Cycle | Consumption | 11.113 kWh/100km | 11.113 kWh/100km | +0 (+0.00 %) |
| bev-car City Cycle | Fuel-economy equivalent (MPGe, AC) | 162.073 MPGe | 162.073 MPGe | +0 (+0.00 %) |
| bev-car WLTC Class 3b | HV Battery Pack — final SOC | 84.9236 % | 84.9236 % | +0 (+0.00 %) |
| bev-car WLTC Class 3b | HV Battery Pack — energy delivered | 4.37127 kWh | 4.37127 kWh | +0 (+0.00 %) |
| bev-car WLTC Class 3b | Consumption | 14.0524 kWh/100km | 14.0524 kWh/100km | +0 (+0.00 %) |
| bev-car WLTC Class 3b | Fuel-economy equivalent (MPGe, AC) | 128.172 MPGe | 128.172 MPGe | +0 (+0.00 %) |
| bev-car WLTC, heating/air-con on | HV Battery Pack — final SOC | 83.1887 % | 83.1887 % | +0 (+0.00 %) |
| bev-car WLTC, heating/air-con on | HV Battery Pack — energy delivered | 5.25559 kWh | 5.25559 kWh | +0 (+0.00 %) |
| bev-car WLTC, heating/air-con on | Consumption | 18.8877 kWh/100km | 18.8877 kWh/100km | +0 (+0.00 %) |
| bev-car WLTC, heating/air-con on | Fuel-economy equivalent (MPGe, AC) | 95.3599 MPGe | 95.3599 MPGe | +0 (+0.00 %) |
| bev-car WLTC, winter day (−7 °C, heating on) | HV Battery Pack — final SOC | 81.4262 % | 81.4262 % | +0 (+0.00 %) |
| bev-car WLTC, winter day (−7 °C, heating on) | HV Battery Pack — energy delivered | 6.2101 kWh | 6.2101 kWh | +0 (+0.00 %) |
| bev-car WLTC, winter day (−7 °C, heating on) | Consumption | 23.7626 kWh/100km | 23.7626 kWh/100km | +0 (+0.00 %) |
| bev-car WLTC, winter day (−7 °C, heating on) | Fuel-economy equivalent (MPGe, AC) | 75.7967 MPGe | 75.7967 MPGe | +0 (+0.00 %) |
| bev-car WLTC, hot day (35 °C, air-con on) | HV Battery Pack — final SOC | 83.951 % | 83.951 % | +0 (+0.00 %) |
| bev-car WLTC, hot day (35 °C, air-con on) | HV Battery Pack — energy delivered | 4.85376 kWh | 4.85376 kWh | +0 (+0.00 %) |
| bev-car WLTC, hot day (35 °C, air-con on) | Consumption | 16.7704 kWh/100km | 16.7704 kWh/100km | +0 (+0.00 %) |
| bev-car WLTC, hot day (35 °C, air-con on) | Fuel-economy equivalent (MPGe, AC) | 107.399 MPGe | 107.399 MPGe | +0 (+0.00 %) |
| fs-electric Acceleration 75 m | Time to 75 m | 3.75372 s | 3.75372 s | +0 (+0.00 %) |
| fs-electric Acceleration 75 m | Accumulator — final SOC | 98.8399 % | 98.8399 % | +0 (+0.00 %) |
| fs-electric Acceleration 75 m | Accumulator — energy delivered | 0.0867386 kWh | 0.0867386 kWh | +0 (+0.00 %) |
| fs-electric Autocross (flying lap) | Lap time | 58.4295 s | 58.4295 s | +2.932e-09 (+0.00 %) |
| fs-electric Autocross (flying lap) | Total time | 118.253 s | 118.253 s | +1.111e-08 (+0.00 %) |
| fs-electric Autocross (flying lap) | Energy per lap | 0.428802 kWh | 0.428802 kWh | -1.18e-08 (-0.00 %) |
| fs-electric Autocross (flying lap) | Accumulator — final SOC | 88.3536 % | 88.3536 % | +1.761e-07 (+0.00 %) |
| fs-electric Autocross (flying lap) | Accumulator — energy delivered | 0.943292 kWh | 0.943292 kWh | -3.287e-08 (-0.00 %) |
| fs-electric Autocross (flying lap) | Consumption | 43.8038 kWh/100km | 43.8038 kWh/100km | -1.205e-06 (-0.00 %) |
| fs-electric Autocross (flying lap) | Fuel-economy equivalent (MPGe, AC) | 41.1181 MPGe | 41.1181 MPGe | +1.131e-06 (+0.00 %) |
| fs-electric Endurance energy | Lap time | 62.6437 s | 62.6437 s | +1.881e-08 (+0.00 %) |
| fs-electric Endurance energy | Total time | 1442.2 s | 1442.2 s | -2.423e-07 (-0.00 %) |
| fs-electric Endurance energy | Energy per lap | 0.248757 kWh | 0.248757 kWh | -9.083e-09 (-0.00 %) |
| fs-electric Endurance energy | Accumulator — final SOC | 19.6581 % | 19.6581 % | +3.272e-06 (+0.00 %) |
| fs-electric Endurance energy | Accumulator — energy delivered | 6.36885 kWh | 6.36885 kWh | -3.584e-07 (-0.00 %) |
| fs-electric Endurance energy | Consumption | 25.4115 kWh/100km | 25.4115 kWh/100km | -9.279e-07 (-0.00 %) |
| fs-electric Endurance energy | Fuel-economy equivalent (MPGe, AC) | 70.8784 MPGe | 70.8784 MPGe | +2.588e-06 (+0.00 %) |
| hybrid-car EPA city (UDDS) | HV Battery — final SOC | 56.281 % | 56.281 % | +0 (+0.00 %) |
| hybrid-car EPA city (UDDS) | HV Battery — energy delivered | 0.788645 kWh | 0.788645 kWh | +0 (+0.00 %) |
| hybrid-car EPA city (UDDS) | Fuel consumption | 2.80866 l/100km | 2.80866 l/100km | +0 (+0.00 %) |
| hybrid-car EPA highway (HWFET) | HV Battery — final SOC | 58.8873 % | 58.8873 % | +0 (+0.00 %) |
| hybrid-car EPA highway (HWFET) | HV Battery — energy delivered | 0.429039 kWh | 0.429039 kWh | +0 (+0.00 %) |
| hybrid-car EPA highway (HWFET) | Fuel consumption | 3.22801 l/100km | 3.22801 l/100km | +0 (+0.00 %) |
| hybrid-car Mixed Cycle | HV Battery — final SOC | 51.9106 % | 51.9106 % | +0 (+0.00 %) |
| hybrid-car Mixed Cycle | HV Battery — energy delivered | 0.207155 kWh | 0.207155 kWh | +0 (+0.00 %) |
| hybrid-car Mixed Cycle | Fuel consumption | 2.86948 l/100km | 2.86948 l/100km | +0 (+0.00 %) |

## A braking search stops at no deceleration

A lap's braking search (the most deceleration at a point) stepped toward
less braking by doubling, down to -60 m/s², and at a corner's entry, where
most of the grip goes sideways and the car can still brake only a little
(from no deceleration to about 1 m/s²: trail braking), it stepped over that
band and found nothing; the lap then coasted there. Below no deceleration no
braking search has an answer (not one on the FS laps), so the search now
stops there and finds the band's edge, a root between two answered probes
with a tyre at its grip (the autocross: 1,654 searches that found nothing
before, 268 after). Only the FS laps move, every other case is the same to
the last digit. The laps are faster by 1.2e-4 to 1.6e-4, braking where they
coasted into 15 corner entries a lap; the time limited by braking falls by
0.06 % (autocross) to 0.75 % (energy target), the energy per lap rises 4.7e-4
(autocross) and 8.1e-4 (endurance) with the faster laps; on the endurance the
battery ends 0.07 points lower and is held at its Output Power Limit 1.30 s
(0.19 %) longer over 23 laps, the energy target's lift-and-coast 0.8 s
longer. The times limited by cornering grip and traction are the same to
1e-9, and so is the autocross's power cap time.

| Case | Figure | Before | After | Change |
|---|---|---|---|---|
| aero-bev EPA city (UDDS) | HV Battery Pack — final SOC | 87.9737 % | 87.9737 % | +0 (+0.00 %) |
| aero-bev EPA city (UDDS) | HV Battery Pack — energy delivered | 1.92569 kWh | 1.92569 kWh | +0 (+0.00 %) |
| aero-bev EPA city (UDDS) | Consumption | 9.5163 kWh/100km | 9.5163 kWh/100km | +0 (+0.00 %) |
| aero-bev EPA city (UDDS) | Fuel-economy equivalent (MPGe, AC) | 189.267 MPGe | 189.267 MPGe | +0 (+0.00 %) |
| aero-bev EPA highway (HWFET) | HV Battery Pack — final SOC | 86.7837 % | 86.7837 % | +0 (+0.00 %) |
| aero-bev EPA highway (HWFET) | HV Battery Pack — energy delivered | 2.08813 kWh | 2.08813 kWh | +0 (+0.00 %) |
| aero-bev EPA highway (HWFET) | Consumption | 11.0643 kWh/100km | 11.0643 kWh/100km | +0 (+0.00 %) |
| aero-bev EPA highway (HWFET) | Fuel-economy equivalent (MPGe, AC) | 162.787 MPGe | 162.787 MPGe | +0 (+0.00 %) |
| aero-bev WLTC Class 3b | HV Battery Pack — final SOC | 85.1105 % | 85.1105 % | +0 (+0.00 %) |
| aero-bev WLTC Class 3b | HV Battery Pack — energy delivered | 3.90915 kWh | 3.90915 kWh | +0 (+0.00 %) |
| aero-bev WLTC Class 3b | Consumption | 11.7854 kWh/100km | 11.7854 kWh/100km | +0 (+0.00 %) |
| aero-bev WLTC Class 3b | Fuel-economy equivalent (MPGe, AC) | 152.827 MPGe | 152.827 MPGe | +0 (+0.00 %) |
| bev-car City Cycle | HV Battery Pack — final SOC | 88.7648 % | 88.7648 % | +0 (+0.00 %) |
| bev-car City Cycle | HV Battery Pack — energy delivered | 0.880344 kWh | 0.880344 kWh | +0 (+0.00 %) |
| bev-car City Cycle | Consumption | 11.113 kWh/100km | 11.113 kWh/100km | +0 (+0.00 %) |
| bev-car City Cycle | Fuel-economy equivalent (MPGe, AC) | 162.073 MPGe | 162.073 MPGe | +0 (+0.00 %) |
| bev-car WLTC Class 3b | HV Battery Pack — final SOC | 84.9236 % | 84.9236 % | +0 (+0.00 %) |
| bev-car WLTC Class 3b | HV Battery Pack — energy delivered | 4.37127 kWh | 4.37127 kWh | +0 (+0.00 %) |
| bev-car WLTC Class 3b | Consumption | 14.0524 kWh/100km | 14.0524 kWh/100km | +0 (+0.00 %) |
| bev-car WLTC Class 3b | Fuel-economy equivalent (MPGe, AC) | 128.172 MPGe | 128.172 MPGe | +0 (+0.00 %) |
| bev-car WLTC, heating/air-con on | HV Battery Pack — final SOC | 83.1887 % | 83.1887 % | +0 (+0.00 %) |
| bev-car WLTC, heating/air-con on | HV Battery Pack — energy delivered | 5.25559 kWh | 5.25559 kWh | +0 (+0.00 %) |
| bev-car WLTC, heating/air-con on | Consumption | 18.8877 kWh/100km | 18.8877 kWh/100km | +0 (+0.00 %) |
| bev-car WLTC, heating/air-con on | Fuel-economy equivalent (MPGe, AC) | 95.3599 MPGe | 95.3599 MPGe | +0 (+0.00 %) |
| bev-car WLTC, winter day (−7 °C, heating on) | HV Battery Pack — final SOC | 81.4262 % | 81.4262 % | +0 (+0.00 %) |
| bev-car WLTC, winter day (−7 °C, heating on) | HV Battery Pack — energy delivered | 6.2101 kWh | 6.2101 kWh | +0 (+0.00 %) |
| bev-car WLTC, winter day (−7 °C, heating on) | Consumption | 23.7626 kWh/100km | 23.7626 kWh/100km | +0 (+0.00 %) |
| bev-car WLTC, winter day (−7 °C, heating on) | Fuel-economy equivalent (MPGe, AC) | 75.7967 MPGe | 75.7967 MPGe | +0 (+0.00 %) |
| bev-car WLTC, hot day (35 °C, air-con on) | HV Battery Pack — final SOC | 83.951 % | 83.951 % | +0 (+0.00 %) |
| bev-car WLTC, hot day (35 °C, air-con on) | HV Battery Pack — energy delivered | 4.85376 kWh | 4.85376 kWh | +0 (+0.00 %) |
| bev-car WLTC, hot day (35 °C, air-con on) | Consumption | 16.7704 kWh/100km | 16.7704 kWh/100km | +0 (+0.00 %) |
| bev-car WLTC, hot day (35 °C, air-con on) | Fuel-economy equivalent (MPGe, AC) | 107.399 MPGe | 107.399 MPGe | +0 (+0.00 %) |
| fs-electric Acceleration 75 m | Time to 75 m | 3.75372 s | 3.75372 s | +0 (+0.00 %) |
| fs-electric Acceleration 75 m | Accumulator — final SOC | 98.8399 % | 98.8399 % | +0 (+0.00 %) |
| fs-electric Acceleration 75 m | Accumulator — energy delivered | 0.0867386 kWh | 0.0867386 kWh | +0 (+0.00 %) |
| fs-electric Autocross (flying lap) | Lap time | 58.4295 s | 58.42 s | -0.009436 (-0.02 %) |
| fs-electric Autocross (flying lap) | Total time | 118.253 s | 118.234 s | -0.01871 (-0.02 %) |
| fs-electric Autocross (flying lap) | Energy per lap | 0.428802 kWh | 0.429002 kWh | +0.0002009 (+0.05 %) |
| fs-electric Autocross (flying lap) | Accumulator — final SOC | 88.3536 % | 88.3482 % | -0.005397 (-0.01 %) |
| fs-electric Autocross (flying lap) | Accumulator — energy delivered | 0.943292 kWh | 0.94372 kWh | +0.0004279 (+0.05 %) |
| fs-electric Autocross (flying lap) | Consumption | 43.8038 kWh/100km | 43.8243 kWh/100km | +0.02052 (+0.05 %) |
| fs-electric Autocross (flying lap) | Fuel-economy equivalent (MPGe, AC) | 41.1181 MPGe | 41.0988 MPGe | -0.01925 (-0.05 %) |
| fs-electric Endurance energy | Lap time | 62.6437 s | 62.636 s | -0.007642 (-0.01 %) |
| fs-electric Endurance energy | Total time | 1442.2 s | 1442.03 s | -0.1759 (-0.01 %) |
| fs-electric Endurance energy | Energy per lap | 0.248757 kWh | 0.248957 kWh | +0.0002004 (+0.08 %) |
| fs-electric Endurance energy | Accumulator — final SOC | 19.6581 % | 19.5881 % | -0.06999 (-0.36 %) |
| fs-electric Endurance energy | Accumulator — energy delivered | 6.36885 kWh | 6.3729 kWh | +0.004047 (+0.06 %) |
| fs-electric Endurance energy | Consumption | 25.4115 kWh/100km | 25.432 kWh/100km | +0.02047 (+0.08 %) |
| fs-electric Endurance energy | Fuel-economy equivalent (MPGe, AC) | 70.8784 MPGe | 70.8213 MPGe | -0.05706 (-0.08 %) |
| hybrid-car EPA city (UDDS) | HV Battery — final SOC | 56.281 % | 56.281 % | +0 (+0.00 %) |
| hybrid-car EPA city (UDDS) | HV Battery — energy delivered | 0.788645 kWh | 0.788645 kWh | +0 (+0.00 %) |
| hybrid-car EPA city (UDDS) | Fuel consumption | 2.80866 l/100km | 2.80866 l/100km | +0 (+0.00 %) |
| hybrid-car EPA highway (HWFET) | HV Battery — final SOC | 58.8873 % | 58.8873 % | +0 (+0.00 %) |
| hybrid-car EPA highway (HWFET) | HV Battery — energy delivered | 0.429039 kWh | 0.429039 kWh | +0 (+0.00 %) |
| hybrid-car EPA highway (HWFET) | Fuel consumption | 3.22801 l/100km | 3.22801 l/100km | +0 (+0.00 %) |
| hybrid-car Mixed Cycle | HV Battery — final SOC | 51.9106 % | 51.9106 % | +0 (+0.00 %) |
| hybrid-car Mixed Cycle | HV Battery — energy delivered | 0.207155 kWh | 0.207155 kWh | +0 (+0.00 %) |
| hybrid-car Mixed Cycle | Fuel consumption | 2.86948 l/100km | 2.86948 l/100km | +0 (+0.00 %) |

## A short stored run keeps its shape: at least 600 points per run

The stored runs kept their comparison signals every second, so FS Electric's
4 s Acceleration 75 m run had 5 points and its Discharge Power seemed to climb
over 1 s, where it climbs in 0.22 s (app pass 2, defect 5). A run now keeps a
point every second or every 1/600 of its length, whichever is shorter (the
run's own points where it records less often): the sprint keeps its 401 points
(every 0.01 s), the autocross 600 instead of 120. Runs of 600 s or more keep
exactly the points they had. No figure moves; only the files' creation lines
change, and fs-electric.json grows from 177 to 261 kB.

| Case | Figure | Before | After | Change |
|---|---|---|---|---|
| aero-bev EPA city (UDDS) | HV Battery Pack — final SOC | 87.9737 % | 87.9737 % | +0 (+0.00 %) |
| aero-bev EPA city (UDDS) | HV Battery Pack — energy delivered | 1.92569 kWh | 1.92569 kWh | +0 (+0.00 %) |
| aero-bev EPA city (UDDS) | Consumption | 9.5163 kWh/100km | 9.5163 kWh/100km | +0 (+0.00 %) |
| aero-bev EPA city (UDDS) | Fuel-economy equivalent (MPGe, AC) | 189.267 MPGe | 189.267 MPGe | +0 (+0.00 %) |
| aero-bev EPA highway (HWFET) | HV Battery Pack — final SOC | 86.7837 % | 86.7837 % | +0 (+0.00 %) |
| aero-bev EPA highway (HWFET) | HV Battery Pack — energy delivered | 2.08813 kWh | 2.08813 kWh | +0 (+0.00 %) |
| aero-bev EPA highway (HWFET) | Consumption | 11.0643 kWh/100km | 11.0643 kWh/100km | +0 (+0.00 %) |
| aero-bev EPA highway (HWFET) | Fuel-economy equivalent (MPGe, AC) | 162.787 MPGe | 162.787 MPGe | +0 (+0.00 %) |
| aero-bev WLTC Class 3b | HV Battery Pack — final SOC | 85.1105 % | 85.1105 % | +0 (+0.00 %) |
| aero-bev WLTC Class 3b | HV Battery Pack — energy delivered | 3.90915 kWh | 3.90915 kWh | +0 (+0.00 %) |
| aero-bev WLTC Class 3b | Consumption | 11.7854 kWh/100km | 11.7854 kWh/100km | +0 (+0.00 %) |
| aero-bev WLTC Class 3b | Fuel-economy equivalent (MPGe, AC) | 152.827 MPGe | 152.827 MPGe | +0 (+0.00 %) |
| bev-car City Cycle | HV Battery Pack — final SOC | 88.7648 % | 88.7648 % | +0 (+0.00 %) |
| bev-car City Cycle | HV Battery Pack — energy delivered | 0.880344 kWh | 0.880344 kWh | +0 (+0.00 %) |
| bev-car City Cycle | Consumption | 11.113 kWh/100km | 11.113 kWh/100km | +0 (+0.00 %) |
| bev-car City Cycle | Fuel-economy equivalent (MPGe, AC) | 162.073 MPGe | 162.073 MPGe | +0 (+0.00 %) |
| bev-car WLTC Class 3b | HV Battery Pack — final SOC | 84.9236 % | 84.9236 % | +0 (+0.00 %) |
| bev-car WLTC Class 3b | HV Battery Pack — energy delivered | 4.37127 kWh | 4.37127 kWh | +0 (+0.00 %) |
| bev-car WLTC Class 3b | Consumption | 14.0524 kWh/100km | 14.0524 kWh/100km | +0 (+0.00 %) |
| bev-car WLTC Class 3b | Fuel-economy equivalent (MPGe, AC) | 128.172 MPGe | 128.172 MPGe | +0 (+0.00 %) |
| bev-car WLTC, heating/air-con on | HV Battery Pack — final SOC | 83.1887 % | 83.1887 % | +0 (+0.00 %) |
| bev-car WLTC, heating/air-con on | HV Battery Pack — energy delivered | 5.25559 kWh | 5.25559 kWh | +0 (+0.00 %) |
| bev-car WLTC, heating/air-con on | Consumption | 18.8877 kWh/100km | 18.8877 kWh/100km | +0 (+0.00 %) |
| bev-car WLTC, heating/air-con on | Fuel-economy equivalent (MPGe, AC) | 95.3599 MPGe | 95.3599 MPGe | +0 (+0.00 %) |
| bev-car WLTC, winter day (−7 °C, heating on) | HV Battery Pack — final SOC | 81.4262 % | 81.4262 % | +0 (+0.00 %) |
| bev-car WLTC, winter day (−7 °C, heating on) | HV Battery Pack — energy delivered | 6.2101 kWh | 6.2101 kWh | +0 (+0.00 %) |
| bev-car WLTC, winter day (−7 °C, heating on) | Consumption | 23.7626 kWh/100km | 23.7626 kWh/100km | +0 (+0.00 %) |
| bev-car WLTC, winter day (−7 °C, heating on) | Fuel-economy equivalent (MPGe, AC) | 75.7967 MPGe | 75.7967 MPGe | +0 (+0.00 %) |
| bev-car WLTC, hot day (35 °C, air-con on) | HV Battery Pack — final SOC | 83.951 % | 83.951 % | +0 (+0.00 %) |
| bev-car WLTC, hot day (35 °C, air-con on) | HV Battery Pack — energy delivered | 4.85376 kWh | 4.85376 kWh | +0 (+0.00 %) |
| bev-car WLTC, hot day (35 °C, air-con on) | Consumption | 16.7704 kWh/100km | 16.7704 kWh/100km | +0 (+0.00 %) |
| bev-car WLTC, hot day (35 °C, air-con on) | Fuel-economy equivalent (MPGe, AC) | 107.399 MPGe | 107.399 MPGe | +0 (+0.00 %) |
| fs-electric Acceleration 75 m | Time to 75 m | 3.75372 s | 3.75372 s | +0 (+0.00 %) |
| fs-electric Acceleration 75 m | Accumulator — final SOC | 98.8399 % | 98.8399 % | +0 (+0.00 %) |
| fs-electric Acceleration 75 m | Accumulator — energy delivered | 0.0867386 kWh | 0.0867386 kWh | +0 (+0.00 %) |
| fs-electric Autocross (flying lap) | Lap time | 58.42 s | 58.42 s | +0 (+0.00 %) |
| fs-electric Autocross (flying lap) | Total time | 118.234 s | 118.234 s | +0 (+0.00 %) |
| fs-electric Autocross (flying lap) | Energy per lap | 0.429002 kWh | 0.429002 kWh | +0 (+0.00 %) |
| fs-electric Autocross (flying lap) | Accumulator — final SOC | 88.3482 % | 88.3482 % | +0 (+0.00 %) |
| fs-electric Autocross (flying lap) | Accumulator — energy delivered | 0.94372 kWh | 0.94372 kWh | +0 (+0.00 %) |
| fs-electric Autocross (flying lap) | Consumption | 43.8243 kWh/100km | 43.8243 kWh/100km | +0 (+0.00 %) |
| fs-electric Autocross (flying lap) | Fuel-economy equivalent (MPGe, AC) | 41.0988 MPGe | 41.0988 MPGe | +0 (+0.00 %) |
| fs-electric Endurance energy | Lap time | 62.636 s | 62.636 s | +0 (+0.00 %) |
| fs-electric Endurance energy | Total time | 1442.03 s | 1442.03 s | +0 (+0.00 %) |
| fs-electric Endurance energy | Energy per lap | 0.248957 kWh | 0.248957 kWh | +0 (+0.00 %) |
| fs-electric Endurance energy | Accumulator — final SOC | 19.5881 % | 19.5881 % | +0 (+0.00 %) |
| fs-electric Endurance energy | Accumulator — energy delivered | 6.3729 kWh | 6.3729 kWh | +0 (+0.00 %) |
| fs-electric Endurance energy | Consumption | 25.432 kWh/100km | 25.432 kWh/100km | +0 (+0.00 %) |
| fs-electric Endurance energy | Fuel-economy equivalent (MPGe, AC) | 70.8213 MPGe | 70.8213 MPGe | +0 (+0.00 %) |
| hybrid-car EPA city (UDDS) | HV Battery — final SOC | 56.281 % | 56.281 % | +0 (+0.00 %) |
| hybrid-car EPA city (UDDS) | HV Battery — energy delivered | 0.788645 kWh | 0.788645 kWh | +0 (+0.00 %) |
| hybrid-car EPA city (UDDS) | Fuel consumption | 2.80866 l/100km | 2.80866 l/100km | +0 (+0.00 %) |
| hybrid-car EPA highway (HWFET) | HV Battery — final SOC | 58.8873 % | 58.8873 % | +0 (+0.00 %) |
| hybrid-car EPA highway (HWFET) | HV Battery — energy delivered | 0.429039 kWh | 0.429039 kWh | +0 (+0.00 %) |
| hybrid-car EPA highway (HWFET) | Fuel consumption | 3.22801 l/100km | 3.22801 l/100km | +0 (+0.00 %) |
| hybrid-car Mixed Cycle | HV Battery — final SOC | 51.9106 % | 51.9106 % | +0 (+0.00 %) |
| hybrid-car Mixed Cycle | HV Battery — energy delivered | 0.207155 kWh | 0.207155 kWh | +0 (+0.00 %) |
| hybrid-car Mixed Cycle | Fuel consumption | 2.86948 l/100km | 2.86948 l/100km | +0 (+0.00 %) |
