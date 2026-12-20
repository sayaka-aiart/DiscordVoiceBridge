// Copyright 2026 Emana Sayaka
// SPDX-License-Identifier: Apache-2.0

//! ブイコラを使わずに、OBS プラグインへ試しの絵と音を送る見本（決まりは PROTOCOL.md）。
//! ほかのアプリから送るときの、いちばん短い書き手。
//!
//! 使い方（このフォルダー、crates/vtc-obs-link で）:
//!
//! ```text
//! cargo run --example obs_link_send -- [線] [秒] [名前の頭]
//! ```
//!
//! - 線: 枠の番号（`1`〜`16`。既定は `9`）、`duet`、`call`、`mic`
//! - 秒: 送る長さ。既定は `0`（Ctrl+C で止めるまで）
//! - 名前の頭: 既定は `Vcolla`（プラグインが読む名前）
//!
//! OBS で「ブイコラ 参加者」の枠を、ここで選んだ番号にすると、透過した背景の上で丸が動く絵と、
//! 1 秒ごとの短い音が出る。`duet`・`call` では音だけ。
//!
//! `mic` は向きが逆の線で、OBS ではなくブイコラが読む（OBS プラグインのフィルター「ブイコラへ送る」の
//! 代わり）。ブイコラの「音」のページで、マイクに「OBS・VST から」を選ぶと、1 秒ごとの短い音が、自分の声として
//! 相手に届く。

use std::time::Duration;

use vtc_obs_link::{self as link, Alpha, Kind, LinkError, Picture, Writer};

/// 絵の大きさ。
const SIZE: u32 = 480;
/// 絵を送る間隔（30 コマ毎秒）。
const FRAME_NS: u64 = 1_000_000_000 / 30;
/// 1 秒ごとに鳴らす音の長さ（秒）と高さ（Hz）と大きさ。
const BEEP_SECONDS: f64 = 0.12;
const BEEP_HZ: f64 = 880.0;
const BEEP_GAIN: f64 = 0.2;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let line = args.first().map_or("9", String::as_str);
    let seconds: f64 = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(0.0);
    let base = args.get(2).map_or(link::DEFAULT_BASE, String::as_str);

    let (channel, kind) = match line.parse::<u32>() {
        Ok(slot) if (1..=link::MAX_SLOT).contains(&slot) => (link::person(slot), Kind::Person),
        Ok(_) => fail(&format!("枠の番号は 1〜{} です", link::MAX_SLOT)),
        Err(_) if [link::DUET, link::CALL, link::MIC].contains(&line) => {
            (line.to_owned(), Kind::Audio)
        }
        Err(_) => fail("線は、枠の番号（1〜16）か duet か call か mic です"),
    };

    let mut writer = match Writer::create(base, &channel, kind) {
        Ok(writer) => writer,
        Err(LinkError::Busy) => fail(&format!(
            "{channel} は、ほかの書き手（ブイコラや、OBS のフィルター「ブイコラへ送る」、DAW の「Vcolla Send」など）が使っています。別の線を選んでください"
        )),
        Err(err) => fail(&format!("{channel} を作れませんでした: {err}")),
    };
    // プラグインの「枠」の選択肢に出る名前。
    writer.set_label("見本（ブイコラなし）");
    println!(
        "送っています: {}（{}）{}",
        link::object_name(base, &channel),
        if kind == Kind::Person {
            "絵と音"
        } else {
            "音だけ"
        },
        if seconds > 0.0 {
            format!("。{seconds} 秒で止めます")
        } else {
            "。Ctrl+C で止めます".to_owned()
        },
    );

    let start = link::now_ns();
    let end = (seconds > 0.0).then(|| start + (seconds * 1e9) as u64);
    let mut frames_done: u64 = 0; // 作り終えた音のフレーム数（時刻はここから決める）
    let mut next_picture = start;
    let mut pixels = vec![0u8; (SIZE * SIZE * 4) as usize];
    let mut sound = vec![0f32; link::PACKET_FRAMES * link::AUDIO_CHANNELS];
    let mut wanted = None;

    loop {
        let now = link::now_ns();
        if end.is_some_and(|end| now >= end) {
            break;
        }
        writer.beat();

        // 読み手（表示されている OBS のソース）がいるかを、変わったときだけ知らせる。
        let now_wanted = writer.wanted();
        if wanted != Some(now_wanted) {
            wanted = Some(now_wanted);
            println!(
                "{}",
                match (now_wanted, channel == link::MIC) {
                    (true, false) => "OBS が読んでいます",
                    (false, false) => "読み手がいません（OBS でソースが表示されていない）",
                    (true, true) => "ブイコラが読んでいます",
                    (false, true) =>
                        "読み手がいません（ブイコラのマイクで「OBS・VST から」が選ばれていない）",
                }
            );
        }

        // 音: いまの時刻までのぶんを、10 ms ずつ。時刻は、始めた時刻 ＋ フレーム数 ÷ 48,000 秒で、
        // 途切れなく進める（読み手がいなくても進める。いないあいだ、push は何もしない）。
        let due = (now - start) * u64::from(link::AUDIO_RATE) / 1_000_000_000;
        while frames_done + link::PACKET_FRAMES as u64 <= due {
            fill_beep(&mut sound, frames_done);
            let timestamp = start + frames_done * 1_000_000_000 / u64::from(link::AUDIO_RATE);
            writer.push_audio_f32(timestamp, &sound);
            frames_done += link::PACKET_FRAMES as u64;
        }

        // 絵: 30 コマ毎秒。その絵を出したい時刻（いま）をつける。
        if kind == Kind::Person && now >= next_picture {
            draw(&mut pixels, (now - start) as f64 / 1e9);
            let picture = Picture {
                width: SIZE,
                height: SIZE,
                stride: (SIZE * 4) as usize,
                pixels: &pixels,
                alpha: Alpha::Straight,
            };
            if let Err(err) = writer.push_video(now, picture) {
                fail(&format!("絵を送れませんでした: {err}"));
            }
            next_picture = (next_picture + FRAME_NS).max(now);
        }

        std::thread::sleep(Duration::from_millis(2));
    }
    // writer を手放すと、線を閉じたことが書かれ、プラグインはすぐに絵を消す。
    drop(writer);
    println!("止めました");
}

