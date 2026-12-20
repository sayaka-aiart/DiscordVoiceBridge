// Copyright 2026 Emana Sayaka
// SPDX-License-Identifier: Apache-2.0

//! OBS プラグインへ、音と映像を時刻つきで渡す決まり（この PC の中だけ）。
//!
//! ほかの言語で書き手を作る人向けに、同じ決まりを PROTOCOL.md にも書いてある（ここを変えたら、そちらも直す）。
//! ブイコラなしで送る見本は examples/obs_link_send.rs。
//!
//! ブイコラ（書き手）と OBS プラグイン（読み手）は、名前つきの共有メモリでつながる。
//! 渡すものの単位を「線」と呼び、線ごとに共有メモリを1つ作る。線は4種類ある。
//!
//! - `person.<枠>`（枠は 1〜[`MAX_SLOT`]）: 1人ぶんの映像と声。OBS では1つのソースになる
//! - 歌のデュエットでそろえた音（[`DUET`]。音だけ）
//! - 通話全体の音（[`CALL`]。いまスピーカーで聞いている音。音だけ）
//! - ブイコラのマイクの代わりに使う声（[`MIC`]。音だけ）。この線だけ向きが逆で、OBS プラグインの
//!   フィルター「ブイコラへ送る」が書き手、ブイコラが読み手になる（中身の並びと手順は同じ）
//!
//! 共有メモリの名前は `Local\VcollaLink.<頭>.<線>`（[`object_name`]）。頭は、ふだんは
//! [`DEFAULT_BASE`]（Spout2 の送り手の名前の頭と同じ）。
//!
//! # 時刻
//!
//! 時刻はナノ秒で、Windows の `QueryPerformanceCounter` の値を、10^9 ÷ 周波数 倍したもの
//! （[`now_ns`]）。OBS の `os_gettime_ns` と同じ物差しなので、OBS へそのまま渡せる。
//! 映像も声も、書き手が「この時刻に出すもの」として時刻をつける。OBS は、同じソースの映像と声を、
//! この時刻でそろえて出す。
//!
//! # 書き手と読み手の取り決め
//!
//! - 書き手は、線ごとに1つだけ。ほかの生きている書き手がいれば、作れない（[`LinkError::Busy`]）。
//!   書き手が落ちたあとは（[`WRITER_TIMEOUT_NS`] のあいだ印が更新されなければ）、別の書き手が引き継げる
//! - 書き手は、生きているあいだ、書き手の印（時刻）を更新し続ける（[`Writer::beat`]）。読み手は、
//!   印が古くなったら、書き手がいなくなったとみなす
//! - 読み手は、ほしいあいだ、読み手の印を更新し続ける（[`Reader::beat`]）。書き手は、印が新しい
//!   あいだ（[`READER_TIMEOUT_NS`]）だけ、映像と声を書く（誰も読んでいないのに、絵を写し続けない）
//! - 書き手が入れ替わると、印の番号（session）が変わる。読み手は、読む位置を新しい書き手に合わせ直す
//!
//! # 中身
//!
//! 数はすべてリトルエンディアン。先頭 4 KiB が見出し、そのあとに声の置き場、そのあとに映像の置き場。
//!
//! 見出し（位置: 中身）:
//!
//! | 位置 | 型 | 中身 |
//! | --- | --- | --- |
//! | 0 | u64 | 印 `VTCLINK1`（ほかの値が書き終わってから書く） |
//! | 8 | u32 | 決まりの版（[`VERSION`]） |
//! | 12 | u32 | 線の種類（1 = 映像と声、2 = 声だけ） |
//! | 16 | u32 | 書き手のプロセス ID |
//! | 20 | u32 | 閉じたら 1 |
//! | 24 | u64 | 書き手の番号（session。書き手が入れ替わると変わる） |
//! | 32 | u64 | 書き手の印（時刻） |
//! | 40 | u64 | 読み手の印（時刻。読み手がいなければ 0） |
//! | 48 | u64 | 共有メモリ全体の大きさ |
//! | 56 | u64 | 名札の版（書いているあいだ奇数） |
//! | 64 | u32 | 名札の長さ（バイト） |
//! | 68 | 256 バイト | 名札（UTF-8。その枠にいる人の名前など） |
//! | 328 | u64 | 書き終えた声のかたまりの数 |
//! | 336 | u64 | 書き終えた映像の数 |
//! | 344 | u64 | 映像の置き場1つのうち、使えるようにしてある大きさ（バイト） |
//! | 352 | u64 | いまの書き手が書き始めたときの、声のかたまりの数（書き手が入れ替わったら、読み手はここから読む） |
//! | 384 | 64 バイト × 2 | 映像の置き場ごとの見出し（下） |
//!
//! 映像の置き場の見出し: 0 に版（u64。書いているあいだ奇数。映像の番号 n なら、書き終えると 2n + 2）、
//! 8 に時刻（u64）、16 に幅、20 に高さ、24 に1行のバイト数、28 に形（1 = 青・緑・赤・透過）、
//! 32 に透過の形（0 = ストレート、1 = 色を透過と掛け合わせた形）、36 に旗（1 = 何も出さない）（どれも u32）。
//!
//! 声の置き場は、4 KiB のかたまりが [`AUDIO_PACKETS`] 個の輪。かたまりは、0 に版（u64。かたまりの
//! 番号 n なら、書き終えると 2n + 2）、8 に時刻（u64）、16 にフレーム数（u32。[`PACKET_FRAMES`] まで）、
//! 32 から 48 kHz・ステレオ（左右交互）の 32 bit 浮動小数点。
//!
//! 映像の置き場は、[`MAX_VIDEO_BYTES`] の置き場が2つ。書き手は、使う大きさのぶんだけ、あとから
//! メモリを割り当てる（見出しの 344 に書く）。読み手は、そこを超えて読まない。

