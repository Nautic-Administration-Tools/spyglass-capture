//! sherpa-onnx 2.0.4 through its C interface. The library is loaded when it is needed, from the
//! folder where Spyglass unpacked it. Only this file and its part `speakers` call it.
use super::Ask;
use libloading::os::windows::{Library, LOAD_WITH_ALTERED_SEARCH_PATH};
use spyglass_core::ai::SpeechModel;
use std::{
    ffi::{c_char, c_void, CStr, CString},
    path::Path,
};

const RATE: i32 = super::cut::RATE as i32;
/// The structures of the library end with choices that are not used here. Zero means "the usual".
const REST: usize = 4096;

/// The start of `SherpaOnnxOfflineRecognizerConfig`.
#[repr(C)]
struct RecognizerConfig {
    rate: i32,
    features: i32,
    encoder: *const c_char,
    decoder: *const c_char,
    joiner: *const c_char,
    paraformer: *const c_char,
    nemo_ctc: *const c_char,
    whisper_encoder: *const c_char,
    whisper_decoder: *const c_char,
    whisper_language: *const c_char,
    whisper_task: *const c_char,
    whisper_tail: i32,
    whisper_token_times: i32,
    whisper_segment_times: i32,
    tdnn: *const c_char,
    tokens: *const c_char,
    threads: i32,
    debug: i32,
    provider: *const c_char,
    model_type: *const c_char,
    rest: [u8; REST],
}

/// The start of `SherpaOnnxVadModelConfig`.
#[repr(C)]
struct SilenceConfig {
    model: *const c_char,
    threshold: f32,
    min_silence: f32,
    min_speech: f32,
    window: i32,
    max_speech: f32,
    /// These first fields are a structure of their own, which ends on a multiple of eight.
    gap: i32,
    rate: i32,
    threads: i32,
    provider: *const c_char,
    debug: i32,
    rest: [u8; REST],
}

/// The start of `SherpaOnnxOfflineRecognizerResult`. Only read through a pointer.
#[repr(C)]
struct Answer {
    text: *const c_char,
    times: *const f32,
    count: i32,
    tokens: *const c_char,
    each: *const *const c_char,
}

#[repr(C)]
struct SpeechSegment {
    start: i64,
    samples: *mut f32,
    count: i32,
}

type Handle = *const c_void;

macro_rules! functions {
    ($name:ident { $($field:ident: $symbol:literal, $kind:ty;)* }) => {
        struct $name {
            $($field: $kind,)*
            /// Keeps the functions valid, so it is dropped last.
            _library: Library,
        }
        impl $name {
            fn load(folder: &Path) -> Result<Self, String> {
                let path = folder.join("sherpa-onnx-c-api.dll");
                let missing = |e: libloading::Error| {
                    format!("The speech engine cannot be loaded. Remove and download it again in the settings ({e})")
                };
                // SAFETY: a library that was checked when it was downloaded, by its full path. Its
                // own folder is searched first for the libraries that it needs.
                unsafe {
                    let library = Library::load_with_flags(path, LOAD_WITH_ALTERED_SEARCH_PATH)
                        .map_err(missing)?;
                    Ok(Self {
                        // SAFETY: the types are those of the header of this version.
                        $($field: *library.get::<$kind>(concat!($symbol, "\0").as_bytes()).map_err(missing)?,)*
                        _library: library,
                    })
                }
            }
        }
    };
}

functions!(Recognizing {
    create: "SherpaOnnxCreateOfflineRecognizer", unsafe extern "C" fn(*const RecognizerConfig) -> Handle;
    destroy: "SherpaOnnxDestroyOfflineRecognizer", unsafe extern "C" fn(Handle);
    stream: "SherpaOnnxCreateOfflineStream", unsafe extern "C" fn(Handle) -> Handle;
    end_stream: "SherpaOnnxDestroyOfflineStream", unsafe extern "C" fn(Handle);
    accept: "SherpaOnnxAcceptWaveformOffline", unsafe extern "C" fn(Handle, i32, *const f32, i32);
    decode: "SherpaOnnxDecodeOfflineStream", unsafe extern "C" fn(Handle, Handle);
    answer: "SherpaOnnxGetOfflineStreamResult", unsafe extern "C" fn(Handle) -> *const Answer;
    end_answer: "SherpaOnnxDestroyOfflineRecognizerResult", unsafe extern "C" fn(*const Answer);
});

