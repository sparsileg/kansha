import { expect, it } from "vitest";
import { madeBy } from "./madeby";

it("names the version whose data the backup holds, when there was an upgrade", () => {
  expect(madeBy({ app_version: "0.118.0" })).toBe("0.118.0");
  expect(madeBy({ app_version: "0.118.0", upgraded_from: "0.117.0" })).toBe(
    "0.118.0, before the upgrade from 0.117.0",
  );
});
