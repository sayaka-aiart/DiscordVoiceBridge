const http = require("node:http");
const { WebSocketServer, WebSocket } = require("ws");

const format = {
  format: "pcm_s16le",
  sampleRate: 16000,
  channels: 1,
  frameMs: 20,
  headerBytes: 24,
};
const bytes = 3840; // 960 stereo frames of signed 16 bit PCM
// Low-pass before decimation by 3. Preserve filter history between packets.
const taps = Float64Array.from({ length: 49 }, (_, i) => {
  const k = i - 24;
  return (
    (k
      ? Math.sin((2 * Math.PI * 7000 * k) / 48000) / (Math.PI * k)
      : 14000 / 48000) *
    (0.54 - 0.46 * Math.cos((2 * Math.PI * i) / 48))
  );
});
const scale = taps.reduce((a, b) => a + b);
class Mono {
  history = new Float64Array(48 + 960);
  convert(pcm) {
    const x = this.history;
    for (let i = 0; i < 960; i++)
      x[48 + i] = (pcm.readInt16LE(i * 4) + pcm.readInt16LE(i * 4 + 2)) / 2;
    const result = new Int16Array(320);
    for (let i = 0; i < 320; i++) {
      let sample = 0;
      for (let j = 0; j < taps.length; j++) sample += x[i * 3 + j] * taps[j];
      result[i] = Math.min(32767, Math.max(-32768, Math.round(sample / scale)));
    }
    x.copyWithin(0, 960);
    return result;
  }
}

function send(socket, message) {
  if (socket.readyState !== WebSocket.OPEN) return;
  // Never wait for a client or grow an unbounded PCM queue.
  if (socket.bufferedAmount > 256 * 1024) {
    socket.terminate();
    return;
  }
  try {
    socket.send(Buffer.isBuffer(message) ? message : JSON.stringify(message));
  } catch {
    socket.terminate();
  }
}
function matches(socket, id) {
  return socket.users && (socket.users.has("all") || socket.users.has(id));
}
class Speaker {
  history = [];
  raw = new Mono();
  adjusted = new Mono();
  seq = 0;
  pending = Buffer.alloc(0);
  pendingRaw = Buffer.alloc(0);
  active = false;
  quiet = 0;
  constructor(api, person, streamId) {
    this.api = api;
    this.id = person.id;
    this.name = person.name;
    this.streamId = streamId;
    this.vad = new api.Detector(1, 16000);
    this.timer = setInterval(() => {
      if (this.last && Date.now() - this.last >= 360) {
        this.end("timeout");
        this.history = [];
        this.pending = this.pendingRaw = Buffer.alloc(0);
        this.last = 0;
        this.raw = new Mono();
        this.adjusted = new Mono();
      }
    }, 60);
  }
  info() {
    return {
      streamId: this.streamId,
      userId: this.id,
      displayName: this.name,
      speaking: this.active,
    };
  }
  event(event, extra = {}) {
    for (const client of this.api.wss.clients)
      if (matches(client, this.id))
        send(client, { event, ...this.info(), ...extra });
  }
  push(pcm, raw) {
    this.last = Date.now();
    if (this.pending.length) {
      pcm = Buffer.concat([this.pending, pcm]);
      raw = Buffer.concat([this.pendingRaw, raw]);
    }
    let offset = 0;
    for (; offset + bytes <= pcm.length; offset += bytes) {
      this.frame(
        pcm.subarray(offset, offset + bytes),
        raw.subarray(offset, offset + bytes),
      );
    }
    this.pending = Buffer.from(pcm.subarray(offset));
    this.pendingRaw = Buffer.from(raw.subarray(offset));
  }
  frame(pcm, raw) {
    const input = this.raw.convert(raw);
    const output = this.adjusted.convert(pcm);
    const voiced = this.vad.processFrame(input);
    if (voiced < 0) throw Error("VAD");
    const sequence = this.seq++ >>> 0;
    const packet = (samples) => {
      const buffer = Buffer.allocUnsafe(664);
      buffer.writeUInt32LE(this.streamId, 0);
      buffer.writeUInt32LE(sequence, 4);
      buffer.writeBigUInt64LE(BigInt(this.id), 8);
      buffer.writeBigUInt64LE(BigInt(this.last), 16);
      Buffer.from(samples.buffer).copy(buffer, 24);
      return buffer;
    };
    const pair = { raw: packet(input), adjusted: packet(output) };
    const start = voiced && !this.active;
    if (start) {
      this.active = true;
      this.event("speech_start", {
        sequence,
        preRollFrames: this.history.length,
      });
    }
    for (const client of this.api.wss.clients) {
      if (!matches(client, this.id)) continue;
      if (client.gated && !this.active) continue;
      if (start && client.gated)
        for (const past of this.history) send(client, past[client.source]);
      send(client, pair[client.source]);
    }
    if (this.active) {
      this.history.length = 0;
      this.quiet = voiced ? 0 : this.quiet + 1;
      if (this.quiet >= 15) this.end("silence");
    } else {
      this.history.push(pair);
      if (this.history.length > 10) this.history.shift();
    }
  }
  end(reason) {
    if (!this.active) return;
    this.active = false;
    this.quiet = 0;
    this.event("speech_end", { reason });
  }
  close() {
    clearInterval(this.timer);
    this.end("closed");
    this.event("stream_end");
    this.vad.destroy();
    this.api.streams.delete(this.id);
  }
}

