const test = require("node:test");
const assert = require("node:assert/strict");
const { once } = require("node:events");
const { setTimeout: delay } = require("node:timers/promises");
const WS = require("ws");
const { AudioAPI } = require("./audio-api");
async function until(check) {
  for (let i = 0; i < 200; i++) {
    if (check()) return;
    await delay(10);
  }
  assert.fail("timeout: " + check);
}
test("local WebSocket: independent streams, VAD pre-roll, PCM, silence, timeout and revocation", async (t) => {
  const api = new AudioAPI(0, "127.0.0.1:47831");
  t.after(() => api.close());
  await api.start();
  await until(() => api.online);
  const base = "http://" + api.host;
  assert.equal(
    (
      await fetch(base + "/v1/status", {
        headers: { Origin: "https://example.org" },
      })
    ).status,
    403,
  );
  assert.equal(
    (await fetch(base + "/v1/participants", { method: "POST" })).status,
    405,
  );
  const foreign = new WS(api.status().url, { origin: "https://example.org" });
  assert.match((await once(foreign, "error"))[0].message, /403/);
  const id = "1234567890123456789";
  async function subscribe(options) {
    const s = new WS(api.status().url),
      messages = [];
    s.on("message", (d, b) => messages.push(b ? d : JSON.parse(d)));
    await once(s, "open");
    s.send(JSON.stringify({ action: "subscribe", ...options }));
    await until(() => messages.some((m) => m.event === "subscribed"));
    assert.equal(messages[0].event, "hello");
    return { s, messages, frames: () => messages.filter(Buffer.isBuffer) };
  }
  const a = await subscribe({ users: [id] }),
    b = await subscribe({ users: ["all"], vad: false, source: "raw" });
  const voice = api.open({ id, name: "話者" }),
    other = api.open({ id: "2", name: "other" });
  const zero = Buffer.alloc(3840),
    tone = Buffer.alloc(3840);
  for (let i = 0; i < 960; i++) {
    const x = Math.round(Math.sin((i * 2 * Math.PI * 440) / 48000) * 8000);
    tone.writeInt16LE(x, i * 4);
    tone.writeInt16LE(x, i * 4 + 2);
  }
  other.push(tone, tone);
  for (let i = 0; i < 12; i++) voice.push(zero, zero);
  await until(() => b.frames().length === 13);
  assert.equal(a.frames().length, 0);
  assert.ok(!a.messages.some((m) => m.userId === "2"));
  voice.push(zero.subarray(0, 1920), tone.subarray(0, 1920));
  voice.push(zero.subarray(1920), tone.subarray(1920));
  await until(() => a.frames().length === 11 && b.frames().length === 14);
  const start = a.messages.find((m) => m.event === "speech_start");
  assert.equal(start.sequence, 12);
  assert.equal(start.preRollFrames, 10);
  assert.equal(a.frames()[0].readUInt32LE(4), 2);
  const f = b.frames().at(-1);
  assert.equal(f.length, 664);
  assert.equal(f.readUInt32LE(0), voice.streamId);
  assert.equal(f.readBigUInt64LE(8).toString(), id);
  assert.ok(f.readBigUInt64LE(16) > 0n);
  assert.ok(f.subarray(24).some(Boolean));
  assert.ok(!a.frames().at(-1).subarray(24).some(Boolean));
  for (let i = 0; i < 50; i++) voice.push(zero, zero);
  await until(
    () =>
      a.messages.some((m) => m.reason === "silence") &&
      b.messages.some((m) => m.reason === "timeout"),
  );
  voice.close();
  other.push(tone, tone);
  await until(() => a.messages.at(-1)?.event === "stream_end");
  assert.deepEqual(
    (await (await fetch(base + "/v1/participants")).json()).participants.map(
      (p) => p.userId,
    ),
    ["2"],
  );
  b.s.send(JSON.stringify({ action: "unsubscribe" }));
  await until(() => b.messages.at(-1)?.event === "unsubscribed");
  assert.equal(api.status().clients, 1);
});
