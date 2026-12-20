const { spawn } = require("node:child_process");
const { createInterface } = require("node:readline");
const Opus = require("opusscript");
const exe = require("node:path").join(
  __dirname,
  "target/release/voice-link.exe",
);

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
    route.child.stdin.end();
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
    const child = spawn(exe, ["write", String(slot), name], {
      windowsHide: true,
      env: {
        SystemRoot: process.env.SystemRoot,
        VTC_LINK_BASE: process.env.VTC_LINK_BASE || "Vcolla",
      },
    });
    const route = { child, slot, status: "準備中", last: 0 };
    this.active.set(id, route);
    const current = () => this.active.get(id) === route;
    const fail = (message) => {
      if (!current()) return;
      this.stop(id);
      this.report(name + " / 枠 " + slot + " • " + message);
    };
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
    const send = (pcm) => {
      if (
        !current() ||
        child.stdin.destroyed ||
        child.stdin.writableLength > 19200
      )
        return;
      child.stdin.write(pcm);
      for (let i = 0; i < pcm.length; i += 8) {
        if (Math.abs(pcm.readInt16LE(i)) > 100) {
          route.last = Date.now();
          break;
        }
      }
    };
    createInterface({ input: child.stdout }).on("line", (line) => {
      if (!current()) return;
      if (line !== "ready") {
        route.status = line === "reading" ? "読取中" : "読取待ち";
        return;
      }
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
    });
  }
}
module.exports = { Routes, exe };
