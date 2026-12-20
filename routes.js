const { Levels } = require("./levels");
const Opus = require("opusscript");
const exe = require("node:path").join(
  __dirname,
  process.argv.includes("--portable")
    ? "voice-link.exe"
    : "target/release/voice-link.exe",
);

// Load the same mixer in development and in the portable build.
const addon = { exports: {} };
if (!process.argv.includes("--portable")) {
  process.dlopen(
    addon,
    require("node:path").join(__dirname, "target/release/bridge_output.dll"),
  );
}
const NativeOutput = (
  process.argv.includes("--portable")
    ? require("./voice-link.node")
    : addon.exports
).Output;
if (!NativeOutput.prototype.rename)
  throw Error("音声処理部を更新してください。npm run build");
class Routes {
  active = new Map();
  assigned = new Map();
  names = new Map();
  outputs = new Map();
  constructor(report, api) {
    this.api = api;
    this.report = report;
  }
  members(slot) {
    return [...this.assigned.values()].filter((m) => m.slot === slot);
  }
  label(slot) {
    const members = this.members(slot);
    return members.length > 1
      ? this.names.get(slot) || "グループ " + slot
      : members[0]?.name || "";
  }
  refresh(slot) {
    if (!slot) return;
    if (!this.members(slot).length) this.names.delete(slot);
    this.outputs.get(slot)?.rename(this.label(slot));
  }
  rename(slot, name) {
    if (
      this.members(slot).length < 2 ||
      typeof name !== "string" ||
      name.length > 64 ||
      /[\x00-\x1f]/.test(name)
    )
      throw Error("グループ名を確認してください");
    if (name.trim()) this.names.set(slot, name.trim());
    else this.names.delete(slot);
    this.refresh(slot);
  }
  groups() {
    return [...new Set([...this.assigned.values()].map((m) => m.slot))]
      .sort((a, b) => a - b)
      .map((slot) => {
        const output = this.outputs.get(slot);
        return {
          slot,
          name: this.label(slot),
          level: output?.level() ?? -60,
          status: output ? (output.wanted() ? "読取中" : "読取待ち") : "オフ",
        };
      });
  }
  assign(person, slot, receiver) {
    if (!Number.isInteger(slot) || slot < 0 || slot > 16)
      throw Error("枠を確認してください");
    const old = this.assigned.get(person.id)?.slot;
    if (this.active.get(person.id)?.obs)
      return this.start(person, slot, receiver);
    if (slot) this.assigned.set(person.id, { ...person, slot });
    else this.assigned.delete(person.id);
    this.refresh(old);
    this.refresh(slot);
  }
  detach(route) {
    if (!route.obs) return;
    const { obs, slot, id } = route;
    route.obs = route.slot = undefined;
    obs.remove(id);
    if (![...this.active.values()].some((r) => r.obs === obs)) {
      this.outputs.delete(slot);
      obs.close();
    }
  }
  stop(id) {
    const route = this.active.get(id);
    if (route) {
      this.active.delete(id);
      this.detach(route);
      route.cleanup?.();
      route.ws?.close();
    }
    const old = this.assigned.get(id)?.slot;
    this.assigned.delete(id);
    this.refresh(old);
  }
  clear() {
    for (const id of this.active.keys()) this.stop(id);
    this.assigned.clear();
    this.names.clear();
  }
  release(route) {
    if (!route.obs && !route.ws) {
      this.active.delete(route.id);
      route.cleanup?.();
    }
  }
  stopObs(id) {
    const route = this.active.get(id);
    if (!route?.obs) return;
    const slot = route.slot;
    this.detach(route);
    if (this.assigned.get(id)?.automatic && this.members(slot).length === 1) {
      this.assigned.delete(id);
      this.refresh(slot);
    }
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
    const route = {
      id,
      levels: new Levels(),
      get status() {
        return this.obs
          ? this.obs.wanted()
            ? "読取中"
            : "読取待ち"
          : undefined;
      },
    };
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
          route.obs.write(id, pcm);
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
    const automatic = slot === "auto";
    if (automatic) {
      slot = Array.from({ length: 16 }, (_, i) => i + 1).find(
        (n) => !this.members(n).length,
      );
      if (!slot)
        throw Error(
          "空き枠がありません。右端でグループに追加する枠を選んでください",
        );
    }
    const { id, name } = person;
    if (!Number.isInteger(slot) || slot < 1 || slot > 16)
      throw Error("枠を選んでください");
    const old = this.assigned.get(id)?.slot;
    if (this.active.get(id)?.slot === slot) return;
    // Open the destination first. A busy target must not interrupt the current slot.
    let output = this.outputs.get(slot);
    if (!output) {
      try {
        output = new NativeOutput(
          process.env.VTC_LINK_BASE || "Vcolla",
          slot,
          name,
        );
      } catch (err) {
        this.report(
          name +
            " / 枠 " +
            slot +
            " • " +
            (err.message.includes("Busy")
              ? "他のアプリが使用中です"
              : "音声出力を開始できませんでした"),
        );
        return;
      }
    }
    const route = this.acquire(person, receiver, Number(id) % 16 || 16);
    if (!route) {
      if (!this.outputs.has(slot)) output.close();
      return;
    }
    this.detach(route);
    this.outputs.set(slot, output);
    this.assigned.set(id, { ...person, slot, automatic });
    route.slot = slot;
    route.obs = output;
    if (old !== slot) this.refresh(old);
    this.refresh(slot);
  }
}
module.exports = { Routes, exe };
