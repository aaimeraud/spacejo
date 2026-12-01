import { describe, expect, it } from "vitest";
import { initial } from "./players";

describe("initial", () => {
  it("l'avatar est l'initiale du nom, en majuscule", () => {
    expect(initial("alice")).toBe("A");
    expect(initial("  élodie")).toBe("É");
    expect(initial("🚀Rocket")).toBe("🚀");
    expect(initial("")).toBe("?");
  });
});
