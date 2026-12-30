//! Which League events make clips and where each clip starts and ends. No I/O, so the rules are
//! tested without a game; `game` does the recording and cutting.

use crate::library::RecEvent;
use crate::lol::GameEvent;
use crate::settings::{GameSettings, EVENT_KINDS};

/// Clips whose windows are this close (seconds) become one.
const JOIN_GAP: f64 = 1.0;
/// Merging never makes a clip longer than this. One event longer than that (a long manual
/// capture) stays whole.
const MAX_CLIP: f64 = 300.0;
/// A penta can follow its quadra this long after the last kill, plus slack.
const PENTA_WINDOW: f64 = 32.0;
/// The event service gets this long after recording starts before it counts as unavailable.
pub const EVENTS_DEADLINE: f64 = 180.0;
/// Below this much free space on the recording drive no clip is cut.
const MIN_FREE_BYTES: u64 = 200 * 1024 * 1024;

pub fn drive_full(free: Option<u64>) -> bool {
    free.is_some_and(|f| f < MIN_FREE_BYTES)
}

/// Whether a clip of this match failed; the player is told about the first one only.
#[derive(Clone, Copy, Default)]
pub struct FailedClips(bool);

impl FailedClips {
    /// Record a failure. True when it is the match's first.
    pub fn first(&mut self) -> bool {
        !std::mem::replace(&mut self.0, true)
    }

    pub fn any(self) -> bool {
        self.0
    }
}

/// What the end of a Highlights match still owes the player.
#[derive(Debug, PartialEq)]
pub enum Ending {
    /// Too short for the deadline and never answered: save the buffer as the full match.
    SaveBuffer,
    /// Never answered, and the setting is to save nothing: say no automatic clips were saved.
    NoEvents,
    /// The service answered: say so if the match left nothing.
    Answered,
    /// The full-match file is already recording.
    FullMatch,
}

/// An event waiting for its clip. `start` is the first second its clip has to hold.
pub struct Pending {
    pub event: RecEvent,
    pub start: f64,
}

pub struct Clip {
    pub start: f64,
    pub end: f64,
    /// Times are still seconds of the recording.
    pub events: Vec<RecEvent>,
}

/// How long a clip waits past its window for an event that would still join it: the longest reach
/// back of anything that can still happen, plus slack.
pub fn wait_secs(gs: &GameSettings) -> f64 {
    EVENT_KINDS
        .iter()
        .filter(|k| gs.event_enabled(k))
        .map(|k| gs.timing_for(k).before)
        .chain([gs.hotkeys.place_before, gs.hotkeys.bookmark_toggle_before])
        .fold(0.0, f64::max)
        + 3.0
}

/// A match's marks and the ones still waiting to be cut into clips.
#[derive(Default)]
pub struct Marks {
    pub events: Vec<RecEvent>,
    pub pending: Vec<Pending>,
}

impl Marks {
    /// Mark `ev` on the timeline and, with `clip`, queue it.
    pub fn push(&mut self, ev: RecEvent, clip: bool) {
        if clip {
            self.queue(ev.clone());
        }
        self.events.push(ev);
        self.events.sort_by(|a, b| a.t.total_cmp(&b.t));
    }

    pub fn queue(&mut self, event: RecEvent) {
        self.pending.push(Pending { start: (event.t - event.before).max(0.0), event });
    }

    /// Add a game event. Returns the mark to show live, or None when it is switched off or
    /// happened before the recording.
    pub fn add(&mut self, gs: &GameSettings, offset: f64, ge: GameEvent, clip: bool) -> Option<RecEvent> {
        if !gs.event_enabled(&ge.kind) {
            return None;
        }
        let t = ge.game_time + offset;
        if t < 0.0 {
            // Happened before the recording started (e.g. the app was opened mid-game).
            return None;
        }
        let tm = gs.timing_for(&ge.kind);
        let mut ev = RecEvent { t, kind: ge.kind, label: ge.label, multi: ge.multi, before: tm.before, after: tm.after, champion: ge.champion, span: None };
        if ev.kind != "multikill" {
            self.push(ev.clone(), clip);
            return Some(ev);
        }
        // A multikill becomes the streak's one mark: it takes the kill it was reported with, then
        // the streak's earlier kills (see `merge_multikills`). Clips waiting to be cut follow.
        if let Some(i) = self.events.iter().rposition(|e| e.kind == "kill" && (e.t - t).abs() < 2.0) {
            let k = self.events.remove(i);
            ev.t = k.t;
            self.pending.retain(|p| !(p.event.kind == "kill" && (p.event.t - k.t).abs() < 0.01));
        }
        let last = ev.t;
        self.events.push(ev);
        self.events.sort_by(|a, b| a.t.total_cmp(&b.t));
        crate::library::merge_multikills(&mut self.events);
        let streak = self.events.iter().find(|e| e.kind == "multikill" && e.t <= last + 0.01 && e.t + e.span.unwrap_or(0.0) >= last - 0.01)?.clone();
        // Only this streak's waiting clips give way to it; other streaks keep theirs.
        self.pending.retain(|p| !(matches!(p.event.kind.as_str(), "kill" | "multikill") && p.event.t >= streak.t - 0.01 && p.event.t <= last + 0.01));
        if clip {
            self.queue(streak.clone());
        }
        Some(streak)
    }

