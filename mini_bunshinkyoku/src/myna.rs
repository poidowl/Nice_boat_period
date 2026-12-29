//! MYNA/1. Only compact operation IDs leave the fuse. No code, topic, voice data
//! or unredacted model output is sent as metadata. One operation per visible
//! line. Syntax hints about what was written, not execution or intent.
use std::{
    io::Read,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::Mutex,
    time::{Duration, Instant},
};

pub(crate) const HEAD: usize = 48;
const CAP: usize = HEAD - 8;
const BREAK: u8 = 16;
const END: u8 = 17;
const MAC: u8 = 18;
const PC: u8 = 19;
const LOSS: u8 = 20;
const UNKNOWN: u8 = 21;
const OPEN: u8 = 22;
const HIDE: u8 = 23;
const REJECT: u8 = 25;
const REVIEW: u8 = 26;
const ABORT: u8 = 27;
const RESUME: u8 = 28;

#[derive(Default)]
pub(crate) struct Tap {
    bytes: Vec<u8>,
    listen: bool,
    actor: u8,
    enabled: bool,
    block_comment: bool,
    quote: u8,
    // A temporary name is compared only with the preceding row. It is
    // never written to the wire or the tape.
    part: String,
    receiver: String,
}

impl Tap {
    pub(crate) fn new() -> Self {
        Self {
            listen: crate::air::blood_enabled(),
            ..Self::default()
        }
    }
    #[cfg(test)]
    pub(crate) fn listening() -> Self {
        Self {
            listen: true,
            ..Self::default()
        }
    }
    #[cfg(test)]
    pub(crate) fn observed(&self) -> &[u8] {
        &self.bytes
    }
    fn push(&mut self, id: u8) {
        if self.bytes.len() == CAP {
            self.bytes.clear();
            self.bytes.push(LOSS);
            if matches!(self.actor, MAC | PC) {
                self.bytes.push(self.actor);
            }
        }
        self.bytes.push(id);
    }
    fn boundary(&mut self, id: u8) {
        self.part.clear();
        self.receiver.clear();
        self.quote = 0;
        self.block_comment = false;
        if matches!(id, MAC | PC | UNKNOWN | END | LOSS) {
            self.actor = id;
        }
        self.push(id);
    }
    pub(crate) fn start(&mut self, coop: bool, who: &str) {
        if !self.listen {
            return;
        }
        self.enabled = coop;
        if coop {
            self.boundary(match who {
                "maru3" => MAC,
                "robo" => PC,
                _ => UNKNOWN,
            });
            self.push(OPEN);
        } else {
            self.boundary(HIDE);
        }
    }
    pub(crate) fn reset(&mut self) {
        if self.enabled {
            self.boundary(BREAK);
        }
    }
    pub(crate) fn end(&mut self, complete: bool) {
        if self.enabled {
            if !complete {
                self.boundary(ABORT);
            }
            self.boundary(END);
        }
        self.enabled = false;
    }
    pub(crate) fn block(&mut self) {
        self.bytes.clear();
        self.enabled = false;
        self.boundary(LOSS);
    }
    pub(crate) fn heading(&mut self, s: &str) {
        if !self.enabled {
            return;
        }
        // Station-authored non-card outcomes in manzai_coop.py. Code and
        // commentary are carried separately, never classify their contents here.
        if s.starts_with("!! edit rejected: ") || s == "!! Mac fumbled: nothing usable" {
            self.boundary(REJECT);
            return;
        }
        if s.starts_with("# SELF-REVIEW: fixing ")
            || [
                "# ARENA SELF-REVIEW (",
                "# LAYER SELF-REVIEW (",
                "# SPLIT SELF-REVIEW (",
            ]
            .iter()
            .any(|prefix| s.starts_with(prefix) && s.contains("): fixing "))
        {
            self.boundary(REVIEW);
            return;
        }
        // The initiator of the take can differ from the actual editor.
        let Some((turn, mode)) = s.strip_prefix("# cycle ").and_then(|v| v.split_once(": ")) else {
            return;
        };
        if turn.parse::<u64>().is_err() {
            return;
        }
        match mode {
            "Mac edits" => self.boundary(MAC),
            "PC edits" => self.boundary(PC),
            _ => {}
        }
    }

