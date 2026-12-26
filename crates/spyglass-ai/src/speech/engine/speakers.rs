//! When somebody speaks, and voices as numbers.
use super::{path, text, Handle, Library, LOAD_WITH_ALTERED_SEARCH_PATH, RATE, REST};
use std::{
    ffi::{c_char, CString},
    path::Path,
};

/// `SherpaOnnxOfflineSpeakerSegmentationModelConfig`. The first two are a structure of their own,
/// which ends on a multiple of eight.
#[repr(C)]
struct TurnsConfig {
    model: *const c_char,
    step: f32,
    gap: i32,
    threads: i32,
    debug: i32,
    provider: *const c_char,
}

/// `SherpaOnnxSpeakerEmbeddingExtractorConfig`.
#[repr(C)]
struct VoiceConfig {
    model: *const c_char,
    threads: i32,
    debug: i32,
    provider: *const c_char,
}

/// The start of `SherpaOnnxOfflineSpeakerDiarizationConfig`.
#[repr(C)]
struct SpeakersConfig {
    turns: TurnsConfig,
    voice: VoiceConfig,
    /// 0: found with the threshold.
    count: i32,
    threshold: f32,
    confidence: i32,
    min_on: f32,
    min_off: f32,
    rest: [u8; REST],
}

/// `SherpaOnnxOfflineSpeakerDiarizationSegment`.
#[repr(C)]
struct Found {
    from: f32,
    to: f32,
    _speaker: i32,
    _confidence: f32,
}

functions!(Telling {
    create: "SherpaOnnxCreateOfflineSpeakerDiarization", unsafe extern "C" fn(*const SpeakersConfig) -> Handle;
    destroy: "SherpaOnnxDestroyOfflineSpeakerDiarization", unsafe extern "C" fn(Handle);
    process: "SherpaOnnxOfflineSpeakerDiarizationProcess", unsafe extern "C" fn(Handle, *const f32, i32) -> Handle;
    count: "SherpaOnnxOfflineSpeakerDiarizationResultGetNumSegments", unsafe extern "C" fn(Handle) -> i32;
    sorted: "SherpaOnnxOfflineSpeakerDiarizationResultSortByStartTime", unsafe extern "C" fn(Handle) -> *const Found;
    end_sorted: "SherpaOnnxOfflineSpeakerDiarizationDestroySegment", unsafe extern "C" fn(*const Found);
    end_result: "SherpaOnnxOfflineSpeakerDiarizationDestroyResult", unsafe extern "C" fn(Handle);
    create_voice: "SherpaOnnxCreateSpeakerEmbeddingExtractor", unsafe extern "C" fn(*const VoiceConfig) -> Handle;
    destroy_voice: "SherpaOnnxDestroySpeakerEmbeddingExtractor", unsafe extern "C" fn(Handle);
    size: "SherpaOnnxSpeakerEmbeddingExtractorDim", unsafe extern "C" fn(Handle) -> i32;
    stream: "SherpaOnnxSpeakerEmbeddingExtractorCreateStream", unsafe extern "C" fn(Handle) -> Handle;
    ready: "SherpaOnnxSpeakerEmbeddingExtractorIsReady", unsafe extern "C" fn(Handle, Handle) -> i32;
    compute: "SherpaOnnxSpeakerEmbeddingExtractorComputeEmbedding", unsafe extern "C" fn(Handle, Handle) -> *const f32;
    end_print: "SherpaOnnxSpeakerEmbeddingExtractorDestroyEmbedding", unsafe extern "C" fn(*const f32);
    accept: "SherpaOnnxOnlineStreamAcceptWaveform", unsafe extern "C" fn(Handle, i32, *const f32, i32);
    finish: "SherpaOnnxOnlineStreamInputFinished", unsafe extern "C" fn(Handle);
    end_stream: "SherpaOnnxDestroyOnlineStream", unsafe extern "C" fn(Handle);
});

/// Somebody speaks without a break. In samples of the block that was given.
pub type Turn = std::ops::Range<usize>;

pub struct Speakers {
    calls: Telling,
    /// Null after a problem while loading, for `drop`.
    turns: Handle,
    voices: Handle,
}

