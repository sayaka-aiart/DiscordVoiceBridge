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
    await page.locator("#join:enabled").waitFor();
    await page.screenshot({ path: "target/mixer-idle.png" });
    await page.locator("#join:enabled").click();
    await page.locator(".row select").first().waitFor();
    assert.deepEqual(
      await page
        .locator(".row select")
        .evaluateAll((nodes) => nodes.map((n) => +n.value)),
      [1, 2, 3, 4, 5, 6, 7, 8],
    );
    await page.locator(".row select").first().selectOption("16");
    await page.locator(".obs").first().check();
    await page.getByText("読取待ち").waitFor();
    assert.equal(await page.locator(".row select").first().inputValue(), "16");
    assert.equal(await page.locator(".obs").count(), 8);
    assert.equal(await page.locator(".ws").count(), 8);
    await page.locator(".ws").nth(2).check();
    await page.getByText("8 人 / OBS 1 本 / WS 1 本").waitFor();
    await page.locator(".ws").first().check();
    await page.getByText("8 人 / OBS 1 本 / WS 2 本").waitFor();
    assert.equal(await page.locator(".obs").nth(2).isChecked(), false);
    const auto = page.locator(".auto").first();
    await page.locator(".db").first().getByText("-29 dBFS").waitFor();
    await auto.click();
    await page.getByText("自動調整 ON").waitFor();
    await page
      .locator(".gain")
      .first()
      .getByText(/補正 \+/)
      .waitFor();
    assert.equal(await page.locator(".auto").nth(1).isDisabled(), true);
    assert.equal(await page.locator("#ports .used").innerText(), "16");
    for (const i of [1, 3]) {
      await page.locator(".obs").nth(i).check();
      await page
        .locator("#ports .used")
        .nth(i === 1 ? 1 : 2)
        .waitFor();
    }
    const fit = async () =>
      assert.ok(
        await page.evaluate(
          () => document.documentElement.scrollWidth <= innerWidth,
        ),
      );
    await page.locator(".db").nth(3).getByText("-29 dBFS").waitFor();
    await page.setViewportSize({ width: 1120, height: 930 });
    await fit();
    await page.screenshot({ path: "target/demo.png", fullPage: true });
    await page.setViewportSize({ width: 375, height: 800 });
    await fit();
    await page.screenshot({ path: "target/mixer-mobile.png" });
    await page.setViewportSize({ width: 880, height: 875 });
    for (const i of [3, 1]) {
      await page.locator(".obs").nth(i).uncheck();
      await page
        .locator("#ports .used")
        .nth(i === 3 ? 2 : 1)
        .waitFor({ state: "detached" });
    }
    await page.locator(".obs").first().uncheck();
    await page.getByText("8 人 / OBS 0 本 / WS 2 本").waitFor();
    await page.locator(".ws").first().uncheck();
    await page.getByText("8 人 / OBS 0 本 / WS 1 本").waitFor();
    await page.locator(".ws").nth(2).uncheck();
    await page.getByText("8 人 / OBS 0 本 / WS 0 本").waitFor();
    await page.locator("#join").click();
    await page.locator(".row").first().waitFor({ state: "detached" });
    await page.setViewportSize({ width: 1150, height: 870 });
    await page.goto(url + "/guide");
    await fit();
    await page.screenshot({ path: "target/guide.png" });
    await page.locator('nav a[href="#token"]').click();
    await page.locator('nav a[href="#token"][aria-current=true]').waitFor();
    await page.screenshot({ path: "target/guide-token.png" });
    await page.setViewportSize({ width: 360, height: 740 });
    await fit();
    await page.goto(
      require("node:url").pathToFileURL(
        require("node:path").resolve("portable/使い方.html"),
      ).href,
    );
    await page.locator('nav a[href="#invite"]').click();
    await fit();
    await page.screenshot({ path: "target/guide-mobile.png" });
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

