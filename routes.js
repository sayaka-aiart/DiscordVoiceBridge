const { Levels } = require("./levels");
const { spawn } = require("node:child_process");
const { createInterface } = require("node:readline");
const Opus = require("opusscript");
const exe = require("node:path").join(
  __dirname,
  process.argv.includes("--portable")
    ? "voice-link.exe"
    : "target/release/voice-link.exe",
);

const NativeOutput = process.argv.includes("--portable")
  ? require("./voice-link.node").Output
  : null;
class Routes {
  active = new Map();
  constructor(report, api) {
    this.api = api;
    this.report = report;
  }
  stop(id) {
    const route = this.active.get(id);
    if (!route) return;
    this.active.delete(id);
    route.cleanup?.();
    route.obs?.close?.();
    route.ws?.close();
  }
  clear() {
    for (const id of this.active.keys()) this.stop(id);
  }
  release(route) {
    if (!route.obs && !route.ws) this.stop(route.id);
  }
  stopObs(id) {
    const route = this.active.get(id);
    if (!route?.obs) return;
    route.obs.close?.();
    route.obs = undefined;
    route.slot = route.status = undefined;
    this.release(route);
  }
  stopWS(id) {
    const route = this.active.get(id);
    if (!route?.ws) return;
    route.ws.close();
    route.ws = undefined;
    this.release(route);
  }
  startWS(person, receiver) {
    if (this.active.get(person.id)?.ws) return;
    const ws = this.api.open(person);
    const route = this.acquire(person, receiver, Number(person.id) % 16 || 16);
    if (!route) {
      ws.close();
      return;
    }
    route.ws = ws;
  }
  acquire(person, receiver, tone) {
    const { id, name } = person;
    if (this.active.has(id)) return this.active.get(id);
    const route = { id, levels: new Levels() };
    this.active.set(id, route);
    const current = () => this.active.get(id) === route;
    const fail = (message) => {
      if (!current()) return;
      this.stop(id);
      this.report(name + " • " + message);
    };
    const send = (pcm) => {
      if (!current()) return;
      const raw = route.ws && route.levels.enabled ? Buffer.from(pcm) : pcm;
      route.levels.process(pcm);
      if (route.obs) {
        try {
          route.obs.write(pcm);
        } catch {
          this.stopObs(id);
          this.report(name + " • OBS 出力を停止しました");
        }
      }
      if (route.ws) {
        try {
          route.ws.push(pcm, raw);
        } catch {
          this.stopWS(id);
          this.report(name + " • WebSocket 出力を停止しました");
        }
      }
    };
    const subscribe = () => {
      if (!current()) return;
      if (!receiver) {
        let index = 0;
        const timer = setInterval(() => {
          const pcm = Buffer.alloc(3840);
          for (let i = 0; i < 960; i++, index++) {
            const sample = Math.round(
              1200 *
                Math.sin((index * 2 * Math.PI * (240 + 40 * tone)) / 48000),
            );
            pcm.writeInt16LE(sample, i * 4);
            pcm.writeInt16LE(sample, i * 4 + 2);
          }
          send(pcm);
        }, 20);
        route.cleanup = () => clearInterval(timer);
        return;
      }
      try {
        const decoder = new Opus(48000, 2, Opus.Application.AUDIO);
        route.cleanup = () => decoder.delete();
        const stream = receiver.subscribe(id);
        route.cleanup = () => {
          stream.destroy();
          decoder.delete();
        };
        stream.on("data", (packet) => {
          if (!current()) return;
          try {
            send(decoder.decode(packet));
          } catch {
            fail("音声を復号できません。選び直してください");
          }
        });
        stream.on("error", () => fail("Discordの音声受信エラー"));
        stream.on("close", () => fail("音声受信が終了しました"));
      } catch {
        fail("受信を開始できません");
      }
    };
    subscribe();
    return this.active.get(id);
  }
  start(person, slot, receiver) {
    const { id, name } = person;
    if (
      !Number.isInteger(slot) ||
      slot < 1 ||
      slot > 16 ||
      this.active.get(id)?.obs ||
      [...this.active.values()].some((r) => r.slot === slot)
    )
      throw Error("空いている枠を選んでください");
    const route = this.acquire(person, receiver, slot);
    if (!route) return;
    const obs = {};
    route.obs = obs;
    route.slot = slot;
    route.status = "準備中";
    const current = () => this.active.get(id)?.obs === obs;
    const fail = (message) => {
      if (!current()) return;
      this.stopObs(id);
      this.report(name + " / 枠 " + slot + " • " + message);
    };
    if (NativeOutput) {
      try {
        const output = new NativeOutput(
          process.env.VTC_LINK_BASE || "Vcolla",
          slot,
          name,
        );
        obs.write = (pcm) => output.write(pcm);
        const update = () => {
          route.status = output.wanted() ? "読取中" : "読取待ち";
        };
        const monitor = setInterval(update, 125);
        obs.close = () => {
          clearInterval(monitor);
          output.close();
        };
        update();
      } catch (err) {
        fail(
          err.message.includes("Busy")
            ? "他のアプリが使用中です"
            : "音声出力を開始できませんでした",
        );
      }
      return;
    }
    const child = spawn(exe, ["write", String(slot), name], {
      windowsHide: true,
      env: {
        SystemRoot: process.env.SystemRoot,
        VTC_LINK_BASE: process.env.VTC_LINK_BASE || "Vcolla",
      },
    });
    let detail = "";
    child.stderr.on("data", (d) => {
      detail += d;
    });
    child.on("error", () =>
      fail("voice-link.exe を起動できません。npm run build を確認してください"),
    );
    child.stdin.on("error", () => {});
    child.on("close", () =>
      fail(
        detail.includes("Busy")
          ? "他のアプリが使用中です"
          : "出力を停止しました " + detail.trim(),
      ),
    );
    obs.close = () => child.stdin.end();
    obs.write = (pcm) => {
      if (!child.stdin.destroyed && child.stdin.writableLength <= 19200)
        child.stdin.write(pcm);
    };
    createInterface({ input: child.stdout }).on("line", (line) => {
      if (!current()) return;
      if (line !== "ready")
        route.status = line === "reading" ? "読取中" : "読取待ち";
    });
  }
}
module.exports = { Routes, exe };