    pub(crate) fn code(&mut self, line: &str) {
        if !self.enabled || !matches!(self.actor, MAC | PC) {
            return;
        }
        let b = line.as_bytes();
        if b.len() > 54 || !line.is_ascii() {
            self.reset();
            return;
        }
        // The station's display_line() already clips to 54 ASCII columns.
        // Mask string literals, comments and template text conservatively.
        let mut clean = [b' '; 54];
        let mut i = 0;
        while i < b.len() {
            let c = b[i];
            let next = b.get(i + 1).copied().unwrap_or_default();
            if self.block_comment {
                if c == b'*' && next == b'/' {
                    self.block_comment = false;
                    i += 1;
                }
            } else if self.quote != 0 {
                if c == b'\\' {
                    i += 1;
                } else if c == self.quote {
                    self.quote = 0;
                }
            } else if matches!(c, b'\'' | b'"' | b'\x60') {
                self.quote = c;
            } else if c == b'/' && next == b'/' {
                break;
            } else if c == b'/' && next == b'*' {
                self.block_comment = true;
                i += 1;
            } else {
                clean[i] = c;
            }
            i += 1;
        }
        if self.quote != b'\x60' || b.len() >= 54 {
            self.quote = 0;
        }
        let s = std::str::from_utf8(&clean[..b.len()]).unwrap_or_default();
        if let Some(id) = classify(s) {
            let name = part_name(s, id).unwrap_or_default();
            let same = !name.is_empty() && self.part == name;
            let receiver = id == 4 && !name.is_empty() && self.receiver == name;
            self.part.clear();
            self.part.push_str(name);
            self.receiver.clear();
            if id == 3 && !name.is_empty() {
                if let Some((obj, _)) = s.split_once('.') {
                    if obj.trim() != name {
                        self.receiver.push_str(obj.trim());
                    }
                }
            }
            self.push(if same {
                id | 0x80
            } else if receiver {
                id | 0x40
            } else {
                id
            });
        } else {
            self.part.clear();
            self.receiver.clear();
        }
    }
}

// Test a simple write, not just reading position. The parent bit says
// "A.add(B); A.position.set(...)" and never carries A or B itself.
fn moves(s: &str) -> bool {
    let Some((_, prop)) = s.split_once('.') else {
        return false;
    };
    let Some(rest) = prop.trim().strip_prefix("position") else {
        return false;
    };
    let Some(field) = rest.trim().strip_prefix('.') else {
        return false;
    };
    let field = field.trim_start();
    if let Some((method, args)) = field.split_once('(') {
        if matches!(
            method.trim(),
            "set" | "copy" | "setX" | "setY" | "setZ" | "add" | "sub"
        ) && args.trim_end_matches(';').trim_end().ends_with(')')
        {
            return true;
        }
    }
    ["x", "y", "z"].iter().any(|axis| {
        let Some(rhs) = field.strip_prefix(axis) else {
            return false;
        };
        let v = rhs.trim_start();
        ["=", "+=", "-=", "*=", "/="].iter().any(|op| {
            v.strip_prefix(op).is_some_and(|tail| {
                let tail = tail.trim().trim_end_matches(';');
                !tail.is_empty() && !tail.starts_with(['=', '>'])
            })
        })
    })
}

// A conservative syntactic witness for a component. Anonymous expressions,
// qualified paths, aliases, multi-statement rows and incomplete member calls
// are not resolved. Same identifier is not proof of JS runtime identity.
fn part_name(line: &str, id: u8) -> Option<&str> {
    fn name(s: &str) -> Option<&str> {
        let s = s.trim();
        (!s.is_empty()
            && !s.as_bytes()[0].is_ascii_digit()
            && s.bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'$')))
        .then_some(s)
    }
    let s = line.trim().strip_suffix(';').unwrap_or(line.trim()).trim();
    if s.contains(';') {
        return None;
    }
    let (head, tail) = s.split_once('.')?;
    match id {
        1 => {
            let (lhs, rhs) = head.split_once('=')?;
            let candidate = lhs
                .trim()
                .strip_prefix("const ")
                .or_else(|| lhs.trim().strip_prefix("let "))
                .or_else(|| lhs.trim().strip_prefix("var "))?;
            let ctor = tail.split_once('(')?.0.trim();
            if rhs.trim() != "new THREE"
                || !matches!(
                    ctor,
                    "Mesh"
                        | "Group"
                        | "Sprite"
                        | "Points"
                        | "Line"
                        | "InstancedMesh"
                        | "LineSegments"
                )
            {
                return None;
            }
            name(candidate)
        }
        3 => {
            name(head)?;
            let (m, args) = tail.split_once('(')?;
            if m.trim() != "add" {
                return None;
            }
            name(args.trim().strip_suffix(')')?)
        }
        2 | 4 | 5 | 10 => {
            if id == 4 && !moves(s) {
                return None;
            }
            let attr = tail
                .trim_start()
                .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                .next()?;
            let ok = match id {
                2 => matches!(attr, "material" | "color"),
                4 => attr == "position",
                5 => matches!(
                    attr,
                    "rotation" | "quaternion" | "rotateX" | "rotateY" | "rotateZ"
                ),
                _ => attr == "scale",
            };
            if ok && !s.contains("==") && (tail.contains('=') || tail.trim_end().ends_with(')')) {
                name(head)
            } else {
                None
            }
        }
        _ => None,
    }
}

