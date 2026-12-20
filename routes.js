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
  constructor(report) {
    this.report = report;
  }
  stop(id) {
    const route = this.active.get(id);
    if (!route) return;
    this.active.delete(id);
    route.cleanup?.();
    route.close?.();
  }
  clear() {
    for (const id of this.active.keys()) this.stop(id);
  }
  start(person, slot, receiver) {
    const { id, name } = person;
    if (
      !Number.isInteger(slot) ||
      slot < 1 ||
      slot > 16 ||
      this.active.has(id) ||
      [...this.active.values()].some((r) => r.slot === slot)
    )
      throw Error("空いている枠を選んでください");
    const route = { slot, status: "準備中", levels: new Levels() };
    this.active.set(id, route);
    const current = () => this.active.get(id) === route;
    const fail = (message) => {
      if (!current()) return;
      this.stop(id);
      this.report(name + " / 枠 " + slot + " • " + message);
    };
    const send = (pcm) => {
      if (!current()) return;
      route.levels.process(pcm);
      route.write(pcm);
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
                Math.sin((index * 2 * Math.PI * (240 + 40 * slot)) / 48000),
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
    if (NativeOutput) {
      try {
        const output = new NativeOutput(
          process.env.VTC_LINK_BASE || "Vcolla",
          slot,
          name,
        );
        route.write = (pcm) => output.write(pcm);
        const update = () => {
          route.status = output.wanted() ? "読取中" : "読取待ち";
        };
        const monitor = setInterval(update, 125);
        route.close = () => {
          clearInterval(monitor);
          output.close();
        };
        update();
        subscribe();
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
    route.close = () => child.stdin.end();
    route.write = (pcm) => {
      if (!child.stdin.destroyed && child.stdin.writableLength <= 19200)
        child.stdin.write(pcm);
    };
    createInterface({ input: child.stdout }).on("line", (line) => {
      if (!current()) return;
      if (line === "ready") subscribe();
      else route.status = line === "reading" ? "読取中" : "読取待ち";
    });
  }
}
module.exports = { Routes, exe };