use std::{
    ptr,
    sync::atomic::{AtomicU32, AtomicU64, Ordering, fence},
};

#[cfg(windows)]
mod shm;
#[cfg(not(windows))]
#[path = "shm_stub.rs"]
mod shm;

use shm::Mapping;

/// 決まりの版。中身の並びを変えたら上げる。
pub const VERSION: u32 = 1;
/// 共有メモリの名前の頭の既定。
pub const DEFAULT_BASE: &str = "Vcolla";
/// 1人ぶんの線の枠の番号の上限。
pub const MAX_SLOT: u32 = 16;
/// デュエットでそろえた音の線。
pub const DUET: &str = "duet";
/// 通話全体の音の線。
pub const CALL: &str = "call";
/// ブイコラのマイクの代わりに使う声の線（向きが逆: OBS プラグインなどが書き、ブイコラが読む）。
pub const MIC: &str = "mic";
/// 声の周波数。
pub const AUDIO_RATE: u32 = 48_000;
/// 声のチャンネル数（左右）。
pub const AUDIO_CHANNELS: usize = 2;
/// 声のかたまり1つの、フレーム数の上限（10 ms）。
pub const PACKET_FRAMES: usize = 480;
/// 声のかたまりの輪の大きさ（1 秒ぶん）。
pub const AUDIO_PACKETS: usize = 100;
/// 映像の幅と高さの上限。
pub const MAX_WIDTH: u32 = 3840;
pub const MAX_HEIGHT: u32 = 2160;
/// 映像の置き場1つの大きさ。
pub const MAX_VIDEO_BYTES: usize = MAX_WIDTH as usize * MAX_HEIGHT as usize * 4;
/// 書き手の印がこれより古ければ、書き手はいなくなったとみなす（3 秒）。
pub const WRITER_TIMEOUT_NS: u64 = 3_000_000_000;
/// 読み手の印がこれより古ければ、読み手はいなくなったとみなす（1.5 秒）。
pub const READER_TIMEOUT_NS: u64 = 1_500_000_000;

const MAGIC: u64 = u64::from_le_bytes(*b"VTCLINK1");
const PAGE: usize = 4096;
const HEADER_SIZE: usize = PAGE;
const PACKET_SIZE: usize = PAGE;
const PACKET_DATA: usize = 32;
const AUDIO_OFFSET: usize = HEADER_SIZE;
const AUDIO_SIZE: usize = AUDIO_PACKETS * PACKET_SIZE;
/// 映像の置き場の始まり（64 KiB にそろえる）。
const VIDEO_OFFSET: usize = (AUDIO_OFFSET + AUDIO_SIZE).div_ceil(65_536) * 65_536;
const VIDEO_BUFFERS: usize = 2;
const LABEL_MAX: usize = 256;
const FORMAT_BGRA: u32 = 1;
const FLAG_CLEAR: u32 = 1;

