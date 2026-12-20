use std::{collections::VecDeque, thread, time::Duration};
use vtc_obs_link::{self as link, Writer};
const STEP: u64 = 10_000_000;
pub const COUNT: usize = link::PACKET_FRAMES * 2;
pub type Frame = [i16; COUNT];

// Independent jitter buffers keep one late or silent speaker from blocking the slot.
#[derive(Default)]
pub struct Queue {
    frames: VecDeque<Frame>,
    playing: bool,
    waiting: u8,
}
impl Queue {
    pub fn push(&mut self, frame: Frame) {
        if self.frames.len() >= 10 {
            self.frames.pop_front();
        }
        self.frames.push_back(frame);
    }
    pub fn pop(&mut self) -> Option<Frame> {
        if !self.playing && !self.frames.is_empty() {
            self.waiting += 1;
        } else {
            self.waiting = 0;
        }
        if self.frames.len() >= 3 || self.waiting >= 3 {
            self.playing = true;
        }
        let frame = if self.playing {
            self.frames.pop_front()
        } else {
            None
        };
        self.playing = frame.is_some();
        frame
    }
}
pub fn run(mut w: Writer, mut tick: impl FnMut(&Writer, bool) -> Option<Frame>) {
    let mut next = link::now_ns();
    loop {
        let now = link::now_ns();
        if now < next {
            thread::sleep(Duration::from_nanos(next - now));
            continue;
        }
        let late = now - next > STEP * 5;
        if late {
            next = now;
        }
        w.beat();
        let Some(frame) = tick(&w, late) else {
            return;
        };
        w.push_audio_i16(next, &frame);
        next += STEP;
    }
}
