// SPDX-License-Identifier: MPL-2.0
// How many messages a text takes, as the Rust's cases have it (`sms-cases.json`).

import { describe, expect, it } from "vitest";

import generated from "../src/generated/sms-cases.json" with { type: "json" };
import { noBroadcast, noService, smsCount, smsNoSender, smsSender } from "../src/sms.ts";

describe("a text's messages", () => {
  it.each(generated.cases)("are counted as the network sends them: $name", (c) => {
    expect(smsCount(c.of.repeat(c.times) + c.then)).toBe(c.messages.length);
  });
});

describe("a text's sender", () => {
  it.each(generated.senders)("is what the network takes it for: $from", (c) => {
    expect(smsSender(c.from)).toBe(c.is);
    const why = smsNoSender(c.from);
    const said = why === null ? null : "blank" in why ? "blank" : "long" in why ? "long" : why.char;
    expect(said).toBe(c.why);
  });
});

describe("a service message", () => {
  it.each(generated.services)("is what the network takes: $url, $times characters", (c) => {
    expect(noService(c.url, c.of.repeat(c.times))).toBe(c.why);
  });
});

describe("a cell broadcast", () => {
  it.each(generated.broadcasts)("is what the network takes: topic $topic, $times of $of", (c) => {
    expect(noBroadcast(c.topic, c.of.repeat(c.times))).toBe(c.why);
  });

  it("is on a whole number", () => {
    expect(noBroadcast(Number.NaN, "x")).toBe("topic");
    expect(noBroadcast(1.5, "x")).toBe("topic");
    expect(noBroadcast(-1, "x")).toBe("topic");
  });
});