class AudioAPI {
  streams = new Map();
  counter = 0;
  online = false;
  error = "";
  constructor(port, uiHost) {
    this.host = "127.0.0.1:" + port;
    this.port = port;
    this.uiHost = uiHost;
    this.wss = new WebSocketServer({
      noServer: true,
      maxPayload: 8192,
      perMessageDeflate: false,
    });
    this.server = http.createServer((req, res) => {
      const reply = (code, obj) => {
        res.writeHead(code, {
          "Content-Type": "application/json; charset=utf-8",
          "Cache-Control": "no-store",
          "X-Content-Type-Options": "nosniff",
        });
        res.end(JSON.stringify(obj));
      };
      if (!this.allowed(req)) return reply(403, { error: "forbidden" });
      if (req.method !== "GET") return reply(405, { error: "read only" });
      if (req.url === "/v1/status")
        return reply(200, {
          version: 1,
          ...this.status(),
          ...format,
          streams: this.streams.size,
        });
      if (req.url === "/v1/participants")
        return reply(200, { participants: this.list() });
      reply(404, { error: "not found" });
    });
    this.server.on("upgrade", (req, socket, head) => {
      socket.on("error", () => socket.destroy());
      if (
        req.url !== "/audio" ||
        !this.allowed(req) ||
        this.wss.clients.size >= 16
      ) {
        socket.end("HTTP/1.1 403 Forbidden\r\nConnection: close\r\n\r\n");
        return;
      }
      this.wss.handleUpgrade(req, socket, head, (ws) => this.connect(ws));
    });
    this.server.on("error", () => {
      this.online = false;
      this.error =
        "外部連携を開始できません。ポート " +
        this.port +
        " を確認してください。";
    });
  }
  allowed(req) {
    return (
      req.headers.host === this.host &&
      (!req.headers.origin ||
        req.headers.origin === "http://" + this.uiHost ||
        req.headers.origin === "http://" + this.host)
    );
  }
  async start() {
    try {
      const vad = await import("@ozymandiasthegreat/vad");
      this.Detector = await vad.default();
      this.server.listen(this.port, "127.0.0.1", () => {
        this.port = this.server.address().port;
        this.host = "127.0.0.1:" + this.port;
        this.online = true;
      });
    } catch {
      this.error = "音声検出の初期化に失敗しました。";
    }
  }
  status() {
    return {
      online: this.online,
      error: this.error,
      url: "ws://" + this.host + "/audio",
      clients: [...this.wss.clients].filter((c) => c.users).length,
    };
  }
  list(client) {
    return [...this.streams.values()]
      .filter((s) => !client || matches(client, s.id))
      .map((s) => s.info());
  }
  open(person) {
    if (!this.online) throw Error(this.error || "WebSocket 準備中です");
    const stream = new Speaker(this, person, ++this.counter);
    this.streams.set(person.id, stream);
    stream.event("stream_start");
    return stream;
  }
  connect(ws) {
    ws.on("error", () => ws.terminate());
    send(ws, { event: "hello", version: 1, ...format });
    ws.on("message", (data, binary) => {
      let m;
      try {
        if (!binary) m = JSON.parse(data.toString());
      } catch {}
      if (m?.action === "unsubscribe") {
        ws.users = null;
        return send(ws, { event: "unsubscribed" });
      }
      if (
        m?.action !== "subscribe" ||
        !Array.isArray(m.users) ||
        !m.users.length ||
        m.users.length > 64 ||
        m.users.some(
          (id) => typeof id !== "string" || !/^(all|[0-9]{1,20})$/.test(id),
        ) ||
        (m.vad !== undefined && typeof m.vad !== "boolean") ||
        !["raw", "adjusted"].includes(m.source ?? "adjusted") ||
        Object.entries(format).some(
          ([k, v]) => m[k] !== undefined && m[k] !== v,
        )
      )
        return send(ws, {
          event: "error",
          message: "Invalid subscription",
          ...format,
        });
      ws.users = new Set(m.users);
      ws.gated = m.vad !== false;
      ws.source = m.source ?? "adjusted";
      const participants = this.list(ws);
      send(ws, {
        event: "subscribed",
        participants,
        vad: ws.gated,
        source: ws.source,
        ...format,
      });
      for (const p of participants)
        if (p.speaking)
          send(ws, {
            event: "speech_start",
            ...p,
            preRollFrames: 0,
            resumed: true,
          });
    });
  }
  close() {
    for (const s of this.streams.values()) s.close();
    this.online = false;
    this.server.close();
    return new Promise((resolve) => {
      const timeout = setTimeout(() => {
        for (const ws of this.wss.clients) ws.terminate();
        resolve();
      }, 750);
      this.wss.close(() => {
        clearTimeout(timeout);
        resolve();
      });
      for (const ws of this.wss.clients) ws.close(1001, "Bridge shutting down");
    });
  }
}
module.exports = { AudioAPI, Mono };