    /// The first second any waiting clip needs: the buffer must not drop it.
    pub fn hold_from(&self) -> Option<f64> {
        self.pending.iter().map(|p| p.start).reduce(f64::min)
    }

    /// Take the clips that can be cut at `now` (all of them with `force`).
    pub fn take_due(&mut self, gs: &GameSettings, now: f64, wait: f64, force: bool) -> Vec<Clip> {
        self.pending.sort_by(|a, b| a.start.total_cmp(&b.start));
        let mut groups: Vec<(f64, f64, Vec<Pending>)> = Vec::new();
        // A clip started because the one before is full begins where that one ends.
        let mut floor = 0.0_f64;
        for mut p in self.pending.drain(..) {
            p.start = p.start.max(floor);
            let end = p.event.t + p.event.after;
            match groups.last_mut() {
                Some((a, b, g)) if p.start <= *b + JOIN_GAP => {
                    if end > *b && end - *a > MAX_CLIP {
                        floor = *b;
                        p.start = floor;
                        groups.push((floor, end, vec![p]));
                    } else {
                        *b = b.max(end);
                        g.push(p);
                    }
                }
                _ => groups.push((p.start, end, vec![p])),
            }
        }
        let mut due = Vec::new();
        for (start, end, g) in groups {
            let quadra = g.iter().any(|p| p.event.kind == "multikill" && p.event.multi == Some(4));
            let wait = if quadra { wait.max(PENTA_WINDOW - gs.timing_for("kill").after) } else { wait };
            if force || end + wait <= now {
                due.push(Clip { start, end, events: g.into_iter().map(|p| p.event).collect() });
            } else {
                self.pending.extend(g);
            }
        }
        due
    }
}

/// What a Highlights match does while the event service stays silent.
#[derive(Default)]
pub struct Safety {
    want_full: bool,
    pub answered: bool,
    /// A full-match file is being recorded.
    pub full: bool,
}

impl Safety {
    pub fn new(want_full: bool) -> Self {
        Self { want_full, ..Default::default() }
    }

    /// True once, when the full-match file has to begin.
    pub fn start_due(&mut self, elapsed: f64) -> bool {
        let due = self.want_full && !self.answered && !self.full && elapsed >= EVENTS_DEADLINE;
        self.full |= due;
        due
    }

    /// The file could not be created; do not try again.
    pub fn give_up(&mut self) {
        self.want_full = false;
        self.full = false;
    }

    /// The service's first answer. `starts` are the first seconds of the owner's events so far and
    /// `buffered_from` the oldest buffered second. True when the full-match file is to be dropped.
    pub fn answer(&mut self, starts: impl IntoIterator<Item = f64>, buffered_from: f64) -> bool {
        self.answered = true;
        let drop = self.full && starts.into_iter().all(|s| s >= buffered_from);
        self.full &= !drop;
        drop
    }

    /// Automatic clips stop for good once the full match is the one being kept.
    pub fn clips(&self) -> bool {
        !self.full
    }

