const test = require("node:test");
const assert = require("node:assert/strict");
const { spawn } = require("node:child_process");
const { PassThrough } = require("node:stream");
const { once } = require("node:events");
const { setTimeout: sleep } = require("node:timers/promises");
const { Routes, exe } = require("./routes");
const Opus = require("opusscript");
process.env.VTC_LINK_BASE = "BridgeTest" + process.pid;
async function until(fn) {
  for (let i = 0; i < 200; i++) {
    if (fn()) return;
    await sleep(25);
  }
  assert.fail("timeout: " + fn);
}
test("8 Opus subscriptions → 8 independent shared memory readers", async (t) => {
  const errors = [],
    routes = new Routes((e) => errors.push(e)),
    channels = [];
  t.after(() => {
    routes.clear();
    for (const c of channels) {
      c.reader?.kill();
      c.encoder.delete();
    }
  });
  for (let slot = 1; slot <= 8; slot++) {
    const stream = new PassThrough({ objectMode: true });
    const c = {
      stream,
      slot,
      encoder: new Opus(48000, 2, Opus.Application.AUDIO),
      chunks: [],
    };
    channels.push(c);
    routes.start({ id: String(slot), name: "話者" + slot }, slot, {
      subscribe(id) {
        assert.equal(+id, slot);
        c.ready = true;
        return stream;
      },
    });
  }
  await until(() => channels.every((c) => c.ready));
  assert.throws(() => routes.start({ id: "9", name: "duplicate" }, 1));
  const other = new Routes((e) => errors.push(e));
  t.after(() => other.clear());
  other.start({ id: "x", name: "busy" }, 1);
  await until(() => errors.length);
  assert.match(errors.shift(), /使用中/);
  for (const c of channels) {
    c.reader = spawn(exe, ["read", String(c.slot)], { windowsHide: true });
    c.reader.stdout.on("data", (d) => c.chunks.push(d));
  }
  await until(
    () =>
      [...routes.active.values()].filter((r) => r.status === "読取中")
        .length === 8,
  );
  for (let k = 0; k < 30; k++) {
    for (const c of channels) {
      const pcm = Buffer.alloc(3840);
      for (let i = 0; i < 960; i++) {
        const sample = Math.round(
          5000 * Math.sin((2 * Math.PI * (200 + 100 * c.slot) * i) / 48000),
        );
        pcm.writeInt16LE(sample, i * 4);
        pcm.writeInt16LE(sample, i * 4 + 2);
      }
      c.stream.write(c.encoder.encode(pcm, 960));
    }
    await sleep(19);
  }
  await sleep(120);
  for (const c of channels) {
    const bytes = Buffer.concat(c.chunks),
      pcm = new Float32Array(bytes.buffer, bytes.byteOffset, bytes.length / 4);
    const powers = channels.map(({ slot }) => {
      let sum = 0;
      for (let offset = 0; offset + 960 <= pcm.length; offset += 960) {
        let re = 0,
          im = 0;
        for (let i = 0; i < 480; i++) {
          const a = (i * 2 * Math.PI * (200 + 100 * slot)) / 48000;
          re += Math.cos(a) * pcm[offset + 2 * i];
          im += Math.sin(a) * pcm[offset + 2 * i];
        }
        sum += re * re + im * im;
      }
      return sum;
    });
    const own = powers[c.slot - 1];
    assert.ok(
      own > 15000 && powers.every((n, i) => i === c.slot - 1 || n < own * 0.01),
      JSON.stringify(powers),
    );
  }
  routes.stop("1");
  await until(() => channels[0].reader.exitCode !== null);
  assert.equal(routes.active.size, 7);
  assert.deepEqual(errors, []);
});
test(
  "local demo UI, slot selection, release and leave",
  { timeout: 30000 },
  async (t) => {
    const server = spawn(process.execPath, ["app.js", "--demo"], {
      env: { ...process.env, BRIDGE_PORT: "47839" },
      windowsHide: true,
    });
    t.after(() => server.kill());
    server.stderr.pipe(process.stderr);
    await Promise.race([
      once(server.stdout, "data"),
      once(server, "exit").then(() => {
        throw Error("server stopped");
      }),
    ]);
    const browser = await require("playwright-core").chromium.launch({
      channel: "msedge",
      headless: true,
    });
    t.after(() => browser.close());
    const page = await browser.newPage({
      viewport: { width: 880, height: 875 },
    });
    page.setDefaultTimeout(5000);
    const url = "http://127.0.0.1:47839";
    assert.equal((await fetch(url + "/api")).status, 403);
    await page.goto(url);
    await page.locator("#join:enabled").click();
    await page.locator(".row select").first().waitFor();
    assert.deepEqual(
      await page
        .locator(".row select")
        .evaluateAll((nodes) => nodes.map((n) => +n.value)),
      [1, 2, 3, 4, 5, 6, 7, 8],
    );
    await page.locator(".row select").first().selectOption("16");
    await page.locator("input").first().check();
    await page.getByText("読取待ち").waitFor();
    assert.equal(await page.locator(".row select").first().inputValue(), "16");
    assert.equal(await page.locator("input").count(), 8);
    await page.screenshot({ path: "target/demo.png", fullPage: true });
    await page.locator("input").first().uncheck();
    await page.getByText("8 人 / 出力 0 本").waitFor();
    await page.locator("#join").click();
    await page.locator(".row").first().waitFor({ state: "detached" });
  },
);