/// 1 秒ごとに鳴る短い音（左右同じ）。`first` は、このかたまりの最初のフレームの番号。
fn fill_beep(out: &mut [f32], first: u64) {
    let rate = f64::from(link::AUDIO_RATE);
    for (i, pair) in out.chunks_exact_mut(link::AUDIO_CHANNELS).enumerate() {
        let t = (first + i as u64) as f64 / rate;
        let within = t.fract();
        let value = if within < BEEP_SECONDS {
            // 始めと終わりを 5 ms かけてなめらかにする（ぷつっと鳴らないように）。
            let edge = (within / 0.005)
                .min((BEEP_SECONDS - within) / 0.005)
                .min(1.0);
            (t * BEEP_HZ * std::f64::consts::TAU).sin() * BEEP_GAIN * edge
        } else {
            0.0
        };
        pair.fill(value as f32);
    }
}

/// 透過した背景の上で、色の変わる丸が円を描いて動く絵（青・緑・赤・透過、ストレート）。
fn draw(pixels: &mut [u8], t: f64) {
    let size = f64::from(SIZE);
    let (cx, cy) = (
        size / 2.0 + (t * 1.6).cos() * 90.0,
        size / 2.0 + (t * 1.6).sin() * 90.0,
    );
    let radius = 110.0;
    let (r, g, b) = hue((t * 0.15).fract());
    for y in 0..SIZE {
        for x in 0..SIZE {
            let distance =
                ((f64::from(x) + 0.5 - cx).powi(2) + (f64::from(y) + 0.5 - cy).powi(2)).sqrt();
            // 丸の中は不透明、まわりの 40 px は薄い光（半透明）、その外は透明。
            let alpha = if distance <= radius {
                1.0
            } else {
                (0.35 * (1.0 - (distance - radius) / 40.0)).max(0.0)
            };
            let o = ((y * SIZE + x) * 4) as usize;
            pixels[o] = (b * 255.0) as u8;
            pixels[o + 1] = (g * 255.0) as u8;
            pixels[o + 2] = (r * 255.0) as u8;
            pixels[o + 3] = (alpha * 255.0).round() as u8;
        }
    }
}

/// 色相（0〜1）から、明るめの色（赤・緑・青、0〜1）。
fn hue(h: f64) -> (f64, f64, f64) {
    let channel = |offset: f64| {
        let k = (h * 6.0 + offset) % 6.0;
        1.0 - 0.6 * (k.min(4.0 - k).clamp(0.0, 1.0))
    };
    (channel(5.0), channel(3.0), channel(1.0))
}

fn fail(message: &str) -> ! {
    eprintln!("{message}");
    std::process::exit(1);
}
