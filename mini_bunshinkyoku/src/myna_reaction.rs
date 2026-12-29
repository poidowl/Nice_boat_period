//! Only the embedded Blood sender can confirm what was actually revealed.
//! Never infer a result from a code row, the audit tape or the training counters.
use std::io::{BufReader, Read};
use std::process::ChildStdout;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

const REVEAL: u64 = 66; // frames, matches myna.learn.REVEAL
const GAP: u64 = 6 * crate::stage::FPS as u64;

fn requested(live_target: bool, setting: Option<&std::ffi::OsStr>) -> bool {
    setting.map_or(live_target, |value| value == "1")
}

pub(crate) fn enabled(live_target: bool) -> bool {
    let on = |key| std::env::var(key).as_deref() == Ok("1");
    crate::air::embedded()
        && requested(live_target, std::env::var_os("MINI_MYNA_REACT").as_deref())
        && on("NUKUMI_KOKORO")
        && !on("MINI_MYNA_REHEARSAL")
        && std::env::var("KOKORO_FORMAT").as_deref() != Ok("dm02")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Verdict {
    frame: u64,
    pub(crate) guess: u64,
    pub(crate) actual: u64,
    pub(crate) count: u64,
    pub(crate) seen: u64,
}

impl Verdict {
    pub(crate) fn parse(line: &[u8]) -> Option<Self> {
        let mut fields = std::str::from_utf8(line)
            .ok()?
            .strip_prefix("MYR1 ")?
            .split(' ');
        let mut number = || {
            let s = fields.next()?;
            if !s.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            s.parse::<u64>().ok()
        };
        let v = Self {
            frame: number()?,
            guess: number()?,
            actual: number()?,
            count: number()?,
            seen: number()?,
        };
        (fields.next().is_none()
            && v.frame > 0
            && (1..=12).contains(&v.guess)
            && (1..=12).contains(&v.actual)
            && v.count >= 2
            && v.count <= v.seen
            && v.seen < 1 << 53)
            .then_some(v)
    }

    pub fn air_fields(self) -> String {
        format!(
            r#","myna":{{"frame":{},"guess":{},"actual":{},"count":{},"seen":{}}}"#,
            self.frame, self.guess, self.actual, self.count, self.seen
        )
    }

    pub fn hit(self) -> bool {
        self.guess == self.actual
    }

    /// The only two station scripts. Neither code nor text crosses the pipe.
    pub fn script(self) -> (&'static str, &'static str) {
        if self.hit() {
            ("当たった！｜あたった！", "Called it!")
        } else {
            ("あれ、外れた。｜あれ、はずれた。", "Oh, a miss!")
        }
    }
}

#[derive(Default)]
pub(crate) struct Clock {
    frame: AtomicU64,
    cut: AtomicU64,
    // The latest public verdict for the face: its frame, then the won bit (63) and the
    // expected-hit estimate as f32 bits. Written by the listener, read by the mixer.
    seen_frame: AtomicU64,
    seen_info: AtomicU64,
}

impl Clock {
    // Mixer path. No IO, allocation or locking. END can still display a verdict.
    pub(crate) fn advance(&self, frame: u64, header: &[u8; crate::myna::HEAD]) {
        if crate::myna::breaks_reveal(header) {
            self.cut.store(frame, Ordering::Release);
        }
        self.frame.store(frame, Ordering::Release);
    }

    pub(crate) fn cancel(&self) {
        self.cut
            .fetch_max(self.frame.load(Ordering::Acquire), Ordering::AcqRel);
    }

    pub(crate) fn current(&self, v: Verdict) -> bool {
        self.can_start_after(v, 0)
    }

    fn publish(&self, v: Verdict) {
        let expected = if v.seen == 0 { 0.0f32 } else { (v.count as f64 / v.seen as f64) as f32 };
        let info = (u64::from(v.hit()) << 63) | u64::from(expected.to_bits());
        self.seen_info.store(info, Ordering::Release);
        self.seen_frame.store(v.frame, Ordering::Release);
    }

    /// The latest public verdict as (reveal frame, expected-hit estimate, hit), for the face.
    pub(crate) fn seen(&self) -> Option<(u64, f32, bool)> {
        let frame = self.seen_frame.load(Ordering::Acquire);
        if frame == 0 {
            return None;
        }
        let info = self.seen_info.load(Ordering::Acquire);
        Some((frame, f32::from_bits(info as u32), info >> 63 == 1))
    }

    /// No reply to the verdict revealed at `frame` can start any more (window over or cut).
    pub(crate) fn reveal_over(&self, frame: u64) -> bool {
        let now = self.frame.load(Ordering::Acquire);
        frame <= self.cut.load(Ordering::Acquire) || now.saturating_sub(frame) >= REVEAL
    }

    pub(crate) fn can_start_after(&self, v: Verdict, frames: u64) -> bool {
        let now = self.frame.load(Ordering::Acquire);
        v.frame > self.cut.load(Ordering::Acquire) && now >= v.frame && (now - v.frame).saturating_add(frames) < REVEAL
    }
}

type Latest = Arc<Mutex<Option<Verdict>>>;

// One bounded mailbox per air session. Drain to EOF even when the MC is busy.
#[cfg(test)]
fn listen(input: impl Read, latest: Latest) {
    listen_into(input, latest, None);
}

fn listen_into(input: impl Read, latest: Latest, clock: Option<Arc<Clock>>) {
    let mut line = Vec::with_capacity(96);
    let mut last = 0;
    let mut overflow = false;
    for b in BufReader::new(input).bytes().map_while(Result::ok) {
        if b == b'\n' {
            if !overflow {
                if let Some(v) = Verdict::parse(&line).filter(|v| v.frame > last) {
                    last = v.frame;
                    eprintln!("[myna] revealed frame={} guess={} actual={}", v.frame, v.guess, v.actual);
                    if let Some(c) = &clock {
                        c.publish(v);
                    }
                    if let Ok(mut slot) = latest.lock() {
                        *slot = Some(v);
                    }
                }
            }
            line.clear();
            overflow = false;
        } else if line.len() < 96 {
            line.push(b);
        } else {
            overflow = true;
        }
    }
}

#[derive(Default)]
pub(crate) struct Reactions {
    pub(crate) clock: Arc<Clock>,
    latest: Latest,
    next: u64,
}

impl Reactions {
    pub(crate) fn open(input: ChildStdout) -> Option<Self> {
        let result = Self::default();
        let slot = result.latest.clone();
        let clock = result.clock.clone();
        std::thread::Builder::new()
            .name("myna-results".into())
            .spawn(move || listen_into(input, slot, Some(clock)))
            .ok()?;
        Some(result)
    }

    pub(crate) fn take(&mut self, wait: Option<u64>) -> Option<Verdict> {
        let mut slot = self.latest.try_lock().ok()?;
        let v = (*slot)?;
        if !self.clock.current(v) || v.frame < self.next {
            *slot = None;
            drop(slot);
            let reason = if v.frame < self.next { "cooldown" }
                else if v.frame <= self.clock.cut.load(Ordering::Acquire) { "cut" }
                else { "expired before synthesis" };
            eprintln!("[myna] skipped frame={} {reason}", v.frame);
            return None;
        }
        if !self.clock.can_start_after(v, wait?) { return None; }
        *slot = None;
        self.next = v.frame.saturating_add(GAP);
        Some(v)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_is_for_broadcast_only_and_respects_opt_out() {
        assert!(requested(true, None));
        assert!(!requested(false, None));
        for live in [false, true] {
            assert!(requested(live, Some("1".as_ref())));
            for value in ["", "0", "false", "other"] {
                assert!(!requested(live, Some(value.as_ref())));
            }
        }
    }

    fn frame(r: &Reactions, t: u64, op: u8) {
        let mut h = [0; crate::myna::HEAD];
        h[4] = 1;
        h[5] = u8::from(op != 0);
        h[8] = op;
        r.clock.advance(t, &h);
    }

    #[test]
    fn accepts_only_complete_public_verdicts_and_never_replays_a_backlog() {
        let mut r = Reactions::default();
        let mut lines = vec![b'x'; 200];
        lines.extend_from_slice(b"\nMYR1 53 4 2 2 2\nMYR1 54 4 4 2 3\nMYR1 54 4 2 2 2\nMYR1 53 3 2 2 2\nMYR1 55 4 2 2 3");
        listen(&lines[..], r.latest.clone());
        frame(&r, 55, 17);
        let hit = r.take(Some(0)).unwrap();
        assert_eq!(hit.frame, 54);
        assert!(hit.hit());
        assert!(hit.script().0.starts_with("当たった"));
        assert_eq!(r.take(Some(0)), None);
        listen(&b"MYR1 153 4 2 2 2\n"[..], r.latest.clone());
        frame(&r, 153, 2);
        assert_eq!(r.take(Some(0)), None);
        listen(&b"MYR1 234 4 2 2 2\n"[..], r.latest.clone());
        frame(&r, 234, 2);
        let miss = r.take(Some(0)).unwrap();
        assert!(!miss.hit());
        assert!(miss.script().0.contains("外れた"));
        for bad in [
            "MYR1 0 4 4 2 2",
            "MYR1 1 0 1 2 2",
            "MYR1 1 2 13 2 2",
            "MYR1 2 2 2 1 1",
            "MYR1 1 1 2 3 2",
            "MYR1 1 2 2 3 9007199254740992",
            "MYR1 2 3 4 2 4 text",
            "MYR1 2 2 2 2 +2",
            "MYR1 3 2 1 2",
            "test",
        ] {
            assert!(Verdict::parse(bad.as_bytes()).is_none(), "{bad}");
        }
    }

    #[test]
    fn the_face_sees_every_public_verdict_and_when_its_reply_window_closes() {
        let r = Reactions::default();
        assert_eq!(r.clock.seen(), None);
        listen_into(&b"MYR1 100 4 4 6 8\nMYR1 300 4 7 2 8\n"[..], r.latest.clone(), Some(r.clock.clone()));
        let (f, expected, won) = r.clock.seen().unwrap();
        assert_eq!((f, won), (300, false));
        assert!((expected - 0.25).abs() < 1e-6);
        frame(&r, 300 + REVEAL - 1, 2);
        assert!(!r.clock.reveal_over(300));
        frame(&r, 300 + REVEAL, 2);
        assert!(r.clock.reveal_over(300));
    }

    #[test]
    fn an_early_or_blocked_poll_does_not_consume_the_verdict() {
        let mut r = Reactions::default();
        frame(&r, 100, 4);
        listen(&b"MYR1 100 4 4 2 2\n"[..], r.latest.clone());
        assert_eq!(r.take(None), None);
        assert_eq!(r.take(Some(66)), None);
        assert!(r.take(Some(65)).unwrap().hit());
        assert_eq!(r.take(Some(0)), None);
    }

    #[test]
    fn interruptions_invalidate_even_late_arrivals_and_in_progress_synthesis() {
        let r = Reactions::default();
        let event = Verdict::parse(b"MYR1 100 4 2 3 4").unwrap();
        frame(&r, 99, 0);
        assert!(!r.clock.current(event));
        frame(&r, 100, 2);
        assert!(r.clock.current(event));
        frame(&r, 165, 17);
        assert!(r.clock.current(event));
        frame(&r, 166, 0);
        assert!(!r.clock.current(event));
        for op in [16, 18, 19, 20, 21, 22, 23, 25, 26, 27, 28] {
            let r = Reactions::default();
            frame(&r, 101, op);
            frame(&r, 102, 4);
            assert!(!r.clock.current(event));
        }
        for (visibility, flags) in [(0, 0), (2, 0), (1, 2)] {
            let mut r = Reactions::default();
            let mut h = [0; crate::myna::HEAD];
            h[4] = visibility;
            h[6] = flags;
            r.clock.advance(101, &h);
            frame(&r, 102, 68);
            listen(&b"MYR1 100 4 2 3 4\n"[..], r.latest.clone());
            assert_eq!(r.take(Some(0)), None);
        }
    }
}
