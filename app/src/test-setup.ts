// One test's pages aren't the next one's.
import { beforeEach } from "vitest";
import { clearKept } from "./lib/keep";

beforeEach(clearKept);
