//! LRC parsing, track keys, and timeline projection.

use super::model::{LyricLine, LyricsState, MediaTrack};

impl MediaTrack {
    pub fn needs_video_match(&self) -> bool {
        if self.simulated {
            return false;
        }
        let app = format!("{} {}", self.source_app, self.session_id).to_ascii_lowercase();
        [
            "youtube",
            "chrome",
            "chromium",
            "msedge",
            "microsoftedge",
            "firefox",
            "brave",
            "opera",
            "vivaldi",
            "browser",
            "waterfox",
            "arc.exe",
        ]
        .iter()
        .any(|s| app.contains(s))
            || self.source_app.eq_ignore_ascii_case("edge")
    }
    pub fn lyric_key(&self) -> String {
        let key = make_track_key(&self.session_id, &self.title, &self.artist);
        if self.needs_video_match() {
            format!("{key}|video:{}", self.duration_sec)
        } else {
            key
        }
    }
}

pub fn make_track_key(session_id: &str, title: &str, artist: &str) -> String {
    format!(
        "{}:{}|{}:{}|{}:{}",
        session_id.len(),
        session_id,
        title.len(),
        title,
        artist.len(),
        artist
    )
}

/// Project playback position in milliseconds from the stored anchor.
/// Non-playing tracks return their stored position (clamped to duration when known).
/// Playing tracks without a reported duration (common on Spotify Desktop SMTC)
/// still advance from their monotonic anchor so synced lyrics stay live.
pub fn project_position_ms(track: &MediaTrack, now_mono_ms: u64) -> u64 {
    if !track.playing || (track.anchor_mono_ms == 0 && track.duration_sec == 0) {
        let pos = if track.duration_sec > 0 {
            track.position_sec.min(track.duration_sec)
        } else {
            track.position_sec
        };
        let ms = pos as u64 * 1000 + track.anchor_fraction_ms as u64;
        return if track.duration_sec > 0 {
            ms.min(track.duration_sec as u64 * 1000)
        } else {
            ms
        };
    }
    let elapsed_ms = now_mono_ms.saturating_sub(track.anchor_mono_ms);
    let base_ms =
        track.anchor_position_sec as u64 * 1000 + track.anchor_fraction_ms as u64 + elapsed_ms;
    if track.duration_sec > 0 {
        let dur_ms = track.duration_sec as u64 * 1000;
        base_ms.min(dur_ms)
    } else {
        base_ms
    }
}

pub fn project_position_sec(track: &MediaTrack, now_mono_ms: u64) -> u32 {
    (project_position_ms(track, now_mono_ms) / 1000) as u32
}

/// Index of the last lyric line whose timestamp is <= `pos_ms`, or -1 before
/// the first line / when there are no lines.
pub fn active_lyric_index(lyrics: &LyricsState, pos_ms: u64) -> i32 {
    if lyrics.lines.is_empty() {
        return -1;
    }
    let mut idx = -1i32;
    for (i, line) in lyrics.lines.iter().enumerate() {
        if line.time_ms as u64 <= pos_ms {
            idx = i as i32;
        } else {
            break;
        }
    }
    idx
}

