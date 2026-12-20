mod playback;
use napi::bindgen_prelude::{Buffer, Error, Result};
use napi_derive::napi;
use playback::COUNT;
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
};
use vtc_obs_link::{self as link, Kind, Writer};

#[napi]
pub struct Output {
    sender: Option<mpsc::SyncSender<[i16; COUNT]>>,
    worker: Option<thread::JoinHandle<()>>,
    reading: Arc<AtomicBool>,
    pending: Vec<u8>,
}
#[napi]
impl Output {
    #[napi(constructor)]
    pub fn new(base: String, slot: u32, name: String) -> Result<Self> {
        if !(1..=link::MAX_SLOT).contains(&slot) {
            return Err(Error::from_reason("slot 1-16"));
        }
        let (sender, rx) = mpsc::sync_channel(12);
        let (init, ready) = mpsc::channel();
        let reading = Arc::new(AtomicBool::new(false));
        let flag = reading.clone();
        // Own the mapping and its Windows handles exclusively on the playback thread.
        let worker = thread::Builder::new()
            .name(format!("slot-{slot}"))
            .spawn(
                move || match Writer::create(&base, &link::person(slot), Kind::Person) {
                    Ok(w) => {
                        w.set_label(&name);
                        if init.send(Ok(())).is_ok() {
                            playback::run(w, rx, |wanted| flag.store(wanted, Ordering::Relaxed));
                        }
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
            sender: Some(sender),
            worker: Some(worker),
            reading,
            pending: Vec::new(),
        })
    }

    #[napi]
    pub fn write(&mut self, pcm: Buffer) -> Result<()> {
        let tx = self
            .sender
            .as_ref()
            .ok_or_else(|| Error::from_reason("closed"))?;
        self.pending.extend_from_slice(&pcm);
        let mut frames = self.pending.chunks_exact(COUNT * 2);
        for raw in frames.by_ref() {
            let frame = std::array::from_fn(|i| i16::from_le_bytes([raw[i * 2], raw[i * 2 + 1]]));
            if let Err(mpsc::TrySendError::Disconnected(_)) = tx.try_send(frame) {
                return Err(Error::from_reason("writer stopped"));
            }
        }
        let done = self.pending.len() - frames.remainder().len();
        self.pending.drain(..done);
        Ok(())
    }
    #[napi]
    pub fn wanted(&self) -> bool {
        self.reading.load(Ordering::Relaxed)
    }
    #[napi]
    pub fn close(&mut self) {
        self.sender.take();
        if let Some(t) = self.worker.take() {
            let _ = t.join();
        }
    }
}
impl Drop for Output {
    fn drop(&mut self) {
        self.close()
    }
}
