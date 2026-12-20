mod playback;
use napi::bindgen_prelude::{Buffer, Error, Result};
use napi_derive::napi;
use playback::{COUNT, Frame, Queue};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, mpsc},
    thread,
};
use vtc_obs_link::{self as link, Kind, Writer};

#[derive(Default)]
struct Input {
    queue: Queue,
    pending: Vec<u8>,
}
#[derive(Default)]
struct Mix {
    inputs: HashMap<String, Input>,
    label: Option<String>,
    reading: bool,
    stopped: bool,
    peak: f64,
    gain: f64,
}
impl Mix {
    fn render(&mut self, late: bool) -> Frame {
        let mut sum = [0i64; COUNT];
        for input in self.inputs.values_mut() {
            if late {
                *input = Input::default();
            }
            if let Some(frame) = input.queue.pop() {
                for (s, v) in sum.iter_mut().zip(frame) {
                    *s += i64::from(v);
                }
            }
        }
        // Stereo-linked peak limiter with immediate attack and gradual release.
        let max = sum.iter().map(|v| v.abs()).max().unwrap_or(0) as f64;
        let ceiling = if max > 32767.0 { 32767.0 / max } else { 1.0 };
        let start = self.gain.min(ceiling);
        self.gain = (self.gain + (1.0 - self.gain) * 0.05).min(ceiling);
        let frame = std::array::from_fn(|i| {
            let g = start + (self.gain - start) * ((i / 2 + 1) as f64 / (COUNT / 2) as f64);
            (sum[i] as f64 * g).round() as i16
        });
        let peak = frame.iter().map(|v| v.unsigned_abs()).max().unwrap_or(0);
        self.peak = (self.peak * 0.96).max(f64::from(peak));
        frame
    }
}
#[napi]
pub struct Output {
    mix: Arc<Mutex<Mix>>,
    worker: Option<thread::JoinHandle<()>>,
}
#[napi]
impl Output {
    #[napi(constructor)]
    pub fn new(base: String, slot: u32, name: String) -> Result<Self> {
        if !(1..=link::MAX_SLOT).contains(&slot) {
            return Err(Error::from_reason("slot 1-16"));
        }
        let (init, ready) = mpsc::channel();
        let mix = Arc::new(Mutex::new(Mix {
            gain: 1.0,
            ..Mix::default()
        }));
        let shared = mix.clone();
        let worker = thread::Builder::new()
            .name(format!("slot-{slot}"))
            .spawn(
                move || match Writer::create(&base, &link::person(slot), Kind::Person) {
                    Ok(w) => {
                        w.set_label(&name);
                        if init.send(Ok(())).is_err() {
                            return;
                        }
                        playback::run(w, |writer, late| {
                            let mut mix = shared.lock().ok()?;
                            if mix.stopped {
                                return None;
                            }
                            if let Some(name) = mix.label.take() {
                                writer.set_label(&name);
                            }
                            mix.reading = writer.wanted();
                            Some(mix.render(late))
                        });
                    }
                    Err(e) => {
                        let _ = init.send(Err(format!("{e:?}")));
                    }
                },
            )
            .map_err(|e| Error::from_reason(e.to_string()))?;
        ready
            .recv()
            .map_err(|_| Error::from_reason("writer unavailable"))?
            .map_err(Error::from_reason)?;
        Ok(Self {
            mix,
            worker: Some(worker),
        })
    }
    #[napi]
    pub fn write(&self, id: String, pcm: Buffer) -> Result<()> {
        let mut mix = self
            .mix
            .lock()
            .map_err(|_| Error::from_reason("writer stopped"))?;
        if mix.stopped {
            return Err(Error::from_reason("closed"));
        }
        let input = mix.inputs.entry(id).or_default();
        input.pending.extend_from_slice(&pcm);
        let mut frames = input.pending.chunks_exact(COUNT * 2);
        for raw in frames.by_ref() {
            input.queue.push(std::array::from_fn(|i| {
                i16::from_le_bytes([raw[i * 2], raw[i * 2 + 1]])
            }));
        }
        let done = input.pending.len() - frames.remainder().len();
        input.pending.drain(..done);
        Ok(())
    }
    #[napi]
    pub fn remove(&self, id: String) {
        self.mix.lock().unwrap().inputs.remove(&id);
    }
    #[napi]
    pub fn rename(&self, name: String) {
        self.mix.lock().unwrap().label = Some(name);
    }
    #[napi]
    pub fn wanted(&self) -> bool {
        self.mix.lock().unwrap().reading
    }
    #[napi]
    pub fn level(&self) -> f64 {
        let peak = self.mix.lock().unwrap().peak;
        (20.0 * (peak / 32768.0).log10()).max(-60.0).round()
    }
    #[napi]
    pub fn close(&mut self) {
        if let Some(t) = self.worker.take() {
            if let Ok(mut mix) = self.mix.lock() {
                mix.stopped = true;
            }
            let _ = t.join();
        }
    }
}
impl Drop for Output {
    fn drop(&mut self) {
        self.close()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sum_limit_and_remove() {
        let mut m = Mix {
            gain: 1.0,
            ..Mix::default()
        };
        for id in ["a", "b"] {
            let q = &mut m.inputs.entry(id.to_string()).or_default().queue;
            for x in [1000, 20000, -25000, 8000] {
                q.push([x; COUNT]);
            }
        }
        assert_eq!(m.render(false)[0], 2000);
        assert_eq!(m.render(false)[0], 32767);
        assert_eq!(m.render(false)[0], -32767);
        m.inputs.remove("b");
        assert!((5000..=8000).contains(&m.render(false)[0]));
        assert_eq!(m.render(false)[0], 0);
    }
}
