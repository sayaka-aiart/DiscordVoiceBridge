const http = require("node:http");
const { readFileSync } = require("node:fs");
const {
  Client,
  GatewayIntentBits,
  ChannelType,
  Events,
} = require("discord.js");
const {
  joinVoiceChannel,
  VoiceConnectionStatus: Status,
} = require("@discordjs/voice");
const { Routes } = require("./routes");
const commands = require("./commands");
const demo = process.argv.includes("--demo");
const html = readFileSync(__dirname + "/index.html");
const guide = readFileSync(
  __dirname +
    (process.argv.includes("--portable")
      ? "/../使い方.html"
      : "/portable/使い方.html"),
);
const host = "127.0.0.1:" + (Number(process.env.BRIDGE_PORT) || 47831);
const client = new Client({
  intents: [GatewayIntentBits.Guilds, GatewayIntentBits.GuildVoiceStates],
});
let message = "",
  selected = "",
  connection,
  status = demo ? "テストモード" : "ログイン中";
const { AudioAPI } = require("./audio-api");
const api = new AudioAPI(Number(host.split(":")[1]) + 1, host);
const routes = new Routes((error) => {
  message = error;
}, api);
const channels = () =>
  demo
    ? [{ id: "demo", name: "テストルーム" }]
    : [...client.channels.cache.values()]
        .filter(
          (c) => c.type === ChannelType.GuildVoice && c.viewable && c.joinable,
        )
        .map((c) => ({ id: c.id, name: c.guild.name + " / " + c.name }));
function people() {
  if (!selected) return [];
  if (demo)
    return Array.from({ length: 8 }, (_, i) => ({
      id: String(i + 1),
      name: "テスト音 " + (i + 1),
    }));
  const channel = client.channels.cache.get(selected);
  if (!channel) return [];
  return [...channel.guild.voiceStates.cache.values()]
    .filter(
      (v) =>
        v.channelId === selected &&
        v.id !== client.user.id &&
        !v.member?.user.bot,
    )
    .map((v) => ({ id: v.id, name: v.member?.displayName || v.id }));
}
function leave() {
  routes.clear();
  selected = "";
  const old = connection;
  connection = null;
  if (old && old.state.status !== Status.Destroyed) old.destroy();
  status = demo ? "テストモード" : "待機中";
}
function join(id) {
  if (selected) throw Error("退出してから参加してください");
  if (!channels().some((c) => c.id === id))
    throw Error("参加できるチャンネルを選んでください");
  leave();
  if (demo) {
    selected = id;
    return;
  }
  const c = client.channels.cache.get(id);
  const vc = joinVoiceChannel({
    channelId: id,
    guildId: c.guild.id,
    adapterCreator: c.guild.voiceAdapterCreator,
    selfDeaf: false,
    selfMute: true,
  });
  selected = id;
  connection = vc;
  status = "接続中";
  commands.announceOnJoin(
    vc,
    c,
    "http://" + host,
    () => connection === vc,
    (error) => {
      message = error;
      console.warn(error);
    },
  );
  const failed = () => {
    if (connection === vc) {
      leave();
      message = "接続が切れました。権限と回線を確認して再参加してください";
    }
  };
  vc.on("error", failed);
  vc.on("stateChange", (_, s) => {
    if (connection !== vc) return;
    if ([Status.Disconnected, Status.Destroyed].includes(s.status))
      return failed();
    status = s.status === Status.Ready ? "接続中 • 受信可能" : "接続中";
    if (s.status !== Status.Ready) routes.clear();
  });
  setTimeout(() => {
    if (vc.state.status !== Status.Ready) failed();
  }, 25000).unref();
  return vc;
}
function ready() {
  return !!selected && (demo || connection?.state.status === Status.Ready);
}
client.on(Events.VoiceStateUpdate, (before, after) => {
  if (
    !selected ||
    before.channelId !== selected ||
    after.channelId === selected
  )
    return;
  if (before.id === client.user.id) {
    leave();
    message = "Bot が退出または移動しました";
  } else routes.stop(before.id);
});
client.on(Events.ChannelDelete, (channel) => {
  if (channel.id === selected) leave();
});
client.on(Events.GuildDelete, (guild) => {
  if (connection?.joinConfig.guildId === guild.id) leave();
});
client.on(Events.ClientReady, () => {
  status = "待機中";
});
client.on(Events.Error, () => {
  leave();
  message = "Discord 接続エラー";
});
client.on(Events.ShardDisconnect, () => {
  if (selected) leave();
});
if (!demo)
  commands.install(
    client,
    {
      people,
      current: () => selected,
      connection: () => connection,
      ready,
      join(id) {
        message = "";
        return join(id);
      },
      leave,
    },
    (error) => {
      message = error;
      console.warn(error);
    },
  );
