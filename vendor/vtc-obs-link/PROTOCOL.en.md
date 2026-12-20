[日本語](PROTOCOL.md)

# Vcolla OBS plugin handoff protocol (version 1)

> This is an English translation. The original is the Japanese document, [PROTOCOL.md](PROTOCOL.md).

The Vcolla OBS plugin (`vcolla-obs`) is a program that only receives timestamped audio and video
from **shared memory** on the same PC and outputs them to OBS. The side that writes to the shared
memory (the **writer**) doesn't have to be Vcolla. If you write by the rules in this document, any
app can output audio and video with transparency to the plugin's sources.

- In Rust, you can use the crate `vtc-obs-link` (this folder), which implements this protocol as
  is. An example that sends without Vcolla is [`examples/obs_link_send.rs`](examples/obs_link_send.rs)
  (see "Example" below)
- In other languages, implement it from this document. All you need is Windows shared memory and
  atomic 8-byte reads and writes
- This document and `vtc-obs-link` are licensed under the Apache License 2.0 (full text in
  [LICENSE](LICENSE))
- Windows only

## Overview

The writer creates one named shared memory for each unit it passes (a **link**). Each source of
the plugin reads the link with a fixed name.

| Link name | Type | Contents | Read by |
| --- | --- | --- | --- |
| `person.1` to `person.16` | 1 (video and audio) | One person's video and voice | "Vcolla Participant" (ブイコラ 参加者). The number chosen in its "Slot" property is the number in `person.<number>` |
| `duet` | 2 (audio only) | Audio | "Vcolla Duet" (ブイコラ デュエット) |
| `call` | 2 (audio only) | Audio | "Vcolla Call Audio" (ブイコラ 通話全体) |
| `mic` | 2 (audio only) | Voice sent in place of Vcolla's microphone | Vcolla (see "Reverse link" below) |

The writer decides what a link's contents mean (whose voice, what audio). The source names and
descriptions are written for Vcolla, but the plugin doesn't distinguish between contents.

### Reverse link (`mic`)

Only `mic` goes the other way: **Vcolla is the reader**. The plugin's "Send to Vcolla" filter is
the writer, and writes the audio of the source it's added to (as processed by the filters up to
it). The VST3 plugin "Vcolla Send", inserted in a DAW, likewise writes the audio of the track it's
inserted on. Vcolla writes the reader heartbeat only while "From OBS / VST (Vcolla plugin)" is
selected for "Microphone", and sends the voice it receives to the others in place of the mic
audio.

The layout and steps are the same as for the other links (read this document with "writer" and
"reader" swapped). The writer doesn't have to be the plugin's filter: any app that writes by this
protocol can feed a voice into Vcolla's microphone.

- Write the voice as 48 kHz stereo. Vcolla sends it as mono (left and right mixed) if "Send
  quality" is "Voice", or as stereo if it's "Singing & music"
- Use the time the voice was captured as its timestamp (Vcolla uses it to log how long the voice
  took to arrive)
- There's only one writer. If one OBS has two "Send to Vcolla" filters, the plugin lets only the
  one that started sending first write, and when that one stops for 1 second, the other takes
  over (the same goes for "Vcolla Send" within one DAW). When different apps (such as OBS and a
  DAW) try to write at the same time, the one that comes later can't write

### Shared memory names

```
Local\VcollaLink.<base>.<link name>
```

- `<base>` is `Vcolla`. If the environment variable `VTC_LINK_BASE` is set, the plugin uses its
  value as the base (for testing)