functions!(Detecting {
    create: "SherpaOnnxCreateVoiceActivityDetector", unsafe extern "C" fn(*const SilenceConfig, f32) -> Handle;
    destroy: "SherpaOnnxDestroyVoiceActivityDetector", unsafe extern "C" fn(Handle);
    accept: "SherpaOnnxVoiceActivityDetectorAcceptWaveform", unsafe extern "C" fn(Handle, *const f32, i32);
    flush: "SherpaOnnxVoiceActivityDetectorFlush", unsafe extern "C" fn(Handle);
    speaking: "SherpaOnnxVoiceActivityDetectorDetected", unsafe extern "C" fn(Handle) -> i32;
    front: "SherpaOnnxVoiceActivityDetectorFront", unsafe extern "C" fn(Handle) -> *const SpeechSegment;
    empty: "SherpaOnnxVoiceActivityDetectorEmpty", unsafe extern "C" fn(Handle) -> i32;
    pop: "SherpaOnnxVoiceActivityDetectorPop", unsafe extern "C" fn(Handle);
    end_segment: "SherpaOnnxDestroySpeechSegment", unsafe extern "C" fn(*const SpeechSegment);
});

mod speakers;
pub use speakers::Speakers;

/// What was heard in one piece: the text, and when there are any, the parts of words with their time
/// in milliseconds. A part that starts a word starts with a space.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Heard {
    pub text: String,
    pub words: Vec<(u64, String)>,
}

pub struct Engine {
    calls: Recognizing,
    model: Handle,
}

fn text(value: &str) -> CString {
    CString::new(value).unwrap_or_default()
}

fn path(folder: &Path, name: &str) -> CString {
    text(&folder.join(name).to_string_lossy())
}

impl Engine {
    pub fn load(ask: &Ask) -> Result<Self, String> {
        let calls = Recognizing::load(&ask.engine)?;
        let folder = &ask.model_folder;
        let (encoder, decoder) = (path(folder, "encoder.onnx"), path(folder, "decoder.onnx"));
        let (joiner, tokens) = (path(folder, "joiner.onnx"), path(folder, "tokens.txt"));
        let (language, task) = (text(&ask.language), text("transcribe"));
        let (provider, transducer) = (text("cpu"), text("nemo_transducer"));
        // SAFETY: numbers and pointers may all be zero.
        let mut config: RecognizerConfig = unsafe { std::mem::zeroed() };
        if ask.model == SpeechModel::Parakeet {
            config.encoder = encoder.as_ptr();
            config.decoder = decoder.as_ptr();
            config.joiner = joiner.as_ptr();
            config.model_type = transducer.as_ptr();
        } else {
            config.whisper_encoder = encoder.as_ptr();
            config.whisper_decoder = decoder.as_ptr();
            config.whisper_language = language.as_ptr();
            config.whisper_task = task.as_ptr();
        }
        config.tokens = tokens.as_ptr();
        config.threads = i32::try_from(ask.threads).unwrap_or(1);
        config.provider = provider.as_ptr();
        // SAFETY: every text outlives this call, and the library copies what it keeps.
        let model = unsafe { (calls.create)(&config) };
        if model.is_null() {
            return Err(
                "The speech model cannot be loaded. Remove and download it again in the settings"
                    .into(),
            );
        }
        Ok(Self { calls, model })
    }

    pub fn hear(&self, samples: &[f32]) -> Result<Heard, String> {
        let count = i32::try_from(samples.len()).map_err(|_| "The piece of sound is too long")?;
        let c = &self.calls;
        // SAFETY: the stream and the answer are used only between their creation and their end,
        // and the samples outlive the call that copies them.
        unsafe {
            let stream = (c.stream)(self.model);
            if stream.is_null() {
                return Err("The speech engine has not enough memory".into());
            }
            (c.accept)(stream, RATE, samples.as_ptr(), count);
            (c.decode)(self.model, stream);
            let answer = (c.answer)(stream);
            let heard = match answer.is_null() {
                true => Heard::default(),
                false => read(&*answer),
            };
            if !answer.is_null() {
                (c.end_answer)(answer);
            }
            (c.end_stream)(stream);
            Ok(heard)
        }
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        // SAFETY: made by `create`, and not used after this.
        unsafe { (self.calls.destroy)(self.model) }
    }
}

/// # Safety
/// `from` is null or a text that ends with a zero and outlives the call.
unsafe fn copy(from: *const c_char) -> String {
    if from.is_null() {
        return String::new();
    }
    // SAFETY: as the caller promises.
    unsafe { CStr::from_ptr(from) }
        .to_string_lossy()
        .into_owned()
}

