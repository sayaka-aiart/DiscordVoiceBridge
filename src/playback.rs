use std::{collections::VecDeque, sync::mpsc, thread, time::Duration};
use vtc_obs_link::{self as link, Writer};
const STEP: u64 = 10_000_000;
pub const COUNT: usize = link::PACKET_FRAMES * 2;
pub fn run(mut w: Writer, rx: mpsc::Receiver<[i16; COUNT]>, notify: impl Fn(bool)) {
    let mut queue = VecDeque::new();
    let mut next = link::now_ns();
    let mut last = None;
    let mut playing = false;
    let mut waiting = 0;
    loop {
        let now = link::now_ns();
        if now < next {
            thread::sleep(Duration::from_nanos(next - now));
            continue;
        }
        if now - next > STEP * 5 {
            next = now;
            queue.clear();
            playing = false;
        }
        loop {
            match rx.try_recv() {
                Ok(frame) => {
                    queue.push_back(frame);
                    if queue.len() > 10 {
                        queue.pop_front();
                    }
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => return,
            }
        }
        w.beat();
        let wanted = w.wanted();
        if last != Some(wanted) {
            notify(wanted);
            last = Some(wanted);
        }
        if !playing && !queue.is_empty() {
            waiting += 1;
        } else {
            waiting = 0;
        }
        if queue.len() >= 3 || waiting >= 3 {
            playing = true;
        }
        let frame = if playing { queue.pop_front() } else { None };
        playing = frame.is_some();
        w.push_audio_i16(next, frame.as_ref().unwrap_or(&[0; COUNT]));
        next += STEP;
    }
}