/// 見出しの中の位置。
mod at {
    pub const MAGIC: usize = 0;
    pub const VERSION: usize = 8;
    pub const KIND: usize = 12;
    pub const WRITER_PID: usize = 16;
    pub const CLOSED: usize = 20;
    pub const SESSION: usize = 24;
    pub const WRITER_BEAT: usize = 32;
    pub const READER_BEAT: usize = 40;
    pub const TOTAL_LEN: usize = 48;
    pub const LABEL_SEQ: usize = 56;
    pub const LABEL_LEN: usize = 64;
    pub const LABEL: usize = 68;
    pub const AUDIO_WRITE: usize = 328;
    pub const VIDEO_WRITE: usize = 336;
    pub const VIDEO_COMMITTED: usize = 344;
    pub const AUDIO_START: usize = 352;
    pub const VIDEO_SLOTS: usize = 384;
    pub const VIDEO_SLOT_SIZE: usize = 64;
    // 映像の置き場の見出しの中。
    pub const SLOT_SEQ: usize = 0;
    pub const SLOT_TIMESTAMP: usize = 8;
    pub const SLOT_WIDTH: usize = 16;
    pub const SLOT_HEIGHT: usize = 20;
    pub const SLOT_STRIDE: usize = 24;
    pub const SLOT_FORMAT: usize = 28;
    pub const SLOT_ALPHA: usize = 32;
    pub const SLOT_FLAGS: usize = 36;
    // 声のかたまりの中。
    pub const PACKET_SEQ: usize = 0;
    pub const PACKET_TIMESTAMP: usize = 8;
    pub const PACKET_FRAMES: usize = 16;
}

/// 1人ぶんの線の名前（`person.<枠>`）。
pub fn person(slot: u32) -> String {
    format!("person.{slot}")
}

/// 共有メモリの名前。
pub fn object_name(base: &str, channel: &str) -> String {
    format!("Local\\VcollaLink.{base}.{channel}")
}

/// いまの時刻（ナノ秒。OBS の `os_gettime_ns` と同じ物差し）。
pub fn now_ns() -> u64 {
    shm::now_ns()
}

/// 線の種類。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// 映像と声（1人ぶん）。
    Person = 1,
    /// 声だけ。
    Audio = 2,
}

impl Kind {
    fn from_u32(value: u32) -> Option<Self> {
        match value {
            1 => Some(Self::Person),
            2 => Some(Self::Audio),
            _ => None,
        }
    }

    /// 共有メモリ全体の大きさ。
    fn total_len(self) -> usize {
        match self {
            Self::Person => VIDEO_OFFSET + VIDEO_BUFFERS * MAX_VIDEO_BYTES,
            Self::Audio => VIDEO_OFFSET,
        }
    }
}

/// 透過の形。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Alpha {
    /// 色は、透過と掛け合わせていない。
    Straight,
    /// 色を、透過と掛け合わせてある。
    Premultiplied,
}

/// 書き手が渡す絵（青・緑・赤・透過の順）。
#[derive(Debug, Clone, Copy)]
pub struct Picture<'a> {
    pub width: u32,
    pub height: u32,
    /// 1行のバイト数（幅 × 4 以上）。
    pub stride: usize,
    pub pixels: &'a [u8],
    pub alpha: Alpha,
}

/// 読み手が受け取った絵の見出し（中身は、読むときに渡した入れ物に、隙間なく入る）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VideoFrame {
    pub timestamp_ns: u64,
    /// 何も出さない（それまでの絵を消す）なら 0。
    pub width: u32,
    pub height: u32,
    pub alpha: Alpha,
}

impl VideoFrame {
    /// 何も出さない（それまでの絵を消す）知らせか。
    pub fn is_clear(&self) -> bool {
        self.width == 0 || self.height == 0
    }
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum LinkError {
    #[error("ほかのブイコラが、この線を使っています")]
    Busy,
    #[error("違う版の決まりで作られた線があります")]
    Incompatible,
    #[error("共有メモリを用意できませんでした: {0}")]
    System(String),
    #[error("絵が大きすぎます（{width} × {height}。{MAX_WIDTH} × {MAX_HEIGHT} まで）")]
    TooLarge { width: u32, height: u32 },
    #[error("絵の形が正しくありません")]
    BadPicture,
    #[error("この線には映像を書けません")]
    NoVideo,
    #[error("この OS では使えません")]
    Unsupported,
}

/// 共有メモリの中を読み書きする窓。
struct Memory {
    base: *mut u8,
}

impl Memory {
    fn u32(&self, offset: usize) -> &AtomicU32 {
        debug_assert_eq!(offset % 4, 0);
        // SAFETY: 位置は見出しか、割り当て済みの置き場の中で、4 バイトにそろっている。
        unsafe { AtomicU32::from_ptr(self.base.add(offset).cast()) }
    }

    fn u64(&self, offset: usize) -> &AtomicU64 {
        debug_assert_eq!(offset % 8, 0);
        // SAFETY: 位置は見出しか、割り当て済みの置き場の中で、8 バイトにそろっている。
        unsafe { AtomicU64::from_ptr(self.base.add(offset).cast()) }
    }

