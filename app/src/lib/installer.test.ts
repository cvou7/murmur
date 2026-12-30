// The installer template is a changed copy of Tauri's. It has to be merged with
// Tauri's again when the CLI that builds it moves on.

import { expect, it } from "vitest";
import lock from "../../package-lock.json";
import template from "../../src-tauri/installer/installer.nsi?raw";
import conf from "../../src-tauri/tauri.conf.json";

it("the installer template matches the Tauri CLI that builds it", () => {
  const cli = lock.packages["node_modules/@tauri-apps/cli"].version;
  expect(template).toContain(`tauri-cli ${cli},`);
});

it("uninstalling takes Murmur off the startup list, and updating doesn't", () => {
  // The app names its entry after the product (startup.rs).
  expect(template).toContain(`!define PRODUCTNAME "{{product_name}}"`);
  expect(conf.productName).toBe("Murmur");
  expect(template).toMatch(
    /\$\{If\} \$UpdateMode <> 1\s+DeleteRegValue HKCU "Software\\Microsoft\\Windows\\CurrentVersion\\Run" "\$\{PRODUCTNAME\}"/,
  );
});
