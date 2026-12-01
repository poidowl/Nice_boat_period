//! Direct FFmpeg dual-pipe broadcast muxer (`pipe:0` RGB24 video + `/tmp/*.pcm` FIFO 24 kHz s16le audio).
//! Uses separate video and audio writer threads so UNIX FIFO open() and rawvideo probing never deadlock.

use std::collections::VecDeque;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::audio::{chunk_mouth_open, SAMPLE_RATE};
use crate::fuse::AirState;
use crate::stage::{render_frame, SubtitleOverlay, FPS, FRAME_BYTES, HEIGHT, WIDTH};

pub const SAMPLES_PER_FRAME: usize = (SAMPLE_RATE / FPS) as usize; // 800 samples @ 24 kHz / 30 fps

pub struct Utterance {
    pub state: AirState,
    pub speaker: String,
    pub samples: Vec<i16>,
    pub overlay: Option<SubtitleOverlay>,
    pub post_pad_frames: u32,
}

#[derive(Clone)]
pub enum AirTarget {
    LocalMp4(PathBuf),
    Rtmp(String),
}

struct ActiveClip {
    utt: Utterance,
    sample_cursor: usize,
    pad_left: u32,
}

struct SharedQueue {
    mode: AirState,
    nice_boat_reason: Option<String>,
    queue: VecDeque<Utterance>,
    current: Option<ActiveClip>,
    stop_stream: bool,
}

pub struct AirEngine {
    shared: Arc<Mutex<SharedQueue>>,
    video_worker: Option<JoinHandle<()>>,
    audio_worker: Option<JoinHandle<()>>,
    ffmpeg: Child,
    fifo_path: PathBuf,
}