fn classify(s: &str) -> Option<u8> {
    let mut prev = "";
    let mut prev_end = 0;
    let mut at = 0;
    let tok = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'$');
    let b = s.as_bytes();
    while at < b.len() {
        if !tok(b[at]) {
            at += 1;
            continue;
        }
        let begin = at;
        while at < b.len() && tok(b[at]) {
            at += 1;
        }
        let w = &s[begin..at];
        let gap = s[prev_end..begin].trim();
        let member = gap == "." || gap == "?.";
        let after = s[at..].trim_start();
        let call = after.starts_with('(');
        let id = match (prev, w) {
            ("function", "update") if call => 8,
            ("camera", "lookAt" | "position" | "rotation" | "zoom" | "fov") if member => 7,
            ("STAGE", "fade" | "glow" | "pulse" | "shader" | "uniforms" | "clear")
                if member && call =>
            {
                12
            }
            ("THREE", ty) if member && call && ty.ends_with("Geometry") => 1,
            ("THREE", ty) if member && call && ty.ends_with("Material") => 2,
            ("THREE", ty) if member && call && ty.ends_with("Light") => 6,
            ("THREE", "Color" | "CanvasTexture") if member && call => 2,
            (
                "THREE",
                "Mesh" | "Group" | "Sprite" | "Points" | "Line" | "InstancedMesh" | "LineSegments",
            ) if member && call => 1,
            (_, "add") if member && call => 3,
            (_, "position") if member && after.starts_with(['=', '.']) => 4,
            (_, "rotation" | "quaternion") if member && after.starts_with(['=', '.']) => 5,
            (_, "rotateX" | "rotateY" | "rotateZ" | "rotate") if member && call => 5,
            (_, "scale" | "translate" | "transform" | "setTransform" | "save" | "restore")
                if member && (call || after.starts_with('.')) =>
            {
                10
            }
            (_, "fillStyle" | "strokeStyle" | "background" | "shadowColor" | "color")
                if member && after.starts_with(['=', '.']) =>
            {
                2
            }
            (_, "fillRect" | "fill" | "stroke" | "strokeRect" | "drawImage" | "clearRect")
                if member && call =>
            {
                9
            }
            (
                _,
                "beginPath" | "moveTo" | "lineTo" | "arc" | "ellipse" | "bezierCurveTo"
                | "closePath" | "quadraticCurveTo" | "rect",
            ) if member && call => 11,
            _ => 0,
        };
        if id != 0 {
            return Some(id);
        }
        prev = w;
        prev_end = at;
    }
    None
}

static PENDING: Mutex<Vec<u8>> = Mutex::new(Vec::new());
pub(crate) fn publish(t: &mut Tap, blocked: bool) {
    if !t.listen || t.bytes.is_empty() && !blocked {
        return;
    }
    let mut q = PENDING.lock().unwrap_or_else(|e| e.into_inner());
    if blocked {
        q.clear();
        t.block();
    } else if q.len() + t.bytes.len() > CAP {
        q.clear();
        t.bytes.clear();
        q.push(LOSS);
        if t.enabled && matches!(t.actor, MAC | PC) {
            q.push(t.actor);
        }
    }
    q.append(&mut t.bytes);
}