const { register, handle } = require("./commands");
const {
  ChannelType,
  MessageFlags,
  ApplicationCommandType,
} = require("discord.js");
const { EventEmitter } = require("node:events");
test("register only missing slash commands", async () => {
  const existing = [{ name: "other", type: ApplicationCommandType.ChatInput }];
  const guild = {
    commands: {
      fetch: async () => existing,
      create: async (c) =>
        existing.push({ ...c, type: ApplicationCommandType.ChatInput }),
    },
  };
  await register(guild);
  await register(guild);
  assert.deepEqual(
    existing.map((c) => c.name),
    ["other", "join", "leave"],
  );
});
test("voice commands respect caller channel, connection readiness and leave", async () => {
  let vc = null,
    active = "",
    stops = 0;
  const bridge = {
    current: () => active,
    connection: () => vc,
    ready: () => vc?.state.status === "ready",
    join(id) {
      active = id;
      vc = new EventEmitter();
      vc.state = { status: "connecting" };
      return vc;
    },
    leave() {
      vc = null;
      active = "";
      stops++;
    },
  };
  const voices = new Map();
  const guild = {
    voiceStates: { cache: voices },
    channels: {
      cache: new Map(
        ["a", "b"].map((id) => [id, { type: ChannelType.GuildVoice }]),
      ),
    },
  };
  const run = (commandName) =>
    handle(
      {
        commandName,
        guild,
        user: { id: "caller" },
        isChatInputCommand: () => true,
        inCachedGuild: () => true,
        deferReply: async (o) => assert.equal(o.flags, MessageFlags.Ephemeral),
        editReply: async (o) => o.content,
      },
      bridge,
    );
  assert.match(await run("join"), /先に/);
  voices.set("caller", { channelId: "a" });
  const joined = run("join");
  await sleep(0);
  assert.equal(active, "a");
  assert.match(await run("join"), /接続中/);
  vc.state.status = "ready";
  vc.emit("ready");
  assert.match(await joined, /参加しました/);
  assert.match(await run("join"), /すでに/);
  voices.set("caller", { channelId: "b" });
  for (const cmd of ["join", "leave"]) assert.match(await run(cmd), /別の/);
  assert.equal(active, "a");
  voices.set("caller", { channelId: "a" });
  assert.match(await run("leave"), /退出しました/);
  assert.equal(stops, 1);
  assert.equal(active, "");
  assert.match(await run("leave"), /参加していません/);
  const failed = run("join");
  await sleep(0);
  vc.emit("error", new Error("connection failed"));
  assert.match(await failed, /参加できません/);
  assert.equal(active, "");
});

test("post the local settings link once on voice readiness, skipping stale connections", async () => {
  const { announceOnJoin } = require("./commands");
  const sent = [],
    errors = [];
  const url = "http://127.0.0.1:47831";
  const channel = { send: async (payload) => sent.push(payload) };
  const attach = (target, current = true) => {
    const vc = new EventEmitter();
    announceOnJoin(
      vc,
      target,
      url,
      () => current,
      (e) => errors.push(e),
    );
    return vc;
  };
  attach(channel, false).emit("ready");
  const vc = attach(channel);
  assert.equal(sent.length, 0);
  vc.emit("ready");
  vc.emit("ready");
  assert.equal(sent.length, 1);
  assert.ok(sent[0].content.includes(url));
  assert.deepEqual(sent[0].allowedMentions.parse, []);
  assert.deepEqual(errors, []);
  attach({
    send: async () => {
      throw Error("missing permissions");
    },
  }).emit("ready");
  await sleep(0);
  assert.match(errors[0], /メッセージを送信/);
});
