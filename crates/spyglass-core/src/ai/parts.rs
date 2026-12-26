//! What can be downloaded for the work on this computer. Every file is fixed by its size and
//! SHA-256, so nothing else than what was tested is ever used. The user agrees to each part.
use super::{
    job::{Want, Work},
    settings::{AiSettings, SpeechModel, TextLevel},
};
use crate::files;
use serde::{Deserialize, Serialize};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Part {
    /// sherpa-onnx, runs the speech models.
    SpeechEngine,
    /// Silero, finds the silences.
    Silences,
    Parakeet,
    WhisperSmall,
    WhisperTurbo,
    /// pyannote and WeSpeaker, tell who speaks.
    Speakers,
    /// llama.cpp, runs the vision model.
    VisionEngine,
    Vision,
    /// pdfium, reads PDF files.
    Pdf,
}

/// One download. An archive is unpacked and then removed.
#[derive(Clone, Copy, Debug)]
pub struct Download {
    pub url: &'static str,
    /// Its name in the folder of the part.
    pub name: &'static str,
    pub bytes: u64,
    pub sha256: &'static str,
    pub archive: bool,
}

/// Shown while a part is offered, and in the settings.
#[derive(Clone, Copy, Debug)]
pub struct About {
    /// The folder below `ai/engines`. It holds the version, so another version is another folder.
    pub folder: &'static str,
    pub name: &'static str,
    pub licence: &'static str,
    pub from: &'static str,
    pub downloads: &'static [Download],
}

const fn file(url: &'static str, name: &'static str, bytes: u64, sha256: &'static str) -> Download {
    Download {
        url,
        name,
        bytes,
        sha256,
        archive: false,
    }
}

const fn archive(
    url: &'static str,
    name: &'static str,
    bytes: u64,
    sha256: &'static str,
) -> Download {
    Download {
        url,
        name,
        bytes,
        sha256,
        archive: true,
    }
}

