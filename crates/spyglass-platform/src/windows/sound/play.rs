//! Plays an edit on the usual speakers, on a thread of its own. Nothing runs while nothing plays.
use super::{Ready, SoundFile};
use crate::sound::{Playing, Speaker, CHANNELS, RATE};
use spyglass_core::sound::{Edit, Render};
use std::{
    path::{Path, PathBuf},
    sync::{
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
        Arc, Mutex, MutexGuard, PoisonError,
    },
    thread::JoinHandle,
    time::Duration,
};
use windows::Win32::{
    Media::Audio::{
        eConsole, eRender, IAudioClient, IAudioRenderClient, IMMDeviceEnumerator,
        MMDeviceEnumerator, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
        AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, WAVEFORMATEX,
    },
    System::Com::{CoCreateInstance, CLSCTX_ALL},
};

const IEEE_FLOAT: u16 = 3;
const FORMAT: WAVEFORMATEX = WAVEFORMATEX {
    wFormatTag: IEEE_FLOAT,
    nChannels: CHANNELS,
    nSamplesPerSec: RATE,
    nAvgBytesPerSec: RATE * CHANNELS as u32 * 4,
    nBlockAlign: CHANNELS * 4,
    wBitsPerSample: 32,
    cbSize: 0,
};
/// 200 ms in units of 100 ns.
const BUFFER: i64 = 2_000_000;

enum Order {
    Play {
        edit: Edit,
        from_ms: u64,
        round: u64,
    },
    Halt,
}

#[derive(Default)]
struct Shared {
    now: Playing,
    /// Goes up with each order, so that an old stretch of playing does not overwrite a new one.
    round: u64,
    started_ms: u64,
}

fn lock(shared: &Mutex<Shared>) -> MutexGuard<'_, Shared> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

pub struct Player {
    file: PathBuf,
    shared: Arc<Mutex<Shared>>,
    thread: Option<(Sender<Order>, JoinHandle<()>)>,
}

impl Player {
    /// Opens nothing until something is played.
    pub fn new(file: &Path) -> Self {
        Self {
            file: file.into(),
            shared: Arc::default(),
            thread: None,
        }
    }

    fn halt(&mut self) -> MutexGuard<'_, Shared> {
        if let Some((orders, _)) = &self.thread {
            let _ = orders.send(Order::Halt);
        }
        let mut shared = lock(&self.shared);
        shared.round += 1;
        shared.now.playing = false;
        shared
    }
}

impl Speaker for Player {
    fn play(&mut self, edit: &Edit, from_ms: u64) {
        let round = {
            let mut shared = lock(&self.shared);
            shared.round += 1;
            shared.started_ms = from_ms;
            shared.now = Playing {
                playing: true,
                position_ms: from_ms,
                problem: None,
            };
            shared.round
        };
        let alive = self.thread.as_ref().is_some_and(|(_, t)| !t.is_finished());
        if !alive {
            let (orders, heard) = mpsc::channel();
            let (file, shared) = (self.file.clone(), self.shared.clone());
            let thread = std::thread::Builder::new().spawn(move || run(&file, &shared, &heard));
            match thread {
                Ok(thread) => self.thread = Some((orders, thread)),
                Err(e) => {
                    let mut shared = lock(&self.shared);
                    shared.now.playing = false;
                    shared.now.problem = Some(format!("The sound could not be played: {e}"));
                    return;
                }
            }
        }
        if let Some((orders, _)) = &self.thread {
            let edit = edit.clone();
            let _ = orders.send(Order::Play {
                edit,
                from_ms,
                round,
            });
        }
    }

    fn pause(&mut self) {
        drop(self.halt());
    }

    fn stop(&mut self) {
        let mut shared = self.halt();
        shared.now.position_ms = shared.started_ms;
    }

    fn now(&self) -> Playing {
        lock(&self.shared).now.clone()
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        // Without the sender the thread ends, and its file and memory with it.
        if let Some((orders, thread)) = self.thread.take() {
            drop(orders);
            let _ = thread.join();
        }
    }
}