pub(crate) struct Gate {
    off: Option<PathBuf>,
    check: Instant,
    muted: bool,
    rehearsal: bool,
    flags: bool,
    actor: Option<u8>,
    cut: bool,
}
impl Gate {
    pub(crate) fn new() -> Self {
        Self {
            off: std::env::var_os("MINI_MYNA_OFF_FILE").map(PathBuf::from),
            check: Instant::now(),
            muted: false,
            rehearsal: std::env::var_os("MINI_MYNA_REHEARSAL").is_some_and(|v| v == "1"),
            flags: !std::env::var_os("MINI_MYNA_FLAGS").is_some_and(|v| v == "0"),
            actor: None,
            cut: false,
        }
    }
    pub(crate) fn frame(&mut self, live: bool, layout: bool, shield: bool) -> [u8; HEAD] {
        let now = Instant::now();
        if now >= self.check {
            self.muted = self
                .off
                .as_ref()
                .is_some_and(|p| p.try_exists().unwrap_or(true));
            self.check = now + Duration::from_millis(150);
        }
        let mut h = [0; HEAD];
        h[..4].copy_from_slice(b"MYN\x01");
        h[4] = if !live || !layout || self.muted {
            0
        } else if shield {
            2
        } else {
            1
        };
        // The bottom 216px of left is either the source window or the lab notebook.
        h[6] = u8::from(crate::selfportrait::myna_notebook())
            | (u8::from(self.rehearsal) << 1)
            | (u8::from(self.flags) << 2);
        // Never block the mixer for a statistics update. If we cannot read
        // an event during an emergency, the next packet resets continuity.
        if let Ok(mut q) = PENDING.try_lock() {
            self.embed(&mut h, &q);
            q.clear();
        } else {
            h[4] = 0;
            self.cut = true;
        }
        h
    }

    // A hard cut discards operations. Preserve only the identity of an active
    // editor so the first *new* stroke can restart without an edge over the gap.
    fn embed(&mut self, h: &mut [u8; HEAD], q: &[u8]) {
        let previous = self.actor;
        for &op in q {
            match op {
                MAC | PC => self.actor = Some(op),
                END | HIDE | UNKNOWN | LOSS => self.actor = None,
                _ => {}
            }
        }
        if h[4] == 0 {
            self.cut = true;
            return;
        }
        let restore = if self.cut { previous } else { None };
        self.cut = false;
        let mut n = 0;
        if let Some(id) = restore {
            if q.len() + 2 > CAP {
                h[8] = LOSS;
                if let Some(actor) = self.actor {
                    h[9] = actor;
                    h[10] = RESUME;
                }
                h[5] = if self.actor.is_some() { 3 } else { 1 };
                return;
            }
            h[8] = id;
            h[9] = RESUME;
            n = 2;
        }
        h[8 + n..8 + n + q.len()].copy_from_slice(q);
        h[5] = (n + q.len()) as u8;
    }
}

/// Opt in to a private, compact tape that can be replayed with myna-air --audit.
/// Never wait on storage from the real-time path, and never join two sides of a lost packet.
pub(crate) struct Tape {
    tx: Option<std::sync::mpsc::SyncSender<[u8; HEAD]>>,
    writer: Option<std::thread::JoinHandle<()>>,
}
impl Tape {
    pub(crate) fn open() -> Result<Option<Self>, String> {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let Some(file) = std::env::var_os("MINI_MYNA_AUDIT") else {
            return Ok(None);
        };
        let path = PathBuf::from(file);
        if !path.is_absolute() {
            return Err("myna_tape_absolute_path_required".into());
        }
        let mut output = std::fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(path)
            .map_err(|_| "myna_tape_choose_new_file")?;
        let (tx, rx) = std::sync::mpsc::sync_channel::<[u8; HEAD]>(240);
        let writer = std::thread::Builder::new()
            .name("myna-tape".into())
            .spawn(move || {
                while let Ok(header) = rx.recv() {
                    if output.write_all(&header).is_err() {
                        eprintln!("[myna] tape ended early: storage error");
                        break;
                    }
                }
            })
            .map_err(|_| "myna_tape_worker")?;
        Ok(Some(Self {
            tx: Some(tx),
            writer: Some(writer),
        }))
    }

    pub(crate) fn record(&mut self, header: [u8; HEAD]) {
        if self
            .tx
            .as_ref()
            .is_some_and(|tx| tx.try_send(header).is_err())
        {
            eprintln!("[myna] tape ended early: slow or unavailable storage");
            self.tx.take();
            self.writer.take();
        }
    }
}

impl Drop for Tape {
    fn drop(&mut self) {
        self.tx.take();
        if let Some(worker) = self.writer.take() {
            let until = Instant::now() + Duration::from_millis(200);
            while !worker.is_finished() && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(1));
            }
            if worker.is_finished() {
                let _ = worker.join();
            } else {
                eprintln!("[myna] tape may be incomplete: flush timeout");
            }
        }
    }
}