impl AirEngine {
    pub fn spawn(target: AirTarget, sw_encode: bool, realtime: bool) -> Result<Self, String> {
        let fifo_path = PathBuf::from(format!("/tmp/mini_bunshinkyoku_{}.pcm", std::process::id()));
        let _ = std::fs::remove_file(&fifo_path);
        let mk = Command::new("mkfifo").arg(&fifo_path).status().map_err(|e| e.to_string())?;
        if !mk.success() {
            return Err("mkfifo_failed".into());
        }

        let mut cmd = Command::new("ffmpeg");
        cmd.args(["-y", "-loglevel", "warning"])
            .args(["-f", "rawvideo", "-pix_fmt", "rgb24"])
            .args(["-s", &format!("{}x{}", WIDTH, HEIGHT), "-r", &FPS.to_string(), "-i", "pipe:0"])
            .args(["-thread_queue_size", "512", "-f", "s16le", "-ar", &SAMPLE_RATE.to_string(), "-ac", "1"])
            .arg("-i").arg(&fifo_path);

        if cfg!(target_os = "macos") && !sw_encode {
            cmd.args(["-c:v", "h264_videotoolbox", "-b:v", "3500k", "-maxrate", "4000k", "-bufsize", "7000k"]);
        } else {
            cmd.args(["-c:v", "libx264", "-preset", "veryfast", "-tune", "zerolatency", "-crf", "21"]);
        }
        cmd.args(["-pix_fmt", "yuv420p", "-g", "60"])
            .args(["-c:a", "aac", "-b:a", "128k", "-ar", "48000", "-ac", "2"]);

        match target {
            AirTarget::LocalMp4(path) => {
                cmd.args(["-movflags", "+faststart"]).arg(path);
            }
            AirTarget::Rtmp(url) => {
                cmd.args(["-f", "flv"]).arg(url);
            }
        }

        let mut ffmpeg = cmd.stdin(Stdio::piped()).stderr(Stdio::inherit()).spawn().map_err(|e| e.to_string())?;
        let mut video_in = ffmpeg.stdin.take().ok_or("missing_ffmpeg_stdin")?;

        let (audio_tx, audio_rx) = mpsc::sync_channel::<Vec<u8>>(32);
        let fifo_bg = fifo_path.clone();
        let audio_worker = thread::spawn(move || {
            let Ok(mut audio_out) = OpenOptions::new().write(true).open(&fifo_bg) else { return; };
            while let Ok(pkt) = audio_rx.recv() {
                if audio_out.write_all(&pkt).is_err() {
                    break;
                }
            }
        });

        let shared = Arc::new(Mutex::new(SharedQueue {
            mode: AirState::Live,
            nice_boat_reason: None,
            queue: VecDeque::new(),
            current: None,
            stop_stream: false,
        }));

        let shared_bg = Arc::clone(&shared);
        let video_worker = thread::spawn(move || {
            let mut frame_buf = vec![0u8; FRAME_BYTES];
            let mut pcm_chunk = vec![0i16; SAMPLES_PER_FRAME];
            let mut frame_idx = 0u64;
            let start_clock = Instant::now();

            loop {
                let (state, speaker, mouth, overlay, should_stop) = {
                    let mut st = shared_bg.lock().unwrap();
                    if st.stop_stream {
                        (st.mode, String::new(), 0.0, None, true)
                    } else if st.mode == AirState::NiceBoat {
                        pcm_chunk.fill(0);
                        (AirState::NiceBoat, String::new(), 0.0, None, false)
                    } else {
                        if st.current.is_none() {
                            if let Some(next_utt) = st.queue.pop_front() {
                                let pad = next_utt.post_pad_frames;
                                st.current = Some(ActiveClip { utt: next_utt, sample_cursor: 0, pad_left: pad });
                            }
                        }
                        if let Some(active) = st.current.as_mut() {
                            pcm_chunk.fill(0);
                            if active.sample_cursor < active.utt.samples.len() {
                                let end = (active.sample_cursor + SAMPLES_PER_FRAME).min(active.utt.samples.len());
                                let n = end - active.sample_cursor;
                                pcm_chunk[..n].copy_from_slice(&active.utt.samples[active.sample_cursor..end]);
                                active.sample_cursor = end;
                            } else if active.pad_left > 0 {
                                active.pad_left -= 1;
                            }
                            let m = chunk_mouth_open(&pcm_chunk);
                            let out_tup = (
                                active.utt.state,
                                active.utt.speaker.clone(),
                                m,
                                active.utt.overlay.clone(),
                                false,
                            );
                            if active.sample_cursor >= active.utt.samples.len() && active.pad_left == 0 {
                                st.current = None;
                            }
                            out_tup
                        } else {
                            pcm_chunk.fill(0);
                            (AirState::Live, String::from("ぬくみ"), 0.0, None, false)
                        }
                    }
                };

                if should_stop {
                    break;
                }

                render_frame(&mut frame_buf, state, frame_idx, &speaker, mouth, overlay.as_ref());
                let mut pcm_bytes = Vec::with_capacity(SAMPLES_PER_FRAME * 2);
                for &s in &pcm_chunk {
                    pcm_bytes.extend_from_slice(&s.to_le_bytes());
                }
                if video_in.write_all(&frame_buf).is_err() || audio_tx.send(pcm_bytes).is_err() {
                    break;
                }
                frame_idx += 1;
                if realtime {
                    let target_t = Duration::from_nanos(frame_idx * 1_000_000_000 / (FPS as u64));
                    if let Some(rem) = target_t.checked_sub(start_clock.elapsed()) {
                        thread::sleep(rem);
                    }
                }
            }
        });

        Ok(Self {
            shared,
            video_worker: Some(video_worker),
            audio_worker: Some(audio_worker),
            ffmpeg,
            fifo_path,
        })
    }

    pub fn enqueue(&self, utt: Utterance) {
        let mut st = self.shared.lock().unwrap();
        if st.mode != AirState::NiceBoat {
            st.queue.push_back(utt);
        }
    }

    pub fn queued_or_playing(&self) -> bool {
        let st = self.shared.lock().unwrap();
        st.current.is_some() || !st.queue.is_empty()
    }

    pub fn current_mode(&self) -> (AirState, Option<String>) {
        let st = self.shared.lock().unwrap();
        (st.mode, st.nice_boat_reason.clone())
    }

    pub fn trigger_nice_boat(&self, reason: &str) {
        let mut st = self.shared.lock().unwrap();
        st.mode = AirState::NiceBoat;
        st.nice_boat_reason = Some(reason.to_string());
        st.current = None;
        st.queue.clear();
    }

    pub fn shutdown(mut self) {
        if let Ok(mut st) = self.shared.lock() {
            st.stop_stream = true;
        }
        if let Some(h) = self.video_worker.take() {
            let _ = h.join();
        }
        if let Some(h) = self.audio_worker.take() {
            let _ = h.join();
        }
        let _ = self.ffmpeg.wait();
        let _ = std::fs::remove_file(&self.fifo_path);
    }
}