const SPEECH_ENGINE: About = About {
    folder: "sherpa-onnx-2.0.4",
    name: "Speech engine (sherpa-onnx 2.0.4)",
    licence: "Apache-2.0",
    from: "github.com/k2-fsa/sherpa-onnx",
    downloads: &[archive(
        "https://github.com/k2-fsa/sherpa-onnx/releases/download/v2.0.4/sherpa-onnx-v2.0.4-win-x64-shared-MT-MinSizeRel-no-tts-lib.tar.bz2",
        "sherpa-onnx.tar.bz2",
        7_168_064,
        "b4bd82e3e7aa3ea41e1f2f086fbcf6bc0189dbef86e7fd1cfc813c90e434e302",
    )],
};
const SILENCES: About = About {
    folder: "silero-vad",
    name: "Finds silences (Silero)",
    licence: "MIT",
    from: "github.com/snakers4/silero-vad",
    downloads: &[file(
        "https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/silero_vad.onnx",
        "silero_vad.onnx",
        643_854,
        "9e2449e1087496d8d4caba907f23e0bd3f78d91fa552479bb9c23ac09cbb1fd6",
    )],
};
const PARAKEET: About = About {
    folder: "parakeet-tdt-0.6b-v3",
    name: "Parakeet TDT 0.6B v3",
    licence: "CC-BY-4.0, by NVIDIA",
    from: "huggingface.co/csukuangfj",
    downloads: &[
        file(
            "https://huggingface.co/csukuangfj/sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8/resolve/1b9656b62082e659d631466eedad15e7fa75b2e0/encoder.int8.onnx",
            "encoder.onnx",
            653_312_901,
            "75746d7d8c3c386eb12e4a853f97bc821c577f2635aba078777ed3466c5dfd2f",
        ),
        file(
            "https://huggingface.co/csukuangfj/sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8/resolve/1b9656b62082e659d631466eedad15e7fa75b2e0/decoder.int8.onnx",
            "decoder.onnx",
            11_845_274,
            "0222a86147299d4dee90edf95b6d13827edb42ad8b7c9cf0b2582f030937c0b5",
        ),
        file(
            "https://huggingface.co/csukuangfj/sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8/resolve/1b9656b62082e659d631466eedad15e7fa75b2e0/joiner.int8.onnx",
            "joiner.onnx",
            6_355_277,
            "cbd02f3696e9944970111fb439d9c3fd365a80374565f13f2b9c7007d253fc98",
        ),
        file(
            "https://huggingface.co/csukuangfj/sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8/resolve/1b9656b62082e659d631466eedad15e7fa75b2e0/tokens.txt",
            "tokens.txt",
            93_939,
            "d58544679ea4bc6ac563d1f545eb7d474bd6cfa467f0a6e2c1dc1c7d37e3c35d",
        ),
    ],
};
const WHISPER_SMALL: About = About {
    folder: "whisper-small",
    name: "Whisper small",
    licence: "MIT, by OpenAI",
    from: "huggingface.co/csukuangfj",
    downloads: &[
        file(
            "https://huggingface.co/csukuangfj/sherpa-onnx-whisper-small/resolve/8f3c18b358db4d1f2fc1eae49d75cd20989e4309/small-encoder.int8.onnx",
            "encoder.onnx",
            112_442_483,
            "4cbe7b22fa9026b843b60a68640c747de05bafb1a11b57edc0e66c232d9f33a9",
        ),
        file(
            "https://huggingface.co/csukuangfj/sherpa-onnx-whisper-small/resolve/8f3c18b358db4d1f2fc1eae49d75cd20989e4309/small-decoder.int8.onnx",
            "decoder.onnx",
            262_226_114,
            "acad50b5c782696e91b55914cc5ab4f756f1532f76e22aa6fc615f39fb69a8ee",
        ),
        file(
            "https://huggingface.co/csukuangfj/sherpa-onnx-whisper-small/resolve/8f3c18b358db4d1f2fc1eae49d75cd20989e4309/small-tokens.txt",
            "tokens.txt",
            816_730,
            "b34b360dbb493e781e479794586d661700670d65564001f23024971d1f2fa126",
        ),
    ],
};
const WHISPER_TURBO: About = About {
    folder: "whisper-large-v3-turbo",
    name: "Whisper large-v3-turbo",
    licence: "MIT, by OpenAI",
    from: "huggingface.co/csukuangfj",
    downloads: &[
        file(
            "https://huggingface.co/csukuangfj/sherpa-onnx-whisper-turbo/resolve/2ca6ff69fc878651b770880507669577ac41c2ff/turbo-encoder.int8.onnx",
            "encoder.onnx",
            674_716_297,
            "b02dcdf54f348741e93fe732b67d933c8dcb6735655f710640143081db38878b",
        ),
        file(
            "https://huggingface.co/csukuangfj/sherpa-onnx-whisper-turbo/resolve/2ca6ff69fc878651b770880507669577ac41c2ff/turbo-decoder.int8.onnx",
            "decoder.onnx",
            361_080_764,
            "20accd02388482eb3a46bd615631adfdc85e1eb2c7db9ea3f02a40ffe6b81547",
        ),
        file(
            "https://huggingface.co/csukuangfj/sherpa-onnx-whisper-turbo/resolve/2ca6ff69fc878651b770880507669577ac41c2ff/turbo-tokens.txt",
            "tokens.txt",
            816_730,
            "b34b360dbb493e781e479794586d661700670d65564001f23024971d1f2fa126",
        ),
    ],
};
const SPEAKERS: About = About {
    folder: "speakers-pyannote3-resnet34",
    name: "Tells speakers apart",
    licence: "MIT, by CNRS (pyannote), and CC-BY-4.0, by WeSpeaker",
    from: "huggingface.co/csukuangfj",
    downloads: &[
        file(
            "https://huggingface.co/csukuangfj/sherpa-onnx-pyannote-segmentation-3-0/resolve/9403a6902bb58e3d5ae8c7e77c3422de279db2e0/model.onnx",
            "turns.onnx",
            5_992_913,
            "220ad67ca923bef2fa91f2390c786097bf305bceb5e261d4af67b38e938e1079",
        ),
        file(
            "https://huggingface.co/csukuangfj/speaker-embedding-models/resolve/7829dca2f727a909e19d85983779c16db91a8f98/wespeaker_en_voxceleb_resnet34_LM.onnx",
            "voice.onnx",
            26_530_589,
            "ce2c5db3fb2c438f1d58de35577c951bc27ea0d41ef74968de4a480a1a59e39b",
        ),
    ],
};
const VISION_ENGINE: About = About {
    folder: "llama-b13718",
    name: "Vision engine (llama.cpp b13718)",
    licence: "MIT",
    from: "github.com/ggml-org/llama.cpp",
    downloads: &[archive(
        "https://github.com/ggml-org/llama.cpp/releases/download/b13718/llama-b13718-bin-win-vulkan-x64.zip",
        "llama.zip",
        31_191_918,
        "5d23e70dfc05201518b05ec7d5b3f475c8a068febf9faf86e79d6d717597f5af",
    )],
};
const VISION: About = About {
    folder: "qwen3-vl-4b",
    name: "Qwen3-VL 4B",
    licence: "Apache-2.0, by Alibaba Cloud",
    from: "huggingface.co/Qwen",
    downloads: &[
        file(
            "https://huggingface.co/Qwen/Qwen3-VL-4B-Instruct-GGUF/resolve/1cd86afb9a95c410a6038ab3b40d8b578c892266/Qwen3VL-4B-Instruct-Q4_K_M.gguf",
            "model.gguf",
            2_497_281_664,
            "66358cb18bb6b3b1b6675aa412c7a88ef01d228f481184d13668e5201c730a0a",
        ),
        file(
            "https://huggingface.co/Qwen/Qwen3-VL-4B-Instruct-GGUF/resolve/1cd86afb9a95c410a6038ab3b40d8b578c892266/mmproj-Qwen3VL-4B-Instruct-Q8_0.gguf",
            "mmproj.gguf",
            453_974_304,
            "30ba2c7dd3127a4561b6cba9d13d0f711c91bdb38742e2f56d73c8cb596bd06d",
        ),
    ],
};
const PDF: About = About {
    folder: "pdfium-8230",
    name: "PDF reader (pdfium)",
    licence: "BSD-3-Clause and Apache-2.0",
    from: "github.com/bblanchon/pdfium-binaries",
    downloads: &[archive(
        "https://github.com/bblanchon/pdfium-binaries/releases/download/chromium/8230/pdfium-win-x64.tgz",
        "pdfium.tgz",
        4_169_186,
        "87e9e231c61305fb571cd18e2fa19f9d95a2f3604bd2214a82153da9bfaebdfa",
    )],
};

