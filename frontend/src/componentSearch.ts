// How a typed search finds library parts: the Components panel's search and
// the diagram's add-a-part box use this one matching.
import type { ComponentDef } from "./types";

// Other names people search for. The library names follow its own vocabulary
// ("E-Motor", "HV Battery Pack"); these are matched like the descriptions.
const SYNONYMS: Record<string, string> = {
  "battery.generic": "accumulator energy storage ess cell",
  "motor.emotor": "inverter electric machine traction motor generator",
  "controller.dcdc": "dcdc converter",
  "engine.combustion": "ice internal combustion petrol gasoline diesel",
  // "ice": the group it was found by until the parts list had five groups
  "fuel.tank": "petrol gasoline diesel ice",
  "mech.gearbox": "transmission",
  "mech.final_drive": "axle reduction",
  "mech.transfer_case": "awd 4wd",
  "electric.constant_drive": "load auxiliaries hvac",
  "electric.node": "bus busbar junction",
  "boundary.ground": "earth",
  "propulsion.wheel": "tyre tire",
  "vehicle.body": "chassis car",
  "signal.driving_task": "drive cycle speed profile wltp wltc nedc epa ftp",
  "signal.road_profile": "slope gradient hill",
  "signal.script": "python code",
  "signal.fmu": "fmi functional mock-up simulink dymola gt-suite modelica co-simulation import",
  "signal.monitor": "scope probe",
  "container.system": "subsystem group",
  "fuel.h2_tank": "h2",
};

/** The search's words, lower case. */
export const searchTerms = (query: string): string[] => query.trim().toLowerCase().split(/\s+/).filter(Boolean);

/** Every search term must hit: anywhere in the name, category or id, or at
 *  the start of a word in the description or synonyms (so "ice" finds the
 *  engine but not "device"). */
export function matchesSearch(def: ComponentDef, terms: string[]): boolean {
  const direct = `${def.name} ${def.category} ${def.id}`.toLowerCase();
  const words = `${def.description ?? ""} ${SYNONYMS[def.id] ?? ""}`.toLowerCase().split(/[^a-z0-9]+/);
  return terms.every((t) => direct.includes(t) || words.some((w) => w.startsWith(t)));
}

/** The parts a search finds (all of them, in the library's order, for an
 *  empty search). Enter and the Down arrow take the first, so parts whose
 *  name holds every word come first (a name that starts with the search
 *  before the rest), then those found by category, id, description or other
 *  names; each group keeps the library's order. "brake" gives Brake first,
 *  not Driver, whose description mentions braking. */
export function searchLibrary(library: ComponentDef[], query: string): ComponentDef[] {
  const terms = searchTerms(query);
  if (!terms.length) return library;
  const q = terms.join(" ");
  const rank = (d: ComponentDef) => {
    const name = d.name.toLowerCase();
    return name.startsWith(q) ? 0 : terms.every((t) => name.includes(t)) ? 1 : 2;
  };
  return library
    .filter((c) => matchesSearch(c, terms))
    .map((d, i) => ({ d, i, r: rank(d) }))
    .sort((a, b) => a.r - b.r || a.i - b.i)
    .map((x) => x.d);
}