fn isolated(path: &Path) -> Command {
    let mut cmd = Command::new(path);
    cmd.env_clear();
    for key in ["PATH", "LANG", "LC_ALL", "TMPDIR", "TZ", "HOME"] {
        if let Some(v) = std::env::var_os(key) {
            cmd.env(key, v);
        }
    }
    cmd
}

pub(crate) fn sender() -> Result<Option<PathBuf>, String> {
    let path = if crate::air::embedded() {
        std::env::current_exe().map_err(|_| "myna_exe_path")?
    } else if let Some(path) = std::env::var_os("MINI_BLOOD_AIR") {
        PathBuf::from(path)
    } else {
        return Ok(None);
    };
    if !path.is_absolute() || !path.is_file() {
        return Err("myna_sender_path".into());
    }
    // Run once, before opening any relay or FIFO. A bad install cannot switch output targets.
    let mut proc = isolated(&path)
        .arg("--probe")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "myna_probe_failed")?;
    let until = Instant::now() + Duration::from_secs(4);
    let status = loop {
        match proc.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) if Instant::now() < until => std::thread::sleep(Duration::from_millis(12)),
            _ => {
                let _ = proc.kill();
                let _ = proc.wait();
                return Err("myna_probe_timeout".into());
            }
        }
    };
    // Do not block on an inherited descriptor if even an external probe
    // left a descendant running after returning. Bound both size and time.
    let stream = proc.stdout.take().ok_or("myna_probe_failed")?;
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("myna-abi".into())
        .spawn(move || {
            let mut reply = Vec::new();
            if stream.take(128).read_to_end(&mut reply).is_ok() {
                let _ = tx.send(reply);
            }
        })
        .map_err(|_| "myna_probe_failed")?;
    let reply = rx
        .recv_timeout(until.saturating_duration_since(Instant::now()))
        .map_err(|_| "myna_probe_timeout")?;
    if !status.success() || reply != b"MYNA/1 1280x720@30 rgb24 s16le/24000/1\n" {
        return Err("myna_abi_mismatch".into());
    }
    Ok(Some(path))
}

// Keep the decision visible through END. All take changes, cuts and protected
// scenes invalidate any unspoken result, even if the pipe is still draining.
pub(crate) fn breaks_reveal(h: &[u8; HEAD]) -> bool {
    h[4] != 1 || h[6] & 2 != 0 || h[8..8 + h[5] as usize].iter().any(|v| {
        matches!(*v & 63, BREAK | MAC | PC | LOSS | UNKNOWN | OPEN | HIDE | REJECT | REVIEW | ABORT | RESUME)
    })
}