    fn get32(&self, offset: usize) -> u32 {
        self.u32(offset).load(Ordering::Relaxed)
    }

    fn get64(&self, offset: usize) -> u64 {
        self.u64(offset).load(Ordering::Relaxed)
    }

    fn set32(&self, offset: usize, value: u32) {
        self.u32(offset).store(value, Ordering::Relaxed);
    }

    fn set64(&self, offset: usize, value: u64) {
        self.u64(offset).store(value, Ordering::Relaxed);
    }

    /// 共有メモリの中へ写す。
    ///
    /// # Safety
    /// `offset..offset + bytes.len()` は、割り当て済みの範囲の中であること。
    unsafe fn write(&self, offset: usize, bytes: &[u8]) {
        // SAFETY: 呼ぶ側が範囲を保証する。相手は別のプロセスなので、重ならない。
        unsafe { ptr::copy_nonoverlapping(bytes.as_ptr(), self.base.add(offset), bytes.len()) };
    }

    /// 共有メモリの中から写す。
    ///
    /// # Safety
    /// `offset..offset + out.len()` は、割り当て済みの範囲の中であること。
    unsafe fn read(&self, offset: usize, out: &mut [u8]) {
        // SAFETY: 呼ぶ側が範囲を保証する。
        unsafe { ptr::copy_nonoverlapping(self.base.add(offset), out.as_mut_ptr(), out.len()) };
    }

    fn label(&self) -> Option<String> {
        let before = self.u64(at::LABEL_SEQ).load(Ordering::Acquire);
        if before % 2 == 1 {
            return None;
        }
        let len = (self.get32(at::LABEL_LEN) as usize).min(LABEL_MAX);
        let mut bytes = vec![0u8; len];
        // SAFETY: 名札は見出しの中にある。
        unsafe { self.read(at::LABEL, &mut bytes) };
        fence(Ordering::Acquire);
        if self.get64(at::LABEL_SEQ) != before {
            return None;
        }
        Some(String::from_utf8_lossy(&bytes).into_owned())
    }
}

fn session_number() -> u64 {
    (now_ns() ^ (u64::from(std::process::id()) << 32)) | 1
}

/// 書き手（ふだんはブイコラの側。[`MIC`] の線では OBS プラグインの側）。線1つにつき1つ。手放すと、線を閉じたことを書いてから、共有メモリを離す。
pub struct Writer {
    map: Mapping,
    kind: Kind,
    audio_next: u64,
    video_next: u64,
    /// 映像の置き場1つのうち、割り当て済みの大きさ。
    committed: usize,
}

// SAFETY: 共有メモリの窓は、どのスレッドから触ってもよい（中は不可分な読み書きと、写すだけ）。
unsafe impl Send for Writer {}

impl Writer {
    /// 線を作る（すでにあれば、引き継ぐ）。ほかの生きている書き手がいれば [`LinkError::Busy`]。
    pub fn create(base: &str, channel: &str, kind: Kind) -> Result<Self, LinkError> {
        let total = kind.total_len();
        let map = Mapping::create(&object_name(base, channel), total)?;
        // 見出しと声の置き場は、すぐに使えるようにする（映像の置き場は、使うときに）。
        map.commit(0, VIDEO_OFFSET)?;
        let memory = map.memory();
        let pid = std::process::id();
        if map.existed() && memory.u64(at::MAGIC).load(Ordering::Acquire) == MAGIC {
            if memory.get32(at::VERSION) != VERSION
                || memory.get32(at::KIND) != kind as u32
                || memory.get64(at::TOTAL_LEN) != total as u64
            {
                return Err(LinkError::Incompatible);
            }
            let other = memory.get32(at::WRITER_PID);
            let closed = memory.get32(at::CLOSED) != 0;
            let beat = memory.get64(at::WRITER_BEAT);
            if other != pid && !closed && now_ns().saturating_sub(beat) < WRITER_TIMEOUT_NS {
                return Err(LinkError::Busy);
            }
        }
        // 数え上げ（声のかたまりと映像の番号）は、前の書き手のものを引き継ぐ（読み手が、古いものを
        // 新しいものと取り違えないように、番号を戻さない）。
        let audio_next = memory.u64(at::AUDIO_WRITE).load(Ordering::Acquire);
        let video_next = memory.u64(at::VIDEO_WRITE).load(Ordering::Acquire);
        let committed = memory.u64(at::VIDEO_COMMITTED).load(Ordering::Acquire) as usize;
        memory.set32(at::VERSION, VERSION);
        memory.set32(at::KIND, kind as u32);
        memory.set64(at::TOTAL_LEN, total as u64);
        memory.set32(at::WRITER_PID, pid);
        memory.set64(at::WRITER_BEAT, now_ns());
        memory.set64(at::AUDIO_START, audio_next);
        memory
            .u64(at::SESSION)
            .store(session_number(), Ordering::Release);
        memory.u32(at::CLOSED).store(0, Ordering::Release);
        memory.u64(at::MAGIC).store(MAGIC, Ordering::Release);
        Ok(Self {
            map,
            kind,
            audio_next,
            video_next,
            committed: committed.min(MAX_VIDEO_BYTES),
        })
    }

