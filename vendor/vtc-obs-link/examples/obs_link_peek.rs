// Copyright 2026 Emana Sayaka
// SPDX-License-Identifier: Apache-2.0

//! OBS プラグインの代わりに、線を1本だけ読む（確かめるための道具。`scripts/e2e-desktop.mjs` が使う）。
//!
//! 使い方: `obs_link_peek <名前の頭> <線> <秒>`
//! - 線は `call`（通話全体）、`duet`（デュエット）、枠の番号（`1` など。その人の線）。
//!
//! 読みたい印を出しながら `秒` のあいだ読み、わかったことを JSON 1行で出す。音は鳴らさず、
//! 絵も表に出さない（数えるだけ）。

use std::time::{Duration, Instant};

use vtc_obs_link::{self as link, Reader};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let [_, base, channel, seconds] = args.as_slice() else {
        eprintln!("使い方: obs_link_peek <名前の頭> <線（call・duet・枠の番号）> <秒>");
        std::process::exit(2);
    };
    let channel = match channel.parse::<u32>() {
        Ok(slot) => link::person(slot),
        Err(_) => channel.clone(),
    };
    let seconds: f64 = seconds.parse().unwrap_or(2.0);

    let Some(mut reader) = Reader::open(base, &channel) else {
        println!("{{\"open\":false}}");
        return;
    };
    let label = reader.label();
    let until = Instant::now() + Duration::from_secs_f64(seconds);
    let mut pixels = Vec::new();
    let (mut frames, mut clears, mut width, mut height) = (0u32, 0u32, 0u32, 0u32);
    let mut opaque = 0usize;
    let (mut samples, mut loudest) = (0usize, 0.0f32);
    while Instant::now() < until {
        reader.beat();
        reader.read_audio(|_, chunk| {
            samples += chunk.len();
            loudest = chunk.iter().fold(loudest, |most, s| most.max(s.abs()));
        });
        if let Some(frame) = reader.read_video(&mut pixels) {
            if frame.is_clear() {
                clears += 1;
            } else {
                frames += 1;
                width = frame.width;
                height = frame.height;
                opaque = pixels.chunks_exact(4).filter(|px| px[3] == 255).count();
            }
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    println!(
        "{{\"open\":true,\"live\":{},\"label\":{},\"frames\":{frames},\"clears\":{clears},\"width\":{width},\"height\":{height},\"opaque\":{opaque},\"samples\":{samples},\"loudest\":{loudest}}}",
        reader.live(),
        label
            .as_deref()
            .map_or_else(|| "null".to_owned(), json_string),
    );
}

/// JSON の文字列にする。
fn json_string(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}
