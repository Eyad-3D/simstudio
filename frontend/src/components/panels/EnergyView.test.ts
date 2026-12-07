import { describe, expect, it } from "vitest";
import { residualText } from "./EnergyView";

describe("the energy residual", () => {
  it("is said in the digits the table shows, its share only when there is one to show", () => {
    // app pass 2: "-0.00000059 kWh (> −0.001 %)"
    expect(residualText(-5.9e-7, -3e-6)).toBe("< 0.001 kWh");
    expect(residualText(0, 0)).toBe("0 kWh");
    expect(residualText(0.0123, 0.25)).toBe("0.012 kWh (0.25 %)");
    expect(residualText(-0.4, -1.5)).toBe("-0.4 kWh (-1.5 %)");
  });
});