    fn memory(&self) -> Memory {
        self.map.memory()
    }

    /// 生きていることを知らせる（声や映像を書かないあいだも、1 秒に1回以上呼ぶ）。
    pub fn beat(&self) {
        self.memory().set64(at::WRITER_BEAT, now_ns());
    }

    /// 読み手がいるか（いなければ、声も映像も書かない）。
    pub fn wanted(&self) -> bool {
        let beat = self.memory().get64(at::READER_BEAT);
        beat != 0 && now_ns().saturating_sub(beat) < READER_TIMEOUT_NS
    }

    /// 名札（その枠にいる人の名前など）を書く。長すぎるぶんは切る（文字の途中では切らない）。
    pub fn set_label(&self, label: &str) {
        let mut end = label.len().min(LABEL_MAX);
        while !label.is_char_boundary(end) {
            end -= 1;
        }
        let bytes = &label.as_bytes()[..end];
        let memory = self.memory();
        let seq = memory.get64(at::LABEL_SEQ);
        let writing = seq | 1;
        memory.set64(at::LABEL_SEQ, writing);
        fence(Ordering::Release);
        // SAFETY: 名札は見出しの中にある。
        unsafe { memory.write(at::LABEL, bytes) };
        memory.set32(at::LABEL_LEN, bytes.len() as u32);
        memory
            .u64(at::LABEL_SEQ)
            .store(writing + 1, Ordering::Release);
    }

    /// 声を書く（48 kHz・ステレオ・左右交互、16 bit）。`timestamp_ns` は最初のフレームの時刻。
    /// 読み手がいなければ、何もしない。
    pub fn push_audio_i16(&mut self, timestamp_ns: u64, stereo: &[i16]) {
        self.push_audio_with(timestamp_ns, stereo.len() / AUDIO_CHANNELS, |from, out| {
            for (slot, sample) in out.iter_mut().zip(&stereo[from * AUDIO_CHANNELS..]) {
                *slot = f32::from(*sample) / 32_768.0;
            }
        });
    }

    /// 声を書く（48 kHz・ステレオ・左右交互、浮動小数点）。`timestamp_ns` は最初のフレームの時刻。
    /// 読み手がいなければ、何もしない。
    pub fn push_audio_f32(&mut self, timestamp_ns: u64, stereo: &[f32]) {
        self.push_audio_with(timestamp_ns, stereo.len() / AUDIO_CHANNELS, |from, out| {
            out.copy_from_slice(&stereo[from * AUDIO_CHANNELS..][..out.len()]);
        });
    }

    fn push_audio_with(
        &mut self,
        timestamp_ns: u64,
        frames: usize,
        mut fill: impl FnMut(usize, &mut [f32]),
    ) {
        self.beat();
        if frames == 0 || !self.wanted() {
            return;
        }
        let memory = self.memory();
        let mut done = 0;
        while done < frames {
            let count = (frames - done).min(PACKET_FRAMES);
            let number = self.audio_next;
            let packet = AUDIO_OFFSET + (number % AUDIO_PACKETS as u64) as usize * PACKET_SIZE;
            memory.set64(packet + at::PACKET_SEQ, number * 2 + 1);
            fence(Ordering::Release);
            let timestamp = timestamp_ns + (done as u64 * 1_000_000_000) / u64::from(AUDIO_RATE);
            memory.set64(packet + at::PACKET_TIMESTAMP, timestamp);
            memory.set32(packet + at::PACKET_FRAMES, count as u32);
            // SAFETY: かたまりは声の置き場（割り当て済み）の中で、PACKET_FRAMES ぶんの場所がある。
            let out = unsafe {
                std::slice::from_raw_parts_mut(
                    memory.base.add(packet + PACKET_DATA).cast::<f32>(),
                    count * AUDIO_CHANNELS,
                )
            };
            fill(done, out);
            memory
                .u64(packet + at::PACKET_SEQ)
                .store(number * 2 + 2, Ordering::Release);
            self.audio_next = number + 1;
            memory
                .u64(at::AUDIO_WRITE)
                .store(self.audio_next, Ordering::Release);
            done += count;
        }
    }

