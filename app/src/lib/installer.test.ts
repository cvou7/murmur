// The installer template is a changed copy of Tauri's. It has to be merged with
// Tauri's again when the CLI that builds it moves on.

import { expect, it } from "vitest";
import lock from "../../package-lock.json";
import template from "../../src-tauri/installer/installer.nsi?raw";

it("the installer template matches the Tauri CLI that builds it", () => {
  const cli = lock.packages["node_modules/@tauri-apps/cli"].version;
  expect(template).toContain(`tauri-cli ${cli},`);
});