test("Discord controls belong to one call and enforce caller membership", async () => {
  const { announceOnJoin } = require("./commands");
  const vc = new EventEmitter();
  let sent,
    connected = vc,
    room = "other";
  announceOnJoin(
    vc,
    {
      send: async (payload) => {
        sent = payload;
      },
    },
    "http://127.0.0.1:47831",
    () => true,
    assert.fail,
  );
  vc.emit("ready");
  const [link, list, leave] = sent.components[0].toJSON().components;
  assert.equal(link.url, "http://127.0.0.1:47831");
  const bridge = {
    connection: () => connected,
    current: () => "call",
    people: () => [{ id: "123", name: "ゲスト" }],
    leave: () => {
      connected = null;
    },
  };
  const press = (button) =>
    handle(
      {
        isButton: () => true,
        inCachedGuild: () => true,
        channelId: "call",
        customId: button.custom_id,
        user: { id: "u" },
        guild: { voiceStates: { cache: { get: () => ({ channelId: room }) } } },
        reply: (r) => {
          assert.equal(r.flags, MessageFlags.Ephemeral);
          return r.content;
        },
      },
      bridge,
    );
  assert.match(await press(leave), /同じ/);
  assert.equal(connected, vc);
  room = "call";
  assert.match(await press(list), /ゲスト.*123/);
  assert.match(await press(leave), /退出/);
  assert.equal(connected, null);
  connected = new EventEmitter();
  assert.match(await press(leave), /終了/);
  assert.ok(connected);
});

test("stereo peak and independent auto gain, silence, limiting and exact bypass", () => {
  const { Levels } = require("./levels");
  const a = new Levels(),
    b = new Levels();
  const block = (value) => {
    const buf = Buffer.alloc(3840);
    for (let i = 0; i < 3840; i += 4) {
      buf.writeInt16LE(value, i);
      buf.writeInt16LE(-value, i + 2);
    }
    return buf;
  };
  const raw = block(800);
  a.process(raw, 10);
  assert.deepEqual(raw, block(800));
  assert.equal(a.snapshot(10).level, -32);
  assert.equal(a.snapshot(1200).level, -60);
  a.setAuto(true);
  b.setAuto(true);
  for (let i = 0; i < 180; i++) {
    a.process(block(800), i * 20);
    b.process(block(12000), i * 20);
  }
  assert.ok(a.snapshot(3600).gainDb >= 11.8);
  assert.ok(b.snapshot(3600).gainDb <= -11);
  const burst = block(32767);
  a.process(burst, 3600);
  assert.ok(burst.readInt16LE(0) <= 29204);
  assert.equal(burst.readInt16LE(0), -burst.readInt16LE(2));
  for (let i = 0; i < 120; i++) a.process(block(12), 3620 + i * 20);
  assert.equal(Math.abs(a.snapshot(6100).gainDb), 0);
  a.setAuto(false);
  a.process(raw);
  assert.deepEqual(raw, block(800));
});

test("retain plain URL and both actions if Discord rejects a link button", async () => {
  const vc = new EventEmitter();
  const attempts = [];
  require("./commands").announceOnJoin(
    vc,
    {
      send: async (payload) => {
        attempts.push(payload.components[0].toJSON().components.length);
        if (attempts.length === 1)
          throw Object.assign(Error("invalid button"), { code: 50035 });
        assert.match(payload.content, /127\.0\.0\.1:47831/);
      },
    },
    "http://127.0.0.1:47831",
    () => true,
    assert.fail,
  );
  vc.emit("ready");
  await sleep(0);
  assert.deepEqual(attempts, [3, 2]);
});

test("one Discord subscription survives independent OBS and WS switches", async (t) => {
  const stream = new PassThrough({ objectMode: true });
  const encoder = new Opus(48000, 2, Opus.Application.AUDIO);
  const errors = [];
  let subscriptions = 0,
    sent = 0,
    closed = 0;
  const receiver = {
    subscribe() {
      subscriptions++;
      return stream;
    },
  };
  const routes = new Routes((e) => errors.push(e), {
    open() {
      return {
        push(pcm) {
          assert.equal(pcm.length, 3840);
          sent++;
        },
        close() {
          closed++;
        },
      };
    },
  });
  t.after(() => {
    routes.clear();
    encoder.delete();
  });
  const person = { id: "345", name: "同時出力" };
  const packet = encoder.encode(Buffer.alloc(3840), 960);
  routes.startWS(person, receiver);
  assert.equal(routes.active.get(person.id).slot, undefined);
  routes.start(person, 14, receiver);
  await until(() => routes.active.get(person.id)?.status === "読取待ち");
  stream.write(packet);
  assert.equal(sent, 1);
  routes.stopWS(person.id);
  stream.write(packet);
  assert.equal(sent, 1);
  assert.equal(routes.active.get(person.id).slot, 14);
  routes.startWS(person, receiver);
  routes.stopObs(person.id);
  stream.write(packet);
  assert.equal(sent, 2);
  assert.equal(subscriptions, 1);
  assert.equal(stream.destroyed, false);
  routes.stopWS(person.id);
  assert.equal(stream.destroyed, true);
  assert.equal(closed, 2);
  assert.equal(routes.active.size, 0);
  assert.deepEqual(errors, []);
});
