// Interleaved 48 kHz s16le. One instance per person; stereo gain is linked.
const db = (ratio) => 20 * Math.log10(Math.max(1e-6, ratio));
const clamp = (n, low, high) => Math.max(low, Math.min(n, high));
class Levels {
  enabled = false;
  gain = 1;
  power = 0;
  peak = -60;
  stamp = 0;

  setAuto(enabled) {
    this.enabled = enabled;
    this.gain = 1;
    this.power = 0;
  }
  snapshot(now = Date.now()) {
    const elapsed = Math.max(0, now - this.stamp);
    return {
      auto: this.enabled,
      gainDb: +db(this.gain).toFixed(1),
      level: Math.round(
        Math.max(-60, this.peak - Math.max(0, elapsed - 120) * 0.065),
      ),
    };
  }
  process(pcm, now = Date.now()) {
    const frames = pcm.length / 4;
    if (!frames) return;
    let energy = 0,
      peak = 0;
    for (let i = 0; i < pcm.length; i += 2) {
      const x = pcm.readInt16LE(i);
      energy += x * x;
      peak = Math.max(peak, Math.abs(x));
    }
    if (this.enabled) {
      const dt = frames / 48000;
      const power = energy / (2 * frames * 32768 ** 2);
      if (now - this.stamp > 1000) {
        this.power = 0;
        this.gain = 1;
      }
      // Ignore quiet gaps in the speech estimate. Don't chase background noise.
      const voiced = power >= 10 ** (-45 / 10);
      let target = 1;
      if (voiced) {
        this.power = this.power
          ? power + (this.power - power) * Math.exp(-dt / 0.3)
          : power;
        const desired = clamp(-20 - db(Math.sqrt(this.power)), -12, 12);
        target = 10 ** (desired / 20);
      }
      const tau = !voiced ? 0.22 : target < this.gain ? 0.08 : 0.65;
      const ceiling = 29204 / Math.max(1, peak);
      const start = Math.min(this.gain, ceiling);
      this.gain = Math.min(
        ceiling,
        target + (start - target) * Math.exp(-dt / tau),
      );
      peak = 0;
      for (let frame = 0; frame < frames; frame++) {
        const gain = start + ((this.gain - start) * (frame + 1)) / frames;
        for (const i of [frame * 4, frame * 4 + 2]) {
          const sample = Math.round(pcm.readInt16LE(i) * gain);
          pcm.writeInt16LE(sample, i);
          peak = Math.max(peak, Math.abs(sample));
        }
      }
    }
    this.peak = Math.max(
      db(peak / 32768),
      this.peak - Math.max(0, now - this.stamp) * 0.065,
      -60,
    );
    this.stamp = now;
  }
}
module.exports = { Levels };