function state() {
  return {
    demo,
    status,
    selected,
    ready: ready(),
    message,
    channels: channels(),
    external: api.status(),
    groups: routes.groups(),
    people: people().map((p) => {
      const r = routes.active.get(p.id);
      return {
        ...p,
        slot: r?.slot,
        assigned: routes.assigned.get(p.id)?.slot,
        ws: !!r?.ws,
        speaking: !!r?.ws?.active,
        status: r?.status,
        ...r?.levels.snapshot(),
      };
    }),
  };
}
function change({ action, id, slot, room, enabled, name }) {
  message = "";
  if (action === "leave") return leave();
  if (action === "join") return join(id);
  if (room !== selected || !ready()) throw Error("接続を確認してください");
  if (action === "auto") {
    const route = routes.active.get(id);
    if (!route || route.slot !== slot || typeof enabled !== "boolean")
      throw Error("出力中の枠を確認してください");
    return route.levels.setAuto(enabled);
  }
  if (action === "ws") {
    const person = people().find((p) => p.id === id);
    if (!person || typeof enabled !== "boolean")
      throw Error("参加者を確認してください");
    if (!enabled) return routes.stopWS(id);
    return routes.startWS(person, connection?.receiver);
  }
  if (action === "rename") return routes.rename(slot, name);
  if (action === "assign") {
    const person = people().find((p) => p.id === id);
    if (!person) throw Error("参加者が見つかりません");
    return routes.assign(person, slot, connection?.receiver);
  }
  if (action !== "route") throw Error("操作を確認してください");
  if (slot === 0) return routes.stopObs(id);
  const person = people().find((p) => p.id === id);
  if (!person) throw Error("参加者が見つかりません");
  routes.start(person, slot, connection?.receiver);
}
const server = http.createServer(async (req, res) => {
  const reply = (code, data) => {
    res.writeHead(code, {
      "Content-Type": "application/json",
      "Cache-Control": "no-store",
    });
    res.end(JSON.stringify(data));
  };
  if (req.headers.host !== host) return reply(403, {});
  if (req.method === "GET" && ["/", "/guide"].includes(req.url)) {
    res.writeHead(200, {
      "Content-Type": "text/html; charset=utf-8",
      "Content-Security-Policy":
        "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; connect-src 'self'; frame-ancestors 'none'; base-uri 'none'",
    });
    return res.end(req.url === "/guide" ? guide : html);
  }
  if (req.url !== "/api" || req.headers["x-bridge"] !== "1")
    return reply(403, {});
  try {
    if (req.method === "POST") {
      if (req.headers.origin !== "http://" + host) return reply(403, {});
      let body = "";
      for await (const chunk of req) {
        body += chunk;
        if (body.length > 2048) throw Error("サイズ超過");
      }
      change(JSON.parse(body));
    }
    reply(200, state());
  } catch (e) {
    reply(400, { error: e.message });
  }
});
server.listen(Number(host.split(":")[1]), "127.0.0.1", () => {
  api.start();
  console.log("http://" + host);
  const token = process.env.DISCORD_BOT_TOKEN;
  delete process.env.DISCORD_BOT_TOKEN;
  if (process.argv.includes("--open"))
    require("node:child_process").spawn("explorer.exe", ["http://" + host], {
      windowsHide: true,
    });
  if (!demo) {
    if (!token) status = ".env に Bot トークンを設定して再起動してください";
    else
      client.login(token).catch(() => {
        status = "ログイン失敗 • トークンと接続を確認してください";
      });
  }
});
async function shutdown() {
  leave();
  server.close();
  await api.close();
  client.destroy();
  process.exit();
}
process.on("SIGINT", shutdown);
if (process.argv.includes("--portable")) {
  process.stdin.once("end", shutdown);
  process.stdin.resume();
}