fn run(file: &Path, shared: &Mutex<Shared>, orders: &Receiver<Order>) {
    let mut open: Option<SoundFile> = None;
    let mut next = None;
    loop {
        let order = match next.take() {
            Some(order) => order,
            None => match orders.recv() {
                Ok(order) => order,
                Err(_) => return,
            },
        };
        let Order::Play {
            edit,
            from_ms,
            round,
        } = order
        else {
            // A file that rests is not held: it can get another name, and its memory is free.
            open = None;
            continue;
        };
        let played = match &mut open {
            Some(sound) => Ok(sound),
            None => SoundFile::open(file, RATE, CHANNELS).map(|sound| open.insert(sound)),
        }
        .and_then(|sound| play(sound, &edit, from_ms, round, shared, orders));
        let mut state = lock(shared);
        match played {
            Ok(order) => next = order,
            Err(problem) if state.round == round => state.now.problem = Some(problem),
            Err(_) => {}
        }
        if next.is_none() {
            open = None;
            if state.round == round {
                state.now.playing = false;
            }
        }
    }
}

/// The speakers of this moment, stopped and released when dropped.
struct Out {
    client: IAudioClient,
    render: IAudioRenderClient,
    size: u32,
    _ready: Ready,
}

impl Out {
    fn open() -> Result<Self, String> {
        let ready = Ready::start()?;
        let cannot = |e| format!("There is no speaker to play on: {e}");
        // SAFETY: COM is ready on this thread, and the format lives through the call.
        unsafe {
            let devices: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).map_err(cannot)?;
            let device = devices
                .GetDefaultAudioEndpoint(eRender, eConsole)
                .map_err(cannot)?;
            let client: IAudioClient = device.Activate(CLSCTX_ALL, None).map_err(cannot)?;
            let flags =
                AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
            client
                .Initialize(AUDCLNT_SHAREMODE_SHARED, flags, BUFFER, 0, &FORMAT, None)
                .map_err(cannot)?;
            let size = client.GetBufferSize().map_err(cannot)?;
            let render = client.GetService().map_err(cannot)?;
            Ok(Self {
                client,
                render,
                size,
                _ready: ready,
            })
        }
    }

    /// Frames that still wait to be heard.
    fn waiting(&self) -> Result<u32, String> {
        // SAFETY: the client is initialised.
        unsafe { self.client.GetCurrentPadding() }.map_err(|e| format!("The sound stopped: {e}"))
    }

    fn give(&self, samples: &[f32]) -> Result<(), String> {
        let frames = (samples.len() / usize::from(CHANNELS)) as u32;
        let cannot = |e| format!("The sound stopped: {e}");
        // SAFETY: the buffer holds `frames` frames of two floats until it is released.
        unsafe {
            let data = self.render.GetBuffer(frames).map_err(cannot)?;
            std::ptr::copy_nonoverlapping(samples.as_ptr().cast::<u8>(), data, samples.len() * 4);
            self.render.ReleaseBuffer(frames, 0).map_err(cannot)
        }
    }
}

impl Drop for Out {
    fn drop(&mut self) {
        // SAFETY: the client is alive. Stopping one that never started is harmless.
        let _ = unsafe { self.client.Stop() };
    }
}

/// Until the end of the edit, or the next order, which is returned.
fn play(
    sound: &mut SoundFile,
    edit: &Edit,
    from_ms: u64,
    round: u64,
    shared: &Mutex<Shared>,
    orders: &Receiver<Order>,
) -> Result<Option<Order>, String> {
    let out = Out::open()?;
    let mut render = Render::new(edit, RATE, CHANNELS, from_ms);
    let channels = usize::from(CHANNELS);
    let (mut held, mut given, mut ended, mut started) = (Vec::new(), 0u64, false, false);
    loop {
        let waiting = out.waiting()?;
        let room = (out.size - waiting) as usize * channels;
        while !ended && held.len() < room {
            match render.next(sound)? {
                Some(more) => held.extend(more),
                None => ended = true,
            }
        }
        let count = room.min(held.len());
        if count > 0 {
            out.give(&held[..count])?;
            held.drain(..count);
            given += (count / channels) as u64;
        }
        if !started {
            // SAFETY: the client is initialised and filled.
            unsafe { out.client.Start() }.map_err(|e| format!("The sound did not start: {e}"))?;
            started = true;
        }
        let waiting = out.waiting()?;
        {
            let mut state = lock(shared);
            if state.round == round {
                let heard = given.saturating_sub(u64::from(waiting));
                state.now.position_ms = from_ms + heard * 1000 / u64::from(RATE);
            }
        }
        if ended && held.is_empty() && waiting == 0 {
            return Ok(None);
        }
        match orders.recv_timeout(Duration::from_millis(15)) {
            Ok(order) => return Ok(Some(order)),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return Ok(None),
        }
    }
}