    pub fn ending(&self) -> Ending {
        match (self.answered, self.full, self.want_full) {
            (true, ..) => Ending::Answered,
            (false, true, _) => Ending::FullMatch,
            (false, false, true) => Ending::SaveBuffer,
            (false, false, false) => Ending::NoEvents,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ge(kind: &str, t: f64, multi: Option<u8>) -> GameEvent {
        GameEvent { kind: kind.into(), game_time: t, label: kind.into(), multi, champion: None }
    }

    /// Feed events (offset 0) as a Highlights match would.
    fn marks(events: &[(&str, f64, Option<u8>)]) -> Marks {
        let mut m = Marks::default();
        for &(kind, t, multi) in events {
            m.add(&GameSettings::default(), 0.0, ge(kind, t, multi), true);
        }
        m
    }

    /// All clips at the end of the match, as (start, end, number of events).
    fn cut(mut m: Marks) -> Vec<(f64, f64, usize)> {
        m.take_due(&GameSettings::default(), 0.0, 23.0, true).iter().map(|c| (c.start, c.end, c.events.len())).collect()
    }

    fn bare(m: &mut Marks, start: f64, end: f64) {
        m.push(RecEvent { t: start, kind: "bookmark".into(), after: end - start, ..Default::default() }, true);
    }

    #[test]
    fn a_single_event_and_overlapping_events() {
        assert_eq!(cut(marks(&[("death", 100.0, None)])), [(88.0, 103.0, 1)]);
        assert_eq!(cut(marks(&[("death", 100.0, None), ("assist", 110.0, None)])), [(88.0, 118.0, 2)]);
    }

    #[test]
    fn windows_join_up_to_a_one_second_gap() {
        let mut m = Marks::default();
        bare(&mut m, 10.0, 20.0);
        bare(&mut m, 21.0, 30.0);
        assert_eq!(cut(m), [(10.0, 30.0, 2)]);
        let mut m = Marks::default();
        bare(&mut m, 10.0, 20.0);
        bare(&mut m, 21.1, 30.0);
        assert_eq!(cut(m), [(10.0, 20.0, 1), (21.1, 30.0, 1)]);
    }

    /// A kill 12 s after a window reaches back to it, so the clip waits instead of being cut 3 s
    /// after its window and repeating footage.
    #[test]
    fn a_clip_waits_for_a_kill_that_reaches_back_to_it() {
        let gs = GameSettings::default();
        assert_eq!(wait_secs(&gs), 23.0);
        let mut m = marks(&[("death", 100.0, None)]);
        assert!(m.take_due(&gs, 103.0 + 22.9, wait_secs(&gs), false).is_empty());
        m.add(&gs, 0.0, ge("kill", 115.0, None), true);
        assert!(m.take_due(&gs, 123.0 + 22.9, wait_secs(&gs), false).is_empty());
        let due = m.take_due(&gs, 123.0 + 23.0, wait_secs(&gs), false);
        assert_eq!((due.len(), due[0].start, due[0].end), (1, 88.0, 123.0));
        assert!(m.pending.is_empty() && m.hold_from().is_none());
    }

    #[test]
    fn a_quadra_waits_for_the_penta() {
        let gs = GameSettings::default();
        let mut m = marks(&[("kill", 100.0, None), ("kill", 108.0, None), ("multikill", 108.0, Some(2))]);
        m.add(&gs, 0.0, ge("kill", 116.0, None), true);
        m.add(&gs, 0.0, ge("multikill", 116.0, Some(3)), true);
        m.add(&gs, 0.0, ge("kill", 124.0, None), true);
        m.add(&gs, 0.0, ge("multikill", 124.0, Some(4)), true);
        // Past the wait of 3 s after the window, still within the quadra's 24 s.
        assert!(m.take_due(&gs, 132.0 + 23.9, 3.0, false).is_empty());
        m.add(&gs, 0.0, ge("kill", 152.0, None), true);
        m.add(&gs, 0.0, ge("multikill", 152.0, Some(5)), true);
        assert_eq!(m.events.len(), 1);
        assert_eq!(cut(m), [(88.0, 160.0, 1)]);
    }

    #[test]
    fn two_doubles_give_both_and_a_double_grows_into_a_triple() {
        let two = marks(&[
            ("kill", 100.0, None), ("kill", 105.0, None), ("multikill", 105.0, Some(2)),
            ("kill", 200.0, None), ("kill", 205.0, None), ("multikill", 205.0, Some(2)),
        ]);
        assert_eq!(cut(two), [(88.0, 113.0, 1), (188.0, 213.0, 1)]);
        let triple = marks(&[
            ("kill", 100.0, None), ("kill", 105.0, None), ("multikill", 105.0, Some(2)),
            ("kill", 112.0, None), ("multikill", 112.0, Some(3)),
        ]);
        assert_eq!(triple.pending.len(), 1);
        assert_eq!(cut(triple), [(88.0, 120.0, 1)]);
    }

    #[test]
    fn a_full_clip_is_followed_by_one_that_starts_where_it_ended() {
        let mut m = Marks::default();
        for i in 0..40 {
            m.add(&GameSettings::default(), 0.0, ge("death", 20.0 + i as f64 * 10.0, None), true);
        }
        let got = cut(m);
        assert_eq!(got.len(), 2);
        assert!(got[0].1 - got[0].0 <= MAX_CLIP);
        assert_eq!(got[1].0, got[0].1);
        assert_eq!(got[0].2 + got[1].2, 40);
    }

    #[test]
    fn a_long_manual_capture_stays_whole() {
        let mut m = Marks::default();
        bare(&mut m, 10.0, 500.0);
        bare(&mut m, 50.0, 60.0);
        assert_eq!(cut(m), [(10.0, 500.0, 2)]);
    }

    #[test]
    fn a_switched_off_event_makes_no_clip_and_extends_none() {
        let mut gs = GameSettings::default();
        gs.events.insert("assist".into(), false);
        let mut m = Marks::default();
        assert!(m.add(&gs, 0.0, ge("assist", 100.0, None), true).is_none());
        assert!(m.pending.is_empty() && m.events.is_empty());
        m.add(&gs, 0.0, ge("death", 100.0, None), true);
        m.add(&gs, 0.0, ge("assist", 110.0, None), true);
        assert_eq!(cut(m), [(88.0, 103.0, 1)]);
        // Nor does it make clips wait for it.
        for k in EVENT_KINDS {
            gs.events.insert((*k).into(), *k == "ultimate");
        }
        gs.hotkeys.place_before = 0.0;
        gs.hotkeys.bookmark_toggle_before = 0.0;
        assert_eq!(wait_secs(&gs), 8.0);
    }

    /// Full match mode queues nothing and marks the same events as before.
    #[test]
    fn marks_without_clips() {
        let mut m = Marks::default();
        for (kind, t, multi) in [("kill", 100.0, None), ("kill", 105.0, None), ("multikill", 105.0, Some(2)), ("death", 130.0, None)] {
            m.add(&GameSettings::default(), 0.0, ge(kind, t, multi), false);
        }
        assert!(m.pending.is_empty());
        let got: Vec<(f64, &str)> = m.events.iter().map(|e| (e.t, e.kind.as_str())).collect();
        assert_eq!(got, [(100.0, "multikill"), (130.0, "death")]);
    }

    #[test]
    fn the_full_match_starts_at_180_s_and_only_when_asked_for() {
        let mut s = Safety::new(true);
        assert!(!s.start_due(179.9));
        assert!(s.start_due(180.0));
        assert!(!s.start_due(181.0), "only once");
        let mut nothing = Safety::new(false);
        assert!(!nothing.start_due(500.0));
        assert!(nothing.clips());
        let mut early = Safety::new(true);
        assert!(!early.answer([], 0.0));
        assert!(!early.start_due(500.0) && early.clips());
    }

    /// How a match of `elapsed` seconds ends.
    fn ending(want_full: bool, elapsed: f64, answered: bool) -> Ending {
        let mut s = Safety::new(want_full);
        if answered {
            s.answer([], 0.0);
        }
        s.start_due(elapsed);
        s.ending()
    }

    #[test]
    fn a_short_match_without_an_answer_follows_the_setting() {
        assert_eq!(ending(true, 100.0, false), Ending::SaveBuffer);
        assert_eq!(ending(false, 100.0, false), Ending::NoEvents);
    }

    #[test]
    fn a_short_match_that_answered_without_events_has_no_highlights() {
        assert_eq!(ending(true, 100.0, true), Ending::Answered);
        assert_eq!(ending(false, 100.0, true), Ending::Answered);
    }

    #[test]
    fn a_long_match_without_an_answer_follows_the_setting() {
        assert_eq!(ending(true, 200.0, false), Ending::FullMatch);
        assert_eq!(ending(false, 200.0, false), Ending::NoEvents);
    }

    #[test]
    fn only_the_first_failed_clip_of_a_match_is_reported() {
        let mut failed = FailedClips::default();
        assert!(!failed.any());
        assert!(failed.first());
        assert!(!failed.first() && !failed.first() && failed.any());
        assert!(FailedClips::default().first(), "the next match reports again");
    }

    #[test]
    fn clips_stop_below_200_mb_free() {
        const MB: u64 = 1024 * 1024;
        assert!(drive_full(Some(0)) && drive_full(Some(200 * MB - 1)));
        assert!(!drive_full(Some(200 * MB)) && !drive_full(Some(u64::MAX)));
        assert!(!drive_full(None), "unknown free space does not stop clips");
    }

    #[test]
    fn a_late_answer_drops_the_file_only_when_every_event_is_buffered() {
        let mut inside = Safety::new(true);
        inside.start_due(180.0);
        assert!(inside.answer([170.0, 190.0], 165.0));
        assert!(inside.clips() && !inside.full);
        let mut outside = Safety::new(true);
        outside.start_due(180.0);
        assert!(!outside.answer([100.0, 190.0], 165.0));
        assert!(outside.full && !outside.clips());
    }
}