    /// 絵を1枚書く。読み手がいなければ、何もしない。
    pub fn push_video(&mut self, timestamp_ns: u64, picture: Picture<'_>) -> Result<(), LinkError> {
        if self.kind != Kind::Person {
            return Err(LinkError::NoVideo);
        }
        let Picture {
            width,
            height,
            stride,
            pixels,
            alpha,
        } = picture;
        if width == 0 || height == 0 {
            return Err(LinkError::BadPicture);
        }
        if width > MAX_WIDTH || height > MAX_HEIGHT {
            return Err(LinkError::TooLarge { width, height });
        }
        let row = width as usize * 4;
        if stride < row || pixels.len() < stride * (height as usize - 1) + row {
            return Err(LinkError::BadPicture);
        }
        self.beat();
        if !self.wanted() {
            return Ok(());
        }
        let bytes = row * height as usize;
        self.ensure_committed(bytes)?;
        let memory = self.memory();
        let number = self.video_next;
        let index = (number % VIDEO_BUFFERS as u64) as usize;
        let slot = at::VIDEO_SLOTS + index * at::VIDEO_SLOT_SIZE;
        let buffer = VIDEO_OFFSET + index * MAX_VIDEO_BYTES;
        memory.set64(slot + at::SLOT_SEQ, number * 2 + 1);
        fence(Ordering::Release);
        for y in 0..height as usize {
            // SAFETY: 置き場は bytes ぶんまで割り当て済み（ensure_committed）。
            unsafe { memory.write(buffer + y * row, &pixels[y * stride..][..row]) };
        }
        memory.set64(slot + at::SLOT_TIMESTAMP, timestamp_ns);
        memory.set32(slot + at::SLOT_WIDTH, width);
        memory.set32(slot + at::SLOT_HEIGHT, height);
        memory.set32(slot + at::SLOT_STRIDE, row as u32);
        memory.set32(slot + at::SLOT_FORMAT, FORMAT_BGRA);
        memory.set32(
            slot + at::SLOT_ALPHA,
            match alpha {
                Alpha::Straight => 0,
                Alpha::Premultiplied => 1,
            },
        );
        memory.set32(slot + at::SLOT_FLAGS, 0);
        self.publish_video(&memory, slot, number);
        Ok(())
    }

    /// 何も出さない（それまでの絵を消す）ことを書く。読み手がいなければ、何もしない。
    pub fn clear_video(&mut self, timestamp_ns: u64) {
        self.beat();
        if self.kind != Kind::Person || !self.wanted() {
            return;
        }
        let memory = self.memory();
        let number = self.video_next;
        let index = (number % VIDEO_BUFFERS as u64) as usize;
        let slot = at::VIDEO_SLOTS + index * at::VIDEO_SLOT_SIZE;
        memory.set64(slot + at::SLOT_SEQ, number * 2 + 1);
        fence(Ordering::Release);
        memory.set64(slot + at::SLOT_TIMESTAMP, timestamp_ns);
        memory.set32(slot + at::SLOT_WIDTH, 0);
        memory.set32(slot + at::SLOT_HEIGHT, 0);
        memory.set32(slot + at::SLOT_STRIDE, 0);
        memory.set32(slot + at::SLOT_FLAGS, FLAG_CLEAR);
        self.publish_video(&memory, slot, number);
    }

    fn publish_video(&mut self, memory: &Memory, slot: usize, number: u64) {
        memory
            .u64(slot + at::SLOT_SEQ)
            .store(number * 2 + 2, Ordering::Release);
        self.video_next = number + 1;
        memory
            .u64(at::VIDEO_WRITE)
            .store(self.video_next, Ordering::Release);
    }