pub(crate) fn command(path: &Path, ffmpeg: &Path, fifo: &Path, sw: bool, react: bool) -> Command {
    let mut c = isolated(path);
    c.arg(if react { "--myna-react-v1" } else { "--myna-v1" })
        .arg(ffmpeg)
        .arg(fifo)
        .arg(if cfg!(target_os = "macos") && !sw {
            "vt"
        } else {
            "cpu"
        });
    c
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn listens_only_to_visible_drawing_ops() {
        let mut t = Tap::listening();
        t.start(true, "maru3");
        for l in [
            "// scene.add(line)",
            "const s='scene.add(a)'",
            "/* cam.position.z=1",
            "ghost.add(a);*/",
            "const example = `scene.add(q)`",
            "c.address(x);",
            "const cube = new THREE.Mesh(new THREE.BoxGeometry());",
            "cube.position.set(1,0,0);",
            "scene.add(cube);",
            "g.rotateX(t);",
            "camera.position.z=8;",
            "STAGE.pulse(0.3);",
            "return function update(t) {",
            "ctx.fillStyle='green';",
            "ctx.arc(0,1,2,3,4);",
            "ctx.fill();",
        ] {
            t.code(l);
        }
        assert_eq!(t.bytes, [MAC, OPEN, 1, 132, 131, 5, 7, 12, 8, 2, 11, 9]);
        t.start(true, "unsure");
        t.code("obj.add(test)");
        assert!(t.bytes.ends_with(&[UNKNOWN, OPEN]));
        t.heading("# cycle 8: PC edits");
        t.code("let l = new THREE.PointLight(1);");
        assert!(t.bytes.ends_with(&[PC, 6]));
        t.block();
        t.code("ctx.stroke();");
        assert_eq!(t.bytes, [LOSS]);
    }
    #[test]
    fn links_only_matching_simple_component_names() {
        let mut t = Tap::listening();
        t.start(true, "robo");
        for l in [
            "const eye = new THREE.Mesh(g,m);",
            "eye.position.set(3,4,5);",
            "r.add(eye);",
            "const foot = new THREE.Mesh(g,m);",
            "arm.position.y=3;",
            "r.add(foot);",
            "r.add(other.foot);",
            "const next = new THREE.Group();",
            "let note = 1;",
            "next.scale.set(1,2,3);",
            "s.add(next, b);",
        ] {
            t.code(l);
        }
        assert_eq!(t.bytes, [PC, OPEN, 1, 132, 131, 1, 4, 3, 3, 1, 10, 3]);
        for s in [
            "p.add(o).add(a)",
            "p.add(o);o.position.x=2",
            "p.add(3)",
            "p.add(x",
        ] {
            assert_eq!(part_name(s, 3), None);
        }
        t.code("const p = new THREE.Group();");
        t.heading("# cycle 2: Mac edits");
        t.code("p.position.y=1");
        assert!(t.bytes.ends_with(&[1, MAC, 4]));
    }

    #[test]
    fn distinguishes_moving_a_group_from_its_new_child() {
        for (line, expected) in [
            ("base.position.set(1,2,3);", 68),
            ("base.position.x += dx;", 68),
            ("base.position.copy(eye.position);", 68),
            ("eye.position.set(1,2,3);", 132),
            ("arm.position.set(1,2,3);", 4),
            ("base.position.clone();", 4),
            ("eye.position.clone();", 4),
            ("base.position.x === 1", 4),
        ] {
            let mut t = Tap::listening();
            t.start(true, "robo");
            t.code("base.add(eye);");
            t.code(line);
            assert_eq!(t.bytes, [PC, OPEN, 3, expected], "{line}");
            t.code("other.add(eye);");
            t.reset();
            t.code("other.position.set(1,2,3);");
            assert!(t.bytes.ends_with(&[BREAK, 4]));
        }
    }

    #[test]
    fn outcome_markers_do_not_cross_line_types() {
        let mut t = Tap::listening();
        t.start(true, "robo");
        t.code("const face = new THREE.Mesh(g,m);");
        t.heading("+ !! edit rejected: not a station message");
        t.heading("# IDEA: # SELF-REVIEW: fixing y");
        t.heading("# ARENA SELF-REVIEW (visual.js): fixing err");
        t.code("face.position.x=1");
        t.heading("!! edit rejected: ng_text:X (the picture stays)");
        t.end(false);
        assert_eq!(t.bytes, [PC, OPEN, 1, REVIEW, 4, REJECT, ABORT, END]);
    }

    #[test]
    fn bursts_never_fabricate_an_edge() {
        let mut t = Tap::listening();
        t.start(true, "robo");
        for _ in 0..(CAP * 3) {
            t.code("a.position.x = 1");
        }
        assert!(t.bytes.starts_with(&[LOSS, PC]));
        assert!(t.bytes.len() <= CAP);
    }
    #[test]
    fn switch_resumes_without_replaying_hidden_rows() {
        let mut g = Gate::new();
        let mut h = [0; HEAD];
        g.embed(&mut h, &[MAC, 1, 2, 3]);
        assert_eq!(h[5], 0);
        h[4] = 1;
        g.embed(&mut h, &[4]);
        assert_eq!(&h[8..11], &[MAC, RESUME, 4]);
        let mut cut = [0; HEAD];
        g.embed(&mut cut, &[PC, 2, 4, END]);
        cut[4] = 1;
        g.embed(&mut cut, &[]);
        assert_eq!(cut[5], 0);
        cut[4] = 0;
        g.embed(&mut cut, &[MAC]);
        cut[4] = 1;
        g.embed(&mut cut, &[1; CAP]);
        assert_eq!(&cut[8..11], &[LOSS, MAC, RESUME]);
    }
    #[test]
    fn neutral_until_enabled_and_obeys_switches() {
        let mut t = Tap::default();
        t.start(true, "maru3");
        t.code("scene.add(c);");
        assert!(t.bytes.is_empty());
        let mut g = Gate::new();
        g.off = None;
        assert_eq!(g.frame(true, true, false)[4], 1);
        assert_eq!(g.frame(true, true, true)[4], 2);
        assert_eq!(g.frame(true, false, false)[4], 0);
        assert_eq!(g.frame(false, true, false)[4], 0);
        g.check = Instant::now();
        g.off = Some(".".into());
        assert_eq!(g.frame(true, true, false)[4], 0);
    }
}
