//! Supercuts: moments picked by kind out of one recording or out of every match in a date range,
//! cut and joined into one video (see `ffmpeg::render_parts`).
//!
//! Kinds are event kinds, except that kills come in tiers: "kill" is a single kill and
//! "double" ... "penta" are multikill streaks, so a supercut can be "triples and up" only.

use crate::library::{Library, RecEvent, Recording, Session, Snapshot};
use anyhow::{bail, Result};
use chrono::NaiveDate;

/// The supercut kind of an event: its kind, or the tier of a multikill.
pub fn key(e: &RecEvent) -> &str {
    match (e.kind.as_str(), e.multi) {
        ("multikill", Some(5)) => "penta",
        ("multikill", Some(4)) => "quadra",
        ("multikill", Some(3)) => "triple",
        ("multikill", _) => "double",
        (k, _) => k,
    }
}

/// Whether the modes of the library's imported matches were corrected by hand. The import never
/// saved ARAM itself, so one imported ARAM match, of any date, shows it. Mirrored by
/// `modesCorrected` in src/lib/events.ts.
pub fn modes_corrected(snap: &Snapshot) -> bool {
    let aram = |s: &Session| s.game == crate::game::LOL_GAME && s.game_mode.as_deref() == Some("ARAM");
    snap.sessions.iter().filter(|s| aram(s)).any(|s| snap.recordings.iter().any(|r| r.session_id == s.id && r.imported_from.is_some()))
}

/// The game mode group of a match, given all its recordings and `modes_corrected` of the library:
/// "aram", "rift", "unknown" (an import whose mode was not saved) or "other". Mirrored by
/// `modeGroup` in src/lib/events.ts.
pub fn mode_group(s: &Session, recs: &[&Recording], corrected: bool) -> &'static str {
    if s.game != crate::game::LOL_GAME {
        return "other";
    }
    let imported = recs.iter().any(|r| r.imported_from.is_some());
    match s.game_mode.as_deref() {
        Some("ARAM" | "KIWI") => "aram",
        // Outplayed does not tell ARAM from the Rift; imports were stored as CLASSIC, later without
        // a mode. In a corrected library the ARAM ones were changed, so CLASSIC is the Rift.
        Some("CLASSIC") if corrected => "rift",
        // Only the Rift has these monsters.
        Some("CLASSIC") | None if imported => {
            let monsters = recs.iter().flat_map(|r| &r.events).any(|e| matches!(e.kind.as_str(), "dragon" | "herald" | "baron"));
            if monsters { "rift" } else { "unknown" }
        }
        Some("CLASSIC" | "SWIFTPLAY") => "rift",
        _ => "other",
    }
}

/// An event with `t` at the first kill and `span` to the last. Outplayed's multikills have `t` in
/// the middle of the streak and a symmetric window, from 12 s before the first kill to 8 s
/// after the last. Mirrored by `momentSpan` in src/lib/events.ts.
fn timed(rec: &Recording, e: &RecEvent) -> RecEvent {
    let span = e.span.unwrap_or(0.0);
    let half = e.after - span;
    if rec.imported_from.is_none() || e.kind != "multikill" || half < 8.0 || (e.before - half).abs() >= 0.05 {
        return e.clone();
    }
    let middle = e.t + span;
    let last = middle + (half - 8.0);
    let first = (middle - (half - 12.0)).min(last);
    RecEvent { t: first, span: Some(last - first), before: first - (middle - half), after: middle + half - first, ..e.clone() }
}

/// A stretch of one recording to keep, with the moments in it.
pub struct Window {
    pub start: f64,
    pub end: f64,
    pub events: Vec<RecEvent>,
}

/// The stretches of `rec` around the picked moments: `before` seconds ahead of each and `after`
/// past it (past the last kill of a streak). Overlapping stretches are joined so nothing plays twice.
pub fn windows(rec: &Recording, kinds: &[String], before: f64, after: f64) -> Vec<Window> {
    let mut picked: Vec<RecEvent> = rec.events.iter().filter(|e| kinds.iter().any(|k| k == key(e))).map(|e| timed(rec, e)).collect();
    picked.sort_by(|a, b| a.t.total_cmp(&b.t));
    let limit = if rec.duration > 0.0 { rec.duration } else { f64::MAX };
    let mut out: Vec<Window> = Vec::new();
    for e in picked {
        let start = (e.t - before).max(0.0);
        let end = (e.t + e.span.unwrap_or(0.0) + after).min(limit).max(start + 0.5);
        match out.last_mut() {
            Some(w) if start <= w.end => {
                w.end = w.end.max(end);
                w.events.push(e);
            }
            _ => out.push(Window { start, end, events: vec![e] }),
        }
    }
    out
}