    /// 映像の置き場を、`bytes` ぶんまで使えるようにする（一度割り当てたものは、閉じるまで返さない）。
    fn ensure_committed(&mut self, bytes: usize) -> Result<(), LinkError> {
        if bytes <= self.committed {
            return Ok(());
        }
        // 少しずつ大きくなる絵で何度も割り当て直さないよう、余裕をもって広げる。
        let size = bytes
            .max(self.committed * 2)
            .div_ceil(PAGE)
            .saturating_mul(PAGE)
            .min(MAX_VIDEO_BYTES);
        for index in 0..VIDEO_BUFFERS {
            self.map
                .commit(VIDEO_OFFSET + index * MAX_VIDEO_BYTES, size)?;
        }
        self.committed = size;
        self.memory()
            .u64(at::VIDEO_COMMITTED)
            .store(size as u64, Ordering::Release);
        Ok(())
    }
}

impl Drop for Writer {
    fn drop(&mut self) {
        self.memory().u32(at::CLOSED).store(1, Ordering::Release);
    }
}

/// 読み手（ふだんは OBS プラグインの側。[`MIC`] の線ではブイコラの側）。
pub struct Reader {
    map: Mapping,
    kind: Kind,
    session: u64,
    audio_next: u64,
    /// 最後に受け取った映像の数（書き終えた映像の数で数える）。
    video_seen: u64,
    scratch: Vec<f32>,
}

// SAFETY: Writer と同じ。
unsafe impl Send for Reader {}

impl Reader {
    /// 線を開く。まだない、中身が書き終わっていない、版が違う、のどれかなら `None`。
    pub fn open(base: &str, channel: &str) -> Option<Self> {
        let map = Mapping::open(&object_name(base, channel))?;
        // 書き手が見出しと声の置き場を割り当てる前なら、触らない。
        if map.committed_from(0) < VIDEO_OFFSET {
            return None;
        }
        let memory = map.memory();
        if memory.u64(at::MAGIC).load(Ordering::Acquire) != MAGIC
            || memory.get32(at::VERSION) != VERSION
        {
            return None;
        }
        let kind = Kind::from_u32(memory.get32(at::KIND))?;
        let total = memory.get64(at::TOTAL_LEN);
        if total != kind.total_len() as u64 || map.len() < kind.total_len() {
            return None;
        }
        // 開く前に書かれていたものは読まない。
        let session = memory.u64(at::SESSION).load(Ordering::Acquire);
        let audio_next = memory.u64(at::AUDIO_WRITE).load(Ordering::Acquire);
        Some(Self {
            map,
            kind,
            session,
            audio_next,
            video_seen: 0,
            scratch: vec![0.0; PACKET_FRAMES * AUDIO_CHANNELS],
        })
    }

    fn memory(&self) -> Memory {
        self.map.memory()
    }

    pub fn kind(&self) -> Kind {
        self.kind
    }

    /// 書き手が生きているか（閉じていなくて、印が新しい）。
    pub fn live(&self) -> bool {
        let memory = self.memory();
        memory.u32(at::CLOSED).load(Ordering::Acquire) == 0
            && now_ns().saturating_sub(memory.get64(at::WRITER_BEAT)) < WRITER_TIMEOUT_NS
    }

    /// 書き手の番号（書き手が入れ替わると変わる）。
    pub fn session(&self) -> u64 {
        self.memory().u64(at::SESSION).load(Ordering::Acquire)
    }

    /// 読みたいことを知らせる（読むあいだ、1 秒に1回以上呼ぶ）。
    pub fn beat(&self) {
        self.memory().set64(at::READER_BEAT, now_ns());
    }

    /// 名札。書き換えの途中なら `None`。
    pub fn label(&self) -> Option<String> {
        self.memory().label()
    }

    /// 書き手が入れ替わっていたら、新しい書き手が書き始めたところから読む（前の書き手の残りは読まない）。
    fn follow_writer(&mut self) {
        let memory = self.memory();
        let session = memory.u64(at::SESSION).load(Ordering::Acquire);
        if session != self.session {
            self.session = session;
            self.audio_next = memory.get64(at::AUDIO_START);
            self.video_seen = 0;
        }
    }

    /// 届いている声のかたまりを、古い順に `each(時刻, 左右交互の音)` へ渡す。渡した数を返す。
    /// 読むのが遅れて、書き手に追い越されたかたまりは飛ばす。
    pub fn read_audio(&mut self, mut each: impl FnMut(u64, &[f32])) -> usize {
        self.follow_writer();
        let memory = self.memory();
        let written = memory.u64(at::AUDIO_WRITE).load(Ordering::Acquire);
        if written < self.audio_next {
            self.audio_next = written;
        }
        // 輪の半分より遅れていたら、新しいほうへ飛ぶ。
        if written - self.audio_next > (AUDIO_PACKETS / 2) as u64 {
            self.audio_next = written - (AUDIO_PACKETS / 4) as u64;
        }
        let mut delivered = 0;
        while self.audio_next < written {
            let number = self.audio_next;
            self.audio_next += 1;
            let packet = AUDIO_OFFSET + (number % AUDIO_PACKETS as u64) as usize * PACKET_SIZE;
            let seq = memory.u64(packet + at::PACKET_SEQ).load(Ordering::Acquire);
            if seq != number * 2 + 2 {
                continue;
            }
            let timestamp = memory.get64(packet + at::PACKET_TIMESTAMP);
            let frames = (memory.get32(packet + at::PACKET_FRAMES) as usize).min(PACKET_FRAMES);
            let samples = frames * AUDIO_CHANNELS;
            // SAFETY: かたまりは声の置き場（割り当て済み）の中。
            unsafe {
                memory.read(
                    packet + PACKET_DATA,
                    bytemuck_f32(&mut self.scratch[..samples]),
                )
            };
            fence(Ordering::Acquire);
            if memory.get64(packet + at::PACKET_SEQ) != seq {
                continue;
            }
            each(timestamp, &self.scratch[..samples]);
            delivered += 1;
        }
        delivered
    }

