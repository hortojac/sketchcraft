// What ships with somebody else's work in it carries their license: About shows this text (Apache 2.0, section 4)
import fs from "node:fs";
import { expect, it } from "vitest";

it("About has the license the denoiser's network came with", () => {
  const read = (f: string) => fs.readFileSync(new URL(f, import.meta.url).pathname, "utf8");
  expect(read("../src/licenses/open-image-denoise.txt").endsWith(read("../../core/src/denoise/LICENSE.txt"))).toBe(true);
});
