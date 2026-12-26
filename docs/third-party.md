# Third-party code

Files ported from other projects. Libraries used through Cargo are not listed here.

| File | Source | Copyright and licence | Changes |
|---|---|---|---|
| None yet | | | |

## Downloaded when the user asks for it

Nothing of this is in the package or the installer. Spyglass shows the name, size, licence and source before each download, and accepts only files with the size and SHA-256 that are written in `crates/spyglass-core/src/ai/parts.rs`. The parts go to `ai\engines` in the data folder and can be deleted in the settings.

| Part | Used for | Size | Copyright and licence | Source |
|---|---|---|---|---|
| sherpa-onnx 2.0.4, with ONNX Runtime | Running the speech models | 7 MB | k2-fsa, Apache-2.0; ONNX Runtime: Microsoft, MIT | github.com/k2-fsa/sherpa-onnx |
| Silero VAD | Finding silences | 1 MB | Silero Team, MIT | github.com/snakers4/silero-vad |
| Parakeet TDT 0.6B v3 | Transcripts | 672 MB | NVIDIA, CC-BY-4.0. Converted to ONNX with 8-bit numbers by the sherpa-onnx project | huggingface.co/nvidia/parakeet-tdt-0.6b-v3 |
| Whisper small | Transcripts | 375 MB | OpenAI, MIT. Converted as above | github.com/openai/whisper |
| Whisper large-v3-turbo | Transcripts | 1.04 GB | OpenAI, MIT. Converted as above | github.com/openai/whisper |
| pyannote segmentation 3.0 | Finding when somebody speaks | 6 MB | CNRS, MIT. Converted to ONNX by the sherpa-onnx project | huggingface.co/pyannote/segmentation-3.0 |
| WeSpeaker ResNet34-LM | Telling voices apart | 27 MB | The WeSpeaker authors, CC-BY-4.0. Trained on VoxCeleb | huggingface.co/Wespeaker/wespeaker-voxceleb-resnet34-LM |
| llama.cpp b13718, Vulkan | Running the vision model | 31 MB | The ggml authors, MIT | github.com/ggml-org/llama.cpp |
| Qwen3-VL 4B Instruct, 4-bit | Descriptions, careful text, values of folder rules | 2.95 GB | Alibaba Cloud, Apache-2.0 | huggingface.co/Qwen/Qwen3-VL-4B-Instruct-GGUF |
| pdfium 8230 | Reading PDF files | 4 MB | The PDFium authors, BSD-3-Clause and Apache-2.0 | github.com/bblanchon/pdfium-binaries |

The declarations of the functions of sherpa-onnx (`spyglass-ai/src/speech/engine.rs` and `engine/speakers.rs`) and pdfium (`spyglass-ai/src/read/pdf/ffi.rs`) are written for Spyglass after their public headers. No code was copied.

Text in pictures is read by Windows itself (`Windows.Media.Ocr`).

The Codex program of OpenAI, for reading with a ChatGPT subscription, is installed by the user. Spyglass only starts it.