/// # Safety
/// The answer comes from the library and was not given back yet.
unsafe fn read(answer: &Answer) -> Heard {
    let count = usize::try_from(answer.count).unwrap_or(0);
    let mut words = Vec::new();
    // SAFETY: both lists have `count` items when they are there.
    unsafe {
        if !answer.times.is_null() && !answer.each.is_null() {
            for i in 0..count {
                let part = copy(*answer.each.add(i)).replace('▁', " ");
                let ms = (f64::from(*answer.times.add(i)).max(0.0) * 1000.0) as u64;
                words.push((ms, part));
            }
        }
        Heard {
            text: copy(answer.text),
            words,
        }
    }
}

/// Finds where somebody speaks.
pub struct Silences {
    calls: Detecting,
    detector: Handle,
    waiting: Vec<f32>,
    /// Samples since somebody started to speak.
    speaking: usize,
}

const WINDOW: usize = 512;
/// Somebody who does not pause at all, or a song. `Cutter` keeps the sound a little longer than this.
const LONGEST_SPEECH: usize = 40 * RATE as usize;

impl Silences {
    pub fn load(engine: &Path, folder: &Path) -> Result<Self, String> {
        let calls = Detecting::load(engine)?;
        let (model, provider) = (path(folder, "silero_vad.onnx"), text("cpu"));
        // SAFETY: numbers and pointers may all be zero.
        let mut config: SilenceConfig = unsafe { std::mem::zeroed() };
        config.model = model.as_ptr();
        // Lower than usual: a word too many is easy to remove, a lost one is never seen.
        config.threshold = 0.35;
        config.min_silence = 0.35;
        config.min_speech = 0.2;
        config.window = WINDOW as i32;
        config.max_speech = 24.0;
        config.rate = RATE;
        config.threads = 1;
        config.provider = provider.as_ptr();
        // SAFETY: every text outlives this call, and the library copies what it keeps.
        let detector = unsafe { (calls.create)(&config, 60.0) };
        if detector.is_null() {
            return Err("The part that finds silences cannot be loaded. Remove and download it again in the settings".into());
        }
        Ok(Self {
            calls,
            detector,
            waiting: Vec::new(),
            speaking: 0,
        })
    }

    /// Returns the speech that ended.
    pub fn feed(&mut self, samples: &[f32]) -> Vec<(u64, u64)> {
        self.waiting.extend_from_slice(samples);
        let whole = self.waiting.len() / WINDOW * WINDOW;
        let mut found = Vec::new();
        for window in self.waiting[..whole].as_chunks::<WINDOW>().0 {
            // SAFETY: the library copies the samples, and the detector is still there.
            unsafe {
                (self.calls.accept)(self.detector, window.as_ptr(), WINDOW as i32);
                let speaks = (self.calls.speaking)(self.detector) != 0;
                self.speaking = if speaks { self.speaking + WINDOW } else { 0 };
                if self.speaking > LONGEST_SPEECH {
                    (self.calls.flush)(self.detector);
                    self.speaking = 0;
                }
            }
            found.extend(self.ended());
        }
        self.waiting.drain(..whole);
        found
    }

    pub fn finish(&mut self) -> Vec<(u64, u64)> {
        let mut last = std::mem::take(&mut self.waiting);
        last.resize(WINDOW, 0.0);
        let mut found = self.feed(&last);
        // SAFETY: the detector is still there.
        unsafe { (self.calls.flush)(self.detector) };
        found.extend(self.ended());
        found
    }

    fn ended(&self) -> Vec<(u64, u64)> {
        let c = &self.calls;
        let mut found = Vec::new();
        // SAFETY: a segment is read before it is given back, and only when there is one.
        unsafe {
            while (c.empty)(self.detector) == 0 {
                let segment = (c.front)(self.detector);
                if segment.is_null() {
                    break;
                }
                let start = u64::try_from((*segment).start).unwrap_or(0);
                found.push((start, start + u64::try_from((*segment).count).unwrap_or(0)));
                (c.end_segment)(segment);
                (c.pop)(self.detector);
            }
        }
        found
    }
}

impl Drop for Silences {
    fn drop(&mut self) {
        // SAFETY: made by `create`, and not used after this.
        unsafe { (self.calls.destroy)(self.detector) }
    }
}