/// Written last, so a part without it is not complete.
const READY: &str = "ready.json";

impl Part {
    pub const ALL: [Self; 9] = [
        Self::SpeechEngine,
        Self::Silences,
        Self::Parakeet,
        Self::WhisperSmall,
        Self::WhisperTurbo,
        Self::Speakers,
        Self::VisionEngine,
        Self::Vision,
        Self::Pdf,
    ];

    pub fn about(self) -> &'static About {
        match self {
            Self::SpeechEngine => &SPEECH_ENGINE,
            Self::Silences => &SILENCES,
            Self::Parakeet => &PARAKEET,
            Self::WhisperSmall => &WHISPER_SMALL,
            Self::WhisperTurbo => &WHISPER_TURBO,
            Self::Speakers => &SPEAKERS,
            Self::VisionEngine => &VISION_ENGINE,
            Self::Vision => &VISION,
            Self::Pdf => &PDF,
        }
    }

    pub fn bytes(self) -> u64 {
        self.about().downloads.iter().map(|d| d.bytes).sum()
    }

    /// `ai` is `Paths::ai`.
    pub fn folder(self, ai: &Path) -> PathBuf {
        ai.join("engines").join(self.about().folder)
    }
    pub fn is_ready(self, ai: &Path) -> bool {
        self.folder(ai).join(READY).is_file()
    }
    pub fn mark_ready(self, ai: &Path) -> io::Result<()> {
        let about = format!("{{\"name\": {:?}}}\n", self.about().name);
        files::write_atomic(&self.folder(ai).join(READY), about.as_bytes())
    }
    pub fn remove(self, ai: &Path) -> io::Result<()> {
        // First the mark: half of a part must not look complete.
        let _ = fs::remove_file(self.folder(ai).join(READY));
        fs::remove_dir_all(self.folder(ai))
    }

    pub fn of_speech(model: SpeechModel) -> [Self; 3] {
        let model = match model {
            SpeechModel::Parakeet => Self::Parakeet,
            SpeechModel::WhisperSmall => Self::WhisperSmall,
            SpeechModel::WhisperTurbo => Self::WhisperTurbo,
        };
        [Self::SpeechEngine, Self::Silences, model]
    }

    pub const OF_VISION: [Self; 2] = [Self::VisionEngine, Self::Vision];

    fn agreed_file(self, ai: &Path) -> PathBuf {
        ai.join("agreed").join(self.about().folder)
    }
    /// The user agreed to download these. The worker does it the next time it runs, also without a
    /// job, so start it after this.
    pub fn agree(parts: &[Self], ai: &Path) -> io::Result<()> {
        parts
            .iter()
            .try_for_each(|p| files::write_atomic(&p.agreed_file(ai), b""))
    }
    pub fn is_agreed(self, ai: &Path) -> bool {
        self.agreed_file(ai).is_file()
    }
    /// Stops the download. What came in already is kept for the next time.
    pub fn withdraw(self, ai: &Path) {
        let _ = fs::remove_file(self.agreed_file(ai));
    }
}

