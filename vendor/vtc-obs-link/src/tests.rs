// Copyright 2026 Emana Sayaka
// SPDX-License-Identifier: Apache-2.0

use std::sync::atomic::AtomicU32;

use super::*;

/// テストごとに違う頭（同じ PC で動くほかのテストや、本物のアプリとぶつからないように）。
fn base() -> String {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    format!(
        "Vcolla Test {}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    )
}

fn picture(width: u32, height: u32, stride: usize, seed: u8) -> Vec<u8> {
    let mut pixels = vec![0u8; stride * height as usize];
    for y in 0..height as usize {
        for x in 0..width as usize {
            let at = y * stride + x * 4;
            pixels[at] = seed.wrapping_add(x as u8);
            pixels[at + 1] = seed.wrapping_add(y as u8);
            pixels[at + 2] = seed;
            pixels[at + 3] = 255;
        }
    }
    pixels
}

fn packed(pixels: &[u8], width: u32, height: u32, stride: usize) -> Vec<u8> {
    let row = width as usize * 4;
    (0..height as usize)
        .flat_map(|y| pixels[y * stride..][..row].iter().copied())
        .collect()
}

#[test]
fn nothing_is_there_until_a_writer_makes_it() {
    let base = base();
    assert!(Reader::open(&base, &person(1)).is_none());
    let writer = Writer::create(&base, &person(1), Kind::Person).unwrap();
    let reader = Reader::open(&base, &person(1)).unwrap();
    assert_eq!(reader.kind(), Kind::Person);
    assert!(reader.live());
    drop(writer);
    assert!(!reader.live(), "閉じたら、生きていないとわかる");
}

#[test]
fn voice_is_written_only_while_someone_reads() {
    let base = base();
    let mut writer = Writer::create(&base, CALL, Kind::Audio).unwrap();
    let mut reader = Reader::open(&base, CALL).unwrap();
    assert_eq!(reader.kind(), Kind::Audio);
    assert!(!writer.wanted());
    writer.push_audio_i16(now_ns(), &[1000; 960]);
    assert_eq!(
        reader.read_audio(|_, _| panic!("読み手がいないのに書いた")),
        0
    );

    reader.beat();
    assert!(writer.wanted());
    let start = now_ns();
    // 1000 フレーム（480 + 480 + 40 のかたまりになる）。左は増えていく値、右は負の値。
    let stereo: Vec<i16> = (0..1000)
        .flat_map(|frame| [frame as i16, -(frame as i16)])
        .collect();
    writer.push_audio_i16(start, &stereo);
    let mut got = Vec::new();
    let count = reader.read_audio(|timestamp, samples| got.push((timestamp, samples.to_vec())));
    assert_eq!(count, 3);
    let frames: Vec<usize> = got.iter().map(|(_, samples)| samples.len() / 2).collect();
    assert_eq!(frames, [480, 480, 40]);
    assert_eq!(got[0].0, start);
    assert_eq!(got[1].0, start + 10_000_000);
    assert_eq!(got[2].0, start + 20_000_000);
    let all: Vec<f32> = got
        .iter()
        .flat_map(|(_, samples)| samples.clone())
        .collect();
    for (frame, pair) in all.chunks_exact(2).enumerate() {
        assert_eq!(pair[0], frame as f32 / 32_768.0);
        assert_eq!(pair[1], -(frame as f32) / 32_768.0);
    }
    // 読んだものは、二度は渡さない。
    assert_eq!(reader.read_audio(|_, _| panic!("二度渡した")), 0);

    // 浮動小数点でも書ける。
    writer.push_audio_f32(start + 1, &[0.25, -0.5]);
    let mut floats = Vec::new();
    reader.read_audio(|_, samples| floats.extend_from_slice(samples));
    assert_eq!(floats, [0.25, -0.5]);
}

#[test]
fn a_slow_reader_skips_to_recent_voice() {
    let base = base();
    let mut writer = Writer::create(&base, DUET, Kind::Audio).unwrap();
    let mut reader = Reader::open(&base, DUET).unwrap();
    reader.beat();
    // 輪の 1.5 周ぶん書く（それぞれ、何番目のかたまりかを値にしておく）。
    let total = AUDIO_PACKETS * 3 / 2;
    for packet in 0..total {
        writer.push_audio_f32(packet as u64, &[packet as f32; PACKET_FRAMES * 2]);
    }
    let mut seen = Vec::new();
    reader.read_audio(|timestamp, samples| {
        assert_eq!(
            samples[0], timestamp as f32,
            "かたまりの中身と時刻が合っている"
        );
        seen.push(timestamp);
    });
    assert!(!seen.is_empty());
    assert!(seen.len() <= AUDIO_PACKETS / 2);
    assert_eq!(*seen.last().unwrap(), total as u64 - 1, "最新まで読んだ");
    assert!(
        seen.windows(2).all(|pair| pair[1] == pair[0] + 1),
        "抜けなく、順に"
    );
}

#[test]
fn pictures_arrive_whole_and_in_order() {
    let base = base();
    let mut writer = Writer::create(&base, &person(2), Kind::Person).unwrap();
    let mut reader = Reader::open(&base, &person(2)).unwrap();
    let mut out = Vec::new();

    // 読み手がいないあいだは書かない。
    let small = picture(8, 4, 40, 1);
    writer
        .push_video(
            5,
            Picture {
                width: 8,
                height: 4,
                stride: 40,
                pixels: &small,
                alpha: Alpha::Premultiplied,
            },
        )
        .unwrap();
    assert!(reader.read_video(&mut out).is_none());

    reader.beat();
    writer
        .push_video(
            7,
            Picture {
                width: 8,
                height: 4,
                stride: 40,
                pixels: &small,
                alpha: Alpha::Premultiplied,
            },
        )
        .unwrap();
    let frame = reader.read_video(&mut out).unwrap();
    assert_eq!(
        frame,
        VideoFrame {
            timestamp_ns: 7,
            width: 8,
            height: 4,
            alpha: Alpha::Premultiplied,
        }
    );
    assert_eq!(
        out,
        packed(&small, 8, 4, 40),
        "1行の余白を除いて、隙間なく届く"
    );
    assert!(
        reader.read_video(&mut out).is_none(),
        "同じ絵は二度渡さない"
    );

    // 大きな絵（置き場を広げる）も、別の窓からそのまま読める。
    let large = picture(1920, 1080, 1920 * 4, 9);
    writer
        .push_video(
            8,
            Picture {
                width: 1920,
                height: 1080,
                stride: 1920 * 4,
                pixels: &large,
                alpha: Alpha::Straight,
            },
        )
        .unwrap();
    let frame = reader.read_video(&mut out).unwrap();
    assert_eq!(
        (frame.width, frame.height, frame.alpha),
        (1920, 1080, Alpha::Straight)
    );
    assert!(out == large, "大きな絵の中身");

    // 2枚続けて書くと、新しいほうだけを受け取る。
    for (timestamp, seed) in [(10, 20u8), (11, 30u8)] {
        let pixels = picture(4, 4, 16, seed);
        writer
            .push_video(
                timestamp,
                Picture {
                    width: 4,
                    height: 4,
                    stride: 16,
                    pixels: &pixels,
                    alpha: Alpha::Straight,
                },
            )
            .unwrap();
    }
    let frame = reader.read_video(&mut out).unwrap();
    assert_eq!(frame.timestamp_ns, 11);
    assert_eq!(out, picture(4, 4, 16, 30));

    // 消す知らせ。
    writer.clear_video(12);
    let frame = reader.read_video(&mut out).unwrap();
    assert!(frame.is_clear());
    assert_eq!(frame.timestamp_ns, 12);
    assert!(out.is_empty());
}

#[test]
fn bad_pictures_are_refused() {
    let base = base();
    let mut writer = Writer::create(&base, &person(3), Kind::Person).unwrap();
    let pixels = vec![0u8; 64];
    let make = |width, height, stride| Picture {
        width,
        height,
        stride,
        pixels: &pixels,
        alpha: Alpha::Straight,
    };
    assert_eq!(
        writer.push_video(0, make(0, 1, 4)),
        Err(LinkError::BadPicture)
    );
    assert_eq!(
        writer.push_video(0, make(4, 4, 8)),
        Err(LinkError::BadPicture)
    );
    assert_eq!(
        writer.push_video(0, make(8, 4, 32)),
        Err(LinkError::BadPicture)
    );
    assert_eq!(
        writer.push_video(0, make(MAX_WIDTH + 1, 1, 0)),
        Err(LinkError::TooLarge {
            width: MAX_WIDTH + 1,
            height: 1
        })
    );
    let mut audio = Writer::create(&base, CALL, Kind::Audio).unwrap();
    assert_eq!(audio.push_video(0, make(4, 4, 16)), Err(LinkError::NoVideo));
}

#[test]
fn one_writer_per_channel_and_a_new_writer_takes_over() {
    let base = base();
    let first = Writer::create(&base, &person(4), Kind::Person).unwrap();
    // 同じプロセスは、同じ書き手とみなす（アプリの中で作り直すときのため）。違うプロセスの
    // ふりをして、見出しの書き手を書き換える。
    first.memory().set32(at::WRITER_PID, std::process::id() + 1);
    assert_eq!(
        Writer::create(&base, &person(4), Kind::Person).err(),
        Some(LinkError::Busy)
    );
    // 違う種類で作ろうとすると、断る。
    assert_eq!(
        Writer::create(&base, &person(4), Kind::Audio).err(),
        Some(LinkError::Incompatible)
    );

    let mut reader = Reader::open(&base, &person(4)).unwrap();
    reader.beat();
    let before = reader.session();
    drop(first);
    // 閉じたあとは、別の書き手が引き継げる。読み手は、開いたまま、新しい書き手のものを読む。
    let mut second = Writer::create(&base, &person(4), Kind::Person).unwrap();
    assert!(reader.live());
    assert_ne!(reader.session(), before);
    second.push_audio_f32(1, &[0.5, 0.5]);
    let mut got = Vec::new();
    reader.read_audio(|timestamp, samples| got.push((timestamp, samples.to_vec())));
    assert_eq!(got, [(1, vec![0.5, 0.5])]);
}

#[test]
fn labels_are_cut_at_a_character_boundary() {
    let base = base();
    let writer = Writer::create(&base, &person(5), Kind::Person).unwrap();
    let reader = Reader::open(&base, &person(5)).unwrap();
    assert_eq!(reader.label().as_deref(), Some(""));
    writer.set_label("ゲスト");
    assert_eq!(reader.label().as_deref(), Some("ゲスト"));
    let long = "あ".repeat(100);
    writer.set_label(&long);
    let label = reader.label().unwrap();
    assert_eq!(
        label,
        "あ".repeat(85),
        "256 バイトに収まる、文字の切れ目まで"
    );
}

#[test]
fn premultiplied_colors_are_restored() {
    let mut pixels = [
        100, 50, 0, 255, // 不透明はそのまま
        0, 0, 0, 0, // 透明は黒
        64, 32, 16, 128, // 半分
        200, 200, 200, 100, // 透過より明るい（壊れた値）は 255 で止める
    ];
    unpremultiply(&mut pixels);
    assert_eq!(
        pixels,
        [
            100, 50, 0, 255, 0, 0, 0, 0, 128, 64, 32, 128, 255, 255, 255, 100
        ]
    );
}

#[test]
fn the_clock_moves_with_the_system_clock() {
    let start = now_ns();
    let instant = std::time::Instant::now();
    std::thread::sleep(std::time::Duration::from_millis(30));
    let elapsed = now_ns() - start;
    let expected = instant.elapsed().as_nanos() as u64;
    assert!(
        elapsed.abs_diff(expected) < 5_000_000,
        "{elapsed} と {expected}"
    );
}