    /// 新しい絵が届いていれば、`out` に写して、その見出しを返す（届いていなければ `None`）。
    /// 何も出さない知らせなら、`out` は空にする。
    pub fn read_video(&mut self, out: &mut Vec<u8>) -> Option<VideoFrame> {
        if self.kind != Kind::Person {
            return None;
        }
        self.follow_writer();
        let memory = self.memory();
        let written = memory.u64(at::VIDEO_WRITE).load(Ordering::Acquire);
        if written == 0 || written == self.video_seen {
            return None;
        }
        let number = written - 1;
        let index = (number % VIDEO_BUFFERS as u64) as usize;
        let slot = at::VIDEO_SLOTS + index * at::VIDEO_SLOT_SIZE;
        let seq = memory.u64(slot + at::SLOT_SEQ).load(Ordering::Acquire);
        if seq != number * 2 + 2 {
            // 書き換えの途中。次に見たときに読む。
            return None;
        }
        let timestamp_ns = memory.get64(slot + at::SLOT_TIMESTAMP);
        let width = memory.get32(slot + at::SLOT_WIDTH);
        let height = memory.get32(slot + at::SLOT_HEIGHT);
        let stride = memory.get32(slot + at::SLOT_STRIDE) as usize;
        let alpha = if memory.get32(slot + at::SLOT_ALPHA) == 1 {
            Alpha::Premultiplied
        } else {
            Alpha::Straight
        };
        let clear = memory.get32(slot + at::SLOT_FLAGS) & FLAG_CLEAR != 0;
        let format = memory.get32(slot + at::SLOT_FORMAT);
        if clear || width == 0 || height == 0 {
            fence(Ordering::Acquire);
            if memory.get64(slot + at::SLOT_SEQ) != seq {
                return None;
            }
            self.video_seen = written;
            out.clear();
            return Some(VideoFrame {
                timestamp_ns,
                width: 0,
                height: 0,
                alpha,
            });
        }
        let row = width as usize * 4;
        let bytes = row * height as usize;
        let committed = memory.u64(at::VIDEO_COMMITTED).load(Ordering::Acquire) as usize;
        if format != FORMAT_BGRA
            || width > MAX_WIDTH
            || height > MAX_HEIGHT
            || stride != row
            || bytes > committed.min(MAX_VIDEO_BYTES)
        {
            // 読めない形。読まずに飛ばす。
            self.video_seen = written;
            return None;
        }
        out.resize(bytes, 0);
        // SAFETY: bytes は、割り当て済みの大きさ（committed）以下。
        unsafe { memory.read(VIDEO_OFFSET + index * MAX_VIDEO_BYTES, out) };
        fence(Ordering::Acquire);
        if memory.get64(slot + at::SLOT_SEQ) != seq {
            return None;
        }
        self.video_seen = written;
        Some(VideoFrame {
            timestamp_ns,
            width,
            height,
            alpha,
        })
    }
}

/// 浮動小数点の並びを、バイトの並びとして見る。
fn bytemuck_f32(samples: &mut [f32]) -> &mut [u8] {
    // SAFETY: f32 は 4 バイトで、どのバイトの並びも f32 として読める。
    unsafe { std::slice::from_raw_parts_mut(samples.as_mut_ptr().cast(), samples.len() * 4) }
}

/// 色を透過と掛け合わせた絵を、ストレートに戻す（その場で）。
pub fn unpremultiply(bgra: &mut [u8]) {
    for pixel in bgra.chunks_exact_mut(4) {
        let alpha = u32::from(pixel[3]);
        match alpha {
            0 => pixel[..3].fill(0),
            255 => {}
            _ => {
                for channel in &mut pixel[..3] {
                    *channel = ((u32::from(*channel) * 255 + alpha / 2) / alpha).min(255) as u8;
                }
            }
        }
    }
}

#[cfg(all(test, windows))]
mod tests;
