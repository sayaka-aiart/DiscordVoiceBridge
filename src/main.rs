mod playback;
use std::{
    io::{self, Read, Write},
    sync::mpsc,
    thread,
    time::Duration,
};
use vtc_obs_link::{self as link, Kind, Reader, Writer};

use playback::COUNT;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let mode = args.next().ok_or("write/read")?;
    let slot: u32 = args.next().ok_or("slot")?.parse()?;
    if !(1..=link::MAX_SLOT).contains(&slot) {
        return Err("slot 1-16".into());
    }
    let base = std::env::var("VTC_LINK_BASE").unwrap_or(link::DEFAULT_BASE.into());
    let channel = link::person(slot);
    if mode == "label" {
        let r = Reader::open(&base, &channel).ok_or("no writer")?;
        println!("{}", r.label().unwrap_or_default());
        return Ok(());
    }
    if mode == "read" {
        let mut r = Reader::open(&base, &channel).ok_or("no writer")?;
        let mut out = io::stdout().lock();
        let mut buf = [0u8; COUNT * 4];
        let session = r.session();
        while r.live() && r.session() == session {
            r.beat();
            let mut batch = Vec::new();
            r.read_audio(|_, pcm| {
                for (sample, b) in pcm.iter().zip(buf.chunks_exact_mut(4)) {
                    b.copy_from_slice(&sample.to_le_bytes());
                }
                batch.extend_from_slice(&buf[..pcm.len() * 4]);
            });
            if r.session() != session || out.write_all(&batch).is_err() {
                break;
            }
            out.flush()?;
            thread::sleep(Duration::from_millis(4));
        }
        return Ok(());
    }
    if mode != "write" {
        return Err("write/read".into());
    }
    let w = Writer::create(&base, &channel, Kind::Person)?;
    w.set_label(&args.next().ok_or("label")?);
    let (tx, rx) = mpsc::sync_channel(12);
    thread::spawn(move || {
        let mut input = io::stdin().lock();
        let mut raw = [0u8; COUNT * 2];
        while input.read_exact(&mut raw).is_ok() {
            let frame: [i16; COUNT] =
                std::array::from_fn(|i| i16::from_le_bytes([raw[i * 2], raw[i * 2 + 1]]));
            if let Err(mpsc::TrySendError::Disconnected(_)) = tx.try_send(frame) {
                break;
            }
        }
    });
    println!("ready");
    let mut queue = playback::Queue::default();
    let mut last = None;
    playback::run(w, |writer, late| {
        if late {
            queue = playback::Queue::default();
        }
        loop {
            match rx.try_recv() {
                Ok(frame) => queue.push(frame),
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => return None,
            }
        }
        let wanted = writer.wanted();
        if last != Some(wanted) {
            println!("{}", if wanted { "reading" } else { "idle" });
            last = Some(wanted);
        }
        Some(queue.pop().unwrap_or([0; COUNT]))
    });
    Ok(())
}