/// The recordings a date range's supercut draws from, oldest match first: each match's full
/// recording, or its highlight and manual clips when it has none. Clips, supercuts and exports
/// made from them are left out so no moment comes twice. `mode` is "all", or the `mode_group`
/// ("aram" or "rift") to keep.
pub fn sources(library: &Library, from: NaiveDate, to: NaiveDate, mode: &str) -> Result<Vec<Recording>> {
    if !matches!(mode, "all" | "aram" | "rift") {
        bail!("unknown game mode filter: {mode}");
    }
    let snap = library.snapshot();
    let corrected = modes_corrected(&snap);
    let mut sessions: Vec<_> = snap.sessions.into_iter().filter(|s| (from..=to).contains(&s.started_at.date_naive())).collect();
    sessions.sort_by_key(|s| s.started_at);
    let mut out = Vec::new();
    for s in sessions {
        let all: Vec<&Recording> = snap.recordings.iter().filter(|r| r.session_id == s.id).collect();
        if mode != "all" && mode_group(&s, &all, corrected) != mode {
            continue;
        }
        let mut recs: Vec<Recording> = all.into_iter().filter(|r| r.deleted_at.is_none()).cloned().collect();
        recs.sort_by_key(|r| r.created_at);
        let full: Vec<Recording> = recs.iter().filter(|r| r.kind == "match" || r.kind == "session").cloned().collect();
        if full.is_empty() {
            out.extend(recs.into_iter().filter(|r| r.kind == "highlight" || r.kind == "manual"));
        } else {
            out.extend(full);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(t: f64, kind: &str, multi: Option<u8>, span: Option<f64>) -> RecEvent {
        RecEvent { t, kind: kind.into(), multi, span, before: 10.0, after: 5.0, ..Default::default() }
    }

    fn rec(events: Vec<RecEvent>) -> Recording {
        let mut r: Recording = serde_json::from_value(serde_json::json!({
            "id": "r", "sessionId": "s", "kind": "match", "title": "Match 01", "file": "Match 01.mp4", "createdAt": "2026-11-02T17:42:00-05:00", "duration": 2000.0,
        }))
        .unwrap();
        r.events = events;
        r
    }

    #[test]
    fn tiers_pick_only_those_streaks() {
        let r = rec(vec![ev(100.0, "kill", None, None), ev(318.4, "multikill", Some(2), Some(6.2)), ev(1695.2, "multikill", Some(5), Some(24.3)), ev(1800.0, "death", None, None)]);
        let only_pentas = windows(&r, &["penta".into()], 5.0, 2.0);
        assert_eq!(only_pentas.len(), 1);
        let w = &only_pentas[0];
        assert!((w.start - 1690.2).abs() < 1e-9 && (w.end - (1695.2 + 24.3 + 2.0)).abs() < 1e-9, "covers the whole streak");
        let triples_up = windows(&r, &["triple".into(), "quadra".into(), "penta".into()], 5.0, 2.0);
        assert_eq!(triples_up.len(), 1, "the double is not a triple");
        let kills = windows(&r, &["kill".into()], 5.0, 2.0);
        assert_eq!(kills.len(), 1, "single kills only, not streaks");
    }

    #[test]
    fn close_moments_share_a_window() {
        let r = rec(vec![ev(100.0, "kill", None, None), ev(104.0, "kill", None, None), ev(300.0, "kill", None, None)]);
        let w = windows(&r, &["kill".into()], 5.0, 2.0);
        assert_eq!(w.len(), 2);
        assert_eq!((w[0].start, w[0].end, w[0].events.len()), (95.0, 106.0, 2));
    }

    fn streak(t: f64, before: f64, after: f64, span: Option<f64>) -> RecEvent {
        RecEvent { before, after, ..ev(t, "multikill", Some(4), span) }
    }

    fn quadras(mut r: Recording, imported: bool) -> Vec<(f64, f64)> {
        r.imported_from = imported.then(|| "D:/Outplayed/a.mp4".into());
        let round = |x: f64| (x * 10.0).round() / 10.0;
        windows(&r, &["quadra".into()], 5.0, 2.0).iter().map(|w| (round(w.start), round(w.end))).collect()
    }

    #[test]
    fn imported_streaks_reach_the_last_kill() {
        // `t` in the middle, 20 s each way: kills from 492 to 512.
        assert_eq!(quadras(rec(vec![streak(500.0, 20.0, 20.0, None)]), true), [(487.0, 514.0)]);
        assert_eq!(quadras(rec(vec![streak(529.8, 16.1, 28.3, Some(12.2))]), true), [(532.9, 552.1)]);
        // Under 10 s each way the first kill would come after the last one.
        assert_eq!(quadras(rec(vec![streak(500.0, 9.0, 9.0, None)]), true), [(496.0, 503.0)]);
        // Clamped to the recording (2000 s).
        assert_eq!(quadras(rec(vec![streak(5.0, 20.0, 20.0, None), streak(1995.0, 20.0, 20.0, None)]), true), [(0.0, 19.0), (1982.0, 2000.0)]);
        // The later streak of the two starts first once corrected.
        assert_eq!(quadras(rec(vec![streak(500.0, 9.0, 9.0, None), streak(505.0, 30.0, 30.0, None)]), true), [(482.0, 529.0)]);

        let mut r = rec(vec![streak(529.8, 16.1, 28.3, Some(12.2))]);
        r.imported_from = Some("D:/Outplayed/a.mp4".into());
        let e = &windows(&r, &["quadra".into()], 5.0, 2.0)[0].events[0];
        assert!((e.t - 537.9).abs() < 1e-6 && (e.t + e.span.unwrap() - 550.1).abs() < 1e-6, "the supercut's own marker sits on the streak");
        assert!((e.t - e.before - 525.9).abs() < 1e-6 && (e.t + e.after - 558.1).abs() < 1e-6, "same capture window");
    }

    #[test]
    fn other_streaks_keep_their_timing() {
        assert_eq!(quadras(rec(vec![streak(500.0, 20.0, 20.0, None)]), false), [(495.0, 502.0)], "recorded by this app");
        assert_eq!(quadras(rec(vec![streak(500.0, 10.0, 25.0, Some(20.0))]), true), [(495.0, 522.0)], "imported, but not Outplayed's window");
        assert_eq!(quadras(rec(vec![streak(500.0, 7.0, 7.0, None)]), true), [(495.0, 502.0)], "window too short");
    }

    #[test]
    fn mode_filter() {
        let root = std::env::temp_dir().join(format!("mgr-modes-{}", uuid::Uuid::new_v4().simple()));
        let lib = Library::new(root.clone());
        let add = |name: &str, game: &str, mode: Option<&str>, imported: bool, kinds: &[&str]| {
            let mut s = lib.create_session(game, name, "match").unwrap();
            s.game_mode = mode.map(Into::into);
            lib.save_session(&s).unwrap();
            let mut r = rec(kinds.iter().map(|k| ev(100.0, k, None, None)).collect());
            r.id = name.into();
            r.session_id = s.id.clone();
            r.title = name.into();
            r.imported_from = imported.then(|| "D:/Outplayed/a.mp4".into());
            r.dir = s.dir.clone();
            lib.save_recording(&mut r).unwrap();
        };
        let lol = crate::game::LOL_GAME;
        add("aram", lol, Some("ARAM"), false, &["kill"]);
        add("mayhem", lol, Some("KIWI"), false, &["kill"]);
        add("classic", lol, Some("CLASSIC"), false, &["kill"]);
        add("swiftplay", lol, Some("SWIFTPLAY"), false, &["kill"]);
        for k in ["dragon", "herald", "baron"] {
            add(k, lol, Some("CLASSIC"), true, &["kill", k]);
        }
        add("imported classic", lol, Some("CLASSIC"), true, &["kill", "turret"]);
        add("imported no mode", lol, None, true, &["kill", "turret"]);
        add("imported no mode dragon", lol, None, true, &["kill", "dragon"]);
        add("no mode", lol, None, false, &["kill"]);
        add("no mode dragon", lol, None, false, &["kill", "dragon"]);
        add("arena", lol, Some("CHERRY"), true, &["kill"]);
        add("tft", "Teamfight Tactics", Some("CLASSIC"), false, &["kill"]);
        add("tft aram", "Teamfight Tactics", Some("ARAM"), false, &["kill"]);

        let day = chrono::Local::now().date_naive();
        let (from, to) = (day - chrono::Days::new(1), day + chrono::Days::new(1));
        let ids = |mode: &str| {
            let mut v: Vec<String> = sources(&lib, from, to, mode).unwrap().into_iter().map(|r| r.id).collect();
            v.sort();
            v
        };
        // A native ARAM match alone does not make the library a corrected one.
        assert_eq!(ids("aram"), ["aram", "mayhem"]);
        assert_eq!(ids("rift"), ["baron", "classic", "dragon", "herald", "imported no mode dragon", "swiftplay"]);
        assert_eq!(ids("all").len(), 15, "All leaves nothing out");
        for bad in ["", "ARAM", "unknown", "other"] {
            assert!(sources(&lib, from, to, bad).is_err(), "{bad:?}");
        }
        let group = |g: &str| {
            let snap = lib.snapshot();
            let corrected = modes_corrected(&snap);
            let mut v: Vec<String> = snap.sessions.iter().filter(|s| mode_group(s, &snap.recordings.iter().filter(|r| r.session_id == s.id).collect::<Vec<_>>(), corrected) == g).map(|s| s.title.clone()).collect();
            v.sort();
            v
        };
        assert_eq!(group("unknown"), ["imported classic", "imported no mode"]);
        let other = ["arena", "no mode", "no mode dragon", "tft", "tft aram"];
        assert_eq!(group("other"), other);

        // An imported ARAM match was corrected by hand, here outside the chosen dates.
        add("imported aram", lol, Some("ARAM"), true, &["kill"]);
        let mut s = lib.snapshot().sessions.into_iter().find(|s| s.title == "imported aram").unwrap();
        s.started_at -= chrono::Duration::days(30);
        lib.save_session(&s).unwrap();
        assert_eq!(ids("aram"), ["aram", "mayhem"]);
        assert_eq!(ids("rift"), ["baron", "classic", "dragon", "herald", "imported classic", "imported no mode dragon", "swiftplay"]);
        assert_eq!(group("unknown"), ["imported no mode"]);
        assert_eq!(group("other"), other);
        std::fs::remove_dir_all(root).unwrap();
    }
}
