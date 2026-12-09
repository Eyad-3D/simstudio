// The part icons: one glyph drawn for each part of the component library
// (9 Dec 2026, the style the owner picked: a thin line, a soft tint behind
// the main body, at most one solid detail). They are drawn in currentColor,
// which the caller sets (a part's kind colour on the diagram, the icon grey
// in lists, the accent in a part window's header). The tints are currentColor
// at 20 % opacity, so a glyph sits right on any background: the panel, a
// hovered or selected row, a sub-system's box. lucide-react stays for the
// ribbon and toolbars; it is not used here.
import type { ReactNode, SVGProps } from "react";

export type PartIconProps = Omit<SVGProps<SVGSVGElement>, "ref"> & { size?: number | string };
export type PartIcon = (props: PartIconProps) => ReactNode;

// a tint fill behind the main body, a tint stroke, the one solid detail and a small dot
const TF = { fill: "currentColor", fillOpacity: 0.2, stroke: "none" } as const;
const TS = { strokeOpacity: 0.2 } as const;
const ACC = { fill: "currentColor" } as const;
const DOT = { fill: "currentColor", stroke: "none" } as const;

/** The drawing inside each glyph, by the library's `icon` key (and "pid"). */
const GLYPHS: Record<string, ReactNode> = {
  // Vehicle: a car body (the tint leaves the wheels out)
  car: (
    <>
      <path {...TF} d="M2 15.5v-2.2c0-.8.5-1.4 1.3-1.6L6.5 11l2.3-3.1c.5-.6 1.2-.9 1.9-.9h4.1c.8 0 1.5.4 2 1l2.2 3 1.9.5c.7.2 1.1.8 1.1 1.5v2.5a1.5 1.5 0 0 1-1.5 1.5H19a2 2 0 0 0-4 0H9a2 2 0 0 0-4 0H3.5A1.5 1.5 0 0 1 2 15.5z" />
      <path d="M5 17H3.5A1.5 1.5 0 0 1 2 15.5v-2.2c0-.8.5-1.4 1.3-1.6L6.5 11l2.3-3.1c.5-.6 1.2-.9 1.9-.9h4.1c.8 0 1.5.4 2 1l2.2 3 1.9.5c.7.2 1.1.8 1.1 1.5v2.5a1.5 1.5 0 0 1-1.5 1.5H19M9 17h6M6.5 11H19M12.6 7v4" />
      <circle cx="7" cy="17" r="2" />
      <circle cx="17" cy="17" r="2" />
    </>
  ),
  // Driver: a helmet and its visor
  user: (
    <>
      <path {...TF} d="M4 18.5V12a8 8 0 0 1 16 0v4.5a2 2 0 0 1-2 2z" />
      <path d="M4 18.5V12a8 8 0 0 1 16 0v4.5a2 2 0 0 1-2 2z" />
      <path {...ACC} d="M20 10.8h-5.8a2.1 2.1 0 0 0 0 4.2H20z" />
    </>
  ),
  // HV Battery Pack: a battery with its two terminals
  "battery-charging": (
    <>
      <rect {...TF} x="3" y="7" width="18" height="12" rx="2" />
      <rect x="3" y="7" width="18" height="12" rx="2" />
      <path d="M6.5 7V4.8h3V7M14.5 7V4.8h3V7" />
      <path d="M6.2 13h3.6M8 11.2v3.6M14.2 13h3.6" />
    </>
  ),
  // E-Motor: a motor on its feet, its shaft end
  fan: (
    <>
      <rect {...TF} x="3" y="7" width="13" height="10" rx="2.5" />
      <rect x="3" y="7" width="13" height="10" rx="2.5" />
      <path {...ACC} d="M16 10.7h4.7a.8.8 0 0 1 .8.8v1a.8.8 0 0 1-.8.8H16z" />
      <path d="M6.5 9.8h6M6.5 12h6M6.5 14.2h6" />
      <path d="M7 7V5h5v2" />
      <path d="M4.5 20h10M6.5 17v3M12.5 17v3" />
    </>
  ),
  // Combustion Engine: a cylinder, its piston and crank
  flame: (
    <>
      <path d="M6.5 12.5V4.5A1.5 1.5 0 0 1 8 3h8a1.5 1.5 0 0 1 1.5 1.5v8" />
      <rect {...ACC} x="8.6" y="5.6" width="6.8" height="4.6" rx="1" />
      <path d="M12 10.2l2.3 5" />
      <circle {...TF} cx="12" cy="17.5" r="3.5" />
      <circle cx="12" cy="17.5" r="3.5" />
      <circle {...DOT} cx="14.3" cy="15.2" r=".9" />
      <circle {...DOT} cx="12" cy="17.5" r=".7" />
    </>
  ),
  // Gearbox: two gears in mesh
  "settings-2": (
    <>
      <circle {...TF} cx="9.3" cy="14.6" r="4.4" />
      <circle {...TF} cx="16.1" cy="8.9" r="2.4" />
      <circle cx="9.3" cy="14.6" r="4.4" />
      <circle cx="9.3" cy="14.6" r="5.5" strokeWidth="2" strokeLinecap="butt" strokeDasharray="1.33 1.33" />
      <circle cx="16.1" cy="8.9" r="2.4" />
      <circle cx="16.1" cy="8.9" r="3.5" strokeWidth="2" strokeLinecap="butt" strokeDasharray="1.37 1.38" />
      <circle {...DOT} cx="9.3" cy="14.6" r="1" />
      <circle {...DOT} cx="16.1" cy="8.9" r=".8" />
    </>
  ),
  // Differential: a round housing, input on top, an output each side
  "git-fork": (
    <>
      <path d="M2 13h5M17 13h5M12 2.8V8M10 2.8h4" />
      <circle {...TF} cx="12" cy="13" r="5" />
      <circle cx="12" cy="13" r="5" />
      <path {...ACC} d="M12 10.6l2.4 2.4-2.4 2.4L9.6 13z" />
    </>
  ),
  // Wheel: a tyre and its spokes
  circle: (
    <>
      <circle {...TS} cx="12" cy="12" r="7.2" strokeWidth="3.6" />
      <circle cx="12" cy="12" r="9" />
      <circle cx="12" cy="12" r="5.4" />
      <path d="M12 10.4V6.6M13.5 11.5l3.6-1.2M12.9 13.3l2.3 3.1M11.1 13.3l-2.3 3.1M10.5 11.5l-3.6-1.2" />
      <circle {...DOT} cx="12" cy="12" r="1.3" />
    </>
  ),
  // Brake: a disc and its caliper
  disc: (
    <>
      <circle {...TS} cx="11" cy="13" r="5.2" strokeWidth="5.2" />
      <circle cx="11" cy="13" r="7.8" />
      <circle cx="11" cy="13" r="2.6" />
      <path {...ACC} d="M14.6 3.4a10.3 10.3 0 0 1 6.6 8.3l-4.7.6a5.6 5.6 0 0 0-3.5-4.5z" />
    </>
  ),
  // Fuel Tank: a tank and its filler, a fuel drop
  fuel: (
    <>
      <rect {...TF} x="3" y="8" width="18" height="11.5" rx="3" />
      <rect x="3" y="8" width="18" height="11.5" rx="3" />
      <path d="M6.6 8V5.6H11V8M5.9 5.6h5.8" />
      <path {...ACC} d="M13.6 10.6c1.5 1.8 2.2 2.9 2.2 4a2.2 2.2 0 0 1-4.4 0c0-1.1.7-2.2 2.2-4z" />
    </>
  ),
  // DC-DC Converter: a converter box split by a diagonal, DC in, DC out
  "sliders-horizontal": (
    <>
      <rect {...TF} x="3" y="4.5" width="18" height="15" rx="2" />
      <rect x="3" y="4.5" width="18" height="15" rx="2" />
      <path d="M5.5 17l13-10" />
      <path d="M6 8.2h5M6 10.6h5M13 13.4h5M13 15.8h5" />
    </>
  ),
  // Voltage Source: a source with a lightning bolt, terminals both sides
  zap: (
    <>
      <path d="M2.5 12h3M18.5 12h3" />
      <circle {...TF} cx="12" cy="12" r="6.5" />
      <circle cx="12" cy="12" r="6.5" />
      <path {...ACC} d="M12.8 7.8l-3.2 4.7h2.6l-.9 3.7 3.2-4.7h-2.6z" />
    </>
  ),
  // Electric Node: thin wires meeting at one solid junction, open terminals
  "circle-dot": (
    <>
      <path d="M5.5 12h13M12 12v6" />
      <circle cx="4" cy="12" r="1.5" />
      <circle cx="20" cy="12" r="1.5" />
      <circle cx="12" cy="19.5" r="1.5" />
      <circle {...ACC} cx="12" cy="12" r="1.7" />
    </>
  ),
  // Power Consumer: a plug with its cord
  plug: (
    <>
      <path {...TF} d="M6.5 8h11v3.5a5.5 5.5 0 0 1-11 0z" />
      <path d="M6.5 8h11v3.5a5.5 5.5 0 0 1-11 0z" />
      <path d="M9.5 8V3.5M14.5 8V3.5M12 17v4.5" />
    </>
  ),
  // Climate Control: a thermometer and moving air
  thermometer: (
    <>
      <path {...TF} d="M6.5 14.2V5.5a2 2 0 0 1 4 0v8.7a3.6 3.6 0 1 1-4 0z" />
      <path d="M6.5 14.2V5.5a2 2 0 0 1 4 0v8.7a3.6 3.6 0 1 1-4 0z" />
      <circle {...ACC} cx="8.5" cy="17.2" r="1.5" />
      <path d="M14 8c1.2-1 2.3-1 3.5 0s2.3 1 3.5 0M14 12c1.2-1 2.3-1 3.5 0s2.3 1 3.5 0M14 16c1.2-1 2.3-1 3.5 0s2.3 1 3.5 0" />
    </>
  ),
  // Ground: the earth rail
  anchor: (
    <>
      <path {...TF} d="M4.5 12h15L12 20.5z" />
      <path d="M12 3v9M4.5 12h15M7.5 15.5h9M10.3 19h3.4" />
    </>
  ),
  // Fuel Cell Stack: end plates clamping a stack of cells
  layers: (
    <>
      <rect {...TF} x="6" y="6.5" width="12" height="11" />
      <path d="M6 6.5h12M6 17.5h12M9 6.5v11M12 6.5v11M15 6.5v11" />
      <rect x="3" y="4" width="3" height="16" rx="1" />
      <rect x="18" y="4" width="3" height="16" rx="1" />
    </>
  ),
  // Shaft: a round bar, its end showing
  minus: (
    <>
      <path {...TF} d="M4.6 9h14.8v6H4.6a1.6 3 0 0 1 0-6z" />
      <path d="M19.4 9H4.6a1.6 3 0 0 0 0 6h14.8" />
      <ellipse cx="19.4" cy="12" rx="1.6" ry="3" />
      <circle {...DOT} cx="19.4" cy="12" r=".9" />
    </>
  ),
  // Final Drive: one big gear and the pinion that drives it
  cog: (
    <>
      <path d="M1.5 12h3" />
      <circle {...TF} cx="14.5" cy="12" r="5.2" />
      <circle cx="14.5" cy="12" r="5.2" />
      <circle cx="14.5" cy="12" r="6.6" strokeWidth="2" strokeLinecap="butt" strokeDasharray="1.38 1.38" />
      <circle {...DOT} cx="14.5" cy="12" r="1.2" />
      <path {...ACC} d="M4.5 10.2l3.4-1.4v6.4l-3.4-1.4z" />
    </>
  ),
  // Mechanical Node: thick shafts meeting at one rigid hub
  asterisk: (
    <>
      <path d="M2.5 10.7h5v2.6h-5zM16.5 10.7h5v2.6h-5zM10.7 16.5h2.6v5h-2.6z" />
      <rect {...TF} x="7.5" y="7.5" width="9" height="9" rx="2" />
      <rect x="7.5" y="7.5" width="9" height="9" rx="2" />
      <circle {...DOT} cx="12" cy="12" r="1.3" />
    </>
  ),
  // Propeller: three blades on a hub
  "loader-pinwheel": (
    <>
      <g transform="rotate(0 12 12)">
      <ellipse {...TF} cx="12" cy="6.4" rx="2.7" ry="4.4" />
      <ellipse cx="12" cy="6.4" rx="2.7" ry="4.4" />
      </g>
      <g transform="rotate(120 12 12)">
      <ellipse {...TF} cx="12" cy="6.4" rx="2.7" ry="4.4" />
      <ellipse cx="12" cy="6.4" rx="2.7" ry="4.4" />
      </g>
      <g transform="rotate(240 12 12)">
      <ellipse {...TF} cx="12" cy="6.4" rx="2.7" ry="4.4" />
      <ellipse cx="12" cy="6.4" rx="2.7" ry="4.4" />
      </g>
      <circle {...ACC} cx="12" cy="12" r="2" />
    </>
  ),
  // Clutch: two friction plates, a gap between them
  target: (
    <>
      <path d="M2.5 12h5.5M16 12h5.5" />
      <rect {...TF} x="8" y="4" width="3" height="16" rx="1" />
      <rect x="8" y="4" width="3" height="16" rx="1" />
      <rect {...ACC} x="13" y="4" width="3" height="16" rx="1" />
    </>
  ),
  // Transfer Case: a housing with a chain inside, one shaft in, two out
  "git-branch": (
    <>
      <rect {...TF} x="7" y="3.5" width="10" height="17" rx="2" />
      <rect x="7" y="3.5" width="10" height="17" rx="2" />
      <path d="M2.5 8H7M17 8h4.5M2.5 16H7" />
      <path d="M10 8v8M14 8v8" />
      <circle cx="12" cy="8" r="2" />
      <circle cx="12" cy="16" r="2" />
    </>
  ),
  // Driving Task: a speed trace over time
  route: (
    <>
      <path d="M3 3.5v17h18" />
      <path {...TF} d="M3 20.5V17l3-6h4l2.5 4L16 8h2.5l2.5 5v7.5z" />
      <path d="M3 17l3-6h4l2.5 4L16 8h2.5l2.5 5" />
    </>
  ),
  // Constant: a block holding one value, its output arrow
  equal: (
    <>
      <rect {...TF} x="2.5" y="6" width="13" height="12" rx="2" />
      <rect x="2.5" y="6" width="13" height="12" rx="2" />
      <path d="M7.4 9.7l1.8-1.3v7.2" />
      <path d="M15.5 12h3.5" />
      <path {...ACC} d="M19 9.6l2.8 2.4-2.8 2.4z" />
    </>
  ),
  // Script: a page of code
  code: (
    <>
      <path {...TF} d="M5 3h9.5L19 7.5V21H5z" />
      <path d="M5 3h9.5L19 7.5V21H5z" />
      <path d="M14.5 3v4.5H19" />
      <path d="M8 11.5l2.3 2.2L8 15.9M12.3 16h3.7" />
    </>
  ),
  // FMU: a packaged model from another tool (a cube)
  package: (
    <>
      <path {...TF} d="M12 2.8l8 4.4v9.6l-8 4.4-8-4.4V7.2z" />
      <path d="M12 2.8l8 4.4v9.6l-8 4.4-8-4.4V7.2z" />
      <path d="M4 7.2l8 4.4 8-4.4M12 11.6v9.6" />
    </>
  ),
  // Monitor: a dial and its needle
  gauge: (
    <>
      <path {...TF} d="M3.5 17.5a8.5 8.5 0 0 1 17 0z" />
      <path d="M3.5 17.5a8.5 8.5 0 0 1 17 0z" />
      <path d="M4.6 13.3l1.5.8M12 9v1.7M19.4 13.3l-1.5.8M12 17.5l3.9-4.6" />
      <circle {...ACC} cx="12" cy="17.5" r="1.5" />
    </>
  ),
  // System: a sub-system holding blocks
  box: (
    <>
      <rect x="2.5" y="4" width="19" height="16" rx="2.5" />
      <rect {...TF} x="5.5" y="7.5" width="6" height="4.5" rx="1" />
      <rect x="5.5" y="7.5" width="6" height="4.5" rx="1" />
      <rect {...ACC} x="12.5" y="12" width="6" height="4.5" rx="1" />
      <path d="M11.5 9.75h4.5V12" />
    </>
  ),
  // Traction Control: a tyre on a slippery road
  activity: (
    <>
      <circle {...TS} cx="12" cy="9.5" r="5.4" strokeWidth="2.6" />
      <circle cx="12" cy="9.5" r="6.7" />
      <circle cx="12" cy="9.5" r="4.1" />
      <circle {...DOT} cx="12" cy="9.5" r="1.3" />
      <path d="M3 20c1.5-1.2 3-1.2 4.5 0s3 1.2 4.5 0 3-1.2 4.5 0 3 1.2 4.5 0" />
    </>
  ),
  // PID Controller: a block with its feedback loop
  pid: (
    <>
      <path d="M1.5 9.5h1.5M7 9.5h2M16 9.5h6M19 9.5v8.5H5v-6.5" />
      <circle cx="5" cy="9.5" r="2" />
      <rect {...TF} x="9" y="6" width="7" height="7" rx="1.2" />
      <rect x="9" y="6" width="7" height="7" rx="1.2" />
      <path {...ACC} d="M3.4 13.5L5 11.5l1.6 2z" />
    </>
  ),
  // Lookup Table: one table, its header row and first column tinted
  table: (
    <>
      <path {...TF} d="M3 9.5V6a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2v3.5H9.5V20H5a2 2 0 0 1-2-2z" />
      <rect x="3" y="4" width="18" height="16" rx="2" />
      <path d="M3 9.5h18M3 14.75h18M9.5 4v16" />
    </>
  ),
  // Road Profile: a road climbing a grade
  mountain: (
    <>
      <path {...TF} d="M2.5 19.5L21.5 7.5v12z" />
      <path d="M2.5 19.5L21.5 7.5v12z" />
      <path d="M9 19.5a6.5 6.5 0 0 0-.8-3.1" />
    </>
  ),
  // Race Track: a closed circuit and its start flag
  flag: (
    <>
      <path {...TS} d="M7 20h10a4 4 0 0 0 0-8h-3.5a2 2 0 0 1 0-4H17a2 2 0 0 0 0-4H7a4 4 0 0 0-4 4v8a4 4 0 0 0 4 4z" strokeWidth="2.8" />
      <path d="M7 20h10a4 4 0 0 0 0-8h-3.5a2 2 0 0 1 0-4H17a2 2 0 0 0 0-4H7a4 4 0 0 0-4 4v8a4 4 0 0 0 4 4z" />
      <path d="M8.5 20v-6.5" />
      <path {...ACC} d="M8.5 13.5h3.6l-.9 1.25.9 1.25H8.5z" />
    </>
  ),
  // Map: tables stacked along more axes
  map: (
    <>
      <path d="M6.5 7.5V5.5h12v11h-2M10 5.5V3h11.5v11h-3" />
      <rect {...TF} x="2.5" y="7.5" width="14" height="13" rx="1.5" />
      <rect x="2.5" y="7.5" width="14" height="13" rx="1.5" />
      <path d="M2.5 11.8h14M2.5 16.2h14M7.2 7.5v13M11.8 7.5v13" />
    </>
  ),
  // Ambient: the sun behind a cloud
  "cloud-sun": (
    <>
      <circle {...ACC} cx="7" cy="7.5" r="2.4" />
      <path d="M7 2.3v.9M2 7.5h.9M3.5 4l.6.6M10.5 4l-.6.6M3.5 11l.6-.6" />
      <path {...TF} d="M8 20h9a3.5 3.5 0 0 0 .4-7 5 5 0 0 0-9.6 1.2A2.9 2.9 0 0 0 8 20z" />
      <path d="M8 20h9a3.5 3.5 0 0 0 .4-7 5 5 0 0 0-9.6 1.2A2.9 2.9 0 0 0 8 20z" />
    </>
  ),
  // Hydrogen Tank: a pressure cylinder and its valve, marked H
  cylinder: (
    <>
      <rect {...TF} x="6.5" y="6.5" width="11" height="15" rx="4" />
      <rect x="6.5" y="6.5" width="11" height="15" rx="4" />
      <path d="M12 6.5v-3M9.5 3.5h5" />
      <path d="M10 11v6M14 11v6M10 14h4" />
    </>
  ),
  // Fallback: a part with no known icon key
  fallback: (
    <>
      <rect {...TF} x="4" y="4" width="16" height="16" rx="3" />
      <rect x="4" y="4" width="16" height="16" rx="3" />
      <circle {...DOT} cx="12" cy="12" r="1.6" />
    </>
  ),
};

// two parts share the "activity" key: the PID Controller is picked by its id
const BY_ID: Record<string, string> = { "control.pid": "pid" };

function glyph(name: string, body: ReactNode): PartIcon {
  const Icon = ({ size = 24, strokeWidth = 1.6, ...rest }: PartIconProps) => (
    <svg
      xmlns="http://www.w3.org/2000/svg"
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth={strokeWidth}
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden
      {...rest}
    >
      {body}
    </svg>
  );
  Icon.displayName = `PartIcon(${name})`;
  return Icon;
}

const ICONS: Record<string, PartIcon> = Object.fromEntries(
  Object.entries(GLYPHS).map(([k, body]) => [k, glyph(k, body)]),
);
export const FALLBACK_ICON: PartIcon = ICONS.fallback;

/** A part's icon: by its id where two parts share a key, else by its key. */
export function componentIcon(key: string, id?: string): PartIcon {
  return ICONS[(id && BY_ID[id]) || key] ?? FALLBACK_ICON;
}
