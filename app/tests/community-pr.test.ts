import { describe, expect, it } from "vitest";
// @ts-expect-error a plain script, not part of the app
import { foldersIn, quoted } from "../../tools/community/check-pr.mjs";

describe("a community model's pull request (#298)", () => {
  it("adds new model folders and nothing else", () => {
    const at = "warehouse/community/garden-bench-0a1b2c3d";
    expect(foldersIn([`A\t${at}/model.sketchcraft`, `A\t${at}/submission.json`])).toEqual({ folders: ["garden-bench-0a1b2c3d"], problems: [] });
    for (const bad of [`M\t${at}/model.sketchcraft`, `D\t${at}/submission.json`, `A\t${at}/run.sh`, `A\t${at}/x/model.sketchcraft`, "M\t.github/workflows/ci.yml", "A\twarehouse/community/../../x/model.sketchcraft", "A\twarehouse/community/--picture/model.sketchcraft", "A\twarehouse/community/model.sketchcraft"])
      expect(foldersIn([bad]).problems.length, bad).toBe(1);
  });

  it("prints a stranger's words so that they are no command to GitHub's runner", () => {
    for (const bad of ["##[add-mask]e", "##[group]x", "::stop-commands::x\n::error::y"]) {
      expect(quoted([bad])).not.toMatch(/#|\n/);
      expect(JSON.parse(quoted([bad]))).toEqual([bad]);
    }
  });
});