- Example: the link for slot 3 is `Local\VcollaLink.Vcolla.person.3`
- Because of `Local\`, run the writer and OBS in the same Windows session (usually the same user)

### Sizes

| Type | Total shared memory size |
| --- | --- |
| 1 (video and audio) | 66,813,952 bytes (header and audio area 458,752 + video buffer 33,177,600 × 2) |
| 2 (audio only) | 458,752 bytes (header and audio area) |

## Layout

All numbers are little-endian. Offsets are in bytes from the start of the shared memory.

| Offset | Size | Contents |
| --- | --- | --- |
| 0 | 4,096 | Header |
| 4,096 | 4,096 × 100 | Audio area (a ring of 100 4 KiB packets; 1 second's worth) |
| 458,752 | 33,177,600 | Video buffer 0 (type 1 only) |
| 33,636,352 | 33,177,600 | Video buffer 1 (type 1 only) |

Each video buffer is 3840 × 2160 × 4 bytes (the maximum video size).

### Header

| Offset | Type | Contents |
| --- | --- | --- |
| 0 | u64 | Magic. The 8 ASCII characters `VTCLINK1`, laid out as is. Write it last, after all the other values |
| 8 | u32 | Protocol version. Currently `1` |
| 12 | u32 | Link type. `1` = video and audio, `2` = audio only |
| 16 | u32 | Writer process ID |
| 20 | u32 | Closed. `1` once closed (the writer writes it when it finishes) |
| 24 | u64 | Writer session number (session). Each time the writer changes, set it to a nonzero value different from before |
| 32 | u64 | Writer heartbeat (timestamp). Rewrite it at least once a second while alive |
| 40 | u64 | Reader heartbeat (timestamp). Written by the plugin. 0 if there's no reader |
| 48 | u64 | Total size of the shared memory (see "Sizes" above) |
| 56 | u64 | Label version (odd while the label is being written) |
| 64 | u32 | Label length (in bytes, up to 256) |
| 68 | 256 bytes | Label (UTF-8). Shown in the plugin's "Slot" choices as `Slot 3 — <label>` (`枠 3 — <label>` in Japanese OBS) |
| 328 | u64 | Number of audio packets written |
| 336 | u64 | Number of video frames written |
| 344 | u64 | How much of each video buffer has been made usable (memory committed), in bytes |
| 352 | u64 | Number of audio packets at the time the current writer started writing |
| 384 | 64 × 2 | Header for each video buffer (below). Buffer 0 at 384, buffer 1 at 448 |

Leave every offset not listed here at 0.

### Video buffer header (64 bytes)

| Offset | Type | Contents |
| --- | --- | --- |
| 0 | u64 | Version. Odd while writing. `2n + 2` after video frame n is written |
| 8 | u64 | Timestamp (see "Timestamps" below) |
| 16 | u32 | Width (1 to 3840; 0 for a "show nothing" notice) |
| 20 | u32 | Height (1 to 2160; 0 for a "show nothing" notice) |
| 24 | u32 | Bytes per row. **Exactly width × 4** (no padding) |
| 28 | u32 | Pixel format. `1` = blue, green, red and alpha, 8 bits each, in that order (BGRA) |
| 32 | u32 | Alpha mode. `0` = straight, `1` = colors multiplied by alpha (premultiplied) |
| 36 | u32 | Flags. `1` = show nothing (clear the previous picture) |

The picture data starts at the beginning of its buffer, rows from top to bottom, with no gaps.
Colors are full range (0–255).

### Audio packet (4,096 bytes)

Packet number n goes at `4,096 + 4,096 × (n mod 100)`.

| Offset | Type | Contents |
| --- | --- | --- |
| 0 | u64 | Version. Odd while writing. `2n + 2` after packet n is written |
| 8 | u64 | Timestamp of the first frame |
| 16 | u32 | Frame count (1 to 480; 480 frames are 10 milliseconds) |
| 32 | f32 × 2 × frame count | 48 kHz stereo audio. 32-bit floats (-1.0 to 1.0) in the order left, right, left, right… |

## Timestamps

Timestamps are in nanoseconds: the value of Windows `QueryPerformanceCounter` multiplied by
`10^9 ÷ QueryPerformanceFrequency`, rounded down. This is the same clock as OBS's
`os_gettime_ns`, so the plugin passes timestamps to OBS as they are.

- For video, use the time you want the picture shown. Usually the moment you write it
- For audio, use the time you want the packet's first frame played. Advance continuous audio
  without gaps: the previous packet's timestamp + frame count ÷ 48,000 seconds, and so on (a big
  jump makes the audio cut out while OBS resyncs)
- OBS aligns the video and audio of the same link by these timestamps

## Writer steps

The order in which you write values matters. Where it says "release", make sure the value becomes
visible only after all earlier writes are visible to the other side (in C++, an atomic write with
`std::memory_order_release`, or a release fence before the write). Read and write 8-byte values
atomically.

### 1. Create the link

1. Create it with `CreateFileMappingW(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE | SEC_RESERVE, size, name)`,
   and map all of it with `MapViewOfFile(..., FILE_MAP_ALL_ACCESS, 0, 0, size)`
2. Make the header and audio area (the first 458,752 bytes) usable with
   `VirtualAlloc(start, 458752, MEM_COMMIT, PAGE_READWRITE)`. Commit the video buffers before you
   use them, only as much as you use (see "Write video" below). You may also skip `SEC_RESERVE`
   and commit everything from the start (in that case, write 33,177,600 to 344)
3. If shared memory with the same name already exists and its magic (0) is `VTCLINK1`:
   - If its version (8), type (12) or size (48) differs from yours, you can't use it (a writer
     for a different version is there)
   - If the writer process ID (16) isn't yours, closed (20) is 0, and the writer heartbeat (32)
     is within 3 seconds of now, another writer is using it. Don't take it over; use a different
     link
   - Otherwise, take it over. Keep the counters (328, 336) and the committed size (344) **as they
     are, and never make them smaller** (so the reader doesn't mistake old contents for new ones)
4. Write version (8) = 1, type (12), size (48), your process ID (16), writer heartbeat (32) = the
   current time, and the starting audio packet count (352) = the current audio packet count (328)
5. Write the writer session number (24) as a nonzero value different from before (release).
   Vcolla uses `(time xor (process ID << 32)) or 1`
6. Write closed (20) = 0 (release)
7. Finally, write magic (0) = `VTCLINK1` (release)

### 2. Show that you're alive

While alive, set the writer heartbeat (32) to the current time at least once a second. If it
isn't updated for 3 seconds, the plugin treats the writer as gone, clears the picture, and waits
for the link to be reopened.

### 3. Write only while there's a reader

Write audio and video only while the reader heartbeat (40) is nonzero and within 1.5 seconds of
now. The plugin writes this heartbeat only while the source is visible in some scene. Writing when
there's no reader doesn't break anything, but it's wasted work.

### 4. Write the label (any time)

1. Make the label version (56) odd (current value or 1)
2. Release fence
3. Write the label (from 68; up to 256 bytes, without cutting a character in the middle) and its
   length (64)
4. Set the label version (56) to the value from step 1 + 1 (even) (release)

### 5. Write audio

The packet number n is the value of the audio packet count (328).

1. Set packet n's version to `2n + 1`
2. Release fence
3. Write the timestamp, frame count and audio
4. Set packet n's version to `2n + 2` (release)
5. Set the audio packet count (328) to `n + 1` (release)

Split audio longer than 480 frames into 480-frame pieces and write them one after another.

### 6. Write video (type 1)

The frame number n is the value of the video frame count (336). Use buffer `n mod 2`.

1. If the picture size (width × height × 4) is larger than the committed size (344), first commit
   both buffers up to that size with `VirtualAlloc(..., MEM_COMMIT, ...)`, then update 344
   (release). Once memory is committed, keep it committed until you close
2. Set the version in that buffer's header to `2n + 1`
3. Release fence
4. Copy the picture into that buffer, and write the header's timestamp, width, height, bytes per
   row, pixel format (1), alpha mode and flags (0)
5. Set the header's version to `2n + 2` (release)
6. Set the video frame count (336) to `n + 1` (release)

To **show nothing** (clear the previous picture), don't copy a picture. Follow the same steps
with width, height and bytes per row set to 0, and flags set to 1.

### 7. Close

Set closed (20) to 1 (release). The shared memory is deleted when both the writer and the reader
have closed it. If the writer crashes and can't write this, the plugin still treats the writer as
gone once the writer heartbeat is 3 seconds old.

## What the plugin (reader) does

For reference when you build a writer.

- It tries to open the link every 0.5 seconds, and reads only when the magic, version, type and
  size are correct and the writer is alive
- While the source is visible, it writes the reader heartbeat (40) every few milliseconds
- It doesn't read audio written before it opened the link. When the writer session number (24)
  changes, it clears the previous picture and reads again from the starting audio packet count
  (352)
- It reads audio packets oldest first. It skips packets whose version isn't `2n + 2`, and packets
  whose version changed while it was reading them. If it falls more than 50 packets behind, it
  jumps ahead to 25 packets before the newest
- For video, it reads only the newest frame. If the colors are premultiplied by alpha, it converts
  them back to straight before passing them to OBS. It doesn't read frames whose bytes per row
  isn't width × 4, or that exceed the committed size

## Example

An example that sends a test picture and sound to the plugin without Vcolla
([`examples/obs_link_send.rs`](examples/obs_link_send.rs)). With Rust 1.93 or later, in this folder
(`crates/vtc-obs-link` in the repository, `source/crates/vtc-obs-link` in the plugin's
distribution), run:

```powershell
cargo run --example obs_link_send -- 9
```

After `9`, you can add the number of seconds to send (default: until Ctrl+C) and the name base
(default: `Vcolla`).

In OBS, add "Vcolla Participant" and set its slot to 9. It shows a circle moving on a transparent
background and plays a short beep every second (with `duet` or `call` instead of `9`, you get
audio only). When you stop it with Ctrl+C, the picture disappears from OBS in about 3 seconds.

If another writer, such as Vcolla, is using the same link, you can't send (choose a different
slot number).

## Versions

When you change the layout or meanings, increase the protocol version (8). The plugin doesn't read
links whose version differs from its own.
