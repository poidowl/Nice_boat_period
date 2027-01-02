//! Optional local RGB24 loop. File access stays off the mixer thread.
use crate::stage::{FPS, FRAME_BYTES, WIDTH};
use std::fs::File;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;

const X: usize = 24;
const ROW: usize = 384 * 3;
const FRAME: usize = ROW * 216;
const RATE: u64 = 12;
const MAX_FRAMES: u64 = RATE * 60;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Position {
    Middle,
    Bottom,
}

#[derive(Clone)]
pub(crate) struct Player {
    position: Position,
    data: Arc<Vec<u8>>,
    talk: Option<Arc<Vec<u8>>>,
    tick: u64,
}

pub(crate) struct Frame<'a> {
    position: Position,
    src: &'a [u8],
    lip: Option<&'a [u8]>,
}

fn load(path: &Path) -> io::Result<Vec<u8>> {
    if !path.is_absolute() || !path.symlink_metadata()?.is_file() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut file = File::open(path)?;
    let meta = file.metadata()?;
    let n = meta.len();
    if !meta.is_file() || n == 0 || n > MAX_FRAMES * FRAME as u64 || n % FRAME as u64 != 0 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut data = Vec::new();
    data.try_reserve_exact(n as usize).map_err(|_| io::ErrorKind::OutOfMemory)?;
    data.resize(n as usize, 0);
    file.read_exact(&mut data)?;
    if file.read(&mut [0])? != 0 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(data)
}

impl Player {
    // Preload at install time on the main thread, before any filler can be selected.
    pub(crate) fn load(work: &Path) -> Option<Self> {
        let path = std::env::var_os("BLACKSHEEP_RGB")
            .map(PathBuf::from)
            .unwrap_or_else(|| work.join("black_sheep.rgb"));
        let position = match std::env::var("BLACKSHEEP_POS").as_deref() {
            Ok("middle") => Position::Middle,
            Ok("bottom") | Err(std::env::VarError::NotPresent) => Position::Bottom,
            _ => return None,
        };
        let data = Arc::new(load(&path).ok()?);
        let talk = load(&path.with_extension("speaking.rgb")).ok().map(Arc::new);
        eprintln!(
            "[black_sheep] ready idle={} talk={}",
            data.len() / FRAME,
            talk.as_ref().map_or(0, |d| d.len() / FRAME)
        );
        Some(Self { position, data, talk, tick: 0 })
    }

    // The sample cursor comes from the actual guest PCM. Never loop the speaking clip.
    pub(crate) fn next(&mut self, cursor: Option<usize>) -> Option<Frame<'_>> {
        let data = &self.data;
        let frame = (self.tick * RATE / u64::from(FPS)) as usize % (data.len() / FRAME);
        self.tick = (self.tick + 1) % ((data.len() / FRAME) as u64 * u64::from(FPS));
        let spoken = cursor.and_then(|n| {
            let i = n / (crate::audio::SAMPLE_RATE as usize / RATE as usize);
            self.talk.as_ref()?.chunks_exact(FRAME).nth(i)
        });
        let src = spoken.unwrap_or(&data[frame * FRAME..(frame + 1) * FRAME]);
        Some(Frame { position: self.position, src, lip: None })
    }

    pub(crate) fn stock_frame<'a>(&'a mut self, cursor: usize, lips: &'a [u8]) -> Option<Frame<'a>> {
        let data = &self.data;
        let i = cursor / (crate::audio::SAMPLE_RATE as usize / RATE as usize);
        // The pre-rendered patch is paired with this exact idle frame.
        let src = data.chunks_exact(FRAME).nth(i % (data.len() / FRAME))?;
        let lip = lips.chunks_exact(crate::sheep_cover::LIP_BYTES).nth(i);
        Some(Frame { position: self.position, src, lip })
    }
}

impl Frame<'_> {
    pub(crate) fn draw(self, canvas: &mut [u8]) -> Option<Position> {
        if canvas.len() != FRAME_BYTES || WIDTH < X + ROW / 3 {
            return None;
        }
        let y = match self.position {
            Position::Middle => 232,
            Position::Bottom => 496,
        };
        let src = self.src;
        let dest = canvas.get_mut(y * WIDTH * 3..(y + 216) * WIDTH * 3)?;
        for (row, pixels) in dest.chunks_exact_mut(WIDTH * 3).zip(src.chunks_exact(ROW)) {
            row[3 * X..3 * X + ROW].copy_from_slice(pixels);
        }
        if let Some(lip) = self.lip {
            for (row, patch) in dest.chunks_exact_mut(WIDTH * 3).skip(136).zip(lip.chunks_exact(84 * 3)) {
                let left = 3 * (X + 160);
                row[left..left + patch.len()].copy_from_slice(patch);
            }
        }
        Some(self.position)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn black_sheep_rejects_partial_and_oversize_loops() {
        let path = std::env::temp_dir().join(format!("black-sheep-{}.rgb", std::process::id()));
        let file = File::create_new(&path).unwrap();
        for n in [0, FRAME as u64 - 1, (MAX_FRAMES + 1) * FRAME as u64] {
            file.set_len(n).unwrap();
            assert!(load(&path).is_err());
        }
        file.set_len(FRAME as u64).unwrap();
        assert_eq!(load(&path).unwrap().len(), FRAME);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn black_sheep_tracks_guest_pcm() {
        let mut p = Player {
            position: Position::Bottom,
            data: Arc::new(vec![1; FRAME]),
            talk: Some(Arc::new([vec![3; FRAME], vec![4; FRAME]].concat())),
            tick: 0,
        };
        for (cursor, expected) in [(None, 1), (Some(0), 3), (Some(1999), 3), (Some(2000), 4), (Some(4000), 1)]
        {
            assert_eq!(p.next(cursor).unwrap().src[0], expected);
        }
    }

    #[test]
    fn black_sheep_exact_bounds_and_twelve_fps() {
        for (position, y) in [(Position::Middle, 232), (Position::Bottom, 496)] {
            let mut player = Player {
                position,
                data: Arc::new([vec![1; FRAME], vec![2; FRAME]].concat()),
                talk: None,
                tick: 0,
            };
            let mut canvas = vec![0; FRAME_BYTES];
            assert!(player.next(None).unwrap().draw(&mut canvas[..10]).is_none());
            player.tick = 0;
            for expected in [1, 1, 1, 2, 2, 1] {
                assert!(player.next(None).unwrap().draw(&mut canvas).is_some());
                assert_eq!(canvas[(y * WIDTH + X) * 3], expected);
                assert_eq!(canvas[((y + 215) * WIDTH + X + 384) * 3 - 1], expected);
            }
            assert_eq!(canvas.iter().filter(|&&b| b != 0).count(), FRAME);
        }
    }
}