/// What a job needs, whether it is there or not. `careful` is also true for the fields of rules.
pub fn needed(work: &Work, settings: &AiSettings, careful: bool) -> Vec<Part> {
    let mut parts = Vec::new();
    if work.want.contains(&Want::Transcript) {
        parts.extend(Part::of_speech(
            work.speech_model.unwrap_or(settings.speech_model),
        ));
        // What starts by itself has nobody to ask, so it uses this only when it is there.
        if settings.tell_speakers && work.by_hand() {
            parts.push(Part::Speakers);
        }
    }
    let is_pdf = work
        .file
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("pdf"));
    let reads = work.want.contains(&Want::Text) || work.want.contains(&Want::Describe);
    if is_pdf && reads {
        parts.push(Part::Pdf);
    }
    let level = work.text_level.unwrap_or(settings.text_level);
    let careful = careful || (work.want.contains(&Want::Text) && level == TextLevel::Careful);
    let here = settings.online_for(work.by_hand(), work.online).is_none();
    if here && (careful || work.want.contains(&Want::Describe)) {
        parts.extend(Part::OF_VISION);
    }
    parts
}

pub fn missing(parts: &[Part], ai: &Path) -> Vec<Part> {
    parts.iter().copied().filter(|p| !p.is_ready(ai)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::OnlineService;

    #[test]
    fn every_part_is_fixed_and_comes_over_https() {
        for part in Part::ALL {
            let about = part.about();
            assert!(!about.downloads.is_empty() && part.bytes() > 0);
            for d in about.downloads {
                assert!(d.url.starts_with("https://"), "{}", d.url);
                assert!(d.sha256.len() == 64 && d.sha256.bytes().all(|b| b.is_ascii_hexdigit()));
                assert!(!d.url.contains("/main/"), "{} can change", d.url);
            }
        }
    }

    #[test]
    fn a_job_needs_only_the_parts_it_uses() {
        let mut settings = AiSettings::default();
        let work = |file: &str, want: &[Want]| Work {
            file: file.into(),
            want: want.to_vec(),
            ..Default::default()
        };
        let picture = work("a.png", &[Want::Text]);
        assert!(needed(&picture, &settings, false).is_empty());
        assert_eq!(needed(&picture, &settings, true), Part::OF_VISION);
        assert_eq!(
            needed(&work("a.PDF", &[Want::Text]), &settings, false),
            [Part::Pdf]
        );
        let speech = needed(&work("a.m4a", &[Want::Transcript]), &settings, false);
        assert_eq!(speech[..3], Part::of_speech(SpeechModel::Parakeet));
        assert_eq!(speech[3..], [Part::Speakers]);
        let by_itself = Work {
            by_itself: true,
            ..work("a.m4a", &[Want::Transcript])
        };
        assert_eq!(needed(&by_itself, &settings, false).len(), 3);
        settings.tell_speakers = false;
        let without = needed(&work("a.m4a", &[Want::Transcript]), &settings, false);
        assert_eq!(without.len(), 3);
        let mut describe = work("a.png", &[Want::Describe]);
        assert_eq!(needed(&describe, &settings, false), Part::OF_VISION);
        settings.online.service = Some(OnlineService::ChatGpt);
        assert_eq!(needed(&describe, &settings, false), Part::OF_VISION);
        describe.online = Some(true);
        assert!(needed(&describe, &settings, false).is_empty());
    }

    #[test]
    fn a_part_counts_only_when_it_is_complete() {
        let ai = tempfile::tempdir().unwrap();
        fs::create_dir_all(Part::Pdf.folder(ai.path())).unwrap();
        assert_eq!(missing(&[Part::Pdf], ai.path()), [Part::Pdf]);
        Part::Pdf.mark_ready(ai.path()).unwrap();
        assert!(missing(&[Part::Pdf], ai.path()).is_empty());
        Part::Pdf.remove(ai.path()).unwrap();
        assert!(!Part::Pdf.is_ready(ai.path()));
        Part::agree(&[Part::Pdf], ai.path()).unwrap();
        assert!(Part::Pdf.is_agreed(ai.path()));
        Part::Pdf.withdraw(ai.path());
        assert!(!Part::Pdf.is_agreed(ai.path()));
    }
}
