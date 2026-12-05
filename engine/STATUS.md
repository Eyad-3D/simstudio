# New engine: status of the work packages (15 October 2026)

*Since 17 November 2026 the new engine is the app's engine, with no fall-back
to today's: the section "The switch-over" says what was done, what is
refused and what is open; step 4 (speed) follows it, then three defects
its acceptance found and the battery's window at its SOC limits (20
November 2026). The sections before
it are dated records; where they say the new engine is opt-in, not in
the installer, or that a case
falls back to today's engine or is refused with `NEW-CASE-KIND`,
`NEW-SAMPLED`, `NEW-LIVE-ERROR-AXIS`, `NEW-LIVE-PID` or `NEW-LIVE-RESTART`,
that was the state at their date.*

The six packages of DESIGN.md §16 are built on their own branches and
merged as they finish. On 15 October 2026 all six were merged together
(each package's latest round): every engine test passes (386), the
golden comparison is unchanged (199 of 201 figures, 984 of 1038 channels,
books closed to 1.5e-9), and the packages' meeting points were fixed
(a table's derivative from WP2 declined by WP3's compiled books, and
forwarded by WP6's `Started`). CI is green on the merged tree, Windows
included, from dd8feb0 (run 38840409543). A review of the merge (16
October) confirmed 38 findings; fixed so far: the prepared-model cache
(it reused a state choice made at other parameter values; it now keys on
every input), the start check of table derivatives, the interpolant's
first derivatives at a NaN argument, and the stale statements in this
file and DESIGN.md; then the native Script runner and the Python module
(the app's own runner as the reference, as the app calls it; every call
bounded in time, memory and stack depth; what cannot match is left to
Python; three rounds of adversarial checks) and fast mode, which refuses
a model whose sampled blocks have no hosts; then fast mode's mode switches
at a trace's samples and a block's ticks (input events, with the solver
work, 20 October), with the independent check's fixes (every bundled
cycle on both battery-electric cars, strict `when`s, a mode set from zero
settling those on it, the standing inverter, an emptied battery flagged).
The app's new-engine path returns today's whole result, made by
today's own code from the run's evidence (step 2's evidence part, 29
October); its live runs, a study's Stop, a run's progress and live edits
go through one control of the engine's run (step 2's item 4, 31 October:
the stream the result's values to the bit, a live edit an event at the
next output point, one the path's checks after the run would read as at
its start taken on the next run with a coded note, a replay from the
run's snapshot bit for bit); FMU parts run on the path through today's
FMPy worker, stepped at their communication points as FMPy and fmusim
step them, text components are read from the file a part names, and a
case in quick mode runs on fast mode, its totals only, with today's checks
of the Ambient and of the tables it read past their data (one that ends at
a distance or a lap count runs in full: QUICK-END; a table axis set to
Error read past its data stops fast mode as a full run, FAST-TABLE-ERROR,
and the case runs in full with QUICK-FAILED) (step 2's item 5,
1 November). Every table read in the engine's part equations has a rule
on the path of where today's engine books that table (5 November: the
reads `lightsim_engine.table_sites` lists, in every configuration, a test
holding the rules to them; the engine's reads at a run's points from the
model itself, `run.table_reads`): a table it reads only in one branch of
its part (an E-Motor's drag table while unpowered, an engine's fuel map
while fired), or at another point (a Fuel Cell Stack's curve at its
current, not at its Maximum Current; a drag table that reaches the maximum
speed, at that speed above it), is judged for the time today's read is
past the data on the run's 0.1 s trace (in quick mode the share of its
points once a second; a time there too near what the run allows to tell
runs in full, QUICK-TABLE-TIME), and not at all when there is none, nor
for a part today's engine leaves out (a battery or stack on no bus, a
motor or engine in no driveline); a PID or Lookup block with a Sample
Time longer than today's solver step runs on today's engine (NEW-SAMPLED,
QUICK-SAMPLED), a run with a view (it cannot start again on today's
engine once it has shown points) goes there before it starts where it
could stop where today's does not: such a table with an axis on Error
short of what its part reaches (NEW-LIVE-ERROR-AXIS, decided without a
run), a PID the engine runs at every step (NEW-LIVE-PID), a run it stops after points with no Stop or edit read starts again on today's engine, the view told (NEW-LIVE-RESTART), and a run whose supply held an E-Motor back stops where
its loss map's torque axis on Error does not reach 0 N·m, as today's (the
mismatch sweep, 6 November: benchmarks/back_to_back/sweep.py); a Lookup's table is judged under today's name for it, its Table 1D
or 2D. The engine watches a table at the edges of its own data (padded only
past an end its argument never reaches), and at each event too, so a
read an event moves past the data at once (a hybrid's control unit
setting its E-Motor's torque at a tick) is booked or stops the run as
today's; a table of one point is a
constant and float noise at an edge is inside, as today's; a table whose
sheets cover different ranges (any number of axes) is watched at the
range of the sheets each read uses, not today's narrowest. Script blocks run
on the path on the engine's own runner (lsim-script) when their code is in
its subset, and in today's worker otherwise, the run started again with a
script that leaves the subset part-way: the owner's choice of 3 December
2026 (B + D, `docs/SCRIPT-RUNNER-DECISION.md`: the threat model, 5.4
million random scripts on the native runner and CPython 3.11 with no
divergence left, the unsafe code the runner pulls in). That worker runs in
step 6's AppContainer on Windows in every run, and an AI agent's or a
command-line run holds it and FMU parts to step 6's OS sandbox with no
approval, or is refused (merged 10 November 2026). The
shared types in `lsim-ir` are unified (`engine/ir-unify`, DESIGN.md
§5.8); every package builds on them.

Build setup for every package: its own target directory, and
`CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=line-tables-only
CARGO_PROFILE_TEST_DEBUG=line-tables-only`, `cargo -j 2`. A target
directory shared between worktrees mixes their workspace crates silently.

Target platform: Windows x86-64 only for now (the owner's decision, 10
October 2026); macOS and Linux may come later. Development and most tests
also run on Linux, but only Windows CI proves what ships.

## Package by package

| Package | Branch | State | Next |
|---|---|---|---|
| WP1 language, units | `wp1/language` (merged) | Done: parser and printer with plain errors and units checked at parse time; Base Modelica import (13 models match exact answers); 70 malformed inputs; round trip of the library, of every vehicle block in every combination of its on/off switches and in fast mode's inverse variants (376 builds, 248 distinct definitions) and of every definition the example projects import; `engine/docs/text-format.md`, every example of it run and checked against the numbers it states; unified shared types. The gear change in the text format (`lsim-lib/text/gear_change.mo`): the library's shifting gear as text runs bit for bit as the model built in Rust (momentum through the shift kept exactly, its 2797.77 J loss to 4e-14, booked to the gearbox); the same shift written with `reinit` matches to 8e-16, its loss the event's, not the gearbox's; `reinit` of a port's across quantity or a part's variable now reads; `stateSelect` read from the text format and Base Modelica (`StateSelect.never` … `.always`, anything else refused with a span) and printed back (the solver work, 21 October) | The app and Python do not read text components yet (WP6); a model with no state runs since WP4's eleventh round (`Examples.Divider` in the guide) |
| WP2 preparation | `wp2/prep` (merged) | Done: index-2/3 models match exact answers to 1e-9 or better; tearing matches the brute-force minimum on 8 loops; 10⁵-equation networks prepare in 0.49–0.69 s; a test model per fault code; inverse models of stand-ins of the example cars; `reinit` as a when-assignment to a state's jump part (gear change exact to 2e-14, its loss booked to 4e-14); a start value carried from an alias to its representative (`wp4/solver`); index reduction through tables (1-D and 2-D, monotone cubic, bicubic and linear): a table read differentiates into reads of its partial derivatives, the interpolant's own (one implementation, moved to `lsim-ir`, for the interpreter, preparation, the generated code and the solver; the compiled code bitwise the interpreter), where a derivative jumps the cell the argument lies in, a table differentiated more often than it is smooth refused (`INDEX-TABLE-NOT-SMOOTH`), a table read along time whose read derivative jumps at its breakpoints stopped just before each and the integrator restarted there; index-2 models through tables match closed forms or quadrature to 1e-10 or better (a capacitor's current to 4e-16), index-3 pendulums whose length follows a 1-D or 2-D table match an independent integration to 1e-8 (their length held to 2e-10), the library's and the vehicle library's table blocks in constraints to 5e-11; the choice of states carried with the prepared model (`state_sets`, for the run to watch), `stateSelect` leading its pivots' preference (the solver work, 21 October; WP4's thirteenth round); the choice made again at a point of a run, by the same pivoting there (`prepare_choosing`, 23 October; WP4's fourteenth round); a table read at a state held in its cells by default wherever the read jumps, on either form (a linear table's slope, a clamped cubic's at its data's edges, a cubic's second derivative, a 2-D read's slopes; on the explicit form released where its jumps are within the tolerance, 1-D, or its crossings come too often, 1-D or 2-D; on the implicit form, where stepped over the runs stopped at a breakpoint, never released), the same reads in every choice of states of a model whose states a run chooses again, a read that only kinks stepped over (`TableCells::Auto`, `lsim_prep::hold`; WP4's fifteenth round and its six fix rounds, measured against exact answers) | A table given data after the build that its held read no longer suits (a linear table's data swapped for a monotone cubic's; a cubic held at its edges given linear data, or data not held there) is refused at the run's start: such a model must be built again. Found by the review of A3 (check 1), before it: a pendulum in x and y (index 3) with any table read at a varying argument in its equations (a drag `D(vx)`, `D(x)`, `D(time)`) is refused at preparation (`STATE-SELECT-SINGULAR`: the constraints singular for every choice of states), though the same function as an `if` expression runs (13 switches) and a read at a parameter runs; found by its second check: the bead on a wire `y = r(x)` with its wire written as `if` branches of the same cubic pieces is refused so too (the table form runs): both for the state selection's owner |
| WP3 code generation | `wp3/codegen` (merged) | Done: one lowering into machine code or a tape (bitwise the same); coloured sparse Jacobians; Steffen 1-D and monotone bicubic 2-D tables (C¹, monotone where the data are); compiled modes, guards, `when`; the initialisation on tapes; condition kernels bitwise the interpreter (the golden comparison byte-identical with them on and off); 10 000 random expressions against the interpreter, every Jacobian against differences, the `when` semantics pinned; the cars compile in 23–32 ms of one thread, 10⁴ equations ready in 42–48 ms (tiered: tapes while the machine code compiles); the ISA's own calling convention everywhere (Windows x64 checked by cross-compiling); machine code not cached (measured: saves 9–16 ms a build); the per-call costs below those at the start (residual 513–560 ns against 565); after the review: machine code freed on drop, background compiles cancelled with their models and reporting how they end, tapes where executable memory is refused, the default floating-point environment for compiling and running, the same bits with and without FMA; one mathematical library, the engine's own (`lsim-math`: CORE-MATH's correctly rounded functions, vendored and built for CPUs with and without FMA, clang-cl on Windows), for every library call of the interpreter, the generated code, the tapes, the kernels, the books and SUNDIALS' own C code, so results are the same on every platform and CPU and the interval code's widening of library results (now one ulp) is a proof; clippy and a source test keep the platform's maths out; Windows CI green with it on the branch (DESIGN.md 7.1; the merged tree from dd8feb0); after the review: the vendored CORE-MATH patched (no `exit` on an unexpected case, no 32-bit `long` on Windows: every reference correctly rounded compiled with clang-cl's semantics) and its files hashed, the environment's C flags ignored and options that break correct rounding refused, the library checked on hard cases at its first call; the energy books' integrands compiled (tape at once, machine code on another thread, kept per spec), bitwise the interpreter (every example project's books, random books, edge cases with signed zeros, infinities and NaNs; golden comparison byte-identical with them on and off and with the code before): the BEV WLTC run 22.41 → 18.76 billion instructions, 4.4 → 3.4 s (about 410× → 525× real time, same machine); a step on which every condition's certificate holds cleared in one pass (the check 773 → 674 million instructions, the same counters) | The check is 3.6 % of the (now cheaper) BEV WLTC run's instructions, not 3 %: its floor without changing what it checks is about 3.5 % (DESIGN.md, WP3); diffsol (the cross-check backend) still calls the C runtime's `pow` and `cbrt` in its step control, so diffsol runs remain CPU- and platform-dependent (patched copies of diffsol, diffsol-nl and diffsol-la would fix it, DESIGN.md 7.1); the Script blocks' Python still computes with the C runtime's maths |
| WP4 solver | `wp4/solver` (merged) | Done: SUNDIALS built with only a C compiler (Linux); SUNDIALS and diffsol backends agree within 4.2·rtol; faer sparse LU; events, initialisation, energy books, accuracy check, sweeps (3.44–4.09× on 4 cores). Second round: the run-loop fixes from WP5's golden comparison, exact time events, cheap restarts, the impulse projection that keeps the momentum at a gear shift (DESIGN.md 8.2). Third round, from the review: the projection only at declared engagements, in two physical stages with exact derivatives; event iteration after it; light restarts opt-in; time crossings re-armed, set to now or at a root's instant; strict `when` conditions; alias start conflicts told. Fourth round: tyres pass no impulse (their slip after a shift integrated, checked against a fully resolved two-axle car); links judged after the rigid stage; cascades of engagements projected to their end or stopped with a named event storm. Fifth round: the energy books' stored-energy rates exact (closure back to round-off), tables read along time stop the integrator at their breakpoints, both sides of an event at an output time recorded. Sixth round: blocks ticking at one instant tick in one event; the books read the model's tables; conditions on explicit functions of time found ahead and reached exactly (the rest warned about); left limits of the changed channels only. Seventh round: iteration variables solved again between the ticks of one instant; mixed conditions checked along every step's dense output; integer powers enclosed with a proven bound, the platform's libm tested; no run without the tables it reads; books without error control flagged. Eighth round: the driving cycle's conditions checked too, most steps cleared by a certificate (a window and a box of the states) and the rest along the dense output; 2-D tables enclosed by their cells; conditions moved only by `noEvent` comparisons left to root finding. Ninth round: Adams' order capped at 7; the mixed conditions checked on the integrator's own dense-output polynomial, bounded rigorously over each step on SUNDIALS (on diffsol up to an estimated round-off; no fitted polynomial, no sampled certificate check); the tables' breakpoints taken from the data the model interpolates (a compiled model's tables swapped after preparation); every table the run reads outside the compiled code checked at its start, and a warning where a model gives a table's values but not its breakpoints; a benchmark of the check's share of the run (`scan_share`); an automatic switch from Adams to BDF made before the next step, so the step that asked for it keeps its dense output (outputs, block ticks, books and the check inside it read it). Tenth round: an idle 10 ms block's tick made cheap (inputs read ahead across the step, bit for bit: the dense output across the ticks, a computed input's chain as a flat tape; idle ticks in a row, nothing allocated): 2.0 / 3.9 / 4.4 % of the 21-state run (discrete / state / computed input; from 13.0 / 16.9 / 25.0 %, and 19.5 % in the earlier measurement), under 3 % of the 101-state one; the recorder's channels each given their own storage (fewer page faults in sweeps); the Windows build and every engine test on MSVC proven by CI; the golden comparison the same to the last digit. Eleventh round (solver fundamentals, 16 October): a model with no state and no equation solved by iteration runs (an integrator of nothing but the books: outputs exact, its events where they are, its books to 1e-15; it stopped at its start before; one with such an equation runs on IDA, its outputs to the tolerance); IDAS decides an order decrease on the states' and the books' errors together (the vendored copy patched: a spin-up whose states are exactly linear took 6 406 / 63 715 / 636 288 steps at 1e-6 / 1e-8 / 1e-10 at order 1, the books 0.26·√rtol off; now 96 / 116 / 184 steps, the books 2e-10 / 1e-12 / 2e-14 off); where IDA's error test fails ten times at a kink the history cannot cross, IDA restarts there and goes on (CVODE, which stops at its seventh failure, lowering its order by one at each from the fourth and reloading its history only at order 1, out of its reach from order 4 or more, crosses such a kink alone and is not restarted since 24 October) (a gear whose torque starts a ramp at a table's breakpoint stopped with IDA's flag -3, now exact to 1e-15; the BEV's city cycle at 1e-9 likewise), and ten steps in a row that no longer move the time stop the run, naming the variable with the largest local error (at a jump without an event they went on without end); with the order fix the golden comparison moves by about the tolerance, every figure and channel on its side of its band (199 of 201, 984 of 1038; at most 0.16 × band), the books closed to 6.6e-10, no case slower. The outside judge (`engine/judge`, DESIGN.md §15: the Bari IVP Test Set's Andrews mechanism, car axis and Akzo Nobel problem against their published references, the IFToMM planar pendulum and multiple four-bar, the pendulum's closed form swinging and looping, the Reference FMUs' Stair and BouncingBall, SUNDIALS' own IDAS examples with quadratures, OpenModelica on the same models; rtol 1e-4 … 1e-10) judged the round: a model with no state (Stair) to the last digit (it failed at its start before); the IDAS patch reproduces none of LLNL's example outputs, which upstream 7.9.0 reproduces to the last digit (7.1.1 too, but for the slider-crank's quadrature in its 12th digit), because it changes more than the zero case: the quadratures come out closer to independent references (7.8e-7 off instead of 2.8e-6, 1.0e-10 instead of 2.5e-9), the steps 22 % fewer to 45 % more (for the same steps, on Akzo Nobel, 20 and 36 times as accurate at rtol 1e-6 and 1e-8, 1.1 and 1.6 times less at 1e-5 and 1e-7, 6 times less at 1e-9), and a patch for the zero case alone does not mend the engine's (DESIGN.md 8.1), so it stays; the run stopped where no step passes now says the model may be singular as well as not smooth (the judge's pendulums stop there at a singular state choice, not at a jump; before the round, a bare SUNDIALS flag −9 or no answer at all); `golden/results.json` recorded again with the order fix (its test failed on the stale record). Twelfth round (the outside judge's checks, 16 October): an independent check of the round found a `when` on a variable solved from an implicit equation firing two or three times for one crossing (8 of the judge's 28 such runs; OpenModelica once in all) and a mode on one staying off until the next step end (its integral 1.6e-2 short at rtol 1e-5): the condition is now held on its side, the mode met again (DESIGN.md 8.2; `lsim-solve/tests/implicit_conditions.rs`; a lone `when`: event iteration still read the conditions without the hold, so complementary `when`s on one variable fired at each other's crossings, until the step 1 review fixes of 24 October, below); the judge now scores by time, not by row (it had taken OpenModelica's event rows for grid points and scored its Stair 2.0 off, not the 1 its late events give), counts crossings against exact answers (`count-…`), and judges a closed-form run right only within 100 rtol of its reference over the run, fixed before scoring; the SUNDIALS, BouncingBall and OpenModelica figures above and in DESIGN.md corrected to what was measured; the golden comparison the same but for one mode of the formula student car, met 1.7e-7 s earlier (at most 6e-4 of a band). Thirteenth round (the solver work's state selection, detection, 21 October): index reduction's choice of states is carried with the prepared model and watched along every run, at its start (a parameter set on a built model, a cached model) and on `set_param`, which refuses values at whose start it does not work; where it degrades (a decided variable moving a hundred times as much as a state, or the chosen block's determinant changing sign inside a step) the run stops at the point the step's dense output shows, naming the constraint, the variables, the parts and what to do (`RUN-STATE-SELECT`), and any other failure of SUNDIALS is told with the equation and variable the run sees there, its words beside it (DESIGN.md §6 step 5); Modelica's `stateSelect`, read and ignored before, leads the pivots' preference (`STATE-SELECT-ALWAYS`, `-NEVER`, `-CONFLICT` told). The outside judge on it: of the pendulum's 2 198 runs released at every 0.01 rad, the 432 that ended wrong without a message and the 840 that stopped on a bare SUNDIALS flag (175) or with no step passing (665) are now 103 wrong and 1 169 stopped, naming the rod, where the states degrade (2.26 ms before the bottom: within 100 rtol seconds of the closed form's time at every tolerance); the IFToMM pendulum and the looping ones stop so at every tolerance (3 and 6 of their runs were wrong, 1 to 2 m off); the 103 still wrong are runs whose choice holds, over five periods, where the same pendulum in its angle (an ODE, no choice of states) is wrong in 1 096 of its 2 198 runs by the same criterion; with x marked `prefer` the pendulum released at 1.50 and 1.55 rad runs to its end (8.4e-8 and 2.7e-7 m off at 1e-10; OpenModelica's dynamic selection 9.8e-8 and 6.6e-8; before, every run stopped or ended 1 m off); no run of the judge ends on a bare SUNDIALS flag (182 before), and the long-haul cycle's full dynamic runs, which empty the battery (both battery-electric cars, the only two of fast mode's judge that stopped on one), name the E-Motor's equation that fits its torque to its supply; every other judge run is bitwise as before; MSL's PlanarFourbar (revolute1 `always`, met) to 3.1e-9 rad at 1e-10 (OpenModelica 1.9e-7); the golden comparison the same to the last digit, the books closed to 6.6e-10, the cars' CPU time the same within this machine's noise (89.9 → 90.5 s for the whole comparison, ±3 % from run to run; instructions +0.04 % on the BEV's WLTC, +0.45 % on the hybrid's mixed cycle), a mechanism paying more (+8.5 % on Andrews', +14 % on PlanarFourbar: the sines and cosines of its blocks' entries, evaluated at every step); the independent check of the round, fixed: the step after any event, and every step with a block's tick inside, went unwatched (released at 2.8 rad, a `when` that changed nothing 2.3 ms before the states degenerate, or a display block ticking every 3 to 10 ms, let the run pass the horizontal on the wrong branch and end 2.45e-2 m off without a word at rtol 1e-4, or stop up to 72 100 rtol seconds late): the points before and after every event are now checked as a step's end, and such runs stop where they stop without the event (the judge's new `pendulum-event-…` within 10 rtol seconds of the closed form at every tolerance; the check's sweep with an event 1 to 4 ms before each stop: 8 of its 882 runs passed the point, now all stop, within 206 rtol seconds of the run without the event); a choice `stateSelect` asks for is taken only where it starts within half the run's limit, at a factor of 50 (at the limit itself, atan 99, x marked `prefer` stopped at its far turning point at one tolerance and ended 297 to 3 664 rtol off without a word at the six others; now the mark is refused, and told, `STATE-SELECT-PREFER`, and the run stops near the bottom within 6 rtol seconds); every other run of the judge bitwise as before (4 557); the golden comparison the same to the last digit, the books closed to 6.6e-10, its CPU time the same (91.7 against 92.2 s, back to back), instructions +0.47 % on the hybrid's mixed cycle (its 56 218 events each checked on both sides), −0.14 % on the BEV's WLTC. Fourteenth round (the solver work's state selection, dynamic, 23 October): where the watched choice degrades past a threshold (3 times its factor where its fixed entries were last read, chosen on the judge's sweep against 1.125, 1.5, 2, 4 and 10; 50 while it keeps a column the model marks to be kept), the run chooses the states again there by preparation's own pivoting at that point (`lsim_prep::prepare_choosing`, `stateSelect` leading as at the start, `never` and `always` respected) and goes on: a new integrator on the new states from the solution at the step's end (or, where the step went past the point, where its dense output shows it), the energy integrals carried and the stored energy's change booked as an event's (the pendulum's books within 22 rtol across 17 switches), the recorded channels kept by name, an event recorded (`EventKind::States`); each choice compiled once and kept with the model; where no other choice works there, or the run cannot switch (diffsol, a model whose tables were swapped after it was built: compared as interpolants, to the bit, since the fix round), the run stops naming the constraint and why it did not choose the states again, as before (fast mode's inverse model is given no choices and never run by the run loop) (DESIGN.md §6 step 5, *the choice made again*). The pendulum released exactly level, refused at preparation before, prepares (an initialisation's explicit solution 0 / 0 keeps its guess; its Newton takes an exact root at a singular Jacobian) and runs. The outside judge on it: every one of its 4 592 runs ends; the release-angle sweep's 1 169 that stopped (from 1.48 rad) go to their end through 8 to 19 switches each, 146 of them right within 100 rtol and 1 023 not, where the same pendulum in its angle (an ODE, no choice of states) is right in 121 of the same runs and the x-y form's error is 1.21 times the angle form's (geometric mean): the problem's own sensitivity over its five periods, so the target of every run right is not met, by either form; at rtol 1e-10 3.2e-8 m released at 1.50 rad, 6.2e-9 at 1.55, 3.6e-8 the IFToMM pendulum, 2.6e-8 exactly level, 5.2e-7 at 3.00, 1.9e-5 at 3.13, 1.8e-7 … 6.7e-6 looping (OpenModelica's dynamic selection, the first verdict's runs: 9.8e-8, 6.6e-8, 8.6e-8, not run, 1.3e-5, 6.4e-4, 6.4e-7 … 2.0e-5; `omc` not run again); per tolerance, rtol 1e-4 … 1e-10, the sweep's runs right / wrong / stopped from 146/1/167 … 112/35/167 to 176/138/0 … 120/194/0 (DESIGN.md §15, the fifth verdict); every run that does not switch bitwise as before (3 360 of the judge's runs; Andrews', PlanarFourbar, the marked pendulums at 1.50 and 1.55 rad); the golden comparison the same to the last digit, and every other field of it, its CPU time the same (100.9 and 109.0 s before, 98.8 and 101.5 s after, back to back), instructions +0.3 % on the hybrid's mixed cycle (the look at each of its 571 511 step ends), none on the BEV's WLTC (no set moves), about 1 % of Andrews' and PlanarFourbar's runs (650 and 400 instructions a step); a switch costs about 0.25 ms on the pendulum (the model prepared again at the point), the first to a choice 4 to 8 ms more (its compilation). Fix round (the independent review of the fourteenth, 23 October): a model with two or more moving sets could not switch (two pendulums released at 1.50 and 1.80 rad stopped at 0.2135 s naming rod 1; every one of the judge's 35 new held-out runs of 2, 5 and 6 pendulums in one model stopped): the re-choice pivoted every set with the window of the one that degraded, held every set to the base threshold and raised the threshold of the set that asked; now only the set that degraded is chosen again (with its own other levels), every other set keeps its choice and its threshold and is held only to the run's limit, a refusal raises the threshold of the set that caused it, and a raised threshold comes back where the factor falls under it (hysteresis); each rod of the held-out models switches as often as alone and every run goes to its end, none of the 35 within 100 rtol (their angle forms 17): one rod's switches restart the integrator for all, and a pendulum near its top is that sensitive to any restart (DESIGN.md §6 step 5, §15 the sixth verdict); a run keeps up to 1 024 models (was 32: six such sets, 64 choices, refused every switch after the 32nd; the held-out six take 43); a model given other tables after it was built switched on the old data where a table changed only between or beyond its breakpoints (z 9.0963 where either table gives 7.5 or 10): tables are now compared as interpolants, to the bit; a start the initialisation's equations do not decide (a singular Jacobian at start values that solve them exactly) is told (a warning; where the integrator cannot start from it, the start's failure named, not IDA's flag −14), and the 0 / 0 guard that keeps a guess is told where it decides (`INIT-UNDECIDED`); a stop on diffsol or with the switch off said a re-choice had failed, though none was tried: it says why now; a switch is readied before the step is cut back to its point, so a refused one leaves the run as it was (before, the integrator restarted there from the step's dense output; at a step's end the holds, kink and stale-mode checks were skipped). The judge's 4 592 runs are bitwise as before but 8 of the sweep with a refused switch (6 nearer the closed form, 2 further; right at rtol 1e-4: 177, was 176), the golden comparison the same to the last digit and in every other field. Second fix round (the second independent review, 23 October): the prepared-model cache's key holds a digest of the preparation's code (lsim-prep, lsim-ir, lsim-math, `Cargo.lock`: `lsim-engine/build.rs`) and its format is `prepared-v5`: an entry written before dynamic state selection hit under the same key and read its sets' new fields as empty, and two pendulums built from such an entry stopped at 0.2135 s as before the fix round (those fields have no default now either: an entry without them is prepared again), and the library's shared enumeration types, which were not in the key (a library listing a type's options in another order hit the first library's entry, its option's value the first's); a choice a run holds a model for is not compiled again (a run of more than 64 choices compiled again those it held, 4 to 8 ms each); a kept set whose constraints are not apart is blamed at its own factor; the start's messages name an unlabelled equation by its text (`the model: x * x + y = 0`, not `the model`), and the switch-off reason is worded for users; the one refused switch that cannot leave the run as it was (a block's tick at exactly the point a step was cut back to, the switch readied again with the tick's discrete values and refused: the integrator restarts there from the step's dense output) is told in the run's notes, tested and measured (DESIGN.md §6 step 5); DESIGN's account of multi-set accuracy measured (each x-y rod 1.92 times as far off as the same pendulum alone, geometric mean: the restarts the other sets' switches force). The judge's 4 676 runs bitwise as in the fix round, the golden comparison the same to the last digit and in every other field (97.7 s user). Fifteenth round (the solver work's A3, 23 October: tables read at a state, DESIGN.md §8.2): measured first, against a decision rule written before the runs, on seven new cases of the outside judge with exact answers, each beside the same function written as `if` branches on its breakpoints (`kink-…` and `kink-…-located`, DESIGN.md §15, the seventh verdict): stepped over by error control, a jump read through index reduction (a gear whose ratio is a linear table of the load's speed, the one case measured before at 7e-11) was 9.7, 9.9, 23, 25, 28, 167 and 178 rtol off at rtol 1e-4 … 1e-10 where the located run is within 2.8, up to 5 261 in a sweep of a ratio held at its edges, and many kinks of a value read cost up to 5 or 6 times the located run's error (geometric means per tolerance over sweeps): not proportional. Now every table read at a state whose read kinks or jumps there is held in its cell during every step (Park and Barton's discontinuity locking: its cell's polynomial with discrete coefficients, the cell's edges zero crossings, each crossing an event where the integrator restarts in the next cell), and every judge case is its located run's (the ratio 1.00 at every tolerance; the gear 1.1 … 2.8 rtol, with 5 … 18 error-test failures where it took 17 … 75); every other judge run bitwise as before (399). The golden cars read their battery and motor maps, all linear tables, at states: every case of the golden comparison moved by the tolerance (at most 1.8e-3 of a band, but the hybrid's clutch losses, about 5e-10 kW at the band's floor of 1e-9, by 0.2 and 0.02 of it), none across its band, 199 of 201 figures and 984 of 1038 channels inside as before; their crossings are events (the BEV's WLTC 2 879, from 122; the hybrid's UDDS 126 830, from 118 072), steps +0.25 %, the books closed to 1.3e-9 (6.6e-10 before), the comparison's CPU time the same within noise (88.6 and 90.2 s before, 90.0 and 89.6 s after, back to back; the BEVs' runs 10 to 25 % longer, the hybrid's the same); their error against the same case at rtol 1e-9 falls with the tolerance as before (slopes 0.73 … 1.06 over the channels, 0.69 … 1.08 before but for the hybrid's HWFET, whose clutch losses at rtol 1e-4 were 2 200 bands off and are 0.4 now): their maps had cost them little stepped over (the BEV's WLTC at rtol 1e-6: 2 951 crossings in 868 of 213 215 steps, 7.6 % of its error-test failures there and in the two steps after). `golden/results.json` recorded again. Fix round after its review (24 October): holding every read that kinks cost a restart of the integrator at each crossing, about 0.1 to 4 rtol each, so a spring whose force is a linear table of 101 points was 3 107 rtol off at rtol 1e-6 held where stepping over gives 72, and the default table (a monotone cubic held at its edges, C¹ between its points) had every point an event; the decision rule could not see it (its control was the remedy itself, and two of its three tests compared sizes, not proportionality: the value reads had failed only those, the jumps the slope and growth tests). Now only the reads that jump are held (a cubic held at its edges, at its edges only), on the slope and growth tests and a work-precision comparison across table densities (DESIGN.md §8.2): a value read of 41 … 401 points held is 7 to 1 270 times as far off as stepped over at rtol 1e-4 … 1e-6, a jump stepped over 0.04 to 99 times as far off as held (six new judge cases, each beside its other way, with exact answers). The judge's runs bitwise as at e4ada13 but the two gears held (the linear one bitwise as held before; the clamped one, at its edges only, 1.1 … 12.5 rtol, stepped over 6.7 … 131); the golden comparison e4ada13's record in every field but the run times (nothing of the cars' is held: their maps are values of linear tables), `golden/results.json` and its README e4ada13's again. The books' closure, which had doubled at the BEV's city cycle when held (6.6e-10 → 1.3e-9), is the integration's error: it falls with the tolerance (slopes 0.9 … 1.4 on the BEVs), and the restarts moved it 0.034 to 52 times either way over ten cases and five tolerances (geometric mean 1.05; DESIGN.md §11). diffsol's root finder lost a crossing and panicked on a dense table held at rtol 1e-10 (a value held on its side, `f64::MIN_POSITIVE`, times one at its rounding level rounded to −0 in its sign test): the values it is given are floored at 1e-150, a panic in its step is the run's named failure. Second fix round (the review of A3, check 2): the default held a kind of read nobody had measured, a cubic's second derivative (the review's bead on a wire, 429 … 737 rtol off held where stepped over it is 10 … 187), and failed its own rule's 100 rtol clause on dense tables swung through (517 … 2 156 rtol held at 1e-4 against 40 … 55 stepped over; at the default 1e-6, 1 308 against 161 on 101 points); a third rule, written before its measurements, applied the second as written, with two releases of a held read tried first (at the start where its jumps are within the tolerance; during the run where its last 8 crossings came within 48 steps); no kind of read passed (a linear table's slope swung through 21 points 254 rtol at 1e-4 against 52, a single pass through 101 points let go of after 29 of its 82 crossings 108 against 54 at 1e-8; a clamped cubic's edges swung through 104 against 34), and nothing is held by default again (`TableCells::Off`: e4ada13's runs); `TableCells::Jumps` holds a slope that jumps on request, with the releases (not a cubic's second derivative, nor a 2-D read). Five new judge cases beside their other ways (`kink-osc-41`, `kink-osc-101`, `kink-edge-11`, `kink-bead-41`, against DOP853 per cell, the energy conserved to 2e-11), and four tests that fail on the default before; the judge's runs as at e4ada13 bitwise (448 runs of its 65 cases, and the dense and pass cases), a held run not released as held before bitwise (45 runs); the golden comparison e4ada13's record in every field but the run times (84.6 s user). Third fix round (the review of A3, check 3, 24 October): the implicit form had never been measured, and there stepping over a read that jumps stopped the run at its first breakpoint (the judge's gear with its torques written implicitly at t = 0.5088 s at every tolerance; the dense gear, a clamped cubic's edges, a cubic's second derivative and a 2-D read alike, or no answer within 120 s), while the releases turned held runs that completed into such stops. Rule v4, written before its measurements, adds to the third a clause for stepping over failing outright or being more than 100 times the held run's error, per form and kind: on the implicit form every read that jumps is held, through every crossing (no release there; a read released on the explicit form is held again where a change of the states chosen takes the run onto the implicit one); on the explicit form a linear table's slope, with the releases (the judge's gear 167 and 178 rtol stepped over at 1e-9 and 1e-10 against 1.2 and 1.7 held; the check's probes 2 163 and 14 109 against 2.2 and 25.5); a read that only kinks is stepped over on both (`TableCells::Auto`, the default; `BuildOptions::table_cells`, in the cache's key, and `table_cells=` of the Python `build`). A run that stops at a breakpoint of a read it steps over names the table, the read and the option that holds it; a run that fails after a release says so. Nineteen new judge cases (the gear, the dense gear and the swing written implicitly, each beside its other ways; `…-over` beside the five cases whose default now holds) and nine tests that fail before (`kinks.rs`); the judge's other runs as at 1d41c7d7 bitwise (591 of 637); the golden comparison e4ada13's record in every field but the run times (nothing of the cars' is held: values only). Fourth fix round (the review of A3, check 4, 24 October): a change of the states chosen between the forms was refused where the forms hold other reads (a gear whose ratio is a monotone cubic held at its edges, the rotor's speed preferred, stopped at t = 3.137 s where 1d41c7d7's run switched and went on): a model whose states a run chooses again now holds what either form holds in every choice, the explicit form releasing what only the implicit one holds (the gear 1.63, 3.56 and 358 rtol at 1e-4, 1e-7 and 1e-10, 1d41c7d7's run bitwise; a 2-D gear 3.1 … 137 and a bead 64.5 … 335 where they stopped too; a dense clamped gear switched onto the implicit form holds its edges again there, 3.24 … 21.7); and the explicit form's decision for a cubic's second derivative had rested on a bead whose `r''` does not jump: on one whose `r''` does (`kink-bead-sin-11`, -41: new judge cases) stepping over is 198 … 81 400 rtol off against 22 … 362 held, so rule v4 holds it there too (with the releases), at the price of the parabola bead (131 … 737 held, 10.5 … 187 stepped over). The judge's 770 runs before: their solution, steps and events as they were bitwise but the parabola bead's eight; the golden comparison e4ada13's record in every field but the run times. Fifth fix round (the review of A3, check 5, 24 October): on the explicit form rule v4 had stepped over a clamped cubic's slope at its edges and a 2-D read whose slopes jump, each decided on one or two cases; on simple variants of them its clause for stepping over being more than 100 times the held run's error triggers (5 of 12 sparse clamped gears leaving their data, 101 to 436 times at 1e-9 or 1e-10; 4 of 4 2-D gears, 101 to 1 209 times), so both are held there too, with the releases (which then weighed 1-D reads only: a 2-D read was held through every crossing, until the sixth fix round), and both forms hold every read that jumps, the same reads in every choice of states (`Holds::AUTO`; the union of the forms' holds and the release by form of the fourth fix round, inert now, removed; the cache's format `prepared-v11`). Ten new judge cases: two each beside `…-over`, `…-always` and `…-located`, `kink-gear-clamp-6` (a monotone cubic of 6 points that the speed leaves at 40 rad/s: stepped over 0.86 … 865 rtol, held 0.45 … 19.1, 4.07 at 1e-10) and `kink-gear-2d` (a bilinear ratio of the speed and a second state: stepped over 20.7 … 3 480, held 2.43 … 10.1, its located run's); `kink-gear-clamp-over` and `kink-edge-11-over`, the stepped-over runs of the two cases whose default changed (`kink-gear-clamp` 6.7 … 131 before, 1.1 … 12.5 now; `kink-edge-11` 34 … 342 before, 17 … 309 now, worse at 1e-4 and 1e-9, 104 against 34 and 267 against 61). The judge's 812 runs before: 784 the same in every field but timings, those two cases' 14 now their `…-held` runs bitwise, and 14 (the swings' `…-over`) telling the "read outside its data" warning once where they told it per table guard; the golden comparison e4ada13's record in every field but the run times (the cars hold nothing: values only). Sixth fix round (the review of A3, check 6, 24 October): the releases weighed 1-D reads only, so on the explicit form the default held a 2-D read crossed often through every crossing, silently: the judge's swings with their ratio read as a 2-D table, constant along its second argument, 631 and 1 480 rtol off at 1e-4 (41 and 101 points) where stepped over (85ae86e8's default) they are 66 and 48. The releases now weigh a 2-D read's crossings as a 1-D read's (`HeldRead::jumps` over every read that jumps; its jumps at the start stay unweighed; the cache's format `prepared-v12`): on 41 points 46.8, 449, 573, 465, 369, 320 and 499 rtol at 1e-4 … 1e-10 (let go of at 1e-4 and 1e-5), on 101 30.8, 138, 1 510, 1 590, 1 350, 916 and 1 030 (at 1e-4 … 1e-6), against 66.4 … 2 580 and 47.7 … 2 460 stepped over. Six new judge cases, `kink-osc2d-41` and `kink-osc2d-101` each beside `…-over` and `…-always`; the judge's 882 runs before and the check 5's 530 variant runs the same in every field but timings (the 2-D gear's crossings are few: nothing is released there); the golden comparison e4ada13's record in every field but the run times. Step 1's cost (24 October, the acceptance's fifth line): each round had measured its own cost as within noise, and together they made the hybrid car's steps dearer, +3.2 % instructions on its mixed cycle, +2.4 % on the HWFET, +0.5 % on the BEV's WLTC against 36c8a0d8 (cachegrind; the whole comparison 87.2 → 89.6 s). By function, on the HWFET (+5.8 G): the holds of a condition on an iteration variable (twelfth round) +3.9 G, every evaluation of the root functions mapped through the holds and every step's end scanning them for a release though the cars hold nothing; the watch on the choice of states (thirteenth and fourteenth rounds) +1.6 G, its look at every step's end and the channels sampled again at the point after each of the 77 005 events; IDAS's order decision (eleventh round) +0.9 G, the quadratures' error at order k−2 at every step (the steps as many to 0.06 % on the HWFET and the UDDS; 0.5 % more on the mixed cycle, 0.6 % across the order fix's own record); the run loop's body and copies +0.9 G; the mixed conditions' check, gone with the Driver's mode (D), −1.6 G. Recovered, every result the same to the bit (`run::ZeroSides`, `Loop::held`, `Loop::sampled_after`, `lsim.patch`): the values mapped through the holds only while one is held (else only exact zeros, looked for eight at a time) and releases looked for only then, −3.8 G; the k−2 error only where it can change the order, −1.1 G (0.2 G on the mixed cycle); the watch's channels after an event taken from the run's own sample, −0.5 G (0.35 G); and, offsetting what remains, the run loop's scans of every root function's scheduled time (88 entries on the hybrid, all of them NaN: it has no time crossing and no function of time searched ahead) three times a step, which 36c8a0d8 made too, now of the time crossings and searched functions alone, −4.9 G. Instructions now: the hybrid's mixed cycle 82.60 G against 36c8a0d8's 83.22 G (−0.75 %), its HWFET 232.99 G against 237.79 G (−2.0 %), the BEV's WLTC 18.48 G against 19.07 G (−3.1 %; counts vary by ±0.06 % from run to run, the model's tapes running until its machine code is in); the whole comparison's CPU time 83.7 s against 86.8 s back to back, pinned to one core, four alternations (each run ±1.3 %, every pair −1.8 … −4.3 %). What step 1 still costs, inherent to what it added: the watch, 0.64 G of the mixed cycle (0.77 %, about 1 100 instructions a step, measured with it switched off; nothing on the BEV's WLTC, whose sets do not move); the holds' bookkeeping at each event, 0.6 % of the mixed cycle and 0.2 % of the HWFET (the root functions evaluated again at the point the integrator had, the sides compared); the mixed cycle's 0.5 % more steps (0.6 % across the IDAS order fix's own record, not measured apart from the rest of step 1; the HWFET's and the UDDS's the same to 0.06 %); the Driver's back-calculation, 0.2 % of a residual evaluation. The golden comparison's 14 cases are the same as `golden/results.json` in every figure, channel and field but the run times, the judge's 751 cases (5 250 runs) in every field but timings, LLNL's two IDAS examples in every count at every tolerance; `check.sh` passes. Step 1's review fixes (two independent reviews of step 1, 24 October): event iteration read the conditions on an iteration variable without the holds, so complementary `when`s on one (`when x > 0.5` beside `when x < 0.5`, or an `elsewhen`'s two branches) fired at each other's crossings, the `elsewhen` left on its second branch for the rest of the run (4 of the review's 14 runs; on a peak 38 of 42), and an event whose own change nudged a held condition across by less than its hold fired its `when` there and again (11 of 14): event iteration now sees the conditions as the integrator does (`Loop::hold_conditions`, DESIGN.md 8.2; `implicit_conditions.rs`, which failed before), the probes wrong in 0 of 14 runs, the peaks in 3 of 42 (both crossings inside one step, the known limit), the judge's eight new `count-pair` and `count-peak` cases in 0 of 56 (33 before), a lone `when` (the 140 runs) and every run that was right the same to the bit; the restart after ten failures of the error test is IDA's alone (CVODE, restarted too until then, untested, stops at its seventh failure, lowering its order from the fourth; a new test that it crosses a kink in its forcing alone, Adams and BDF within 55 rtol of the exact answer; none of 132 probe runs, nor the judge or the golden comparison, reached its limit); a model with no state halves a step down to the run's resolution, not the time's (a jump at t = 0 took 1 071 steps, 48 now), its method named once; `SolverOptions::record` names the channels a run keeps (the same run to the bit: `state_choice.rs`), and fast mode's judge replays keeping only what it reads, so the long-haul cycle's two replays at the default 0.1 s, killed at 12.9 GB, peak at 0.96 and 1.03 GB (its other 76 rows the same in every field but times); debug builds check the speed work's conventions (`Loop::held` against the holds, the channels sampled after an event against the model's, scheduled crossings and searched functions among the live ones); the judge's `sundials` builds the patch on 7.9.0 too; both MSL references at one commit; the eleventh round's statements corrected (the patch on Akzo Nobel as measured ratios, its steps cycle by cycle, CVODE's limit). Instructions after them (cachegrind with `--fair-sched=yes`, under which the model's machine code, compiled on another thread, comes in at the same point of every run: two runs of the mixed cycle 0.0007 % apart, where under the default scheduling on a loaded machine the tapes ran up to 1.1 G longer): the hybrid's mixed cycle 82.64 G against 36c8a0d8's 83.17 G (−0.63 %; +0.06 % on 4e3afdd0's 82.60 G, the holds evaluated at events), its HWFET 233.05 G against 237.71 G (−1.96 %; +0.03 % on 4e3afdd0's 232.99 G), the BEV's WLTC 18.48 G against 19.07 G (−3.07 %; 4e3afdd0's to 0.01 %). The golden comparison the same as `golden/results.json` in every figure, channel and field but the run times (11 347 values, the books closed to 6.6e-10), the judge's 751 earlier cases (5 250 runs) in every field but timings but `fmu-stair`'s method's name, LLNL's two IDAS examples in every count on 7.1.1 and 7.9.0; `check.sh` passes. Step 1's recheck fixes (an independent recheck of the review fixes, 24 October): event iteration, and the hold the integrator gets after an event, told an event's own change from the integrator's inconsistency by the conditions at the point the integrator had with the new discrete values, where an iteration variable still has its value from before the event, so a condition an event moved across to within its hold was held where the integrator saw it (`x³ + x = 0.5 + 0.125 k`, k set at 1 s, moved x from 0.41 onto 0.5 and `when x >= 0.5` never fired; 116 of the recheck's 273 probe runs wrong, on every backend), a smaller nudge fired 3.6 rtol late, and where x rose on the `when` fired twice (4e3afdd) or not at all: the conditions are now evaluated too with the iteration variables solved for the discrete values before the event (`Loop::keep_unmoved`), and only a crossing the integrator located early is held; and a hold kept a function strictly short of its side only, so a `when x > 0.5` beside a mode on its relation fired again where the mode's crossing was met with x exactly 0.5 (1 of the recheck's 70 runs): a hold keeps an exact zero on its side now (DESIGN.md 8.2; two new tests in `implicit_conditions.rs`, which failed before, and the judge's seven `count-moved` cases, 0 of 49 runs wrong, 38 before); CVODE's error-test limit (its history reloaded only at order 1, out of reach from order 4 or more) and the Akzo Nobel ratio (36 times, not 37) stated as they are. The recheck's probes 0 of 273 runs wrong, its runs beside a mode 0 of 70; the judge's 759 other cases (5 306 runs) and the golden comparison the same to the bit; instructions (cachegrind, fair scheduling, both built on the same machine) the hybrid's mixed cycle 82.65 G against 36c8a0d8's 83.17 G (−0.63 %), its HWFET 233.04 G against 237.72 G (−1.97 %), the BEV's WLTC 18.49 G against 19.07 G (−3.05 %), d0a0b10's at most about 0.01 % fewer; `check.sh` passes. Step 1's second recheck fixes (an independent second recheck, 24 October): a hold was released only at a step's end that was no event, so a hold from a crossing located a little early still stood at an event shortly after, where the integrator had x past 0.5, and where the event put x back under, `when x < 0.5` never fired, nor `when x > 0.5` where x was lifted again (87 of the recheck's 515 IDA runs): one rule holds now wherever a hold is made, carried, applied or released. A hold stands only while the integrator's own solution, at every step's end and at every event's point (a root, a time event or crossing, a tick inside a step, a stale mode's settle; before event iteration reads a condition there), is still short of its side within the hold; one that went back past it crossed, and its `when` fires there whether or not the integrator reported it (diffsol, told it was held, did not); a hold still standing at an event's point is judged after the event's change as a new one is (`Loop::find_moved`). A probe of the family (181 440 runs: time events, state crossings and ticks inside a step 1e-6 … 1e-2 s after the crossing, putting x back, further on or nowhere, lone, complementary and mode conditions, on IDA's three forms, diffsol, CVODE and the stateless backend, rtol 1e-4 … 1e-10, against hand-worked counts and times): on IDA no run wrong but the named limits (an event closer to a crossing than its location tolerance; x left 5.7e-13 off its threshold, below what its solve resolves, 2 runs) and 87 event storms beside a mode on x, at rtol 1e-10 (without a state 1e-5 … 1e-10), which are no hold's and come from every commit since 4e3afdd (open: DESIGN.md 8.2), against 6 526 runs wrong at f29ed27; on diffsol 50 (46 crossings lost right after a restart, 4 with an extra pair of crossings within the location tolerance: the same runs wrong or within that limit at f29ed27 and 4e3afdd; 498 runs wrong at f29ed27). The judge's 766 earlier cases (5 355 runs), the golden comparison and the recheck's probe sets the same to the bit, its stale-hold probe 0 of 515 IDA runs wrong; eleven new `count-held-back` cases 0 of 77 runs wrong (14 at f29ed27); three new tests in `implicit_conditions.rs`, which failed at f29ed27; DESIGN.md 8.1's CVODE sentence stated as sundials.rs states it. Instructions (cachegrind, fair scheduling, built on this machine): the hybrid's mixed cycle 82.68 G against 36c8a0d8's 83.18 G (−0.60 %), its HWFET 233.09 G against 237.716 G (−1.95 %), the BEV's WLTC 18.49 G against 19.07 G (−3.06 %); +0.028 %, +0.018 % and +0.018 % on f29ed27's counts here; `check.sh` passes. Step 1's hold rule was accepted on 30 October 2026 with three recorded limits, none yet reachable by a user (below, and DESIGN.md 8.2): a hold timed again after a stop loses a later firing (534 of the holds suite's 364 770 counted runs), diffsol at a time event beside a `when` that slows x (5 runs right at 4d24528), and a threshold set at a value the model pins stops every build with an event storm (the 80 kW case, 0.706 s). Step 1 accepted on 30 October 2026 by its second acceptance pass (at fae1ba0): the judge's 5 250 runs of the first pass the same as at 8639421c (7 differ only in the name of their method), none of its 5 432 runs on a bare SUNDIALS flag, the golden comparison 0 differences in 11 347 values (books 6.6e-10), the golden cars 0.6 to 3.0 % fewer instructions than at 36c8a0d8, every engine change reviewed after its last change. | Tables read at a state (A3): each held crossing restarts the integrator at its lowest order, a roughly fixed error of one sign (0.1 … 3.6 rtol) that adds up over the crossings, so where crossings are many holding loses to stepping over where stepping over can go on (on CVODE the 101-point swing held through every crossing is 1 238 rtol off at 1e-4 against 55 stepped over; the releases let go of it there), and on the implicit form there is no other way (the swings held 502 … 2 910 rtol, stepped over no answer): a cheaper restart is the remedy to measure (on the 101-point swing at 1e-4 held on diffsol is 47 rtol off; or a one-step method's start), or, on the explicit form, a release that passes the rule (the two tried let go of the swings at loose tolerances, not of the 21-point swing at 1e-4, and of single passes mid-way where holding throughout was the better: 401 points at 1e-9, 229 rtol against 87 held throughout and 152 stepped over). A cubic whose second derivative does not really jump (the bead's wire, Steffen's cubic of a parabola) is held all the same on both forms, on CVODE 131 … 737 rtol off where stepped over it is 10.5 … 187, on IDA 391 … 541 against 13 … 137: the release at the start keeps it, its `r''` jumping to 0 at the data's edges, which the bead never reaches (a release that counted only the points within reach, measured, would let it go). Where the CVODE default is worse than 1d41c7d7's (stepped over) on the judge's cases: `kink-osc-101` at 1e-6 (1 308 against 161), `kink-osc-41` at 1e-5 (522 against 168), `kink-dense-gear-401` at 1e-4, 1e-5, 1e-9 and 1e-10 (4.7, 14.5, 164 and 368 against 1.9, 1.7, 152 and 158), `kink-dense-gear-41` at 1e-4 and 1e-5 (11.5 and 19 against 5.2 and 7.5), `kink-edge-11` at 1e-4 and 1e-9 (104 and 267 against 34 and 61), and the parabola bead. On the explicit form the releases weigh a 2-D read's crossings as a 1-D read's (the sixth fix round), not its jumps at the start (that test measures a 1-D read's two sides at its points); the 2-D swings are let go of where the 1-D ones are (41 points at 1e-4, 101 at 1e-4 and 1e-5); at 41 points 1e-5 and 101 points 1e-6, where the 1-D swings are held throughout, the 2-D ones are let go of at t = 10 s only, because c's one crossing of its point 0.5 adds a restart to a window just under the bar, and are then worse than stepped over (`kink-osc2d-41` 449 against 344, `kink-osc2d-101` 1 510 against 223); with c crossing none of its points they are held throughout there (640 and 1 610 rtol), and with c's point at 0.25 they are 428 and 685: those two figures depend on where c's point lies. For the state selection's owner: a choice kept near-singular, silently off, with no table to blame (the A3 check 5's `e1-24`, built by its `mk5.py`: the gear of the fourth check's `sw-k3`, a monotone cubic held at its edges, its data's upper edge at 24 rad/s, the rotor's speed preferred, on IDA; the pivot r + r' w2 falls to 0.056 at 3.0 s and 0.017 at 4.56 s without changing sign, and the run keeps w1 as the state until 4.33 s, where 1/P is 50: 16.6, 900 and 28 000 rtol off at 1e-4, 1e-7 and 1e-10, 30 128 steps at 1e-10, about the same in every table mode (stepped over 16.6, 900 and 28 000, 30 158 steps; held always 16.6, 890 and 28 000) and with the ratio as `if` branches (22.6, 890 and 28 000), at ade9eaa7 (3.1e4 at 1e-10) and 1d41c7d7 alike; the rotor's speed is marked `prefer`, and a choice that keeps a marked column is held to a factor of 50, which 1/P reaches only at 4.33 s: a threshold or a re-choice that weighs the error the choice has already let in is the remedy to measure). Also for the state selection's owner: a choice that decides a variable through a read whose slope in it changes sign at a breakpoint is singular there, and the watch stops the run, held or stepped over (the A3 check 4's first 2-D gear, c not marked `always`: taken at 0.92 s to the choice deciding c, stopped at c = 1.6 where r's slope in c turns from −0.33 to +0.44, "choosing the states again there gives the same states"; the same function as `if` branches runs, 2.13 … 4.96 rtol, only because its set is not watched); reading the held cells in the watch let the run go on in that choice, 4 600 rtol off at 1e-10 in 27 375 steps, so it was not done: choosing again without the column whose entry changes sign is the remedy to build. IDAS went through stepped over on the library's gear, on the dense gears after a change of states onto the implicit form and on the switching gears of the fourth check before their switch, and stopped on every judge case written implicitly: what makes a jump fatal there is not known ahead. On diffsol the held and the located runs of a dense table are not proportional (the 101-point spring held 105, 5 171 and 5 150 rtol at 1e-4, 1e-7 and 1e-10; the 101-point swing held 47, 2 249 and 2 296, located 52, 2 229 and 2 296; CVODE's flat): open on the cross-check backend. Before this round: holding a read that jumps costs about 0.45 rtol a crossing where crossings come faster than the integrator regains its order after each restart: a gear on a torsion spring whose ratio is a linear table of 101 or 401 points of its oscillating speed (2 847 and 11 448 crossings in 20 s) is 754 … 1 347 and 2 156 … 5 581 rtol off held, 55 … 341 and 40 … 324 stepped over at rtol 1e-4 … 1e-6 (held the better from 1e-7 with 101 points, 1e-9 with 401; with 6 points held is the better at every tolerance, with 21 at every one but 1e-4: 254 against 52), measured again in the second fix round, above. A 2-D read held for comparison on diffsol is 0.97 … 1.5 times its located run's error (the same run on CVODE's Adams and BDF; every 1-D case the same on diffsol): cause not found. Along time, restarting at a cubic's kinks (where its slope is read: held at its edges, it restarts at every point) measured more accurate than stopping only (a gear whose ratio is a cubic of time, 6 … 61 points: 0.6 … 6 rtol against 1.2 … 28), so a cubic continued linearly, whose slope read along time stops at its points without restarting, may be the better for restarting too: not measured. The smallest model with a computed input is at the 5 % target, not clearly under it when run at 10 ms (4.9 % median, noise ±2 %): about 160 instructions of bookkeeping a tick remain; sweeps 3.2–3.5× on 16 short runs (target 3.5×; this VM's noise ±15 %), the rest is fresh memory for each run's results (a change to `SimResult`'s layout, WP6); diffsol's events at 1e-10 within 34·rtol (its step error control; the cross-check only). Dynamic state selection (risk R3) runs every pendulum of the judge to its end, but from 1.48 rad most of its runs (1 022 of the 1 169; 147 right) are more than 100 rtol off the closed form, as the same pendulum in its angle is (1 048): the problem's own sensitivity over five periods, which no choice of states mends; it switches on SUNDIALS only (on diffsol, the cross-check, the run stops where the choice degrades, as before, saying so); in a model with several parts that switch on their own, each switch restarts the integrator for every part, which costs the others accuracy (the held-out multi-pendulum models, 119 rod-runs: each x-y rod 1.92 times as far off as the same pendulum alone and 3.25 times its angle form in the same model, geometric means, up to 20 and 49 times; none of their 35 runs within 100 rtol, the angle forms 17; the same angle forms given events that change nothing at the x-y switch instants lose 2.25 times, right in 9, and the x-y rods are 1.44 times those: the restarts, not the switches); a set whose fixed entries alone put its factor above the base threshold (a gear ratio's scale) cannot be chosen again, the re-choice being held to the base threshold: it keeps the detection (no golden case switches); each switch prepares the model again (0.25 ms on the pendulum; keeping the structure and pivoting alone at the point would be cheaper); two sets past their thresholds at one instant are chosen again one after the other, each with its own preparation and integrator start (26 such pairs among the 1 938 switches of the held-out multi-pendulum runs, mostly at rtol 1e-4 and 1e-5; one re-choice for both would save one of each); a switch refused after a block's tick at exactly the point its step was cut back to restarts the integrator there from the step's dense output, which costs accuracy (the pendulum at 1.50 rad, threshold 9.5: 1 209, 5 076 and 11 712 rtol off at rtol 1e-4 … 1e-6, where the same refusal at the step's look is 388, 267 and 92; reached only by such a coincidence: a cut itself is not rare, 215 of the judge's 20 641 switches (1.0 %, counted on 24 October; A3's dense-gear cases' 63 cut none) cut their step back, none at a tick, as the judge has no sampled blocks); the IFToMM four-bar does not prepare (`SINGULAR-LOOP` at its start values, the accelerations' and rod forces' block: not a choice of states; neither of OpenModelica's selections runs it). The runs still wrong below 1.48 rad, where the choice holds and nothing switches (103 of the 2 198, released at 0.72 to 1.47 rad, the error growing with the angle: 17 to 69 rtol up to 0.70 rad, 868 at 1.45 rad, rtol 1e-10) are the x-y form's own larger error under a choice that stays inside its window (the factor at the release at most 9.9): in its angle the pendulum is wrong in only 48 of its 1 029 runs up to 1.47 rad, and right in 66 of these 103 at the same angle and tolerance; per run the x-y form is up to 28.6 times the angle form's error (1.47 rad, rtol 1e-6), up to 6.0 times at 1e-10 from 1.31 rad; with `prefer` at 1.55 rad (a factor of 48 at the release, inside the 50 a marked choice may start at) 22 times the angle form's. Andrews' mechanism gets more significant correct digits than the test set's five solvers at the same tolerance (6.6 at 1e-7 against 3.5–5.4) in 8 to 20 times their steps. A known limit: a condition on the states alone, not on time, is left to root finding, which misses two crossings inside one step without a warning (the judge's `count-explicit-pulse` at four tolerances of seven, an oscillator's peaks at six; OpenModelica misses the peaks at five); checking such conditions along the step as the mixed ones are checked finds them all, but stops the hybrid's HWFET run as an event storm of its clutch's stick conditions and takes 12 to 13 times as long without compiled kernels for them (DESIGN.md 8.2): it waits for the clutch's switching and those kernels. Tables held in their cells (the fifteenth round): the cells' edges are left to root finding, so a pair of crossings inside one step (out of a cell and back) is missed, as for any condition on the states alone; held, the clamped spring of the judge is worse than stepped over at five tolerances of seven (10 … 1 370 rtol against 55 … 790: the run goes from Adams to BDF and back at each of its 30 events); a held table's data swapped after the build for data of a higher degree is refused, not held anew. Found by the round's measurement, not caused by it (they stop so before it too): at rtol 1e-9 the aero BEV's WLTC stops at t = 1 381.005 s, no step passing ('Brake FR'), and the hybrid's HWFET at 283.35 s (IDA's flag −3); at 1e-10 the aero BEV's HWFET stalls at 121.0128 s (steps of 1.7e-14 s, no cell changing there); the BEV's winter WLTC, which stopped at 1 381.008 s at 1e-9, runs to its end held |
| WP5 library, import | `wp5/library` (merged) | Done: physical library and the 36 vehicle blocks; project importer; 199 of 201 golden figures inside their bands, 984 of 1038 channels; energy books closed to 1e-6 or better (1.5e-9 or better on every case). Triage of every difference outside (October 2026): all 2 figures and 54 channels are today's engine's error, one cause (it applies a gear's efficiency to, and reports as the gear's, the torque of the sources above it, the rotor's and gears' inertias not taken out; the new engine's gears lose it on, and report, the torque their teeth carry); shown by today's rule rebuilt from the new engine's run (`golden/definitions.py`: every channel to 0.17 × band or less), the same car without those inertias (every figure and channel inside), the inertias moved past the gear (the figure inside), an exact answer (`tests/gear_loss.rs`) and the wheels' momentum balance; none is the new engine's or a band's | The 2 figures (the BEV's city recuperation, 1.0039 × since IDAS's order fix, 1.0013 × before, converged 1.0044 ×) and 54 channels stay outside as compared: today's engine is not changed here (`lsim-project/golden/README.md`). Found on the way, for WP4, and fixed there (eleventh round): on IDA a model whose states are exactly polynomial in time stayed at order 1, so its books' quadratures set the step (9 336 steps for a 2 s spin-up at 1e-6, steps growing as 1/√rtol, the books off by about 0.26·√rtol); IDAS's order decrease is now decided on the books' errors too (96 steps, the books 2e-10 off) |
| WP6 fast mode, Python | `wp6/fast-engine-python` (merged) | Rosenbrock-W fast stepper; limit flags match the forward run's limit hits; the example projects' drive-cycle cases in fast mode (`ImportOptions::inverse`, DESIGN.md §10: the cycle prescribed, the Driver's pedal freed, inverse variants of the Driver, body, wheels, brakes and e-motor; an acceleration test and the hybrid, whose Script reads the pedal, refused with their reasons; judged by `engine/judge/fast.py`); input events (FMI 3.0) at a trace's breakpoints and a block's ticks, every mode checked against its crossing after each step, strict `when`s fired as the forward run loop fires them, the modes and clauses on a mode set where its crossing leaves zero following at once (DESIGN.md §10); every bundled cycle runs on both battery-electric cars (54; 9 stopped on a singular Jacobian that named nothing before, 2 raised flags the car never reached): the inverse variants follow the pedal beyond full throttle and brake and have one root (no saturation leaves the pedal free, the tyre's slip held to its grip, a supply window flagged, not cut), the inverter draws nothing standing still, an emptied battery is flagged, every solve kept to the root that continues from its consistent point, a singular Jacobian names the variables it leaves free; fast mode's charge used within 1 % of the full dynamic run's on all 61 cases with a reference (−0.76 … +0.02 %; New York's city cycle was 1.43 % over without a flag, and on 7 of the 9 example cases 25 to 48 % short before the input events), −0.05 … +0.07 % on the speed the full dynamic run drove, a cycle changed at round-off level changing it by 1.5e-7 at most and no flag, its energy on EPA's four reference cars within 1.3 % of FASTSim 3.1.0's given the same cars (mean 0.92 %), samples added on a trace's lines changing nothing (a property test); engine facade, whose `Started` wrapper forwards every `ModelFunctions` method (a test fails if one is missed); the Python module `lightsim_engine` (build, simulate, set_params, sweep, diagnose, NumPy arrays, interpreter lock released, plain errors; bit for bit the golden comparison's run on the BEV and hybrid cases, DESIGN.md §13); Script blocks without Python (`lsim-script`: a strict subset of Python whose results are the app's Script runner's bit for bit, checked against that runner as the app calls it; anything outside the subset runs on Python, a case that meets it mid-run is run again on Python; each call held to the worker's 2 s and 512 MB (every heap block its values and code hold counted) and to half a MiB of stack; DESIGN.md §9); numbers in JSON read exactly (before, about one in eight came back off by a unit in the last place); the app's backend runs drive-cycle and acceleration cases on the new engine when `LIGHTSIM_ENGINE=new` is set (today's engine is the default and the fall-back; Script blocks still run in today's locked-down worker there; `backend/app/solver/new_engine.py`), every fall-back with a reason code, and `LIGHTSIM_ENGINE_STRICT=1` making each a coded failure instead; that path judged by step 2's both-engines diff (`python -m benchmarks.back_to_back`: both engines on every field, the planted-fault verdict matrix, the result schema, exact speed traces, streaming, stop, replay, mutation testing of the verdict), its baseline in `benchmarks/back_to_back/baseline/README.md`, measured
before the wiring, after its evidence part, after that part's four fix rounds and after item 4
(live runs, a study's Stop, progress and live edits through the run's control: S1 and S3 pass (S2, the stop's latency, was not measured on Windows CI:
run 42709765031 stopped at a test_api.py failure; the acceptance's local
p95 on a loaded machine was 0.283 s live and 0.752 s for the study), the
stream equal to the result bit for bit, the stop's p95 0.18 s live and 0.55 s for a 16-point WLTC
study on a shared Linux machine, the marks of 0.25 s and 1.0 s to be judged on Windows CI, a replay
from the run's snapshot the same SHA-256, a live edit included; STATUS 7 of 11), and after
item 5 (FMU parts, text components, quick mode: TEXT passes, 92 parts written as text the built-in
parts' results to the SHA-256; QUICK fails on the energy recuperated and the internal losses, up to
1.75 % from the full run's on 6 of the 9 cycle cases it runs, every other row within the 1 % band;
FMU not measured on Linux, and not measured on Windows CI either; STATUS 7 of 11 as the
acceptance of 9 and 10 November counted it) (the verdict, the
energy report, part energies, duty, limits and references from the run's
evidence: lsim-py's integrals, trace from the dense output, table records,
per-part books and events; ANALYTIC and META pass, ENERGY's E1 and E2
pass and its E3 is vacuous, so ENERGY is too: no registered case meets a
limit on either side, and the one probe that does fails E3's mark while
the forward car falls behind the cycle, which needs a pass mark of its
own before such a case is registered; no planted fault hidden, 20 of them now a case's own value; a run reading a value outside its parameter's limits, which a study's point can hold, runs on today's engine with the code NEW-LIMITS, as do the 53 planted faults outside them); measured on one machine, release builds, against the start of this round: fast mode on the test car 16.6 → 6.0 ms (1.1·10⁵ → 3.0·10⁵× real time), its full dynamic run 1008 → 119 ms (the cycle read as a time table), the hybrid's UDDS 93 → 56 s, its mixed cycle 26 → 12 s (Script blocks without Python), the BEV's WLTC unchanged (2.7–2.8 s, about 650×); the golden comparison unchanged (199 of 201 figures, 984 of 1038 channels, books closed to 1.5e-9) | Speed against the average of comparable tools (the owner's goal since 15 October 2026, DESIGN.md §2; the fixed 10⁶× and 1000× targets are dropped): to measure. Today fast mode 3.0·10⁵× real time; full dynamic BEV WLTC 2.2 s on a 4-core VM after the merge with WP3's compiled books (about 820×), the hybrid's UDDS 42 s; the hybrid (33× real time on the UDDS since the merge; 25× before it) restarts the integrator at every controller output change (about 22 steps per 10 ms tick; going on without a restart is off by default for accuracy, WP4); Python 3.13 fails two of the backend's Script-safety tests (they pass on 3.11, CI's version, and failed before this work too); whether the app may run Script blocks on the native runner instead of the worker is the owner's call; on the new engine's path in the app, one planted fault today's engine warns on comes out a success (bev-car's Driver with no P gain: the new engine's PI, LimPID's back-calculation, follows the cycle within 1.6 km/h where today's lags 17 km/h; the Drivers' laws differ; the new Driver can also ask for more recuperation than the battery takes, where today's never asks it), 1 090 of the 1 917 differences against today's engine are unclassified (the acceptance of 9 and 10 November: the hybrid's channel minima, maxima, values and means; every battery-electric item's part energies in and out; the hybrid's peak powers and its energy in reverse. The tenth measurement had 852 of 1 498, from these causes: the channels' 270 of before; the gears' rule in the reports' gear rows; the wheels' and brakes' flows each way from a 0.1 s trace; the books' remainder of 1e-10 against today's 0; duty minima at the first instant; a checked battery limit's time over it, which today's counts in whole steps), its duty RMS rides on the integrator's steps (not error-controlled quadratures), a table guard counts a read in a branch the run does not take (the E-Motor's drag table while powered: the path judges such a record for the share of the output points in the branch today's engine reads it in, a stretch between two points missed; an axis set to Error there stops the run, which then runs on today's engine with NEW-FAILED), and FMU parts, text components and quick mode are wired on the new path (TEXT passes: 92 of 92 parts the same as the built-in parts; quick mode runs 9 of 16 cases and refuses 7 with listed codes, and QUICK fails its 1 % band; the FMU probe item runs, and FMU is not measured against the Reference FMUs), and so are live runs, a study's Stop, progress and live edits, through the run's control (stop latency not measured on Windows CI, whose run 42709765031 stopped at a test_api.py failure); Python API: fast mode for project files, FMU parts; wheels; fast mode for a car whose sampled controller reads the pedal (the hybrid: its supervisory controller would have to be inverted, or its outputs freed instead of the pedal); the full dynamic run of the 805 km long-haul cycle, which empties the battery, stops where the battery empties (14 881 s on the aerodynamic BEV, 14 541 s on the BEV), naming the E-Motor's equation that cuts its torque to what its supply gives (before, on a bare SUNDIALS flag −4; fast mode runs it and flags the battery from the second it is empty); the inverse model has no stiction and no slip below 0.5 m/s (on the driven speed fast mode is within 0.07 % of the full dynamic run) |

## Run-loop issues from the golden comparison: resolved (`wp4/solver`)

- A `when` condition made true by a sample tick's new outputs fires at the
  tick (its value before the event is the one before the tick).
- Mode changes a tick or a time event makes at its instant are scheduled,
  not an event storm; the golden harness's allowance is gone.
- A `when` condition already true at the start: decided as Modelica does
  (nothing fires at the start; it fires once it has been false and becomes
  true again), documented and tested.
- Event iteration re-checks the conditions with the iteration variables
  solved for the new discrete values.
- A tick a few ulps before the end time is that instant (no "tout too
  close to t0"); the output grid ends at the end time exactly.
- A restart hands IDA y' in full (z' too), skips the second consistency
  solve and sizes its first step from x''. Going on with the history after
  a slight change (a light restart) is opt-in: its error accumulates over
  a long run (the review: 57 tolerance units on a 10 000-tick ramp); a tick
  whose outputs reach nothing integrated goes on exactly.
  `suppress_algebraic_error` was measured and stays off (its errors grow up
  to 8× on the exact-answer suite's DAEs).
- A condition on time alone (`time >= c`) is an exact time event at c; its
  right limit holds only while its time is still now (a timer re-armed at
  its own instant, `t_last := time`), and a root SUNDIALS reports at a
  scheduled time joins it.
- A strict `when x > 0` from x = 0 fires as x leaves zero (Modelica).
- A gear shift, declared by the gearbox as a rigid engagement, keeps the
  momentum of everything the gears tie together, and that loss is the
  gearbox's. A tyre passes no impulse (its force is bounded by its grip):
  its slip relaxes after the shift through its own law, inside its grip
  or sliding at it, integrated, passing the momentum on to the vehicle
  over that time, its loss its own (today's engine relaxes a gripping
  tyre's slip at once; a fully resolved two-axle car agrees with the new
  engine, not with that). Couplings a model declares stiff and unbounded
  still pass an impulse on, judged after the rigid stage. Nothing else
  starts a projection, what a `reinit` set stays, and a cascade of
  engagements at one instant is projected to its end or stops the run
  naming it.
- `Integrator::consistent_z` fails by default (a DAE backend cannot skip
  it silently); the run report counts inert ticks apart from light
  restarts.
- The energy books take each stored energy's rate exactly (forward-mode
  differentiation through the assignments; the model's x' on IDA): the
  finite difference before it lost precision whenever an entry of the
  state passed zero while moving, and the hybrid's books closed to only
  1.6e-6; now 1.5e-9 or better on every golden case.
- Tables read along time (a driving cycle) stop the integrator at their
  breakpoints, so a condition they drive is not stepped over while
  nothing integrated moves.
- An output time at an event records both sides (`SimResult::left_limits`
  beside the values after it, only the channels the event changed); the
  golden comparison takes the side today's engine records.
- Every sampled block due at an instant ticks in one event: an output
  point there shows the values after all of them.
- A declared stored energy or loss may read a table: the books read the
  model's own interpolants (they were NaN, and the default run stopped at
  its start), the rates through tables and time exact; a zero direction
  has a zero rate (no `inf · 0`).
- A condition on an explicit function of time (`sin(2π time / T) >
  0.95`) is not stepped over while nothing integrated moves: its sign
  changes are found ahead and reached exactly; one that also reads
  states (a driving cycle's target against a speed, a motor's limits
  from its 2-D maps) is checked on every step, by a certificate where
  one holds and along the dense output elsewhere (the polynomial the
  integrator interpolates with, bounded rigorously over the step on
  SUNDIALS; on diffsol up to an estimated round-off), and
  the step ends at a pulse root finding did not see; one moved only by `noEvent`
  comparisons is left to root finding, as `noEvent` asks; what cannot be
  searched is named in a warning.
- Blocks ticking at one instant read the iteration variables as the
  blocks before them left them (solved again when needed), and a
  computed input at the instant it is read.
- A model that does not give the tables its books, conditions, time
  events or impulse projection read does not start; books computed
  without error control are flagged.
- The breakpoints of a table whose position moves are recomputed after
  a discrete change (no stale stops).
- A `when` on a variable solved from an implicit equation (`x > 0.5` with
  `x³ + x = z`) fires once per crossing: where solving the iteration
  variables again at the event put the condition back a little short of
  zero, the restarted integrator saw it cross again and the `when` fired
  two or three times (43 of 140 runs; OpenModelica: one at every
  tolerance); the condition is now held on its side until it gets there.
  A mode on one, which its relation set back at the event, stayed off
  until the integrator's next step end (its integral 1.6e-2 short at
  rtol 1e-5); the integrator now restarts there and meets the crossing
  again (DESIGN.md 8.2, *Conditions on iteration variables*).
  Complementary `when`s on one (`x > 0.5` beside `x < 0.5`, or an
  `elsewhen`) fired at each other's crossings, event iteration reading
  the conditions without the hold: since 24 October it reads them as
  the integrator does, and each crossing fires its own direction's
  clauses alone (both crossings inside one step stay a known limit).
  A condition on one is held only where the crossing's early location
  explains why it reads short, never where the event itself moved it
  back (its own `when`, a sibling, a `reinit`, a value it froze, a
  rounding wider than the solve's), read where the crossing really is;
  and every hold has a time limit: the event that makes it works its
  time out, and if x does not get across by itself in eight times what
  its shortfall needs (at the speed x has after the event where the
  condition is on the crossing's line, however it is written, else at
  the speed it had), it is read as it is, and its opposite `when` fires
  there; a later event works the time out again and can only shorten it
  (step 3, 12 November). A hold that is wrong can so hide at most its
  width of x, for no longer than x needs to cross that width at its
  speed at the event that made it: within the solver's timing precision
  where no event changes x's speed, K times that where the crossing's
  own event slows x K times (round 4, the hold rule: DESIGN.md 8.2,
  *Conditions on iteration variables*). On diffsol and the stateless
  backend the opposite `when` of a crossing's own move now fires (it
  never did). The holds suite (`engine/judge/holds.py`, 364 770 counted
  runs of every shape the reviews and re-checks found, against
  hand-worked counts and times), at step 3's engine: 352 626 right,
  2 026 bounded (an extra or a lost pair of firings within the solver's
  timing precision), 284 within the time limit where an event slows x, 1
  within the known limit below, 7 801 within the other named limits,
  2 032 wrong. Of those, 1 429 (1 345 solver stops, and 84 runs where
  diffsol's own x drifts below the line it should stay above) are wrong
  at 4d24528 too, and 603 are re-check 5's shapes (mostly diffsol never
  reporting a crossing after a restart, at every build, no holds
  included); one run right at 4d24528 is wrong (the chatter of the known
  limit below). Step 3 (12 November) closed the first of the two holes
  recorded on 30 October (a hold from a crossing that an event then
  stopped just short of its line was timed again at a later event from
  x's creep, and its back and the next forth were lost for good: 534
  suite runs, now 0) and the second where a time crossing beside the
  crossing changes nothing x reads (tev: 2 runs in the limit and a
  chatter, now right). Known limits: (1) on diffsol only, a crossing it
  reports at a `when time >= t2` that itself slows x gets the short
  limit, and the slowed re-crossing is never reported (1 run in the
  limit, 1 chattering; the rule cannot tell that slow from a stop, where
  reading the crossing as its own made 135 suite runs wrong); (2) a
  user's threshold set exactly at a value the model holds (a `when` on
  battery power at 80 kW beside the Accumulator's 80 kW Output Power
  Limit) stops the run with an event storm at rtol 1e-6 on every build,
  no holds included (at 0.706 s here, and at 0.210 s at 1e-8); at 1e-4
  it does not stop but counts 125 to 135 firings, by build (125 at 88b5e2f, 135 at 4d24528); since step 3 the model's preparation warns
  of it (`WHEN-AT-LIMIT`, naming the `when`'s part, the part holding the
  value and the limit). Neither reached a user then (20 October; since 17 November the new
  engine is the app's and a text component is a project file edit away):
  users ran today's Python engine, the new one was opt-in and not in the
  installer, no library component has a `when` on a solved value, the golden cars make
  no hold, diffsol is not selectable, and an equation-text part (step
  2's text components, merged 10 November 2026) runs only on the new
  engine, from a project file edit. Also known: a mode and a `when` on
  one relation can read two values at one event (mode read), the event
  storm beside a mode, and diffsol losing a crossing right after a
  restart.

## The vendored IDAS against SUNDIALS 7.9.0 (20 October 2026)

The engine's IDAS is 7.1.1 with `sundials/lsim.patch` (an order decrease is
decided on the states' and the books' errors together, DESIGN.md 8.1). It
was checked against the 7.9.0 release; the vendored copy stays at 7.1.1
(moving it moves every result, and is a separate decision).

- The bug is still there: `IDAQuadTestError` is the same text in 7.1.1 and
  7.9.0, its guard (`knew != kk`) included, and the changelog from 7.2.0 to
  7.9.0 does not mention it. The patch applies to the 7.9.0 release as it
  is (160 lines further down).
- A short C program (IDAS, `y' = 1`, the quadrature `z' = y²` under error
  control) takes 1 422 steps at rtol 1e-4 and 361 976 at 1e-10 on both
  releases, never above order 2, with z off by 1.0e-3 and 1.1e-6; with the
  patch it takes 42 or 43 steps at every tolerance and z is off by 9e-15 at
  most. The program and a draft issue for LLNL are with the owner; nothing
  is filed.
- SUNDIALS' own `idasSlCrank_dns` and `idasAkzoNob_dns`, built from each
  release: as released they reproduce the shipped outputs to the last
  digit, but for 7.1.1's slider-crank G in its 12th digit (the build prints
  3.3366160662909388, the value 7.9.0's `.out` has, against the shipped
  3.3366160662934146). With the patch, on either release (the judge's
  `sundials` builds it on both: every count of every row the same), they take other
  steps (312 instead of 251, 473 instead of 500); every printed solution
  digit of Akzo Nobel is the shipped one, 70 of the slider-crank's 78 are
  (the rest one unit of the last digit away), and G is closer to its
  independent value in both. A patch for the zero case alone (the decrease
  is revisited only where the states' errors are all exactly zero) leaves
  both outputs byte for byte and mends the program above, but not the
  engine's cases whose states' errors are round-off rather than zero (8.1,
  measured earlier), nor the same program with `y = t²`, whose states'
  errors are round-off: as released and with that patch it never goes
  above order 4 and takes 1 140 steps at rtol 1e-10, with the patch 93.
- From 7.1.1 to 7.9.0 the order and error-test code of IDAS and CVODES is
  unchanged, and the two releases agree on the steps and solutions of the
  eight of SUNDIALS' examples we ran. Three changes can still move a
  number: the quadrature's first derivative is set after `IDACalcIC` (7.8.0),
  `TOO_CLOSE` is returned at more first calls (7.6.0), and the linear
  solver's counters are reset at a restart (7.6.0; statistics only).

## The library Driver's anti-windup (20 October 2026)

The solver work's item D (the merge review's finding 37), judged from
outside (`engine/judge`: `msl-pid-controller` and `driver.py`).

- **The cause.** The Driver froze its integral while its command was held
  at a limit it pushed against (conditional integration, as today's
  engine does), written as a mode. A car held at full throttle that fell
  behind and caught up met the mode's boundary with both sides driving it
  back: frozen, the command falls below its limit; integrating, the
  integral pushes it above. It slid along the boundary (Filippov sliding),
  and the run loop, which switches a mode only at an event, stopped it as
  an event storm (DESIGN.md 8.2): the Battery Electric Car at 6000 kg on
  the WLTC at 961.83 s, at 19 270 kg on its city cycle at 2.64 s.
- **The fix.** The anti-windup is Modelica `LimPID`'s back-calculation,
  which has no mode: der(I) = err + (cmd − cmd_u)/(ki·Tt), Tt = Ni·Ti,
  Ti = kp/ki, Ni = 0.9 (`blocks/vehicle.rs`). Inside the limits it is the
  old equation. `lsim-project/tests/driver.rs`: a point car held at full
  throttle follows back-calculation's closed form (speed and integral to
  5e-9 and 8e-8 at rtol 1e-8; it stopped as a storm at 92 s before); the
  review's two cars run to their ends, inside the speed-trace rule's band
  wherever no pedal is fully down (both stopped as storms before).
- **MSL's `PID_Controller`** with the Driver as its `LimPID`, against the
  library's reference result (six signals, each relative to its largest
  value): with the frozen integral 1.6 off at every tolerance, the limit
  left 6.5e-2 s late; now 5.1e-3 at rtol 1e-4, 8.9e-5 at 1e-6 and 1.2e-4
  at 1e-7 … 1e-10, where OpenModelica's run of the original example is
  too: the reference's own accuracy (Dymola at tolerance 1e-6; its limit's
  instants are 1.2e-6 s off both). Beside OpenModelica's run at the same
  tolerance the engine's differs by 4.0e-3 at 1e-5, 1.3e-5 at 1e-8 and
  1.6e-7 at 1e-10 (the spring's relative speed, the most sensitive signal;
  the controller's integral by 5.3e-9), the limit's instants by 2.9e-10 s.
- **The map** (`driver.py`): the Battery Electric Car at 1 to 25 t on the
  27 bundled cycles and its own city cycle (19 270 kg too), 701 runs, each
  driven trace judged by 40 CFR 1066.425(b) with its allowances. Before:
  191 inside, 1 outside only where the car was too fast with its brakes
  fully applied, 504 stopped as event storms of the frozen integral (the
  first at 4 t, on the LA92 and the US06), 5 with a bare SUNDIALS flag
  (long-haul at 1 to 5 t). After: 588 inside; 75 outside only at full
  brake, the car unable to brake as the schedule asks (on 11 of the 28
  columns, from 10 t on the LA92, 15 t on the US06, 18 to 23 t on the
  other nine); 37 inside only by the rule's allowance for a car at its
  maximum available power, standing at its empty battery on the two
  long-haul cycles; 1 stopped with an event storm the run loop names (the
  battery's minimum-SOC mode, 93 switches in 2.1 s as the car, coasting at
  its empty battery, began to recuperate: long-haul at 11 t). None is
  outside where the Driver could have helped, and none ends on a bare
  flag. The 192 runs that ran before and after: 22 437 127 → 22 484 196
  steps, 2 842 885 → 2 867 306 error-test failures, 20 927 → 20 033
  events, 285 → 281 s of CPU.
- **Found on the way and fixed**: the E-Motor at an empty battery. Its
  supply's share was still solved while the inverter was off, and with
  no room for the spin losses the share whose power fits is a generator
  torque that grows as the rotor slows; below about 4 rad/s there is
  none, and IDA stopped with a bare flag -4 (corrector convergence). With
  the Driver's fix alone, 37 runs stopped so (long-haul at 24 of its 25
  masses, long-haul-100km from 13 t) and one with the run loop's "no
  progress" naming the share (long-haul at 11 t). The share is not solved
  while the inverter is off now (DESIGN.md 12.2,
  `lsim-project/tests/motor.rs`), and those 38 runs are the 37 and the 1
  above.
- **Today's engine beside the new one** on the heavy cars (6, 12 and 25 t
  on the 26 bundled cycles but long-haul, and 6, 12, 19.27 and 25 t on the
  city cycle; 82 runs, today at 10 ms): the same verdict in 78; in 4 (the
  FTP-75, its motorcycle version, the UDDS and the US06 at 25 t) today's
  engine has occasions the rule counts against its Driver where the new
  engine's are all at full brake: on the same occasions its Driver lets
  the brake up (to 0.94 … 0.99) for the last 0.1 to 0.3 s, the car still
  0.2 to 0.7 km/h too fast. A frozen integral lets the command off its
  limit while the error is still large; back-calculation pulls the
  integral toward cmd_u = −1 + Ni·kp·err, beyond the limit until the
  error is nearly gone. The consumptions differ by up to 1.4 % at 6 t,
  1.6 % at 12 t (both the NYCC) and 2.0 % at 25 t. Some of that is
  today's 10 ms step (at 1 ms today's engine moves by 0.03 to 0.8 %, most
  on the NYCC); the rest is the anti-windup. Today's engine at 1 ms with
  back-calculation in place of its frozen integral (`driver.py today
  --back-calculation`: a check in one process, today's engine itself not
  changed) agrees with the new engine in the five cases checked (the NYCC
  at 6 and 12 t; the WLTC's medium phase, its city part and the US06 at
  25 t) to 0.05 % in the energy its battery delivers, 0.13 % in
  consumption and 0.03 % in distance, the recuperated energy to 0.54 %;
  at 25 t its speed to 0.11 km/h and its pedal to 0.018, where the frozen
  integral's pedal is up to 0.76 away; and its US06 at 25 t is then
  outside only at full brake too. On the review's WLTC car at 6 t the new
  engine's consumption is 0.02 % from today's at 1 ms.
- **The golden comparison** (14 cases): one moved, the hybrid's UDDS, by
  at most 1.6e-5 of a band (12 figures, 73 channels, none across its
  band; steps 3 022 879 → 3 022 291, events 118 074 → 118 072). No
  golden car is held at its Driver's limit (a build with the mode taken
  out and nothing in its place reproduces every case to the last digit);
  the integral's equation now reads the command before and after its
  limits, which is the same to the bit inside them, but the Newton
  matrix is not (the integral reads itself through the command), and in
  the hybrid's 118 000 events the rounding of its solves moves a clutch
  event 2.7e-10 s at 163.05 s. Every other case is the same to the last
  digit, the books closed to 6.6e-10; the E-Motor's fix moves none. Not
  slower: the whole comparison took 101.0 and 102.7 s of CPU against
  103.0 and 102.7 s for cb76842's build, the two alternating
  (`lsim-project/golden/README.md`).
- **Left**: the battery's minimum-SOC storm above (the battery's, not the
  Driver's); the 75 runs at full brake are the car's (its brakes sized
  for 1.9 t), not the Driver's. The library's PID block (`control.pid`)
  keeps today's conditional integration as a mode (the app documents
  that its sum stops growing at a limit), so a loop that slides along
  its limit stops there as a named storm (fixed on 17 November: the PID is now
  today's discrete controller, see "The switch-over"). Only the Battery Electric Car
  was mapped. The rule is read on a 0.1 s output grid (an occasion's
  length known to a step; 1 s on the 83 042 s long-haul cycle). SAE
  J2951's drive-quality metrics, which 1066.425(j) asks for, are not
  computed: the standard is paid for.

## Known issues left at the end of step 2 (9 November 2026)

The owner's decision of 9 November: the problems the mismatch sweep's last
re-check (re-check 5, at 55e293f) left open are recorded here as known
issues, not fixed now. Step 2's acceptance was run on 9 and 10 November
at 1debfc4 and did not pass (see the section below).

- **A case handed back before its first point turns success into a
  warning.** The note of a fall-back before any point (and quick mode's
  for a case run in full) is a warning, so a run today's engine finishes
  with success shows a warning: 241 of the sweep's app-style runs.
  55e293f left these out of the sweep's compare and its `[sweep]` measure
  after the measured run. The 9 November entry in `acceptance.toml`'s
  `[[changes]]` records that afterwards and names them known issue (a),
  to be reported with their count. `sweep.compare` itself counts them as
  hand-backs; the count of (a) (241) comes from the acceptance's recount
  of the raw records, a script outside the repository. A likely fix: those notes at level info, with their codes, as
  `NEW-LIVE-RESTART`'s and the refusal before a run already are.
  (`docs/KNOWN-LIMITS.md` says so.)
- **A restart after `NEW-ERROR` counts as a hand-back.** `sweep.compare`
  counts a run restarted on today's engine after a path fault as a
  `NEW-LIVE-RESTART` hand-back, where a fall-back or a strict run with the
  same `NEW-ERROR` is a mismatch.
- **Two of the sweep's round-5 changes have no test:** `frontend/src/api.ts`
  passing the `restart` event to `onRestart` (without it the chart adds
  today's points from t = 0 after the new engine's), and `run_fault`
  giving the `live` setting a view on a case that is not live.
- **`overspeed:hybrid-car/case-hwfet:down` still differs:** the new engine
  adds the battery's "charging exceeds max charge power" warning (2 runs,
  1 fault), the 9 November entry in `acceptance.toml`'s `[[changes]]` excuses them
  as known issue (b), to be reported with its count, so the sweep line passes.
  `sweep.compare` itself reports them as its 2 mismatched runs; the same
  recount names them (b). (`docs/KNOWN-LIMITS.md` says so.)
- **Two Reference FMUs fail the FMU line's test, on Linux and on
  Windows.** With Reference FMUs 0.0.41 and fmusim 0.7.0,
  `test_new_engine_fmu.py`'s line test has 14 FMUs. On Linux (since 12
  November, fix round 3) 11 pass, 2 fail and 1 is skipped. Pass:
  2.0/BouncingBall, 2.0/Dahlquist, 2.0/Feedthrough, 2.0/Resource,
  2.0/VanDerPol, 3.0/BouncingBall, 3.0/Dahlquist, 3.0/Feedthrough,
  3.0/Resource, 3.0/Roberts and 3.0/VanDerPol. Fail: 2.0/Stair and
  3.0/Stair, where the new path stops the run with `RUN-BLOCK` when the
  FMU asks to stop the simulation at t = 8.8 s (2.0: `fmi2DoStep`
  returns discard). Skipped: 3.0/StateSpace, whose outputs are arrays, so
  it has no output LightSim can pin and nothing is compared. The 2
  failures are marked as expected failures (strict), see the step 2 close
  below. Windows CI run 43116535929 (989204b, the line's first run there)
  gave 10 pass and 3 fail, 3.0/BouncingBall the third: that was a defect
  of the test, not of the engine. The test asked fmusim for every output
  by name, `h_ft` too, which the FMU declares as an FMI 3 alias of `h`,
  and fmusim 0.7.0 refuses an alias by name (on Linux: "The requested
  output variable "h_ft" does not exist"; CI does not print fmusim's
  error text). The test now asks fmusim once per value and reads `h_ft`
  from `h`'s column (`fmusim_columns`, with a test), and 3.0/BouncingBall
  passes on Linux to the last digit against FMPy and fmusim. Windows CI
  has not run since that fix.
- **Docs:** `docs/spec/api.md` has no `restart` event (no fields: drop the
  points shown, the run starts again at t = 0), and
  the `sweep.md` that the sweep writes in its output folder
  (`sweep.summarise`) calls the app-style runs strict ("8052 strict runs
  compared", 2 684 of them app-style); there is no such file in the
  repository.
- **Fixed but not re-checked:** the judge's fix round 5 (2ef9b76, 95b945d,
  baseline-6 at e0b81e5) and the live runs' fix round 2 (0d74737) fixed the
  defects their last re-checks found, each with tests that fail without the
  fix, but no independent re-check ran after them.

## Step 2 closed without acceptance (10 November 2026)

Step 2's acceptance ran on 9 and 10 November 2026 on `work/step2` at
1debfc4, and an independent audit of it agrees on all 15 line states.
**Step 2 was not accepted:** of the 15 lines in its acceptance file, 6 pass,
7 fail and 2 could not be measured. The owner decided on 10 November to
close step 2 with the failed and unmeasured lines recorded as known issues,
to be taken up in later steps. `acceptance.toml` is unchanged: the marks of
the lines stay as written. The acceptance report is kept in the project's
private workspace.

The installed engine module was found out of date (installed before the
motor fix of 7 November, 955a90c). It was rebuilt from 1debfc4 for the
measurement; every raw record names the build it ran on.

Passed: SCHEMA, META, ANALYTIC, TEXT, SCRIPTS and SWEEP (SWEEP under the 9
November change: 2 684 faults, 241 runs of known issue (a), 2 of known issue
(b), 0 other mismatches).

Failed or not measured, with the numbers:

- **B2B fails.** 25 of 26 items are as expected; `probe/bev-performance`, a
  0 to 100 km/h performance case, is refused with `NEW-CASE-KIND` where it
  should run. 1 917 differences against today's engine: class a 0, class b
  147, class c 680, unclassified 1 090. Every item's ledger balances. The
  unclassified differences are the hybrid's channel minima, maxima, values
  and means; every battery-electric item's part energies in and out; and
  the hybrid's peak powers and its energy in reverse.
- **STRICT fails.** 114 refusals, all with listed codes (`NEW-LIMITS` 53,
  `NEW-FAILED` 36, `NEW-BUILD` 16, `NEW-BALANCE` 3, `NEW-LAP` 2,
  `NEW-CASE-KIND`, `NEW-CELLS`, `NEW-FS-EVENT` and `NEW-MISSING` 1 each),
  0 `NEW-ERROR`; 1 item refused that should run, the same performance
  case.
- **FAULTS fails.** 288 faults measured: 1 violation,
  `bev-car:el-driver.driver_kp:zero`, where today's engine warns and the
  new path says success; 0 hidden, 0 flips. Mutation testing of the
  verdict (mutmut 3.8.1): 1 391 mutants, 965 killed, 412 survived with no
  written reason (`survivors.toml` is empty), 14 with no tests. A class does
  not excuse a FAULTS violation: it needs a fix or the owner's dated
  decision on the pass mark.
- **ENERGY fails.** E1 passes (17 of 17) and E2 passes (5.4313902456001095
  kW against 5.431390245600108 exact), but E3 is vacuous: its 8 items meet
  no limit on either side, and a vacuous E3 is not a pass (29 October). It
  needs a registered case that meets a limit, with a pass mark for the
  forward car falling behind the cycle.
- **QUICK fails.** 16 cases: 9 run, 7 are refused with listed codes
  (`QUICK-KIND` 3, `QUICK-BALANCE` 3, `QUICK-SAMPLED` 1), 0 flagged. 11 rows
  are outside the 1 % band, on 6 of the 9 cases that run (aero-bev UDDS and
  WLTC, bev-car WLTC, hvac, winter and summer): energy recuperated up to
  -1.750 % (bev-car WLTC winter) and internal losses up to -1.395 %
  (bev-car WLTC).
- **NOSKIP fails** (its part c). a: 170 tests, 0 skipped besides the 2
  Windows-only ones, 0 failed. b: with the module hidden, 7 fail and none
  is skipped. c: `ci.yml`'s `engine-windows` job builds the wheel and runs
  the tests with `LIGHTSIM_REQUIRE_NEW_ENGINE=1`, but on run 42709765031
  that step was skipped, so the tests did not run on Windows CI at 1debfc4.
  The line's wording is ambiguous: read as the CI configuration, c is
  yes; read as the tests running on Windows CI, c is no and the line fails.
  The acceptance kept the second reading.
- **STATUS fails.** The harness counts 7 of 11 present (the energy report,
  part energies, duty, limits, references, live streaming and text
  components). Missing: the verdict (FAULTS), study stop and progress
  (STREAM S2), FMU parts (not measured) and quick mode (QUICK fails). The
  audit notes that a more literal count of what runs on the new path gives
  more than 7, and that the line fails under both counts.
- **STREAM: S2 not measured.** S1 passes (601 of 601 points equal on both
  live items, both engines) and S3 passes (5 replays with the same
  SHA-256, a live edit included; engine, version and solver options
  recorded). S2 is on Windows CI, and the Windows CI run 42709765031 never
  reached `test_stop_latency.py`. Local indication only, on a shared,
  heavily loaded machine: the new engine's live p95 0.283 s (over the 0.25
  s mark) and study p95 0.752 s; today's engine 0.246 s and 0.790 s. At
  the merge of 10 November (also local and loaded): the new engine's live
  p95 0.233 s, but its study p95 rose to 0.975 s, 2.5 % under the 1.0 s
  mark. **Measured on Windows CI for the first time** (run 43116535929,
  989204b, 11 November): the live stop fails, p95 0.296 s against the 0.25
  s mark (20 stops, all shown; median 0.176 s, maximum 0.308 s, 3 stops
  over 0.25 s); the study stop passes. S2 was a known issue (the owner's
  decision of 10 November), closed on 1 December ("Expected failures in CI").
  **The study stop at its mark (Windows CI, 12 to 16 November):** p95
  1.024 s (a02d591; it passed on a rerun) and 1.226 s (d19c5e7: 18 of 20
  stops shown, median 0.468 s, 6 of the 18 over 0.9 s). Measured on Linux
  on 16 November, on a shared machine (an indication; Windows CI is the
  judge): the phases of a point before the engine runs (today's model, the
  engine's build, the second model build of the live edits) take 0.02 s of
  a 1.7 s point (0.1 s in a worker's first), and in 20 stopped studies none
  of the 78 points that were running was in one when the stop came; a
  running point read the stop within 0.02 s and gave its result back within
  0.02 to 0.35 s. What the study waited for was its own loop: after a stop
  the wait set held the stop's finished future, so the loop spun, 5 000 to
  20 000 passes a second until the last point was back, and starved the
  pool's threads that hand the results on and feed the points it had
  already queued (up to the workers plus one, which cannot be cancelled and
  end at once), which then came back 0.2 to 0.5 s apart. Fixed in
  `studies.run_study` (the stop's future leaves the wait once it is set; the
  test counts the loop's passes, it does not time them). Same tree, same
  load, 20 stops of the new engine: p95 0.71 and 0.98 s before, 0.43 and
  0.43 s after (median 0.40 and 0.31 s before, 0.19 and 0.15 s after);
  today's engine, 10 stops: 0.74 s before, 0.43 s after. The phases before
  the engine run were not changed. The CI step now prints a stop test's
  result line when it passes and its reason when it is an expected failure
  (`-rsxP`). **On Windows CI after the fix** (run 43947526693, 58f952a):
  the study stop passes with p95 0.913 s (20 of 20 stops shown, median
  0.359 s, maximum 1.060 s, 3 stops over 0.9 s; the unstopped study 21.95
  s). That is one run, and the run before the fix (dd35ac4) passed too, so
  it does not show that the fix helped on Windows: the wait there still
  sits near its mark.
- **FMU: not measured** at 1debfc4. Not run locally (`LIGHTSIM_REFERENCE_FMUS` and
  `LIGHTSIM_FMUSIM` not set, and the line's FMUs are x86_64-windows), and
  on Windows CI `test_new_engine_fmu.py` never ran. At the merge of 10
  November it ran on Linux with the Linux build of the same FMUs, and on
  Windows CI run 43116535929 (989204b) for the first time: on both, 10
  pass, 3 fail (2.0/Stair, 3.0/Stair, 3.0/BouncingBall) and 3.0/StateSpace
  is skipped (see the known issues above). 3.0/BouncingBall's failure was
  a defect of the test, fixed on 12 November (fix round 3): on Linux the
  line is now 11 pass, 2 fail (the two Stair FMUs), 1 skipped. The line
  fails; a known issue (the owner's decision of 10 November).

**Expected failures in CI** (since 12 November). So that CI shows new
failures again without hiding these, the 3 tests that fail on Windows CI
run 43116535929 for the known issues above report XFAIL (an expected
failure) naming the known issue, each only for its own failure; any other
failure of the same test still fails (since 12 November, fix round 2: at
first each matched only the error's type, so another assertion in a
Stair case, or a live stop where nothing was measured, would have been
hidden as an expected failure). A fourth, 3.0/BouncingBall, is no longer
one: its failure was the test's own, and is fixed (fix round 3).

- `test_new_engine_fmu.py`, the FMU line's 2.0/Stair and 3.0/Stair:
  marked **strict**. Each fails the same way on every run, on Linux and
  on Windows CI (the same `RUN-BLOCK` text, word for word, in run
  43116535929's log); a fix makes the test pass, and strict turns that
  pass into a CI failure until the mark is removed, so a fix shows. A
  failure counts as expected only when its message holds the run's whole
  `RUN-BLOCK` refusal (`KNOWN_FMU_FAILURES`).
- `test_stop_latency.py`: S2's live and study stops had an allowance from
  12 and 17 November (p95 up to 0.4 s against 0.25 s, and up to 1.5 s
  against 1.0 s, reported XFAIL; a larger one failed). **Removed on
  1 December:** on the seven Windows CI runs from 29 November to 1
  December (from the result-cost work on) the live p95 is 0.074 to 0.153 s
  against 0.25 s and the study's 0.49 to 0.69 s against 1.0 s; every live
  stop was shown, and the study's 19 or 20. The runners differ by 1.5 times
  (a fixed test of 1.41 to 2.12 s), so a slow one is inside these. Before
  that work, three runs of 27 November: the live stop over its mark (0.41 s
  in one) and the study 0.76 to 0.97 s. A p95 over its mark fails now, for
  either.

The same run's two licence failures are fixed (12 November): FMPy 0.3.32
declares no licence in its metadata, so `scripts/licenses/clarifications.json`
now records it from its licence file (BSD-2-Clause, and BSD-3-Clause for the
FMI schema files frozen with it); and on Windows `test_licence_policy.py`
checked its Linux NumPy example against NumPy's Windows entry (the Windows
wheel's licence file does name the GCC runtime library; the test now checks
the example as Linux).

Why the Windows CI run failed (run 42709765031, `workflow_dispatch`, at
1debfc4; the branch's first run, before run 43116535929 above): "Engine (Rust) on Windows"
stopped at "Python module (tests)" in
`test_api.py::test_table_sites_lists_every_table_read_of_the_blocks`, which
still expects an entry for the E-Motor's power loss that 955a90c removed
when motor.rs began reading its maps at the speed held to the maximum. The
steps after it, among them the stop-latency, FMU and live tests of the new
engine in the app, were skipped. Three other jobs failed too: the Linux
backend and the Windows backend (`test_ai_skills.py`, whose generated
references are out of date; on Windows also `test_licence_policy.py`), and
the third-party licences check (`libzstd.so.1` belongs to no known project
and FMPy 0.3.32 declares no licence).

To be taken up in later steps: update that test and regenerate the skill pack (both done at
the merge of 10 November: the test now expects the loss map read at the
held speed, and test_ai_skills passes);
review the licence entries; then run `ci.yml` again on the fixed commit
and read the stop-latency and FMU results there. Class with evidence, or
fix, the 1 090 unclassified differences, and make `probe/bev-performance`
run. Fix the Driver with no P gain, or have the owner decide the pass mark
with a dated reason. Write a reason for each of the 412 surviving mutants or
add tests that kill them. Register a case that meets a limit for ENERGY's
E3. Fix fast mode's recuperation and losses, or have the owner decide the
band with a dated reason.

## Step 3, hard problems, phase 1 (12 and 13 November 2026)

`benchmarks/hard` (its manifest pre-registered before any run, 6be3f87;
later changes dated in it), one command: `hard.py all CACHE WORK`. The IVP
Test Set 2.4's 23 problems transcribed by script from their Fortran
(`fortran.py` runs each `feval` on symbols) and checked against the
gfortran-built originals at eight points to 1e-13 of each row's largest
term: all 23 match (the wheelset after a transcriber fix: an arm setting a
positive IERR is the model's, not a step rejection). Step 1's three hand
transcriptions match. SUNDIALS 7.1.1's six serial dense examples print
their `.out` files' numbers and counts line for line built against
upstream (cvPendulum's header prints its tolerances in another format) and
against the engine's own copy (lsim-sundials-sys's static library
`sundials_c`), except idasAkzoNob's steps and counts there, which the
engine's IDAS patch changes by design (it decides the order on the states
and the error-controlled quadrature together); its printed states are the
same. The same six examples transcribed from their C code (`csun.py`, each
checked against its C functions to the bit) and run on the engine at their
own tolerances: on IDA (every block implicit) all but cvRoberts print what
their `.out` prints within 100 rtol plus atol; cvRoberts misses at
t = 4e10 on every backend, where the `.out`'s own y1 (6.9e-8) is 33 % off
the exact value (2083/t = 5.2e-8) and the engine's is nearer, and at
t = 4e9 on the default path, where the `.out`'s y2 (2.1034e-12) is 1.0 %
above the exact value (2.0833e-12: the default path at rtol 1e-10 and
1e-11 agree to 7 digits) and the engine's (2.0702e-12) 0.6 % below: the two
errors together exceed the allowance. On the
default path idaRoberts' root comes 1 % late (y3 solved from the states
carries their error), idaSlCrank misses once by 1.4e-5 where y1 crosses
zero, and cvPendulum ends 95 m off its 1 m circle at 1e-5, with no
warning: its rod's length is kept only through its second derivative.
The engine's default run there (rtol = atol = 1e-5) starts on Adams with
fixed-point iteration and no linear solver, changes to BDF at t = 27.1 s
after repeated convergence failures, takes 1 645 steps and ends 95.7 m
from the pivot; held to Adams it takes 12 897 steps and ends 95.7 m off
too; held to BDF it takes 1 549 steps and stays on the circle (radius
0.9997). Upstream CVODE with Adams, fixed-point iteration and no linear
solver (how the engine runs its Adams method) ends 95 m off as well, in
12 939 steps: that run belongs beside the engine held to Adams (12 897
steps), not beside the default run, which changes method on the way.
Upstream's BDF leaves the circle too at some tolerances (55 m at rtol
1e-5 with atol 1e-7), so whether a run keeps it is the luck of the
method. RADAU5, DASSL and
PSIDE ran beside the engine's IDA (every block implicit), its default path
and diffsol at rtol = atol 1e-4 to 1e-10. What users of such models meet is
in `docs/KNOWN-LIMITS.md` (*The new engine on published hard problems*).

Engine changes from it (13 November): the run loop counts its steps
against `max_steps` (SUNDIALS counts its limit per call, and the run calls
it a step at a time, so the limit never ended a run: beam with every block
implicit at 1e-10 ran for hours, and now stops after 10 000 000 steps); a
state the equations keep at or above zero (an interval proof over the
assignments, made only when a step ends with one clearly below zero, and a
step an event cut back (a hold expiring, a pulse inside it, a state switch, a
clock tick that changes an output) is judged at the cut, not at the end the
integrator had reached) that a run takes below it is named in a run warning
(Robertson's blow-up at a loose absolute tolerance, which upstream CVODE
shares, was silent). Fix
round 2: a variable the model sets to a constant plus a weighted sum of
the states (Robertson's third species as 1 - y1 - y2, SUNDIALS'
idaRoberts form, whose blow-up stayed silent) joins the proof as not
negative while every step ends with it at or above zero (up to the
rounding of its sum, not the tolerance: a first try with the tolerance
told the ring modulator's y2 falsely, its rate being such a sum over
1.6e-8), and leaves it for the rest of the run once one does not; the
warning says the
result may be wrong from that step, not that it is. Integration is
unchanged (`tests/solver_guards.rs`).

## Step 3: fuzzing the engine's inputs (16 November 2026)

The plan is `benchmarks/fuzz/PLAN.md`, committed before the first run (a7c91b8); the targets are in `engine/fuzz`. Four targets feed the engine with machine-made inputs: `text` (the text format), `basemodelica` (the Base Modelica importer, which exists although the brief said it did not), `project` (edited example projects) and `params` (extreme parameter values). The one rule: every input ends in a result or a coded refusal within 30 s and 1.5 GB, never a panic, an abort, a hang, or a NaN or infinity reported as a result. Every run inside the harness is under a 10 s time limit and a 256 MB memory limit.

**Time spent, by the plan's rule.** At least 4 h of wall time per target; if the coverage count still grew in the last hour, 2 h more, up to 12 h. Rounds M1 to M4 took 9.05 h per target. In M4's last hour `text`, `basemodelica` and `project` still grew (+71, +1 261 and +90 edges) and `params` did not (+0), so the plan called for more, and the first report stopped there against its own rule. M5 (2 h) and M6 (1 h, up to the cap) followed on the final code. Result: `text` 12.07 h, `basemodelica` 12.06 h, `project` 12.03 h, `params` 9.05 h (replayed once on the final build, clean). At the cap coverage still grew a little in the last hour (+59, +56 and +7 edges): these hours did not exhaust the targets.

| target | executions | coverage (edges) | corpus (after merging) |
|---|---|---|---|
| `text` | 10 555 376 | 49 255 | 3 435 |
| `basemodelica` | 146 553 300 | 40 174 | 4 661 |
| `project` | 187 730 | 57 391 | 2 533 |
| `params` | 99 615 | 50 943 | 1 195 |

**What it found, all fixed at the root with a test that fails without the fix:**

1. A Base Modelica function with no output panicked: now the coded refusal `FUNCTION`.
2. Units whose exponents leave -128 to 127 panicked in the unit parser, the equation checks (`dims.rs`, `units_check.rs`), the derivative's unit (`system.rs`) and the Base Modelica importer's unit inference. The independent check found the last one after the first fix. `Dim`'s `*` and `/` no longer exist: only `checked_mul`, `checked_div` and `checked_pow` remain for a model's units, which return nothing on overflow (`Dim::pow`, which panics, stays for the dimensions the code names: no model input reaches it), and a name whose inferred unit would overflow keeps none.
3. A variable that is NaN or infinite was reported as a result: now `RUN-NOT-FINITE`, at the first output point it shows (and for a minimum, maximum or mean at the run's end).
4. A model that holds a part of its own kind overflowed the stack: now `COMPONENT-CYCLE`, naming the cycle. The test uses the input the fuzzer found.

The time and memory limits (`RUN-TIME-LIMIT`, `RUN-MEMORY-LIMIT`) came with it; `docs/KNOWN-LIMITS.md` says what they cover.

**Failures since the last fix (98975bc), and the bound they allow.** The three extended targets had no panic, abort, out-of-memory or NaN result in M5 and M6. Every slow input or timeout the fuzzers wrote (144 files: 78 in M5, 66 in M6) ran again alone without failure: the slow ones take 20 s (two harness runs, each stopped by the 10 s limit), and the timeouts come from WSL's clock stepping back, which libFuzzer reads as an endless unit. With no failure in N executions, the failure rate per input is probably (95 %) below 3/N: `text` N = 3 329 814 (below 9.0e-7), `basemodelica` N = 30 897 730 (below 9.7e-8), `project` N = 56 351 (below 5.3e-5), `params` N = 22 469 (below 1.3e-4 counting its last fuzzing run, 21 205 executions made on 6b62cae before the fix in item 2, and the 1 264-input corpus replay after it; params does not run the Base Modelica importer that fix changed, but on the replay alone the bound is 2.4e-3). These bounds hold for what these generators reach, not for every input.

**Open.** A 1 s run of the gear example with its `__LightSim_energy` line taken out (the fuzzer's input; the example itself runs to the end in 0.001 s at 2.78e18 N.m) at the fuzzer's exact torque, 2777777777777777700 N.m, takes 60 to 100 s before the integrator refuses it (`RUN-INTEGRATOR`, "made no progress"); at 2.78e18 N.m the same model had reached t = 4.6e-5 s of 1 s after 1300 s and was still running (the second check's run). The app sets no time limit. Inside the harness's 10 s budget both are a coded refusal, but for a person the first is slow and the second does not end (see `docs/KNOWN-LIMITS.md`). The fuzzing ran on Linux only; the Windows CI has not run on this branch.

## Step 3 closed (16 November 2026): what stays open

Step 3's four pieces are merged: the hard problems, the below-zero watch at a cut step, the fuzzing of the engine's inputs and the study stop's wait. None of the points below blocked a merge; each is a thing known and not done.

1. **The study stop on Windows sat near its mark** (well under it since 29 November; "Expected failures in CI"). After the loop fix its one Windows CI run gave p95 0.913 s against 1.0 s (the paragraph on the study stop above). On Linux the same fix halved it (an independent check, the two versions run in turn on one build: p95 0.69 to 0.95 s before, 0.33 to 0.43 s after). What a stopped study still waits for: each running point's result up to where it stopped (0.006 to 0.3 s to assemble, more the further the run got), its dump and its decoding on the server, and one round trip for each point the pool had already queued. None of these was changed. The CI log now holds the number on every run, so the next runs say whether Windows needs more.
2. **The live stop** was still the known issue of 10 November (an expected failure on Windows CI); closed on 1 December.
3. **The below-zero watch at a cut step.** Four planted changes to it (the recorded low, the largest value seen, a member leaving the watched set, the state handed over at a clock tick) are caught by no test, and no model was found in which they change a run's output. Its tests reach their case only through the steps CVODE takes on the machine they were written on; each test's comment names what to turn if a new CVODE moves them. With the diffsol integrator and the stateless one there is no error estimate, so the watch's floor stays at the start values.
4. **`DESIGN.md` has no section** on the below-zero warning or on the step limit counted over a run.
5. **A run the integrator cannot follow** can take minutes to be refused, or not end, and the app sets no time limit (the fuzzing section's last paragraph; `docs/KNOWN-LIMITS.md`).
6. **The fuzzing ran on Linux only**, and its hours did not exhaust three of the four targets (coverage still grew a little at the 12 h cap).

## The switch-over: the new engine is the app's engine (17 November 2026)

The owner decided on 20 October, 7 November and 16 November 2026: the new
engine becomes the app's engine with no fall-back to today's. Three features
stay refused, each with its code and a message, until they are ported: lap
cases (`NEW-LAP`), Formula Student events (`NEW-FS-EVENT`) and a battery
built from cells (`NEW-CELLS`, until its port of 21 November 2026, below;
it runs now). A fourth, a hybrid's charge-balanced case,
was refused (`NEW-BALANCE`) until charge balancing was ported on 17 November
2026 (the owner's yes of that day); it runs on the new engine now, and
`NEW-BALANCE` no longer exists. Today's code stays in the repository (the new path uses its
model builder and its result-judging code; `LIGHTSIM_ENGINE=today` runs it
for developers and for the both-engines comparison; a replay of a run stored
from it runs on it) but no run of the app uses it. There is no public
release: the lane ends with a Windows installer the owner tries. The work
was one lane, `work/switch`, in five pieces (the sixth, an independent check,
comes after this one).

**1. The installer holds the engine** (`fba6de6`, `45494dd`, `75723a2`). The
build compiles the Rust module `lightsim_engine` with maturin, installs it
and freezes it into the backend (`LIGHTSIM_FREEZE_ENGINE=1` stops the freeze
when it is missing); the notices list the module as LightSim's own file with
163 third-party Rust crates, SUNDIALS 7.1.1, CORE-MATH and musl's fma (all
permissive). Windows: the installer build, its silent and MSI installs, the
click-through and the smoke test (engine `new` on every run) passed on the
first dispatch (run 43960421157); the build went from 16 to 22 minutes and
the installer artifact from 269.9 to 309.6 MB.

**2. Performance cases run on the new path** (`d9b818f`, `2df6e3b`,
`899ecea`). The library Driver has a performance variant: full throttle
until the speed first reaches the target, then its PI command (the integral
frozen while the throttle is forced; one line, an error of 1e-9 m/s, both
forces the throttle and latches the target as reached, because a split line
chatters into a `RUN-EVENT-STORM`). The probe's time to 100 km/h is 7.123 s
against today's 7.126 s (1 ms step; 7.102 s at 10 ms); 14 of 15 performance
cases agree within the band of today's own 10 ms and 1 ms runs, and the
hybrid's 80 to 120 km/h test (12.36 s against 10.41 s) was an initial-state
difference of the Engine, fixed on the main work branch (an engine's clutch that a
controller commands starts open: 10.420 s). A found defect was fixed with it:
the new path ignored a case's end Distance and Laps for every kind but
acceleration (a city cycle to 3000 m ran 7.29 km and 600 s; now 3.0 km and
195.009 s, today's 195.01 s). The back-to-back harness has a probe for it.

**3. PID and Lookup blocks, tables in unused branches** (`ac48390`,
`db66884`, `2450432`). The cause of `NEW-LIVE-PID` was the block: a continuous
PID whose anti-windup was a mode that drove the state onto its own boundary,
which the run loop can switch only at an event (an event storm at 309.4 s on
the BEV's city case). The PID is now today's discrete controller (a sampled
sub-block, 10 ms or its Sample Time), and a Lookup with a Sample Time over
10 ms holds its inputs at today's instants, sampling 1 ns after each so that
an output point holds the value before the tick, as today's. An axis set to
Error now stops a run only where the branch that reads the table is taken
(`RunInfo.table_when`, `Loop::read_in_use`): the E-Motor's drag table, the
Engine's three fuel-map reads and the Climate's demand table. Both-engines
sweeps: 105 sampled faults and 772 Error-axis faults, 0 mismatched runs;
the 173 runs where today's succeeds and the new one stops are all parts
connected to nothing, which today's engine leaves out. Golden comparison 0
differences in 11,347 values throughout.

**4. The default** (`b28c855` and the commits after it). With the variable
unset every case runs on the new engine; a case it does not run, or that it
refuses or stops, fails with *Not run* and its code, and nothing falls back.
`LIGHTSIM_ENGINE_STRICT`, the fall-back branches, the restart of a live run
and the AI tools' `progress_only` emit were removed. Quick mode refuses what
it cannot run instead of running it in full. Windows CI is true and green on
it (run 44161342487, every job; the installer build 44161347642): Linux
backend 2389 passed, 29 skipped, 82 expected failures; Windows 2339 passed,
80 skipped, 81 expected failures; the browser tests 196 passed and 9 marked
as expected failures; the smoke test reports engine `new` on every run.
Before the flip the suite, on today's engine, was 2445 passed, 1 failed (the
known Reference-FMUs version test), 15 skipped, 2 expected failures; the
first run after it 352 failed and 206 errors, sorted by cause into
`backend/tests/engine_marks.py`: 179 tests of the four features and 58 of
today's own workings run on today's engine (the reference for the port), 40
expected values replaced after each was checked to lie inside the two engines'
band (`scratch/lanes/switch-expected-changes.md`), 83 defects of the new path
recorded as strict expected failures with their codes. Two root fixes with
the flip: the lab and fuel rows ignored a case's own battery and tank values
(a 50 % charger gave 12.92 kWh/100 km instead of 22.23), and a scaled or
repeated bundled cycle got phase rows it should not have.

**5. The documents** (this piece). Merged first: the main work branch's 10
newer commits (the Driver's wired inputs in an acceleration test, a DC-DC
converter feeding a battery bus, the Engine's rev limiter held in a band, the
study-stop ceiling), no conflicted file; 11 of the expected failures they
fixed pass now and their marks are removed (6 acceleration tests, 2 fuel cell
tests, the hybrid's low-battery test, the rev limiter test, one limiter test);
the reasons of six others they changed are updated, and one test, which reads today's
integrator row, moved to the group that runs on today's engine. The pages that say
what runs: `docs/KNOWN-LIMITS.md` (a section "Does not run in this version",
the refusals and defects below, the bullets the PID, Sample Time, table and
performance work removed), its copy in the AI pack, the README (how a
developer builds the module, `LIGHTSIM_ENGINE=today`), CONTRIBUTING, the help
pages and the in-app texts of the four features, the validation page (the new
engine's eight gaps, mean 4.1 %, largest 7.5 %; its exact-answer tier does
not run), the release notes, `DESIGN.md` §13's account of the app and the
back-to-back harness's documents.

**What is refused.** The three features above (lap cases, Formula Student events, and until 21 November a battery built from cells); `NEW-LIMITS` (a value outside
its parameter's limits, a study's point or a case's own Ambient or Vehicle
value, which today's engine clamped and Data Checks never see); the engine's
own refusals and stops (`NEW-FAILED` with its codes); quick mode's
`QUICK-*` codes. Two refusals beyond the owner's four, an acceleration test of a car whose
Driver has Target Speed linked (`PORT-NOT-MAPPED`) and a DC-DC converter
feeding a battery bus (`BLOCK`), were fixed on the main work branch.

**What is open** (each with its evidence in the piece's notes; none blocked
the switch):

- The expected failures of `backend/tests/engine_marks.py` that remain: the Engine's fired switch and a machine at its maximum speed (a
  `RUN-TABLE` stop now), tables stopping in the engine's own words and
  giving no partial result, the reference suite's coast-down model
  (`SINGULAR-LOOP`: the validation page's exact-answer tier), a battery driven
  to its limits and an empty battery's consumers (`RUN-INIT`), notes and rows
  today's engine wrote and the new path does not, and 26 tests whose numbers no
  class explains (gear shifts, load transfer, coasting up a grade, a clutch
  that never locks exactly, Traction Control, an Engine coasting in gear).
- `NEW-LIMITS` as an input guard, or clamping as today's engine did: the
  owner's call. So is a part connected to nothing, which today's engine leaves
  out and the new one builds (a lone E-Motor fails `RUN-INIT`, a lone Climate
  Control `STRUCT-OVER`).
- The three remaining features' screens are unchanged (a Lap case kind, the
  FS events button and points table, the endurance study, Pack model
  *Cells*, lap calibration): hiding or greying them is the owner's choice;
  they carry a sentence saying they do not run yet. Charge balancing, whose
  screen (Charge balance) was one of the four, was ported on 17 November 2026
  (the owner's yes of that day): the P2 Hybrid example's three cycle cases run
  charge-balanced, each settling in 1 run. Quick mode refuses a case it cannot run
  where it used to run it in full: the owner may prefer the run in full.
- The examples' stored results are the app's engine's runs (22 November 2026,
  tests/update_stored.py; tests/golden/CHANGES.md, "Stored results from the
  app's engine"). The six Results screenshot baselines are regenerated on the
  CI runner (its commits carry no trailer line).
- The Engine's drag table is read in a variable of its own, so with its axis on
  Error it still stops a run where the engine is fired past the table's
  speeds; putting the read in its branch moves the hybrid's golden values by
  rounding (169 per case, about 1e-8): a re-baseline decision. The performance
  Driver's 1e-9 m/s line is a difference in kind from today's exact
  comparison. On a stiff model today's engine steps at 10/n ms; the new
  engine's PID and Lookup sampling stay at 10 ms (not measured). A live edit
  of a Traction Control or Script block's parameters is reported as made and
  never read by its host (found by reading, not run). The 1 ns sampling that
  makes an output point show the value before a tick covers the PID and the
  held Lookup only: a Script or Traction Control block with a Sample Time on
  the output grid shows the value after.
- A case that ends at a Distance runs to the whole duration first and again to
  the finish (up to twice the time; live, the second only, its progress ending
  at the share of the duration). Nine runs of the hard harness (`ivp-emep`)
  stop with `RUN-NOT-FINITE` since the per-point not-a-number stop of the
  fuzz lane; the same stop could refuse an app run whose unused branch is
  infinite at an output time. A run the engine stops after streaming points
  says *Not run*.
- Build and CI: the Rust build of the module (6, 5 and 3 minutes in three
  jobs) is not cached; the committed `THIRD-PARTY-NOTICES.txt` lacks six
  native-library entries that CI's Linux Python has (the licences job warns
  and every desktop build rewrites the file); NumPy 2.5.5 on Python 3.12 fails
  the notices check; maturin's bill of materials puts the build machine's
  paths in the wheel; the engine's and the notices' licence lists differ on
  MIT-0 and BSL-1.0; the notices file grew from 438 KB to 1.2 MB; the local
  build scripts were not run on Windows. The study-stop test on Windows ran
  at p95 0.78 to 1.23 s against its 1.0 s mark (an allowance up to 1.5 s
  until 1 December, then gone). `scripts/mcp/launcher.js` and `matlab/lightsim_run.m` read
  `LIGHTSIM_ENGINE` as the path of an installed engine, a name clash that is
  harmless (any value but `today` means the new engine).

## Step 4, speed: the dummy derivatives out of the error test (19 November 2026)

Step 4's first change, from the diagnosis of the same day (where the new
engine spends its time on the P2 Hybrid Car): in 98 % of the hybrid's
steps the step was set by the error test on two iteration variables index
reduction made, the final drive's and a brake's accelerations
(`der(el_fd.w_out)`, `der(el_brake_l.s)`).

Why, as measured (throwaway instrumentation, not committed): such a
variable is the derivative of a quantity the solver integrates, and the
error test's estimate for a derivative is one order in the step worse
than for the integrated quantity itself. With the step capped and halved
its estimate fell one power of h more slowly than the states' (on the BEV
at order 3 to 4 by 2^2.0 to 2^3.3 per halving, the states by 2^3.2 to
2^4.4), at 2 600 (BEV WLTC) and 25 000 (hybrid) times the largest state's;
it set 79 % and 98.5 % of their steps. On the cruising hybrid the uniform
absolute floor (atol 1e-8 × nominal 1, whatever the unit) binds besides:
an acceleration of about 1e-5 rad/s² held to 1e-8. The weights are not
wrong for these models (every nominal is 1; a dummy derivative copies its
integral's), and a looser floor alone does not cure the BEV (scaled ×1e6,
a relative-only test, 150 602 steps against 135 991 with the dummy
derivatives out). SUNDIALS' IDAS guide encourages `IDASetSuppressAlg`
for systems of index 2 or more, whose higher-index components these are.
Nothing jumps but at the controller's ticks, which the restarts handle.

IDA's error test now leaves out
the dummy derivatives by default and keeps every other iteration variable
in it (`SolverOptions::suppress_dummy_derivative_error`; preparation lists
them, `PreparedModel::dummy_derivatives`, and the prepared-model cache
went to `prepared-v13`; DESIGN.md 8.2, *The error test leaves out the
dummy derivatives*). With both options off every iteration variable is
tested as before; `suppress_algebraic_error` keeps its meaning and stays
off.

Three variants were measured first, on 59d4d72 (this PC, 8 CPUs, the
least of three runs; the UDDS one run with charge balance off):

| | every iteration variable tested (before) | every one left out | the dummy derivatives left out (now) |
|---|---|---|---|
| hybrid UDDS | 26.91 s, 3 022 291 steps | 11.40 s, 682 894 | 18.53 s, 1 648 592 |
| hybrid mixed cycle, first 120 s | 1.83 s | 1.06 s | 1.24 s |
| BEV WLTC | 1.44 s | 0.67 s | 1.04 s |
| golden comparison: worst books closure | 6.6e-10 | 2.2e-8 | 1.27e-9 |

Leaving every iteration variable out is faster, but the energy books read
iteration variables the test then no longer holds (a bus's current): the
BEV's city cycle closes to 2.2e-8 of its throughput, past the golden
comparison's 1.5e-9, and three of the formula student car's rows are lost.
The dummy derivatives alone were chosen.

Measured on the change (work/speed-errtest):

- **Speed** (the least of three): the hybrid's UDDS 18.09 s, the BEV's
  WLTC 1.047 s (pass marks 20 s and 1.1 s). The CI performance test's two
  slices, main's module against this one in alternating fresh processes,
  best of five each: the BEV's city cycle 0.965 × main's time, the
  hybrid's mixed cycle (charge-balanced, as shipped) 0.692 ×. That test
  itself cannot see an engine change: base and head share the one
  installed module.
- **Golden comparison** against the record before (59d4d72): 2 109 of
  11 347 values move, none across its band; as a share of its value at
  most 3.8e-5 (the hybrid's UDDS bag 2 fuel consumption, 2.4569287 →
  2.4570230 l/100 km; its fuel 2.8088985 → 2.8089691 l/100 km), but the
  books' closures and a closed clutch's losses, whose RMS is round-off
  (7e-11 to 6e-10 W). The books close to 1.27e-9 or better (6.6e-10
  before), inside 1.5e-9; steps 7 427 371 → 3 998 129 over the fourteen
  cases. The record is `lsim-project/golden/results.json` (0237851); the
  README's last section has the detail.
- **Tests**: `engine/check.sh` passes (619 tests). Two tests in
  `lsim-solve/tests/error_test.rs` assumed `der(fd.w_out)` is
  error-tested: the restart at a kink and the stop at a jump with no
  event now happen where it is (the option off), and by default the run
  passes the jump to the exact answer (6.6e-16) and crosses the kink
  without a restart at rtol 1e-8 (at 1e-10 the states' own test restarts
  it there too). A new test fails if the default goes back. Two expected
  values moved: lsim-project's `tests/golden.rs` reads the BEV city
  cycle's recuperation from the record (0.070016062 → 0.070015942 kWh),
  and lsim-py's edit asked for at 0.5 s is made at 0.52 s instead of 0.51
  s (taken at the end of the first step after 0.5 s, now 0.512 s); no
  tolerance changed. The backend suite with the module built from this
  branch: 2 427 passed, 1 failed, 15 skipped, 73 expected failures (the
  one failure the Reference FMUs' version on this PC, 0.0.41, the same
  with main's module); CI on main: 2 415 passed, 0 failed.
- **Both-engines acceptance** (`benchmarks/back_to_back all`, the head
  2e7340b and main 59d4d72 run here one after the other): every one of
  the 14 lines in the same state on both (B2B, FAULTS, QUICK and STATUS
  fail on both, as on main's record; ENERGY vacuous and FMU not measured
  on both; the rest pass). Inside them: B2B's differences 2 659 → 2 650;
  STRICT's refusals 109 → 112; FAULTS' new path success 124 → 123,
  warning 31 → 32. Six fault-sweep runs, each a case planted to fail,
  changed how they fail:
  - `fs-electric:el-vehicle.mass_kg:div100` runs on main and is refused
    on the head: at 0.0638 s, where the Accumulator reaches its Output
    Power Limit, the mode counting the time held there flips 101 times at
    one instant. Its crossing, evaluated with the mode off, is +1.7e-10 W
    (on 78 kW: round-off) and turns it on; its relation, evaluated again
    with the mode on, turns it off. The event iteration has no rule for a
    mode that holds when off and not when on; main has the same at one
    instant in `fs-electric:case/el-vehicle.cg_height_m:x100` and
    `…wheelbase_m:div100` (101 events within 0 s, on both). Where it
    would be fixed: `lsim-solve/src/run.rs`, `Loop::rounds` and
    `Loop::modes_from_relations`.
  - `hybrid-car:db-3` is refused on main (101 events within 6.6e-9 s:
    the HV Battery at its minimum SOC, delivering and not on alternate
    steps of 1e-10 s, a chatter at a limit) and runs on the head with
    warnings. `hybrid-car:el-wheel-l.radius_m:x100` goes the other way:
    refused on main reading `el_motor.power_loss` outside its torque axis,
    on the head by the same minimum-SOC chatter. That chatter refuses nine
    hybrid fault runs on each side.
  - `bev-car:el-final-drive.ratio:div100` and, at rtol 1e-8 (META),
    `bev-car:el-vehicle.mass_kg:x100` and `el-motor.torque_scale_pct:div100`
    fail on main because the car cannot move (0.00 of 7.29 km) and are
    refused on the head reading `el_motor.power_loss` outside its torque
    axis by one unit of round-off (2^-44 with the motor's torque scale
    at 1, 2^-51 at a hundredth: the read sits on the map's torque edge,
    which scales with it), while the car stands. Which of the motor's
    four reads of that map it is was not traced. The motor holds the
    speed it reads its maps at to its maximum speed, not the torque
    (`lsim-lib/src/blocks/motor.rs`), and the table guard
    (`lsim-solve/src/run.rs`, `Loop::sync_guards`) takes one ulp past the
    edge as outside; the same refusal ends
    `hybrid-car:el-wheel-l.radius_m:x100` on main.

## Step 4: three defects the speed change's acceptance found (20 November 2026)

The acceptance of the speed change (the section before) found six fault
runs failing differently on main and on the change, from three defects
that exist on both. Each was reproduced on the run of the golden
comparison's path (`lsim-project`'s `dump_case`, the same instants and
messages as the acceptance's records) and measured with throwaway
instrumentation (not committed; kept as a patch outside the repository).

- **A mode that its own event iteration sets on and off at one instant**
  (fixed: `Loop::decide_mode`, DESIGN.md 8.2, *A mode that event
  iteration sets on and off without end*). On the formula student car at
  a hundredth of its mass, the Accumulator's "time held at its Output
  Power Limit" mode flipped 101 times at 0.0638 s. Solved for each of its
  two values its condition is the same, -2.9e-11 W (its rounding bound
  7.3e-10 W, its band 0.87 W): the mode does not move it, and the event
  loop's own solves put it at +1.7e-10 W with the mode off and below zero
  with it on, round after round. At a hundred times its cg height (and a
  hundredth of its wheelbase) the Vehicle's axle-lift mode does move its
  condition, +3.3e-6 N off and -8.8e-6 N on (band 2.3e-3 N), and each of
  its values drives it back (rising at 4.8e3 N/s off, falling at 1.3e4 N/s
  on). Event iteration now sees a round end where an earlier one did, and
  decides the one mode that changes along the repeat from its condition
  and its rate at each value: at zero to the tolerances, the value its
  condition has just after the instant; where each value drives it back,
  or where its own value moves it beyond the tolerances, the run stops
  there, saying which. The first runs to its end; the other two stop at
  the same instant as before, saying that the axle-lift mode would slide
  along its switching point. Tests: three in
  `lsim-solve/tests/implicit_conditions.rs` (a mode moving its own
  condition within the tolerance, sliding, and beyond it), each an event
  storm before.
- **A table read one rounding step past its edge** (fixed:
  `Loop::on_the_edge`, DESIGN.md 8.2, *A read on its edge*). On the
  Battery Electric Car with a hundredth of its final drive's ratio, and
  at rtol 1e-8 with a hundred times its mass or a hundredth of its motor's
  torque scale, the car stands at full load and the motor reads its loss
  map at its full-load torque, the map's last torque point. Its torque is
  the share of the command its supply allows times the command's, and
  the share's equation where the supply does not cut it, share = 1, is
  met to the integrator's tolerance: 1.000000001 at 22.76 s, the torque
  310.00000031 N·m against 310. The guard of a read on an axis that
  allows no values outside now takes a read past its edge by no more than
  what the iteration variables' tolerances allow in it (4 bands) as on the
  edge, held there. Changing the block instead moved the energy books
  past the comparison's 1.5e-9 (three forms measured, DESIGN.md). Tests:
  `lsim-solve/tests/implicit_conditions.rs` (a read 1.85e-6 past its edge
  at an event, its band 1.01e-6), `lsim-project/tests/motor.rs` (the car
  above, to the end of its city cycle).
- **Not fixed here: the hybrid's HV Battery at its minimum SOC** (and at
  full charge in `db-2`; fixed the same day, the next section). Measured on `hybrid-car:el-wheel-l.radius_m:x100` at
  547.19 s: the SOC is a state, its window closed it rises at 4.3e-5 /s,
  open it falls at 5.4e-5 /s; the integrator meets the crossing each way
  every 1e-11 to 1e-10 s, and the run stops with an event storm. This is
  the sliding at a state's boundary that DESIGN.md 8.2 records the run
  loop as not following (it stops and names the mode); it is not the
  one-instant repeat above, which a mode at a state's boundary never
  makes. Removing it at its cause is one of two things, each a change of
  what users see, not made here: the run loop following the slide (the
  mode a share between its values, held where the SOC stays at its
  minimum: preparation, code generation and the run loop), or the
  battery's window closing continuously at its minimum SOC, as today's
  engine's 10 ms rule does (a library change that moves every result of a
  car that reaches its minimum SOC).

What holds on the branch: the golden comparison's record is the same to
the bit (0 of 11 347 values move; the books close to 1.27e-9 or better);
`engine/check.sh` passes (624 tests); the hybrid's whole UDDS 18.89 s
and the BEV's WLTC 1.097 s, the same steps and events as origin/main built
the same way on this PC (18.96 s and 1.098 s; the best of seven runs each,
the two alternating in fresh processes); the backend suite with this
branch's module, 2 427 passed, 1 failed, 15 skipped, 73 expected failures
(the one failure the Reference FMUs' version on this PC, as on main's
module), and lsim-py's 59 tests pass.
The fault runs, through the backend as the acceptance runs them:
`fs-electric:el-vehicle.mass_kg:div100` runs to its end (refused before);
`…cg_height_m:x100` and `…wheelbase_m:div100` are refused at the same
instant, now saying the axle-lift mode would slide along its switching
point; `bev-car:el-final-drive.ratio:div100` and the rtol 1e-8 runs with
a hundred times the BEV's mass or a hundredth of its motor's torque scale
run and fail as the car cannot move ("did not drive the cycle: 0.00 of
7.29 km", as on main before step 4's speed change; refused reading the
loss map before); `hybrid-car:db-3` runs with warnings (minimum SOC,
cycle not followed); the nine hybrid runs at the minimum SOC and `db-2`
at full charge, `el-wheel-l.radius_m:x100` among them, are refused at the
same instants as in the acceptance's record (not fixed, above).

## The battery's window closes continuously at its SOC limits (20 November 2026)

The defect left open above. The battery's window (the power it gives,
`p_deliver`, and takes, `p_absorb`) closed at a jump at its minimum SOC
and at 100 %, a mode switched by the SOC; a car that both draws and
charges there (a hybrid whose engine charges its empty battery while its
motors draw) drove the SOC back to the limit from each side, and the run
stopped with an event storm. Today's engine never had the jump: it limits
the current to what reaches the limit within its 10 ms step. The lead's
decision: the window closes continuously, as that rule does, not a run
loop that follows sliding motions (a real battery management system
tapers too, and as the taper steepens its limit is the sliding motion
itself).

- **The change** (`lsim-lib/src/blocks/battery.rs`, DESIGN.md 8.2): the
  window lets through at most the current that would take the charge left
  above the minimum SOC (or up to full, over the charging efficiency) in
  `TAU_SOC` = 10 ms, a model constant; with a derating band the smaller of
  the two limits holds. No mode switches at the limits. Those currents are
  the battery's variables `i_floor` and `i_full`, and the app's new-engine
  path reads them to say which limit held the motors as today's engine
  does (a BEV run empty had gained a wrong "motor torque limited at the
  maximum power point" warning before that; its messages are main's
  again).
- **The time constant, on evidence**: of the ten hybrid fault runs that
  stormed at a SOC limit, 10 ms runs seven to their ends, 1 ms and 100 ms
  six (at a hundredth of the engine's scale the re-initialisation at 1038
  s fails at 1 ms; the inverter switch below chatters at 957 s at 100 ms).
  The long-haul cycle at 11 t on the BEV, the Driver map's one storm,
  runs to its end at all three (books 4.5e-10; before: stopped at 6193 s).
- **The E-Motor's inverter switch, the next switch along** (the lead's
  decision, DESIGN.md 8.2): a smooth taper passes through the motor's spin
  losses, and its inverter, off where its window did not cover them, slid
  as the battery had (a battery and a motor alone, run to its minimum SOC:
  the backend's `test_battery_min_soc_blocks_discharge`, refused at 3.4 s;
  main runs it), and on the hybrid at a hundred times its mass it switched
  on the sign of a request that was the solver's noise about zero (±1e-9
  W), its bus handing it an open window (1e30 W) below zero and its share
  of no room above. Now a short supply cuts the motor's torque and does
  not switch its inverter off: short of even its spin losses it takes its
  whole window and its shaft feeds the rest (a torque against the motion
  that fades below 0.1 rad/s; near standstill the losses its window cannot
  pay are not paid), blended from the command's torque where the command
  just fits; and each motor's window is continuous in its request (never
  open). Three other forms were measured and dropped: the feeding torque
  alone jumped where the request crosses its window, a torque chosen by
  shaft power jumped as the speed crossed zero, and an inverter off below
  the speed where its generator could feed the losses slid in seven of the
  ten hybrid runs.
- **A time condition's look-ahead** (`RunInfo::time_functions`): with the
  motor reading its window, a DC-DC converter's condition (it reads the
  motor's electrical power) expanded to 54,592 nodes (657 before), past
  the 20,000 the analysis allows a pure function of time, and the
  backend's five range-extender runs ended `warning` (left to root
  finding without the pulse check). That budget was applied before asking
  whether the condition reads a state; a mixed one is scanned through its
  chain and never expanded. Now it is asked first. Test:
  `lsim-solve/tests/events.rs`, a condition through 16 definitions (2^16
  nodes expanded) fires at 0.5 s unwarned.
- **Newly running**: a P2 car driven by its E-Motor, its Engine off behind
  an open Clutch (the backend's `test_gear_losses[motor-0.0]` and
  `[motor--4.0]`, refused at the start with `STATE-SELECT-SINGULAR` before):
  their expected-failure entries are taken out.
- **Still refused, not the battery's or the motor's**:
  `hybrid-car:db-9` (the gear command's link cut): its shaft settles at
  6000 1/min, the Engine's speed and a breakpoint of the E-Motor's
  full-load map, the motor regenerating at its full generator torque, and
  the integrator cannot pass a point that is not smooth there (holding
  table reads in their cells does not help). Open.
- **What users see** (the fault runs through the backend): nine of the ten
  hybrid runs finish with warnings ("reached minimum SOC (10 %) at t =
  …", the 12 V loads cut back, the cycle not followed; `db-2` "is full —
  regenerative torque limited"), where they were refused; the long-haul
  cycle at 11 t, and the BEV and aerodynamic BEV at their own masses,
  run to its end (342.7 and 333.8 km at their own masses); a car run empty
  warns of its minimum SOC as main does, and the BEV run empty on its city
  cycle from 4.1 % drives 0.681 km instead of 0.707 (its motor's spin
  losses, fed from the shaft, brake it, where the inverter was off with
  its drag torque).
- **Tests**: `lsim-project/tests/soc_limits.rs`: the hybrid with a
  hundredth of its battery's capacity, charged at its minimum SOC
  (stopped at 207.38 s), and the hybrid whose control unit is not told the
  SOC, charged past full on the whole UDDS (stopped at 368.68 s), run to
  their ends, the SOC within its limits but for rounding, sitting at them,
  the books closed; the hybrid at 147 t runs to its end at its minimum
  SOC (stormed at 558.48 s on the inverter switch). `tests/motor.rs`: the
  BEV whose battery empties coasts to rest, its motor taking exactly its
  window and its torque against the motion.
- **Golden comparison** (the motor's and bus's change: the same to the bit
  but two output channels of the hybrid's E-Motor, its electrical power
  and losses, one unit in the last place at some output points, the RMS
  by 1e-13 to 1e-10 of their value; every state, step and event the same.
  The battery's change:) only the formula student car's acceleration run
  moves (its Accumulator starts full, and its charge window, held shut by
  a mode until the SOC left 1, opens with the SOC): 141 values, by at most
  3.2e-4 × band and 1.2e-5 of their value; steps 796 → 779, events 10 →
  8, its books 1.2e-10 → 1.9e-10. The other thirteen cases are the same to
  the bit; 199 of 201 figures and 984 of 1038 channels inside, the worst
  closure 1.274e-9, as before. The record (`results.json`, `results.md`)
  has that case again.
- **Speed**: the motor's spin losses (its loss map at zero torque) are
  one variable, `l0`: the compiled code computes both branches of every
  `if` and does not share table reads, so the short supply's form read the
  map six more times per evaluation, and the hybrid's UDDS took 4.1 % and
  the CI test's hybrid slice 5.7 % longer than main for the same steps,
  evaluations and Jacobians. With the one variable the results are the
  same to the bit.
- **Checks**: `engine/check.sh` passes (628 tests). Speed, best of seven in
  alternating fresh processes against main (ba2288a) built the same way on
  this PC: the hybrid's UDDS 19.73 s against 19.26 s (+2.4 %, inside the
  runs' spread of 19.3 to 21.3 s), the BEV's WLTC 1.151 s against 1.170 s,
  the CI performance test's slices 0.928 x (BEV city) and 1.012 x (hybrid
  mixed). The backend suite with this module: 2 429 passed, 1 failed (the
  Reference FMUs' version on this PC, as on main's module), 17 skipped (two
  need Node.js), 71 expected failures; lsim-py's 59 tests pass, the edit
  asked for at 0.5 s on the formula student car made at 0.51 s (its first
  step at or after 0.5 s now ends at 0.502 s). The golden comparison: 0
  differences against the record, the worst closure 1.274e-9, 199 of 201
  figures and 984 of 1038 channels inside.

## Tables of any number of axes and the Map block (20 November 2026)

Branch `work/engine-naxis` (from `work/battery-window` ca80f1c, with
`work/ui-import` 60564bc, the app side, merged), built to
`docs/spec/tables.md`. The owner's requirement: a table has any number of
axes, engine to editor, and the Map block runs.

- **One table model for every number of axes.** `TableData` holds a list
  of axes (breakpoints, outside rule, unit, a name for messages) and the
  values row-major, the first axis outermost; `ParamValue::Table1D` and
  `Table2D` (the 1-D and 2-D literals with the default rules) are gone;
  `Expr::Table`'s order is a list (empty for a value read); the
  interpolant, the model functions' table calls (`eval_table`,
  `eval_table_order`, `table_axes`), the guards (`TableGuard::axis` a
  `u32`), the held reads (a degree per argument, coefficients row-major,
  nested Horner), the time-outside report and the text form
  (`x1, x2, x3 …, values = {…}`) all take N axes. The generated code calls
  `lsim_tabn`/`lsim_tabnd` for three axes or more (arguments and rates in
  a stack slot), the tape a `TabN` op.
- **Where one and two axes keep their own arithmetic** (`interp.rs`): the
  axes a table varies along pick it. One or two keep the power-basis
  coefficients per cell (Steffen's cubics, the monotone bicubic, linear
  and bilinear) and the same evaluation, so their numbers are the same to
  the bit, which the golden record confirms. Three or more are evaluated
  from the nodes' values and slopes, cell by cell, as the tensor product of
  the same 1-D rules (multilinear; Hermite cubics with zero cross
  derivatives, Steffen's slopes along each grid line reduced to Carlson and
  Fritsch's monotone Bézier-net condition on every row of the net): a per
  cell table of 4^N coefficients would not fit a fine grid of many axes.
  For two axes it is the same function as the bicubic. A
  table of three axes with one point on one of them is the 2-D table, to
  the bit (tested).
- **Not extended to three axes or more**: the run's interval enclosures of
  a table read along a step (a 1-D table's breakpoints, a 2-D table's
  grid, `Grid2`) and the condition kernels' table op; a condition that
  reads such a table is interpreted, and if its arguments move it is
  located by root finding without the pulse check (the path a condition
  the enclosures do not cover already takes).
- **The Map block** (`signal.map`): its library entry moved from
  `awaitingEngine` (now empty) into `components` (37 parts). Each port is
  typed by its unit group (SI inside, the link converts display numbers as
  for every typed port, so nothing changes on the wire); each output is
  its map read at the inputs (`Blocks.Map…`, one table parameter per
  output named after it: `loss_map`), the per-input `tableOutside.maps`
  its axes' rules, the inputs' names its axes' names. A library table of
  any number of axes is read from the stored form by its number of axes
  (`lsim_lib::table::stored_data`: one and two axes by `Table1`/`Table2`,
  three or more as a full grid).
- **Refusals lifted**: `NEW-TABLE-AXES` and `QUICK-TABLE-AXES` are gone
  from `new_engine.py`, `CODES` and `acceptance.toml` (a `[[changes]]`
  entry), and the known limit with them. **Quick mode runs a Map block**:
  fast mode evaluates the same compiled model; its own report of time
  outside a table had assumed two axes and crashed on a 1-D table's empty
  axis list in the new layout (found by the test, fixed).
- **Messages**: an `Error` axis stops the run naming its axis by place and
  name (`… on its first (Speed) axis …`, unchanged for unnamed axes); the
  backend says a Map's time past its data in its own words (*'Motor Map'
  output 'Loss': read past its data on its input 'Speed' for … s*), not as
  a comparison with today's engine, which had no Map block.
- **Cache**: `prepared-v14` (what is cached changed shape).
- **Speed**: the first build was 6.4 % slower on the hybrid's UDDS (20.84 s
  against 19.59 s, every one of seven runs) for the same steps and
  events: the table reads made outside the compiled code (interpreted
  conditions, the pulse check's enclosures, the energy integrands, along
  every step) got their rates in a new `Vec` each, where two axes had
  returned an array. They come in `interp::Rates` now, inline for up to
  four arguments and on the heap past that (a capacity, not a limit), a
  derivative table's orders in a stack buffer, and the one- and
  two-axis path reads its arguments without the general lists: 19.63 s
  against 19.54 s.
- **Tests**: `lsim-ir/tests/tables_nd.rs` (three and four axes against
  the multilinear definition computed in the test: inside, on the
  breakpoints, on and past each edge under each rule, an axis of one
  point, every rate against a central difference; monotone cubics
  reproducing a sum of quadratics with their second derivatives, C¹ across
  cells and monotone where their data are); `lsim-lang` round trip of
  three- and four-axis tables; `backend/tests/test_table_axes.py`, a Map
  of three inputs (Speed, SOC, Torque from the BEV's parts) and two
  outputs into the Monitor, full and quick, its outputs against the
  trilinear definition at every seventh output point, the time Speed was
  held past 100 km/h booked and said, and an `error` input stopping the
  run with the map and the input named; the old refusal tests turned into
  these.
- **Golden comparison**: 0 differences against the record (11 347
  values), steps 3 998 112 and events 308 453 as before, the worst closure
  1.274e-9, 199 of 201 figures and 984 of 1038 channels inside.
- **Checks**: `engine/check.sh` passes (632 tests). The backend suite
  with this module (`LIGHTSIM_REQUIRE_NEW_ENGINE=1`): 2 478 passed, 1
  failed (the Reference FMUs' version on this PC, as on main's module), 17
  skipped, 71 expected failures, run before the last two engine edits (the
  sum of a read's orders in index reduction's smoothness check, a
  message's wording), after which the Map, flag, docs, generated-copy and
  table-rule tests (256) and lsim-py's 59 passed again; `ruff check .`
  clean; the frontend's unit tests 495 passed (its library copy changed).
  Speed, best of seven in alternating fresh processes against the base's
  module (the battery-window engine) built the same way: the hybrid's UDDS
  19.75 s against 19.67 s (medians 20.54 and 20.13 s; the spread 19.7 to
  20.7 s on both sides), the BEV's WLTC 1.097 s against 1.106 s, the CI
  performance test's slices 1.000 to 1.014 × (hybrid mixed) and 1.011 to
  1.071 × (BEV city, 0.09 s against 0.085 to 0.089 s) over the last two
  measurements.

## A battery built from cells runs on the new engine (21 November 2026)

Branch `work/engine-cells` (from `work/engine-naxis` e08dd46). The lead's
decision of 21 November: the first of the three features this version did
not run, ported as today's model (`backend/app/solver/battery.py`), not
today's numerics; `NEW-CELLS` and `QUICK-CELLS` are gone.

- **The model** (`lsim-lib/src/blocks/battery.rs`, `CellsConfig`): Np ×
  the cell's charge, Ns × its open-circuit voltage; R0 a variable, the
  cell's DC resistance × its factor by pulse length and SOC × its factor
  at the cells' temperature (the first Ambient's `T_amb`, 20 °C without
  one, wired by the importer), per series element ÷ Np, plus each element's
  interconnect and the contactors; the cells' continuous and peak currents
  (the peak for a pulse's first *Peak Duration*) and minimum and maximum
  cell voltages, for the normal cells and the weak element, behind each
  cell's resistance in the pulse that way and its share of the RC pair's
  voltage; the derating band (the weak element's SOC, if lower, for
  discharging); the mass estimate. Its outputs: the lowest and highest cell
  voltage and the state of power for 2, 10 and 30 s pulses (today's `sop`).
  A pack of pack values builds the same definition as before, expression
  for expression.
- **Where today switched at an instant**, each now a form the loop handles:
  the pulse timer, a `when` on the current crossing +1 µA upward and one on
  −1 µA downward (the direction looked at in the action), so the pulse is
  `time − t0` and the resistance table's breakpoints along it are stop
  times (DESIGN.md 8.2, *A battery's pulse*: a first form whose conditions
  read the direction stopped the BEV's winter WLTC with an event storm);
  the peak current's duration running out, a time event at `t0 + Peak
  Duration`, with no switch back until the current reverses; the weak
  element stopping the string, the pack's continuous rule at its SOC limits
  (`TAU_SOC`) applied to the weak element's SOC. The voltage limits use the
  RC pair as it is now (the continuous limit of today's look over its step,
  as for pack limits).
- **Every loss is booked**: R0·i² with R0 the sum of the cells', the weak
  element's, the interconnects' and the contactors' shares, the RC pair's
  v1²/R1 and the charge not stored; the stored energy ∫OCV·dQ is a state
  whose OCV includes the weak element's (each series cell carries the same
  current). The battery's own books close within 1.5e-8 J of 3.4e6 J on
  the city case.
- **The app's path**: the summary's layout, charge capacity, mass estimate
  and lowest and highest cell voltage (with the cells' limits) are the
  engine's figures; the *time at … limit* rows and today's note that a
  limit held the motors back are worked out from the run's trace by
  today's rule (`new_engine._bms`), for a pack of pack values with limits
  too, which had no such rows on the new engine before; the weak group's
  "reached minimum SOC" warning; the cells' tables' read rules
  (`BRANCH_READS`: today books only the OCV's read at the pack's SOC).
  The resistance factors' Clamp axes are padded far past their data, so the
  run records no read past them (today books none). Quick mode runs it.
- **Against today's engine** (the harness's items part on seven items,
  `acceptance.toml`'s `probe/bev-cells` and `cells/*`, each set against its
  base item, the same case with pack values): the BEV's city, WLTC, winter
  WLTC and WLTC with a weak element, a band and an RC pair add 8 to 12
  differences each to their base item's, all explained: the limit
  channels' first point (today's holds no limit before its first step), a
  motor's table read past its voltage data said in the new path's words
  (a full cells pack, 403 V, passes the motor map's 400 V), and the
  battery's loss duty with an RC pair (the same with pack values: today's
  per-step reading of what the cells give up includes the capacitor's
  charging; the losses agree, 0.082231 and 0.082227 kWh). Final SOC within 0.004
  points of today's on each, battery losses within 1e-4 of today's. The hybrid on
  84s1p power cells: today's 1 ms run gives the new engine's figures
  (final SOC 52.294 and 52.292 %, today's 10 ms 52.520 %); today's highest
  cell voltage 4.561 V at 10 ms and 1 ms is the step after a current
  reversal, which today reads at the old pulse's resistance (its documented
  simplification); the new engine holds 4.200 V. The FS car on 140s3p
  cells adds only its limit channels and first points: its 4 % more
  battery power is its base item's launch difference (with pack values
  78.08 against 75.15 kW). The 96s10p pack whose limits hold adds 187
  differences: today's engine holds the regeneration 1.8 % short of its
  charge window (58.9 A against 60 A), so its own count of the time at
  the limit misses those stretches, and the engines book a regeneration
  the battery cuts differently (today's brakes take it; the new engine's
  motor is held and its regeneration not recovered is booked), which moves
  the brakes', the driver's and the motor's channels; the same with a pack
  of pack values and a 60 A charge limit (36.1 against 54.4 s at the limit,
  final SOC 84.845 and 84.856 %).
- **Closure**: within 1.5e-9 on five of the seven items (2.8e-12 to
  5.9e-10); 1.56e-9 on the city case and 2.25e-9 on the 96s10p pack, each
  carried by the E-Motor's and the Final Drive's books (the battery's within
  1.3e-7 J of 1.2e7 J): a motor held by its supply window closes its books
  worse, with pack values too (a 60 A charge limit on the same WLTC:
  1.16e-8, before this piece).
- **Checks**: `engine/check.sh` passes (633 tests, one new: a pack built
  from cells against its hand values). Golden: 0 differences over 11 347
  values, steps 3 998 112 and events 308 453 unchanged, worst closure
  1.274e-9. The backend suite with this module
  (`LIGHTSIM_REQUIRE_NEW_ENGINE=1`): 2 481 passed, 1 failed (the Reference
  FMUs' version on this PC, as before), 15 skipped, 72 expected failures;
  `test_battery_cells.py`, today's engine its oracle until now, runs on the
  new engine (15 pass, the live table edit an expected failure,
  `NEW-LIVE-NEXT-RUN`); lsim-py's 59 pass; `ruff check .` clean; the
  frontend's unit tests 510 pass. Speed, best of seven in alternating fresh
  processes against the engine-naxis module (venv-speed's): the hybrid's
  UDDS 18.17 against 17.83 s, the BEV's WLTC 1.021 against 0.996 s, the
  steps and events the same; the base built again now from e08dd46 runs
  the hybrid's UDDS in 18.610 s against this branch's 18.608 s and the
  BEV's WLTC (the engine's own run) in 0.779 against 0.786 s, so most of
  that gap is between two builds of the same base; the CI performance
  test's slices 0.079 against 0.085 s (BEV city) and 2.490 against
  2.498 s (hybrid mixed).

## Four defects the Help writer found: the Road Profile's grade from a cycle and three on the DC-DC (21 November 2026)

The Help writer's reading of the engine for the parts' pages
(`help-parts-report.md`, "Possible engine defects") named four places where
the engine did not do what the parts' texts and today's engine do. Each has
a test that failed on main's module and passes now.

- **Road Profile, *Grade From Cycle***: the engine read a bundled cycle's
  grade against the cycle's time column and kept the part's own *Profile
  Axis* (Distance by default), so seconds were read as metres. It now places
  the grade of a cycle against time along the distance its speed covers,
  with today's arithmetic (`cycles._grade_along`: x grows by
  (t2 − t1)·(v1 + v2)/7.2 m a row, a point only where it grows, x to the
  millimetre, rounded as Python's `round(x, 3)` rounds, ties to even), and
  reads it against Distance whatever the part's axis says, as today's
  `build_model` forces it. A project's own cycle against time gets the
  same; one against distance is read as it is. Test:
  `test_cycles.py::test_a_road_profile_meets_its_cycles_hills_where_the_car_is`
  (the BEV's WLTC for 600 s with a Road Profile on `long-haul-100km` set
  to Time: its grade against the cycle's profile at the car's distance,
  within 1e-6 %; 1.06 % off before).
- **DC-DC holding its output voltage, outside every window**: the converter
  drew whatever its output bus took, with no bus manager there (the
  `DCDC-WINDOW` warning) and not counted on its input bus, so it took a
  battery past its *Minimum SOC* and below 0 %, and a hydrogen tank below
  0 kg. Today's engine counts the loads behind such a converter in its
  input source's tree (consumers at 1/η, cut with the root's consumers;
  motors at 1/η, sharing the root's room). Now: the converter is the
  source of a bus manager on its output bus (`bus_manager_asking`, a
  variant that also says what its loads ask: its consumers' demand and
  its motors' requests to draw), and on its input bus it takes two places,
  a consumer asking that demand ÷ η and a motor asking those requests ÷ η;
  what the input bus grants it, × η, is its output bus's window. So the
  input source is never drawn past its window, and the output is served
  short like any part its supply holds: its consumers cut (and said, in
  today's words), its motors held (and said as the input source's limit).
  Two places, not one, because today's tree serves every consumer first
  and lets every motor share what is left: one consumer place would put
  the motors behind the converter before the input bus's own, one motor
  place would put its consumers behind them. A converter whose input bus
  has a voltage source gets an open window; one whose input is left open,
  none. A chain of converters works the same way (a converter-fed bus is
  windowed). One difference from today's tree, small and inside the
  window: the motor place asks only the positive requests, so a motor
  recuperating behind the converter while another draws there reserves a
  little more room than today's net sum. Tests:
  `test_source_limits.py::test_a_dcdc_holding_its_voltage_keeps_its_battery_above_minimum_soc`
  (a 0.02 kWh battery at 20 %, a 3 kW consumer behind the converter: cut
  back to 0 at the Minimum SOC, which holds; before, the consumer kept its
  3 kW) and `…_leaves_its_hydrogen_tank_at_empty` (a 1 g tank behind a
  fuel cell, 20 kW behind the converter: the mass stays at 0; before,
  −2.15 g).
- **DC-DC direction**: in voltage mode the converter passed power fed back
  on its output to its input at η (`P_in = P_out·η` for P_out < 0), though
  its texts say one way. Today's engine passes none (`out = max(0, load)`,
  a surplus a residual it warns about) and holds the regeneration behind
  the converter to that bus's own loads (`allocate_motor_power`, "passes
  power one way only"). Now the output bus's manager takes nothing back,
  so the motors there feed back only what its consumers use (the rest is
  their *regeneration not recovered*, and the adapter says today's
  one-way message); the converter's input is max(P_out, 0) ÷ η, so a
  surplus on its output bus (rounding, once the window holds: 2.3e-9 kW in
  the older one-way test) is its loss, booked, not vanished. Setpoint
  mode keeps its equation (its output is never negative). Test:
  `…_passes_power_one_way_only` (a battery, the converter, a 2 kW consumer
  and a motor at −0.5 command from 100 km/h: the converter never draws
  less than nothing, the battery is never charged, the motor feeds back at
  most 2 kW and the message is today's; before, 51.8 kW went back).
  `test_regeneration_the_supply_cannot_take_is_reported[one-way DC-DC]`
  passes now (its expected-failure mark removed);
  `test_one_way_dcdc_passes_no_regen_upstream` runs now (before:
  `RUN-TABLE` at t = 0, the fuel cell asked past its curve by the
  unwindowed converter) and keeps a mark only for today's *Electrical
  energy balance error* row, which the new path does not write; its first
  check takes the 1e-6 kW the test holds its other checks to.
- **DC-DC Power Setpoint linked with no battery on the output**: refused
  (`PORT-NOT-MAPPED`). Today's engine reads the setpoint only for
  converters feeding a battery bus, so it ignores it, silently. Now the
  input stays a port the converter does not read, and the import warns
  (`DCDC-SETPOINT-IGNORED`: "The Power Setpoint linked to 'DC-DC' is
  ignored: …"). Test: `…_ignores_a_linked_power_setpoint`.
- **Texts**: the DC-DC's library description says what voltage mode does
  (draws only what its input side can give, its output loads cut with
  that side's own) and its Power Setpoint text that neither the value nor
  the input is used with no battery on the output; KNOWN-LIMITS loses the
  missing *regeneration not recovered* rows behind a one-way DC-DC and the
  fuel cell behind one failing at t = 0; RELEASE-NOTES has the four under
  *Fixed*; DESIGN's table rows for `controller.dcdc` and the Road Profile.
- **Golden comparison**: 0 differences against the record (11 347
  values), steps 3 998 112 and events 308 453 as before, the worst closure
  1.274e-9 (no golden case has a DC-DC or a Road Profile on a cycle).
- **Closure on the cases added** (|closure| ÷ throughput): the battery to
  its Minimum SOC 6.0e-10, the hydrogen tank to empty 1.2e-16, the motor
  recuperating behind the converter 5.9e-12, the setpoint ignored 0, the
  older one-way tests 3.7e-11 (fuel cell) and 2.7e-10 (battery); the
  Road Profile case as its test runs it 2.57e-9, which is the BEV's WLTC
  cut at 600 s itself (the same with no Road Profile, on main's module
  too), and 6.8e-10 with the profile linked to the Vehicle's grade. Two
  converters holding their voltages in a chain (by hand) hold their
  battery at 10 % and cut the consumer (main's module: −30 %); one with
  its input open is refused on both modules (`ELEC-NO-GROUND`).
- **Checks**: `engine/check.sh` passes (632 tests). The backend suite
  with this module (`LIGHTSIM_REQUIRE_NEW_ENGINE=1`): 2 482 passed, 6 failed, 15 skipped, 70 expected failures; of the six, one is the Reference FMUs' version on this PC (as on main), and five start a process of their own (the command line, the wheel, the agent sandbox and bench) that did not see this branch's module, kept outside the venv for the run: with it installed in the venv the five pass; lsim-py's 59 pass;
  `benchmarks/back_to_back/tests` 157 passed; `ruff check .` clean; the
  frontend's unit tests 510 pass (its library copy changed); the generated
  copies regenerated and their guard tests pass. Speed, best of seven in
  alternating fresh processes against main's module built the same way,
  the steps and events the same: the hybrid's UDDS 19.050 against
  18.972 s, the BEV's WLTC 1.059 against 1.040 s, the CI performance
  test's slices 1.073 × (BEV city, 0.091 against 0.085 s) and 1.008 ×
  (hybrid mixed). None of these cars has a converter or a Road Profile,
  so their model is the same; the BEV's gap is all in the engine's run,
  and main's own source built a second time (its own worktree and target
  folder) runs that in 0.832 s against the first build's 0.811 s, this
  branch's 0.840 s, its slices 0.947 × and 1.010 ×: most of the gap is
  between two builds of the same code.

## The weakest group's charge factor and resistance, in both engines; a flaky stop test (21 November 2026)

The Help writer noted two asymmetries in a pack built from cells with a
weakest group, the same in both engines (the port was faithful, so this is
a model change, decided by the lead, made in both together):

- **The derating band's charge factor** read the pack's SOC, though its
  discharge factor read the lower of the pack's and the weak group's. A
  group with less capacity fills first as it empties first, so the charge
  factor now reads the higher: `k_ch = clamp((1 − max(soc, soc_w)) / band)`
  (`battery.rs` `cells_part`; `battery.py` `CellPack.derate`).
- **The weak group's resistance** was the normal cell's × its multiple,
  with the *Cell Resistance Factor* read at the pack's SOC. It is now read
  at the group's own SOC (the normal cells keep the pack's):
  `R0 = ((Ns − 1)·R_cell + k·R_cell,w) ÷ Np + Ns·R_ic + R_ct`, and the same
  R_cell,w in the group's cell voltage limits, its cell voltage (the
  *Lowest/Highest Cell Voltage* outputs) and the state of power. In the new
  engine that is three variables (`r_pulse_w`, `r_cell0_w`, `r_cell_w`) and
  five more reads of the factor table in a weak pack only (two for R, three
  for the 2/10/30 s state of power); a linear table's value read is stepped
  over, not held (`lsim-prep` `hold.rs`), and the pulse axis's breakpoints
  are the times the run already stops at, so it adds no event (the
  both-engines item and the tests' runs: the same event counts). In the
  older model, a field `r_weak_now` beside `r_cell_now`, set where it is.
  The adapter's table-read rule for the factor table (`BRANCH_READS`) names
  the new read (today's engine books none). A pack without a weakest group
  keeps its expressions as they were: bit for bit on both engines (below).

Tests, each failing before and passing after, in both engines' suites:
`lsim-project/tests/battery.rs`
`a_weak_groups_charge_band_reads_the_higher_soc` (charging at 300 A from
70 %, half the capacity: the factor 0.667 at 150 s where it read 1) and
`a_weak_groups_resistance_is_read_at_its_own_soc` (R0 and the weak cell's
voltage by hand at 5, 60 and 150 s; R0 was 8.4e-7 Ω off at 5 s);
`backend/tests/test_battery_cells.py`
`test_a_weak_group_fills_first_and_the_charge_band_follows_it` and
`test_a_weak_groups_resistance_is_read_at_its_own_soc`, each `[new]` and
`[today]` (today's marked in `engine_marks.py`): the charge limit 10 A × the
factor by hand (it stayed at 10 A), and the lowest cell voltage by hand at
the group's SOC within 2 mV (it read 84 mV high at 10 kW).

**A flaky test**: `lsim-py/tests/test_api.py::test_a_control_stops_the_run_where_it_is`
expected the point before a stop at `floor(stopped)`. A stop on a step that
ends on an output time (512.0) records that point once (`Recorder::end_at`
adds no second point at the same time), so the points end 511, 512; the
expectation is now `ceil(stopped) − 1`, the last output time before the
stop. Its neighbour, the live change's `at == floor(t) + 1`, holds: the run
takes a change after recording every output time up to where it is, so its
next output time is after it. The run loop's own stop test stops between
output times.

- **Packs without a weakest group, bit for bit**: the BEV's WLTC on the
  library's cells (as it is; with a 10 % band, an RC pair and from 22 %;
  and 96s10p, its limits holding) gives the same hash of every recorded
  value and summary figure before and after, on both engines (the older
  one over 600 s).
- **Golden comparison**: 0 differences against the record (11 347
  values), steps 3 998 112 and events 308 453 as before, the worst closure
  1.274e-9. No golden case has a pack built from cells, let alone a
  weakest group (the four example projects use Pack values).
- **Closure** (|closure| ÷ throughput) on the weak-group runs: the
  both-engines item `cells/bev-wltc-weak` (the BEV's WLTC with a weak group
  of 90 % capacity and 150 % resistance, a 10 % band and an RC pair, from
  22 %) 7.0e-10 (4.2e-10 before), its events 443 as before, steps 139 064
  (139 355); the two new tests' runs 2.0e-16 and 0.
- **Both engines**: `cells/bev-wltc-weak` runs as expected on both, with
  the same classes before and after (b 11, c 33, 58 unclassified, none of
  class a) and the same rows; the battery's rows keep their gaps (its
  losses duty, a known RC-pair difference, 16.039 → 16.038 band widths):
  the two models moved together.
- **Checks**: `engine/check.sh` passes (636 tests); the backend files
  that touch the battery (`test_battery_*`, `test_source_limits`,
  `test_new_engine_evidence`) pass; lsim-py's 59 pass;
  `benchmarks/back_to_back/tests` 157 passed; `ruff check .` clean; the
  frontend's unit tests 513 pass (its library copy changed); the generated
  copies regenerated and their guard tests pass. Speed, best of seven in alternating fresh processes against 4b0091f's module built the same way, the steps and events the same: the hybrid's UDDS 19.007 against 18.897 s, the BEV's WLTC 1.069 against 1.063 s, the CI performance test's slices 0.965 × (BEV city) and 1.002 × (hybrid mixed); none of these cars has a pack built from cells, so their model is the same (the last piece measured two builds of one source 2.6 % apart).
## Formula Student scoring without a lap runs on the new engine (21 November 2026)

Stage 1 of the lap and Formula Student port (the design note
`engine-lap-design.md`, decided by the lead): the Formula Student events
that need no lap run and score on the new engine. These are the 75 m
acceleration (an Acceleration case with *FS event* Acceleration) and an
endurance driven from a speed trace (a Cycle case with *FS event*
Endurance). `NEW-FS-EVENT` now refuses only a Lap case with an event set.

- **The scoring layer is shared.** `fs_events.add_event_rows`, used by
  both engines' runs, holds today's block from `core.py` (the event rows,
  or the note that the case's kind has none). The new path fills today's
  `BatteryState` figures from the run, which `fs_events` reads:
  - the peak current, and the highest and lowest terminal voltage (the
    integrals' max and min over every point the integrator visited);
  - ∫P² dt, for the RMS power;
  - the rules' 500 ms moving average of the power (D 10.4.1).
- **No engine change.** The engine keeps any list of (channel, span)
  windows. The battery's own check keeps its window on the channel
  `el:sig_power`, and the rule's 500 ms window is asked for on the same
  variable's engine name, `inst.sig_power`. So the second window per
  channel the design note expected needed no change to the engine or to
  `lsim-py`.
- **Both engines.** `probe/fs-event-acceleration` goes from
  `refuse:NEW-FS-EVENT` to `run` (acceptance.toml). It runs on both
  engines with the same 15 unclassified rows as its base case and no
  others: the event adds no difference.

  | Row (the FS example's 75 m) | New | Today, 1 ms | Today, 10 ms |
  |---|---|---|---|
  | Acceleration time | 3.75372 s | 3.75393 s | 3.75066 s |
  | Current | 150.2027 A | 150.2022 A | |
  | Power (500 ms average) | 80.0 kW | 80.0 kW | |
  | Voltage | 579.6 V | 579.6 V | |
  | Points | 50 | 50 | |

  The trace endurance (a MoTeC lap repeated to 5 km) against today's 10 ms
  run:

  | Row | New | Today, 10 ms |
  |---|---|---|
  | Endurance energy | 0.64938 kWh | 0.64617 kWh |
  | Current | 149.74 A | 149.71 A |
  | Voltage | 589.43 V | 590.14 V |
  | Power (500 ms average) | 80.0 kW | 80.0 kW |
- **Tests.** `test_fs_events.py`'s nine tests that need no lap run on the
  new engine (engine_marks.py: the file's today mark becomes one per lap
  test):
  - the scoring formulas;
  - the 500 ms power rule whatever the check window;
  - the trace endurance;
  - an event on the wrong kind of case;
  - the 22 km laps.

  The eight lap ones stay on today's engine, the oracle.
  `test_new_engine_flag.py` refuses `NEW-FS-EVENT` on a Lap case with an
  event (it refused the acceleration before), and checks that the
  acceleration and a trace endurance are not refused.
- **Closure.** The acceleration with its event: 1.9e-10 (779 steps, 8
  events). The trace endurance: 9.9e-12.
- **The app.** The per-case *FS event* control was never dimmed. The
  ribbon's *FS events* button stays dimmed: it marks and runs all four
  events, three of them on Lap cases. `mod43-fs-events.spec.ts` says so,
  and a new test there sets an Acceleration case's *FS event*. It is
  checked with eslint and tsc; no browser runs in WSL, so GitHub's checks
  run it.
- **Texts.** KNOWN-LIMITS (the `NEW-FS-EVENT` bullet and the points
  section), the Help page *Score the Formula Student dynamic events* (a
  *Score the acceleration* section), and RELEASE-NOTES (the refusal's
  words and a *New* bullet). The skill pack's copy is regenerated.
- **Checks.** `engine/check.sh` passes (634 tests). Golden: 0
  differences over 11 347 values, steps and events as before, the worst
  closure 1.274e-9; the engine is unchanged, so every other case runs the
  same module as main. The guard, FS and engine-flag tests pass (247), as
  do `benchmarks/back_to_back/tests` (157); `ruff check .` is clean.

## The Differential's Type: Open, Locked, Limited-slip (23 November 2026)

`work/engine-diff`: the Differential's Locked box becomes a Type. Open is
the model text as before; Locked is the locked model the engine had;
Limited-slip is open with the clutch's stick/slip friction between the
outputs (locking torque preload + ½ × share × the torque passed on, the
drive or coast share by its sign), its heat in the part's loss. In fast
mode and a lap a locked or limited-slip one splits by its wheels' grip
(DESIGN.md, section 10.1). Hand answers in lsim-project
tests/differential.rs (each type, a slipping and a stuck clutch, off
power, the fast-mode split) and backend tests/test_differential.py (a
split-grip launch in a full run and quick mode, the FS autocross ordered
locked < limited-slip < open). Golden 0 differences; the older engine
refuses a limited-slip one where it runs.

The FS example is Limited-slip (20 N·m, 40 %, 25 %; the lead's decision).
Its coupling starts stuck when its outputs start together, and a mode 1 ns
after the start breaks a stuck start away if it cannot hold (the shared
friction rule's sliding start passed its whole capacity from one rear
wheel to the other for 1.8 ns and took the 75 m run's books to 2.3e-9;
now 7.8e-10). The golden record's FS 75 m case is recorded again
(golden/README.md); the other 13 cases are kept.

## A state's derivative in the look-ahead (24 November 2026)

`work/engine-lookahead`. A stuck friction's break-away condition (a
Clutch's, a limited-slip differential's) on a driveline a drive cycle
drives reads the cycle's time and an E-Motor's `J·dω/dt`; the look-ahead
refused the derivative, left the condition to root finding and warned, so
the run ended as warning (STUCK-FRICTION-LOOKAHEAD). It now takes a state's
derivative as that state's rate along the step from the dense output
(DESIGN.md 8.2, *Conditions on explicit functions of time*). Only
conditions that were refused before change: golden 0 differences over the
14 cases, every case's books inside 1.5e-9. Measured on the case that
warned (the BEV city cycle with a limited-slip differential, one front
wheel on low grip), the warning cost nothing: the same events, figures and
books to the bit before and after. Tests: lsim-project differential.rs (a
rising torque breaks the clutch away at its hand answer to 1e-9 s),
backend test_stuck_friction.py.

## Lap cases on the engine: lap port, stage 3 (22 November 2026)

Lap cases and the FS events scored from one run on the new engine
(`work/engine-lap3`; DESIGN.md section 10.1; the report in the lane's
notes). `NEW-LAP` and `NEW-FS-EVENT` are gone. A lap case gives its part
energies, Energy report, duty, limit band and automatic hand checks as a
full run does. Where a battery gives less than the lap's start assumed, the
rest of that lap's profile is solved again from the car's state there (at
most 3 times a lap; beyond that the lap's rows are marked not valid, and a
pass that cannot go on stops the run with a message naming the lap). The
FS example's brakes are 600/250 N·m and its Recuperation Weight 40 %.
Golden 0 differences, check.sh passes, the full-mode model text of every
example case is unchanged but the Race Track's description (fast mode: the
E-Motor's p / v). FS autocross 0.63 s, endurance 7.5 s (today 0.37 s,
3.8 s). (The lap's wheel took the tyre's slip loss out of the force where
the motors' torque held the car, 3.5 % slower over 75 m at μ 2.5: closed
30 November 2026, the section below.)

## A lap's wheel turns with its slip (30 November 2026)

The last strict expected failure (NEW-LAP-SLIP) is closed: over 75 m at μ
2.5 the lap took 3.835 s against the time-domain test's 3.706 s. Where the
motors at full torque held the car, the lap's wheel (fast mode's inverse
model) turned with the road and took its slip loss out of the force, so the
force fell short by the slip (1640 N against 1795 N on a rear wheel at
30 km/h, 10.9 % slip). Now in a lap case's model the wheel turns at
`ω·r = v·(1 + slip)` and passes `F·r`, the slip settled
(`VarDecl::steady`: index reduction takes its rate as 0 and sets its own
equation aside, DESIGN.md §6; the initialisation matches it only to that
equation). The lap gives 3.7086 s against 3.7057 s (+0.08 %), the battery
282.83 kJ against 282.63 kJ (+0.07 %; 275.10 kJ before). What the settled
slip leaves out, the spinning parts' energy as their slip changes, is the
lap's books' own entry (`FastBooks::settling`, ∫ ½v² dq over each step and
across each jump, DESIGN.md §10.1): it equals the rotating parts' stored
change less what their torques paid to 1.3e-9 (lsim-lap's test), and the
books close as before (Autocross +0.00001 %). Drive cycles in fast mode keep
their wheel (the slip's loss as torque). Moved: the FS example's lap rows
only (tests/golden/CHANGES.md); golden 0 differences. The top speed in a
gear now has the slip under the road load (FS example 34.7 m/s, 35.3 before).

## The pedal of a lap held at its top speed (1 December 2026)

A lap's profile held the battery's charge at the lap's start. The energy
pass discharges it, the bus voltage falls (559 to 534 V over 4 km at the
top speed) and with it the motor's full load, so a car the motor holds was
asked for more than it gives: the Driver past full throttle, growing with
the distance (4.8 % after 4 km, 2.2 % in the corner track's 1.7 km), and the
lap marked not valid. Of the pass's values that differ from the profile's,
only the charge moves the car's acceleration at full load (held at its end
value: 0.0927 to 0.0450 m/s² at 34.4 m/s; the others leave it as it was).
`drive_resolving` now solves such a lap again with the charge along it as
the pass found it (`LapOptions::charge`); on the FS car's 4 km straight one
time clears the pedal (the most it asks: 0.9999998). It is tried only where
the pass asks the Driver past full throttle, and kept only where the charge
moves the profile by more than 1e-5 m/s: the FS laps never ask it, so
they are not solved again.

## Corrections to the lap's slip and corners (2 December 2026)

Points of the lap-slip report closed by a run or a change:

- **A corner's own motor cap.** f056f302 named one by solving again 1e-6 m/s
  above it, where the model answers or not by the solve before it, and only
  within 2 % of the level's top speed. So the radii 50, 55 and 60 m on the
  car below were named cornering grip by the 2 %, and 70, 80 and 150 m on a
  like one (limited-slip) by the solve above it; on 9b163e17's code the six
  radii 50 to 80 m of the car below were all named cornering grip.
  Worse, the forward pass held the car at such a corner's speed, where the
  motors give no torque, and the energy pass stopped there ("the equations
  do not determine el_driver.cmd") on every such corner it was run on
  (radii 50 to 80 m, the FS car with the differential open, slip stiffness 3
  and drag 0.8). The cap is now told from the motors' speed and the grip
  left, and the forward pass asks the motors there. Ordinary laps and the
  FS laps are as before to the last digit printed.
- **`steady` in a forward model** gave 9.109 for 7.333 and is refused
  (`STEADY-FORWARD`).
- **A tyre with its μ at or over its slip stiffness** stood its wheel with a
  loss booked that it did not have; a lap refuses it (`LAP-SLIP`), and
  `max(1 + slip, 0)` is gone.
- **The settling rebuilt from the recorded speeds** is 3.7 % short of the
  books' entry because a point a metre is coarse: the same pass recorded at
  0.01 s is 0.31 % short, at 0.001 s 0.03 %, the entry unchanged.
- **The FS example's recuperation** (6.3 % less): below about 85 km/h, where
  the motor's torque limit holds, its power falls as its speed does (0.925
  to 0.94 on one braking stretch, the same torque); above, where the
  regeneration is capped at about 14.5 kW, it does not change (1.002 to
  1.007). That stretch: 4.3 % less; the whole lap's motor: 6.9 % less.

## A lap follows its motors' latches (2 December 2026)

The all-wheel-drive car of test_lapsim (front motor past its 6 500 1/min at
24 m/s, the car on to 37.5 m/s) had the Driver 7 % past full throttle for 13 s
and the rear wheels up to 113 N past their grip, its lap not valid. Cause: the
front motor's latch past its top speed is set by an event, and the lap's point
solver runs none, so the profile had it on (no drag) where the energy pass had
it off. With the pass's latch and charge both in the point solver, walked along
the lap, all 600 points agree in every compared variable. Fixed by settling the
latch in lsim-lap (DESIGN.md section 10.1): the straight and braking from it
into a 30 m corner are valid.

Tried before and left: the motor's torque, power and drag passing from on to
off over 0.1 % as a function of its speed. It cured the straight, but braking
the car had the rear wheels 751 N past their grip over 4 points: one instant has
two answers there (at 24.4 m/s and -9 m/s² the front motor recuperates 44 N·m
at 0.974 of its top speed, or is off at 1.026), so the latch's memory is needed.

**Open:**

- **A motor whose drag takes it across its own latch can stop a lap** ("events
  keep firing"). The FS example with a second motor on the front wheels through
  a 6.5 final drive, its own drag (1.86 N·m at 6 500 1/min), 600 m straight
  from rest. Shown and passing by luck until 2 December: see "Two clauses that
  undo each other stop the run" below. Cured by the fade ("An E-Motor past its
  maximum fades to its drag").
- **Not run:** three or more motors (whether they settle in each other's way), a
  hybrid (an engine driving a motor past its top speed), a motor past its top
  speed in a corner, laps after the first of several, a lap started over.

## A located crossing fires (2 December 2026)

lsim-fast's stepper dropped a `when` it had located. `locate` found the crossing
in the step, the point was solved again, and where that read a hair on the other
side (2.6e-12 for a motor's speed, by the Newton tolerance) the step was accepted
whole, so the next one started with the condition already true. No step boundary
is needed (the reading that a curvature sample was is wrong). Over the backend
suite: 577 fast-mode runs, 189 679 crossings located, 14 071 lost (7.4 %) in 469
runs, all laps; a mode's clause is set one step later (the "time held at its
Output Power Limit" of the FS laps: 43 of 258 in the flying lap), a latch's is
not. Quick mode's 18 runs (40 located), golden (no fast run) and lsim-fast's and
lsim-project's Rust fast tests (203) lost none. On a model of one state and one
iteration variable 6 to 10 % of 2 000 levels were lost, and non-strict clauses
fired 81 twice; on a latch the old code's event count is wrong in 161 to 400 of
400 runs. Fixed, with both (`lsim-fast/tests/stepper.rs`). The two placed laps
are valid (0 of 126 with a long flag, 2 before). The FS rows move in late
digits (CHANGES.md), the all-wheel-drive laps' flag counts and energies do.

## The latches' cost (2 December 2026)

Settling the latches made the FS endurance 13 % slower (10.3 to 11.7 s; the
profile 5.9 to 7.4 s, the energy pass 2.3 s as before, the located crossings
nothing): 111 040 of its 1 479 284 point solves were a motor's off answer at a
braking probe, each with its derivatives taken anew. All but 8 256 decided only
whether that stretch's history was followed, so a motor that was not over and is
not past is not solved off any more. The 8 256 stay: a motor really 2.3 % past
its maximum (in a corner, at the level's top speed), which the code before the
latches answered running. The history is followed on every stretch where it
could matter instead (3 845 points for 888). No figure moves:
the FS laps' 104 figures and four charges, 35 test laps and 126 placed laps as
text. 1.7 % slower than before the latches.

A point's limit sites evaluated the residual again that its solve had just ended
on: not any more (`PointSolver::sites`), 1.3 million of 8.5 million evaluations.
The same figures to the last digit; 3 % faster than before the latches.

Against 8d2dc724, before lap-slip, each commit with its own backend (one machine,
in turn, four rounds): the endurance 9.50 s there, 10.35 on main of 1 December,
11.70 with the latches and the crossings, 9.74 now; with an energy target of 5
kWh 18.80, 20.36, 24.10 and 18.84. No lap is solved again in either at any of
these commits (23 profiles and passes; 31 with the target). The settled slip gives
the lap model a sixth iteration variable: fewer Newton iterations and residuals
(8.36 million for 8.97), the residual 3 % dearer, and each derivative product 424
ns for 317, so a refresh of the derivatives about 2.5 µs for 1.6 (610 000 of them an
endurance, 0.6 s). That stays. The rest is won back exactly: each search reads
only the limits it decides by (coasting none, braking not the motors' supply with
its loss map), a point's variables are read once, and the point solver allocates
nothing a solve.

## A lap goes on with the last one's conditions (2 December 2026)

A run's first point fired no `when`, so a condition that became true across the
join of two laps had no edge. Over the backend suite, before the fix: 429 joins
(a run started from another's end state, bit for bit), 431 conditions that
became true there without firing, in 409 joins: 396 "the time it is held at its
Output Power Limit", 35 "the rolling resistance against the prescribed motion".
Both are modes, set at the next run's start from their relations, so no lap's
figure moved; a latch has no relation and was lost (no lap of the suite meets
it). Now a run's end state has its conditions, and the next one fires what
crossed. The all-wheel-drive car braking at 6.2 m/s² and then held, whole
against joined where the acceleration jumps, agrees at 24.10, 24.05, 24.00,
23.95 and 23.90 m/s (0.99808 and 0.99922 of the top speed at 24.00 and 24.05;
the joined run's latch stayed on there). 35 laps as text, the FS laps at four
charges and every figure of six lap runs are as before.

Which runs start from an end state: every lap after the first, and
lift-and-coast trials of one (both with its conditions now); a lap driven again
(`drive_resolving`) and the head of `resolve_from` start where the lap did, so
with the same. `resolve_from`'s tail, a point solver's, fires no events: the
whole lap is driven after. A live edit between laps compares across the edit
(read, not run). Quick mode and full dynamic runs start from none.

## A lap's points do not depend on the point before (2 December 2026)

Three things, told apart by runs:

- **The low-voltage root** is a root of the same equations: at 28.589 m/s and
  5.103 m/s² on the all-wheel-drive car 529.3 V and 149.1 A, or 52.2 V and
  1 512.4 A, both 78 900.8 W, the line through 581.5 V to rounding, the Newton
  step left under 1e-10 at each, every supply limit inside at both. From a bus
  voltage guess of 10 V (and to 120 V at half the acceleration) the solver comes
  out on it. No far start is needed to meet it: between ordinary points of a
  7 by 9 grid in speed and acceleration 2 of 3 402 jumps on the FS
  car and 4 of 3 339 with a second motor land there, with eight times the
  resistance 44 of 2 268. On test_lapsim's and test_new_lap's laps and six
  others, 84 profiles of 3.5 million points, two did (both coasting probes).
- **A failed solve taken for an edge.** The differences between searches, which
  were put down to that root, are this: 0.857 m/s² for 1.034 at 37 m/s after a
  search at 34, no point of it on the low root. The bracket's outside end was a
  point with an answer, reached neither from the last point nor from the start.
  It was in real laps: the all-wheel-drive car leaving the 39 m corner, 5.019
  m/s² at 23.820 m/s where a scan gives 7.154.
- **The level cap** from a solver left at an extreme pedal, 37.5 m/s for 37.780
  (and 18.75 from the top speed's own search), is the same: 4 of the first
  points asked fail from such a start, and the search takes them for the end.

Cure: the ceiling, the walk, asking a bracket's end again from the inside, and
the model's own start for a lap that goes on (DESIGN.md 10.1). Each removed in
turn fails a test of lsim-fast or lsim-lap. Five placed laps of test_lapsim are
1.7 to 2.4 ms shorter (7 s), their short rear-wheel flags larger at the worst
(292 to 473 N over 38 ms); of the other 30, 18 differ by at most 1e-5 of a flag's
size and 12 not at all. The FS rows move in late digits (CHANGES.md).
A lap held by its battery's maximum power takes 1.5 times as long (2.5 to 3.9 s
for a test's laps; walking to every probe took 8.3). The FS laps take about
6.6 % longer than at 54d1dd8d (the endurance 10.50 s against 9.85, the energy
target 20.16 against 19.14, one process each, quiet machine). About 0.45 s of the
endurance's added time is walks that fail: 4 360 of the 4 731 walks tried end at
1/64 without an answer. Item for the lap speed work: these walks and the failing
probes have one cause, the search's upward bracket asks for accelerations no
answer exists for (the 37 and 60 m/s² probes, doubling up to A_MAX). A cheaper
walk that tries the smallest step first was tried and dropped: 178 of the 371
walks that answer gave up, the FS results moved and the endurance took longer.

Not shown: cars other than these (a point that needs steps under 1/64 of the way
counts as unanswered, and so does a far probe of a search whose nearest probes
answer), and a pack of batteries in parallel, where one can be past its maximum
with the other under it.

## Two clauses that undo each other stop the run (2 December 2026)

The all-wheel-drive lap above (1.86 N·m) ran since 6f693fea, and not for a
reason. Its front motor's latch went off past its maximum at t = 2.883 s; off,
its drag took the wheels back by their slip 1.64e-3 of the maximum, under the
lower threshold (0.1 %), and the lower clause set it on again at the same
instant. On, the upper clause's crossing read exactly 0.000 (the run-up made by
hand: +4.9e-12): `>` does not hold at 0, so the event iteration ended with the
motor on, and the stepper took the clause that had fired as passed (its rule for
a crossing the step's error leaves a hair short), so it never fired again. The
motor ran 17 s at up to 1.44 times its maximum with no drag, and the lap read
valid. Which side of 0 one solve lands on decided it: on this tree, drags of
1.5, 1.8, 1.86 and 3.0 N·m ran so, 1.0 to 1.3, 1.7, 1.84, 1.85, 1.87 to 2.5
stopped, at every length from 590 to 610 m.

Fixed in lsim-fast: a latch's clause whose action another clause undid in the
event iteration is not taken as passed; it watches its crossing again, and two
clauses that undo each other stop the run with events that keep firing
(`clauses_that_undo_each_other_stop_the_run`, the reading at exactly 0 and
±1e-13, ±1e-9: it ended silently before). A mode's clause is left as it was:
the battery's "held at its Output Power Limit" is set back by its own relation
112 times in the FS autocross, read 1e-11 to 2e-6 short (the solve's
tolerance), and the mode follows its relation. Taken as undone they moved the
FS laps in late digits; left, the FS cases, the energy target and the
all-wheel-drive laps are the same to the last digit (0 of 5 360 903 values).
Every drag from 1.0 to 3.0 N·m now stops; 0.5 runs as before. The cure of the
band itself is the next entry.

The placed laps' "2 of 126 not valid" (above, "A located crossing fires") had
another cause: a crossing located and never fired. It was fixed there.

## An E-Motor past its maximum fades to its drag (2 December 2026)

Off at its maximum, an E-Motor's drag came in at once, and the wheels' slip
under it took the motor back by more than the latch's 0.1 %: on the FS
example's car with a second motor on the front wheels (its own drag, 1.86 N·m),
1.64e-3 of the maximum at a constant speed, 2.08e-3 at 7.2 m/s². Over a band of
car speeds (23.8765 to 23.891 m/s at a constant speed) neither on nor off held:
a forward run held at 86 km/h switched about 38 times a second (the motor
between exactly 0.999 and 1.000 of its maximum), the lap stopped or ran with
the motor wrongly on. The band opened at 1.13 N·m of drag at a constant speed
(0.89 at 7.2 m/s²) and grew with the drag and a softer tyre.

Cure, in the block: a running motor driven past its maximum fades the part of
its powered torque above its drag out over 0.3 % (`SPEED_FADE`; its share s
falls smoothly from 1 at the maximum to 0 at the top), and its latch goes off
at the top, where a driving or coasting motor gives exactly its drag: the event
moves nothing. What it draws fades with s (what it feeds back does not), so
the books' loss is the powered loss by s and the drag's by 1 − s. Recuperating
harder than its drag nothing fades, and the latch's memory still decides between
its two answers there (DESIGN.md 10.1). lsim-lap's thresholds are the block's;
its all-wheel-drive fixture has the FS motor's own drag again (0.5 N·m before).

Shown (scratch probes b9, b10, fwd.py, fclose.py in the lane's scripts):
- at every car speed one state holds: drag 0.25 to 4 N·m at 0, 0.875 and
  7.2 m/s², and 4 N·m on tyres of half the slip stiffness; at the fade's top on
  and off give the same motor speed;
- the hand-made run-up and holds at 23.95 to 24.15 m/s run (23.95 on the fade,
  no event; the others one event); the lap on 590 to 610 m with drags of 0.5 to
  3.0 N·m: every one runs, the latch set once, the drag there after; at the
  passing instant the off clause fires at +2.9e-9 and the lower one stays
  2.72 rad/s away;
- forward, held at 86.0 km/h: no switching, the motor on its fade at 1.0004 of
  its maximum with −0.1 N·m (0.97 s for the 60 s run, 12.7 s switching before);
  84 to 85.9 km/h as before to the digit, 86.1 and 86.3 on the fade, 87 and up
  off with its whole drag;
- the books: forward holds 1.3e-9 of the source's energy on the fade (1e-10 to
  4e-10 elsewhere, as before), lap holds on the fade 1e-14 of their throughput,
  the 1.86 N·m lap 1.6e-8.

The fade's width: 1e-3, 3e-3, 5e-3 and 1e-2 tried. The solvers do not tell them
apart (the lap's point solves 169 641 to 170 185 iterations, 13 failed; a
forward hold's time the same). 3e-3 is the one that keeps every lap test as it
was: at 1e-3 the level's top speed of the car with two motors on 5.0 ratios
depended on the search's start by 1.4e-3 m/s (at a pedal of 33 or 79, the edge
where the model stops solving); from 5e-3 the join test found no hold the join
decides.

What moves: the all-wheel-drive laps of test_lapsim, from where the front motor
passes its maximum (24.30 m/s, before it went off there and its whole drag came
in; now it fades over 0.3 %): up to 1.7e-3 m/s faster on the straight after,
the lap 0.1 ms shorter. The FS laps in late digits (speeds at most 3.4e-7 m/s
apart, inside the searches' 1e-6): their motor never passes 0.94 of its
maximum in the energy pass; the profile asks 610 (autocross) and 7 034
(endurance) points past it, none on the fade, where the answer running is now
the drag instead of 0, and the next point is solved from there.
Time against f940e2fb, the four FS events and the energy target, a fresh process each
in turn, three rounds: the endurance 10.35 s against 10.50, the energy target 19.92
against 20.14, the events 11.32 against 11.48. Written first with the fade inline it
cost 12 % (10.52 to 11.72 s): the block's code evaluates every branch of an `if` and
shares no table lookup, so the fade's three copies of the electrical power read the
loss map six times an evaluation, the drag twice; the work was the same (5.78 against
5.80 million Newton iterations). The drag torque, the powered electrical power and the
fade's share are now variables of their own, each lookup made once; that also drops a
second loss-map read the block made before (the electrical power and its limit), hence
1 to 1.5 % faster. The two read their tables only where they are used (the drag off or
past the maximum, the powered power on), so that a table on Error stops no run where the
motor does not use it (`branch_reads.rs`; read always, the BEV's city case with its drag
table cut to 4 000 1/min stopped); new_engine's rule for the loss map names the read at
the powered torque. Golden is the same to the last digit (written inline it moved
bev-car's WLTC summer and winter by up to 5.3e-7, by the electrical power's equation
reading the command's torque; with the variables nothing moves).

Not shown: a motor whose supply does not cover its spin losses at its maximum
(the shaft's feeding torque can then exceed its drag, and the event at the
fade's top moves the torque by the difference); one recuperating more weakly
than its drag as it passes the top (the event moves its electrical power by
what it fed back). Neither is in the examples.

## A braking search stops at no deceleration (4 December 2026)

A lap's braking search stepped toward less braking by doubling to -A_MAX
and, at a corner's entry, stepped over the band the corner leaves for
braking (no deceleration to about 1 m/s², the tyres' grip mostly used
sideways), found nothing and let the lap coast there. Below no deceleration
no braking search answers (the study in the lap speed report: not one on the
FS laps), so the search stops there (`Car::root`'s `low`; the acceleration
and coasting searches keep -A_MAX) and finds the band's edge, a tyre at its
grip (`a_braking_search_finds_the_band_a_corner_entry_leaves`: 0.96 m/s² at
10.97 m/s on 0.125 1/m, the rear axle's; nothing before). The FS laps 1.2e-4
to 1.6e-4 faster, the energy per lap up to 8.1e-4 higher with them; stored
results and the Help's quoted figures re-recorded (tests/golden/CHANGES.md).
The FS endurance 5.56 s against 6.79 s (least of five, each side its own
module): the failed probes toward -A_MAX are gone.

Known and open, not built:

- **A search unanswered at no deceleration** still coasts: on the autocross
  24 of the 268 braking searches that find nothing have no answer at d = 0
  itself (the point solver fails there); a walk to it might answer them.
- **A band wholly above zero** between two probes with negative margins
  could still be stepped over: the other 244 of the 268 found a negative
  margin at d = 0, and their smallest braking probe was 0.62 m/s² (median),
  so such a band is unlikely there but not excluded.

## The laps' speed: the same results, less work (4 December 2026)

From the lap speed plan (lap-speed-plan.md: where an FS endurance's 10 s
go, measured). Built, the results the same to the last digit (golden 0
differences, update_stored no row, every value of every example's whole
result the same):

- **The point solver refreshes ∂g/∂z from one coloured Jacobian sweep**
  (e09bc878) instead of one directional product per iteration variable: a
  fifth of an endurance's instructions; about 1.5 s.
- **A lap's channels are thinned to its stored points all at once**
  (8bd86880, new_lap.thin with NumPy, each channel's operations in the
  original's order; a channel with a NaN the original way; a test compares
  the two to the bit); about 0.5 s.
- **The energy pass's integrated quantities are compiled** (54221d6f) as the
  time-domain books are; about 0.35 s.

Measured and dropped: the pass's recording loop without its bounds checks
(a fifth of its own instructions, not measurable on the endurance: 6.844 s
against 6.874 s). Not built: the braking search's stepping (variant B moves
stored figures in their last digits; variant A, which stops it at no
deceleration, finds braking at corner entries that today's search jumps
over, and moves the laps' times: a decision of its own, after its study in
the lane's report). The 1.5 s mark needs a lap's profile reused where the
battery cannot change it and books that close independently of the energy
pass's step, both design items.

## The hybrid's speed: table reads and restarts (3 December 2026)

From the diagnosis of the same day (the hybrid's UDDS at 62 times real time:
its controller's 113 986 output changes, each a restart of IDA; the plan and
every measurement in the lane's report, hybrid-speed-plan.md). Built, the
results the same to the last digit (golden 0 differences, every value of
every example's whole result the same):

- **A restart reuses the integrator's scratch** (3789d831): the consistent
  rates and the first step's size allocated a zeroed scratch as large as the
  model's work area at every restart; 3.0 % fewer instructions on the
  hybrid's first 120 s.
- **Generated code reads a table once per segment, and only in a taken
  branch** (7c418bbc): a table read inside an `if`'s branches is a call made
  where they are taken, and the same read under the same conditions is made
  once in a segment; table work 2.11 → 1.19 billion instructions, the run
  8.1 % fewer. The hybrid's UDDS 21.15 → 19.52 s; no slice slower (0.914 to
  0.999 of main's time).
- **The golden harness reads an acceleration test's finish as the app does**:
  where the run crosses the line, and where a run made again to its finish
  ends without crossing it (a hair short, within the integration's error at
  its last step), at its end; before, the record could lose the finish's
  three figures with the run's last bits.

Measured and dropped: one all-variables evaluation a step shared by the
books and the recorder (the books' integrand sees IDA's corrected y, the
step's end y as IDA rebuilds it from its history: they differ by a rounding
in 4 to 17 of 27 entries, so the results would move; no gain either), and
the recorder's sums in one vectorised pass (two lanes wide, no gain: 1.216 s
against 1.188 s).

Measured and rejected (DESIGN.md §8.2, *Measured and rejected*):
`el_vehicle.acc`, a state's rate itself, out of the error test (the UDDS
19.25 → 16.66 s; the golden worst closure 1.433e-9; but the 6000 kg BEV's
WLTC closes to 1.748e-9 against the 1.5e-9 mark, 5.30e-10 tested, and an
energy figure leaves its step integral by 1.42e-6 against 1e-6 in
`test_precision.py`), and the gearbox's `tau_x` with it (the UDDS 691 373
steps; the hybrid's highway closure 3.5e-12 → 1.9e-11). The step is limited
by the error estimate of `el_vehicle.acc`, and taking it out of the test
costs the books their mark on a heavy car. Built since: the engine's own
Script runner in the app (the owner's B + D, `docs/SCRIPT-RUNNER-DECISION.md`;
the UDDS 21.94 → 18.62 s on four CPUs, the same results). Open: books that
close independently of the step, and a one-step integrator for sampled
models. 1 000 times real time is out of reach of
these while the hybrid's controller ticks at 10 ms (the report's floor:
about 300 times with IDA's restarts).

## The lap profile on the engine: lap port, stage 2 (21 November 2026)

A lap's speed profile is computed from the engine's own model of the car
(DESIGN.md 10.1). The method is today's: cornering speeds, then the
forward and backward passes. Every point comes from the case's lap model,
fast mode's inverse model with the lap variants of the Race Track, the
Vehicle and the Wheel, solved one instant at a time (`lsim_fast::PointSolver`,
`lsim-lap`). `lightsim_engine.lap_model` gives `LapModel.solve`.
Calibrate lap runs on it. Lap cases themselves still refuse (`NEW-LAP`)
until stage 3 adds the energy pass.

**The variants change no other model.** The model text of every example
case is the same before (85aa535) and after: 23 cases, full and fast mode.
Golden shows 0 differences.

**The point solver.** The first smoke run had 2 366 of 86 809 solves failing
and 81 674 refreshes of the derivatives. The causes were in the searches,
not the model:
- each acceleration search started at +60 m/s², then +30 m/s²;
- a mode change threw the derivatives away;
- at a corner's apex the only acceleration inside the limits is coasting,
  which the bracket stepped over.

Fixes: each search brackets from the last answer; a mode change keeps the
derivatives; where nothing is inside, the search gives coasting's (today's
rule). The autocross profile now takes 0.158 s and about 2.6 µs a solve;
321 of 60 357 solves fail, all outside the limits. Every braking probe at
or below the top speed solves (a test).

**The top speed** is the motor's in its gear: 35.272 m/s on the FS car. The
car settles at 35.005 m/s, where the fading torque meets the road load, and
the limit is named *top speed*.

**Against today's lap solver** (the FS example, profile only):

| Track | From rest | Flying |
|---|---|---|
| Autocross | 62.217 against 59.138 s (+5.2 %) | 60.893 against 57.721 s (+5.5 %) |
| Skidpad | +1.7 % | +0.6 % |
| Endurance lap (30 kW) | +3.3 % | +3.5 % |

- **Braking:** 87 % of the autocross difference is on braking stretches.
  The engine brakes as the car's brakes are set: 62.5 % front, with
  recuperation on the driven rear axle first. So the rear tyres reach their
  grip first; 20.0 of 21.4 s of braking is held by the rear axle.
- **Cornering:** the rest is cornering speeds 0.3 to 6.3 % lower,
  increasingly with speed. The engine's open differential gives each rear
  wheel half the drive force, so the unloaded inner wheel reaches its grip
  first. Today's solver pools the two wheels' grip. Checked at a 48 m
  corner: the inner rear wheel is at its grip (355.1 of 355.6 N) while the
  outer one has 1 072 N.
- Both deviations come from the engine's parts, as decided.

**Calibrate lap:**
- On laps logged from the engine's own profile (0.9 × the grip, 2.5 m²):
  it fits grip 0.9 and CzA 1.875 m², with 2.7 km/h RMS, and predicts the
  check lap to −0.04 %, in 9.2 s.
- On the browser test's fixtures from today's lap mode: grip 0.9 and CzA
  6.25 m², with the check lap 2.3 % fast.
- The check lap's energy waits for stage 3.

**Tests:**
- `lsim-lap`: 8 tests, among them the top speed, the braking probes, the
  named limits and the stop for the driver change.
- `backend/tests/test_new_lap.py`: the profile against today's, within the
  measured gaps.
- `test_calibrate` and `test_laplog` run on the new engine.

**Checks:**
- `check.sh` passes (642 tests).
- The guard and lap tests pass (296), and `benchmarks/back_to_back/tests` (157).
- Ordinary cases' timings, best of 7 in alternating fresh processes, the
  steps and events the same: hybrid UDDS 20.565 against 20.734 s, BEV WLTC
  1.152 against 1.122 s, the CI slices 1.012 × and 1.023 ×. Their model is
  the same text, so this is build noise; the guard tests ran on the other
  CPUs at the same time.