impl Speakers {
    /// `folder` is that of `Part::Speakers`.
    pub fn load(engine: &Path, folder: &Path, threads: usize) -> Result<Self, String> {
        let calls = Telling::load(engine)?;
        let (turns, voice): (CString, CString) =
            (path(folder, "turns.onnx"), path(folder, "voice.onnx"));
        let provider = text("cpu");
        let threads = i32::try_from(threads).unwrap_or(1);
        let voice = VoiceConfig {
            model: voice.as_ptr(),
            threads,
            debug: 0,
            provider: provider.as_ptr(),
        };
        // SAFETY: numbers and pointers may all be zero.
        let mut config: SpeakersConfig = unsafe { std::mem::zeroed() };
        config.turns.model = turns.as_ptr();
        // A finer step takes more than twice as long and finds the same voices.
        config.turns.step = 0.25;
        config.turns.threads = threads;
        config.turns.provider = provider.as_ptr();
        config.count = -1;
        // The library also says which turns are of one voice, but puts two people together too
        // easily. So it is kept from joining much, and `voices` compares the turns.
        config.threshold = 0.3;
        config.min_on = 0.2;
        config.min_off = 0.1;
        // SAFETY: every text outlives these calls, and the library copies what it keeps.
        let made = unsafe {
            let voices = (calls.create_voice)(&voice);
            config.voice = voice;
            let turns = (calls.create)(&config);
            Self {
                calls,
                turns,
                voices,
            }
        };
        match made.turns.is_null() || made.voices.is_null() {
            true => Err("The part that tells speakers apart cannot be loaded. Remove and download it again in the settings".into()),
            false => Ok(made),
        }
    }

    pub fn turns(&self, samples: &[f32]) -> Result<Vec<Turn>, String> {
        let count = i32::try_from(samples.len()).map_err(|_| "The piece of sound is too long")?;
        let c = &self.calls;
        let place = |seconds: f32| {
            let at = (f64::from(seconds.max(0.0)) * f64::from(RATE)) as usize;
            at.min(samples.len())
        };
        let mut turns = Vec::new();
        // SAFETY: the result and its list are used only between their creation and their end, and
        // the list has as many items as the library says.
        unsafe {
            let result = (c.process)(self.turns, samples.as_ptr(), count);
            if result.is_null() {
                return Ok(turns);
            }
            let found = usize::try_from((c.count)(result)).unwrap_or(0);
            let list = (c.sorted)(result);
            if !list.is_null() {
                for i in 0..found {
                    let one = &*list.add(i);
                    turns.push(place(one.from)..place(one.to));
                }
                (c.end_sorted)(list);
            }
            (c.end_result)(result);
        }
        turns.retain(|t| !t.is_empty());
        Ok(turns)
    }

    /// The voice in this sound, or nothing when it is too short.
    pub fn print(&self, samples: &[f32]) -> Vec<f32> {
        let Ok(count) = i32::try_from(samples.len()) else {
            return Vec::new();
        };
        let c = &self.calls;
        let mut print = Vec::new();
        // SAFETY: the stream and the numbers are used only between their creation and their end, and
        // there are as many numbers as the library says.
        unsafe {
            let stream = (c.stream)(self.voices);
            if stream.is_null() {
                return print;
            }
            (c.accept)(stream, RATE, samples.as_ptr(), count);
            (c.finish)(stream);
            if (c.ready)(self.voices, stream) != 0 {
                let numbers = (c.compute)(self.voices, stream);
                if !numbers.is_null() {
                    let size = usize::try_from((c.size)(self.voices)).unwrap_or(0);
                    print.extend_from_slice(std::slice::from_raw_parts(numbers, size));
                    (c.end_print)(numbers);
                }
            }
            (c.end_stream)(stream);
        }
        print
    }
}

impl Drop for Speakers {
    fn drop(&mut self) {
        // SAFETY: made by the library, and not used after this.
        unsafe {
            if !self.turns.is_null() {
                (self.calls.destroy)(self.turns);
            }
            if !self.voices.is_null() {
                (self.calls.destroy_voice)(self.voices);
            }
        }
    }
}
