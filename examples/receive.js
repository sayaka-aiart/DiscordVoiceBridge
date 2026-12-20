// ZIPのルートで .\app\node.exe .\examples\receive.js [Discord ID] [--continuous] [--raw]
const args = process.argv.slice(2);
const id = args.find((arg) => /^\d+$/.test(arg));
const socket = new WebSocket(
  process.env.BRIDGE_AUDIO_URL || "ws://127.0.0.1:47832/audio",
);
socket.binaryType = "arraybuffer";
let connected = false;
socket.onopen = () => {
  connected = true;
  socket.send(
    JSON.stringify({
      action: "subscribe",
      users: [id || "all"],
      vad: !args.includes("--continuous"),
      source: args.includes("--raw") ? "raw" : "adjusted",
    }),
  );
};
socket.onmessage = ({ data }) => {
  if (typeof data === "string") {
    const event = JSON.parse(data);
    console.log(event);
    // speech_end で該当 streamId の認識結果を確定する。
    return;
  }
  const packet = Buffer.from(data);
  if (packet.length !== 664) return;
  const streamId = packet.readUInt32LE(0);
  const sequence = packet.readUInt32LE(4);
  const userId = packet.readBigUInt64LE(8).toString();
  const time = Number(packet.readBigUInt64LE(16));
  const pcm = packet.subarray(24);
  // ここで streamId 別の認識器に pcm (16 kHz / mono / s16le) を渡す。
  if (sequence % 10 === 0) {
    let peak = 0;
    for (let i = 0; i < pcm.length; i += 2)
      peak = Math.max(peak, Math.abs(pcm.readInt16LE(i)));
    console.log({ userId, streamId, sequence, time, peak });
  }
};
socket.onerror = () => {
  console.error(
    connected
      ? "音声の接続が途切れました。"
      : "接続できません。起動状態と接続先を確認してください。",
  );
  process.exitCode = 1;
};
socket.onclose = () => console.log("接続終了");
