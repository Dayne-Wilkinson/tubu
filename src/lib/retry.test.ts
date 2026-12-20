import { describe, expect, it } from "vitest";
import { backoffMessage, retryLabel, retryWaitText } from "./retry";

describe("retryLabel", () => {
  it("is empty until a job has been retried", () => {
    expect(
      retryLabel({ status: "downloading", retries: 0, retryLimit: 0, slowMode: false }),
    ).toBeNull();
  });

  it("counts retries and flags slow mode", () => {
    expect(retryLabel({ status: "downloading", retries: 1, retryLimit: 2, slowMode: true })).toBe(
      "Retry 1 of 2 · slower mode",
    );
    expect(retryLabel({ status: "queued", retries: 1, retryLimit: 1, slowMode: false })).toBe(
      "Retry 1 of 1",
    );
  });

  it("says when Tubu gave up", () => {
    expect(retryLabel({ status: "failed", retries: 2, retryLimit: 2, slowMode: true })).toBe(
      "Gave up after 2 retries",
    );
    expect(retryLabel({ status: "failed", retries: 1, retryLimit: 1, slowMode: false })).toBe(
      "Gave up after 1 retry",
    );
  });

  it("disappears once the download completes", () => {
    expect(
      retryLabel({ status: "completed", retries: 1, retryLimit: 2, slowMode: true }),
    ).toBeNull();
  });
});

describe("retryWaitText", () => {
  it("counts down to the retry", () => {
    expect(retryWaitText({ status: "queued", retryAt: 1090 }, 1000)).toBe("Retrying in 1m 30s");
  });

  it("waits for a slot once the delay has passed", () => {
    expect(retryWaitText({ status: "queued", retryAt: 1000 }, 1000)).toBe(
      "Waiting for a free slot",
    );
  });

  it("is empty for jobs that aren't waiting to retry", () => {
    expect(retryWaitText({ status: "queued", retryAt: null }, 1000)).toBeNull();
    expect(retryWaitText({ status: "downloading", retryAt: 1090 }, 1000)).toBeNull();
  });
});

describe("backoffMessage", () => {
  it("is empty when the queue runs normally", () => {
    expect(backoffMessage(null, 0)).toBeNull();
    expect(backoffMessage({ cooldownUntil: null, slow: false }, 0)).toBeNull();
  });

  it("counts down the cooldown", () => {
    expect(backoffMessage({ cooldownUntil: 1105, slow: true }, 1000)).toBe(
      "YouTube is rate-limiting downloads. Resuming in 1m 45s, then one at a time in slower mode.",
    );
  });

  it("explains slow mode after the cooldown", () => {
    expect(backoffMessage({ cooldownUntil: 900, slow: true }, 1000)).toBe(
      "YouTube was rate-limiting downloads, so they run one at a time in slower mode until a few succeed.",
    );
  });
});