/// Parse LRC text: supports multiple `[mm:ss.xx]` / `[mm:ss:xx]` tags per
/// line, trims trailing whitespace, maps an empty lyric body to `♪`, and
/// stable-sorts by timestamp.
pub fn parse_lrc_text(raw: &str) -> Vec<LyricLine> {
    let mut lines: Vec<LyricLine> = Vec::new();
    for raw_line in raw.split('\n') {
        let bytes_all = raw_line.as_bytes();
        let mut end = bytes_all.len();
        while end > 0 && (bytes_all[end - 1] == b'\r' || bytes_all[end - 1] == b' ') {
            end -= 1;
        }
        let line = &raw_line[..end];
        let bytes = line.as_bytes();
        let mut stamps: Vec<u32> = Vec::new();
        let mut cur = 0usize;
        while cur < bytes.len() && bytes[cur] == b'[' {
            let close_rel = match bytes[cur + 1..].iter().position(|&b| b == b']') {
                Some(p) => p,
                None => break,
            };
            let close = cur + 1 + close_rel;
            let tag = &line[cur + 1..close];
            let colon = match tag.find(':') {
                Some(c) => c,
                None => break,
            };
            if !(colon > 0 && tag.as_bytes()[0].is_ascii_digit()) {
                break;
            }
            let mut min_v: u32 = 0;
            let mut ok_min = true;
            for ch in tag[..colon].bytes() {
                if !ch.is_ascii_digit() {
                    ok_min = false;
                    break;
                }
                min_v = min_v.wrapping_mul(10).wrapping_add((ch - b'0') as u32);
            }
            if !(ok_min && colon + 1 < tag.len()) {
                break;
            }
            let sec_part = &tag[colon + 1..];
            let dot = sec_part.find(['.', ':']);
            let sec_whole = match dot {
                Some(d) => &sec_part[..d],
                None => sec_part,
            };
            let mut sec_v: u32 = 0;
            let mut ok_sec = !sec_whole.is_empty();
            for ch in sec_whole.bytes() {
                if !ch.is_ascii_digit() {
                    ok_sec = false;
                    break;
                }
                sec_v = sec_v.wrapping_mul(10).wrapping_add((ch - b'0') as u32);
            }
            let mut ms_v: u32 = 0;
            if ok_sec {
                if let Some(d) = dot {
                    if d + 1 < sec_part.len() {
                        let frac = &sec_part[d + 1..];
                        let mut scale: u32 = 100;
                        for ch in frac.bytes() {
                            if scale < 1 {
                                break;
                            }
                            if !ch.is_ascii_digit() {
                                break;
                            }
                            ms_v += (ch - b'0') as u32 * scale;
                            scale /= 10;
                        }
                    }
                }
            }
            if ok_sec {
                stamps.push(
                    min_v
                        .wrapping_mul(60_000)
                        .wrapping_add(sec_v.wrapping_mul(1000))
                        .wrapping_add(ms_v),
                );
                cur = close + 1;
                continue;
            }
            break;
        }
        if stamps.is_empty() {
            continue;
        }
        let lyric_raw = if cur < line.len() { &line[cur..] } else { "" };
        let lyric = lyric_raw.trim_start_matches(' ');
        let text = if lyric.is_empty() {
            "\u{266A}".to_string()
        } else {
            lyric.to_string()
        };
        for ts in stamps {
            lines.push(LyricLine {
                time_ms: ts,
                text: text.clone(),
            });
        }
    }
    lines.sort_by_key(|l| l.time_ms);
    lines
}

/// Offline demo lyrics for the built-in simulated playlist.
pub fn simulated_lyrics_for(title: &str) -> Vec<LyricLine> {
    if title == "Pasang" {
        return vec![
            LyricLine {
                time_ms: 0,
                text: "Ombak tenang menyentuh tepian pagi".into(),
            },
            LyricLine {
                time_ms: 68_000,
                text: "Angin membawa nada dari pelabuhan".into(),
            },
            LyricLine {
                time_ms: 75_000,
                text: "Menyapa langkah di bawah langit biru".into(),
            },
            LyricLine {
                time_ms: 84_000,
                text: "Pasang surut waktu terus berputar".into(),
            },
            LyricLine {
                time_ms: 95_000,
                text: "Tetap tenang dalam irama malam".into(),
            },
        ];
    }
    vec![
        LyricLine {
            time_ms: 0,
            text: "Senja turun di ujung dermaga".into(),
        },
        LyricLine {
            time_ms: 42_000,
            text: "Lampu kapal menyala satu per satu".into(),
        },
        LyricLine {
            time_ms: 52_000,
            text: "Nada hangat mengalir pelan di udara".into(),
        },
    ]
}
