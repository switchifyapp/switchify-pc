import "@testing-library/jest-dom/vitest";
import { cleanup, configure } from "@testing-library/react";
import { afterEach } from "vitest";

// A wait gives up after 1 second unless told otherwise, which a busy machine
// can take to render one change (#2042). A wait that succeeds is no slower.
// 10 seconds leaves a wait that fails time to say so within the test's limit.
configure({ asyncUtilTimeout: 10_000 });

afterEach(cleanup);
