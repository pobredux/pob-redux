//! Read-aloud audio for Phonon, VoxCPM2 and speech servers.

use std::collections::VecDeque;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use ptts::checkpoint::{Checkpoint, ResolveOptions};
use ptts::preprocess::Lang;
use ptts::synth::{DeviceKind, Quant, SpeechOptions, Synth};
use rubato::audioadapter_buffers::direct::InterleavedSlice;
use rubato::{Fft, FixedSync, Resampler};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, State};

use crate::stretch::Stretcher;

const MODEL_BASE: &str = "https://huggingface.co/gradium/phonon-31m-en/resolve/8f7a37c94a4c58b04c8287300c53f11d2e208eae";
const VOICE_BASE: &str = "https://huggingface.co/gradium/phonon-voices/resolve/0ee17205f254b5abc43b266c8a0f215565c352f7";

struct File {
    name: &'static str,
    bytes: u64,
    sha256: &'static str,
}

const MODEL_FILES: &[File] = &[
    File { name: "config.json", bytes: 4_634, sha256: "b5d0f88353638370d94035b7d73d7d6577c0554d78f8d7ecfd40490aae39ae85" },
    File { name: "generation_config.json", bytes: 220, sha256: "ffb086e8f531b10a43bfd17a56069f90b649171a55aae98b5e9a28c8411cffc0" },
    File { name: "processor_config.json", bytes: 747, sha256: "1ba08d75f0aba95fb494e8264e65e6b3e6b0b50981e1d49f183cb70eed58cfee" },
    File { name: "tokenizer.json", bytes: 277_967, sha256: "691a00068fa7b989f2f3e5ae5daa2d1a5bb319f2d5360deafcfb19a8bb6e7936" },
    File { name: "tokenizer_config.json", bytes: 575, sha256: "17d12cf8dee2891506648bb1d5657e26fb165263686d0e2ef311513488d6446f" },
    File { name: "default-voice.safetensors", bytes: 256_136, sha256: "dc537478eaadc1a5257fcda2e3501ab81e14c111a5d95a5838f350db2afd0f1a" },
    File { name: "model.q8.gguf", bytes: 64_512_352, sha256: "a7d9aad2cd6dc66473f24a08bc6d2939030ef4d751ef82349361fbef3272dbae" },
];

struct Voice {
    id: &'static str,
    name: &'static str,
    file: &'static str,
    sha256: &'static str,
}

const VOICE_BYTES: u64 = 256_136;
const VOICES: &[Voice] = &[
    Voice { id: "zoey", name: "Zoey", file: "NbpkqMVS3CJeq2j8", sha256: "97c7f8c253413574406ab80dd23f49c3ebb2517163b00a9bf86b9c4cf43e7e23" },
    Voice { id: "harper", name: "Harper", file: "4SZHfMpw-p46Ywgs", sha256: "6b3da6e2d796a20c51af892c482bd6509fb88267a221aff83c870843dee2a123" },
    Voice { id: "easton", name: "Easton", file: "LMDIYE0Oa377Qh6Z", sha256: "45c582673cb20edb04ddcca2b5a8865ddfb0a82599efadb269021e87d20fbdd4" },
    Voice { id: "russell", name: "Russell", file: "_6Aslh2DxfmnRLmP", sha256: "beae9e4030efce0a935fcb0f807dc0784d598bcaa87ad4aacb047436b1eaa411" },
    Voice { id: "maeve", name: "Maeve", file: "6PWnV0Nq4wu7RVBT", sha256: "56494ee67d533ad227ff0dfd0b1c13ff5aa91f1ad6e596e66c2986ba3005e844" },
    Voice { id: "hugh", name: "Hugh", file: "YyKcxPG7iIgS3jsK", sha256: "3169d74b47a54d1eb15e4c243f56393abe9fe90c7e1c308ecf96ee67618b152a" },
    Voice { id: "toby", name: "Toby", file: "dME3IWyZBvmh1n1q", sha256: "09ab315c7f4b72b4d71e66cb756184cedfb1f14d222d096e115bf95bfe7b29dc" },
    Voice { id: "aldric", name: "Master Aldric", file: "gSgG5Tor0GPEnqzC", sha256: "a83430cc022b85c83753f859f9e44f406651646dab994fced8ef7a9a88005971" },
    Voice { id: "mortlake", name: "Old Mortlake", file: "lX3LavMNdlIbgEHH", sha256: "d3f9429205e5906dcd3c78edaf7c9d5148c7e389e34c82c86f72f154adb5d923" },
];

static SPEAKING: AtomicBool = AtomicBool::new(false);
static CURRENT: AtomicU64 = AtomicU64::new(0);

/// True while a reply is playing, so the wake word does not hear the app's own voice.
pub fn speaking() -> bool {
    SPEAKING.load(Ordering::Relaxed)
}

pub(crate) fn generation() -> u64 {
    CURRENT.load(Ordering::SeqCst)
}

#[derive(Default)]
pub struct TtsState {
    synth: Mutex<Option<Arc<Synth>>>,
}

#[derive(Serialize)]
pub struct VoiceStatus {
    id: &'static str,
    name: &'static str,
    installed: bool,
}

#[derive(Serialize)]
pub struct TtsStatus {
    installed: bool,
    bytes: u64,
    voices: Vec<VoiceStatus>,
}

#[derive(Serialize, Clone)]
pub struct Progress {
    pub(crate) done: u64,
    pub(crate) total: u64,
}

fn model_dir(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(app.path().app_local_data_dir().map_err(|e| e.to_string())?.join("models").join("phonon-31m-en"))
}

fn has(path: &Path, bytes: u64) -> bool {
    std::fs::metadata(path).is_ok_and(|m| m.len() == bytes)
}

fn installed(dir: &Path) -> bool {
    MODEL_FILES.iter().all(|f| has(&dir.join(f.name), f.bytes))
}

fn voice_path(dir: &Path, v: &Voice) -> PathBuf {
    dir.join("voices").join(format!("{}.safetensors", v.id))
}

#[tauri::command]
pub fn tts_status(app: AppHandle) -> TtsStatus {
    let dir = model_dir(&app).unwrap_or_default();
    TtsStatus {
        installed: installed(&dir),
        bytes: MODEL_FILES.iter().map(|f| f.bytes).sum(),
        voices: VOICES.iter().map(|v| VoiceStatus { id: v.id, name: v.name, installed: has(&voice_path(&dir, v), VOICE_BYTES) }).collect(),
    }
}

pub(crate) struct PendingFile(pub PathBuf);

impl Drop for PendingFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

pub(crate) async fn download(client: &reqwest::Client, url: &str, path: &Path, bytes: u64, sha256: &str, mut progress: impl FnMut(u64)) -> Result<(), String> {
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let part = PendingFile(path.with_extension(format!("part-{}-{}", std::process::id(), SEQ.fetch_add(1, Ordering::Relaxed))));
    let _ = std::fs::remove_file(path.with_extension("part"));
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let host = url.split('/').nth(2).unwrap_or(url);
    let mut res = client.get(url).send().await.map_err(|e| format!("could not reach {host}: {e}"))?;
    if !res.status().is_success() {
        return Err(format!("{host} returned {}", res.status()));
    }
    let mut file = std::fs::File::create(&part.0).map_err(|e| format!("{}: {e}", part.0.display()))?;
    let mut hash = Sha256::new();
    let mut done = 0u64;
    while let Some(chunk) = res.chunk().await.map_err(|e| format!("the download stopped: {e}"))? {
        hash.update(&chunk);
        file.write_all(&chunk).map_err(|e| format!("{}: {e}", part.0.display()))?;
        done += chunk.len() as u64;
        progress(done);
    }
    drop(file);
    let digest: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if done != bytes || digest != sha256 {
        return Err("The download does not match the published file, so it was deleted. Try again.".into());
    }
    std::fs::rename(&part.0, path).map_err(|e| format!("{}: {e}", path.display()))
}

pub(crate) fn client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent(concat!("pob-redux/", env!("CARGO_PKG_VERSION")))
        .read_timeout(Duration::from_secs(30))
        .build()
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn tts_install(app: AppHandle, state: State<'_, TtsState>, on_progress: Channel<Progress>) -> Result<(), String> {
    static LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _guard = LOCK.lock().await;
    let dir = model_dir(&app)?;
    let client = client()?;
    let total: u64 = MODEL_FILES.iter().map(|f| f.bytes).sum();
    let mut before = 0u64;
    let mut reported = u64::MAX;
    for f in MODEL_FILES {
        let path = dir.join(f.name);
        if !has(&path, f.bytes) {
            download(&client, &format!("{MODEL_BASE}/{}", f.name), &path, f.bytes, f.sha256, |done| {
                let pct = (before + done) * 100 / total;
                if pct != reported {
                    reported = pct;
                    let _ = on_progress.send(Progress { done: before + done, total });
                }
            })
            .await?;
        }
        before += f.bytes;
    }
    *state.synth.lock().unwrap() = None;
    Ok(())
}

#[tauri::command]
pub async fn tts_voice_install(app: AppHandle, state: State<'_, TtsState>, voice: String) -> Result<(), String> {
    static LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _guard = LOCK.lock().await;
    let v = VOICES.iter().find(|v| v.id == voice).ok_or_else(|| format!("Unknown voice: {voice}"))?;
    let path = voice_path(&model_dir(&app)?, v);
    if !has(&path, VOICE_BYTES) {
        download(&client()?, &format!("{VOICE_BASE}/voices/{}.safetensors", v.file), &path, VOICE_BYTES, v.sha256, |_| {}).await?;
        *state.synth.lock().unwrap() = None;
    }
    Ok(())
}

#[tauri::command]
pub async fn tts_remove(app: AppHandle) -> Result<(), String> {
    CURRENT.fetch_add(1, Ordering::SeqCst);
    tauri::async_runtime::spawn_blocking(move || {
        *app.state::<TtsState>().synth.lock().unwrap() = None;
        let dir = model_dir(&app)?;
        match std::fs::remove_dir_all(&dir) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(format!("{}: {e}", dir.display())),
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

fn synth(app: &AppHandle) -> Result<Arc<Synth>, String> {
    let state = app.state::<TtsState>();
    let mut slot = state.synth.lock().unwrap();
    if let Some(s) = slot.as_ref() {
        return Ok(s.clone());
    }
    let dir = model_dir(app)?;
    if !installed(&dir) {
        return Err("The speech voice is not downloaded. Download it in Settings > Experimental.".into());
    }
    let fail = |e: ptts::Error| format!("The speech voice could not be loaded: {e}");
    let checkpoint = Checkpoint::resolve(&dir, ResolveOptions { quant: Quant::Q80, weights: None }).map_err(fail)?;
    let mut builder = checkpoint.builder(Lang::En).device(DeviceKind::Cpu);
    for v in VOICES {
        let path = voice_path(&dir, v);
        if has(&path, VOICE_BYTES) {
            builder = builder.add_voice(v.id, path);
        }
    }
    let mut synth = builder.build().map_err(fail)?;
    checkpoint.register_voices(&mut synth);
    let synth = Arc::new(synth);
    *slot = Some(synth.clone());
    Ok(synth)
}

type Queue = Arc<Mutex<VecDeque<f32>>>;

fn open_output(queue: Queue) -> Result<(cpal::Stream, u32), String> {
    let device = cpal::default_host().default_output_device().ok_or("No speakers or headphones were found.")?;
    let supported = device.default_output_config().map_err(|e| format!("The speakers could not be opened: {e}"))?;
    let rate = supported.sample_rate();
    let channels = supported.channels().max(1) as usize;
    let format = supported.sample_format();
    let config: cpal::StreamConfig = supported.into();
    fn build<T>(device: &cpal::Device, config: cpal::StreamConfig, channels: usize, queue: Queue) -> Result<cpal::Stream, cpal::Error>
    where
        T: cpal::SizedSample + cpal::FromSample<f32>,
    {
        device.build_output_stream(
            config,
            move |data: &mut [T], _: &cpal::OutputCallbackInfo| {
                let mut q = queue.lock().unwrap();
                for frame in data.chunks_mut(channels) {
                    let s = q.pop_front().unwrap_or(0.0);
                    frame.iter_mut().for_each(|x| *x = T::from_sample(s));
                }
            },
            |e| log::warn!("tts: speakers: {e}"),
            None,
        )
    }
    let stream = match format {
        cpal::SampleFormat::F32 => build::<f32>(&device, config, channels, queue),
        cpal::SampleFormat::I16 => build::<i16>(&device, config, channels, queue),
        cpal::SampleFormat::I32 => build::<i32>(&device, config, channels, queue),
        cpal::SampleFormat::U16 => build::<u16>(&device, config, channels, queue),
        other => return Err(format!("The speakers use a sample format this app cannot write ({other:?}).")),
    }
    .map_err(|e| format!("The speakers could not be opened: {e}"))?;
    stream.play().map_err(|e| format!("The speakers could not start: {e}"))?;
    Ok((stream, rate))
}

fn speak(app: &AppHandle, text: &str, voice: &str, speed: f32, id: u64) -> Result<(), String> {
    let synth = synth(app)?;
    let queue: Queue = Arc::new(Mutex::new(VecDeque::new()));
    let (_stream, out_rate) = open_output(queue.clone())?;
    let opts = SpeechOptions::default().voice(if voice.is_empty() { "default" } else { voice });
    let stream = synth.stream_with(text, &opts).map_err(|e| format!("Speech failed: {e}"))?;
    let in_rate = stream.sample_rate() as usize;
    let mut resampler = Fft::<f32>::new(in_rate, out_rate as usize, 1024, 1, FixedSync::Input).map_err(|e| e.to_string())?;
    let mut stretch = Stretcher::new(in_rate as u32, speed);
    let live = || CURRENT.load(Ordering::SeqCst) == id;
    let mut pending: Vec<f32> = Vec::new();
    let mut push = |pending: &mut Vec<f32>, flush: bool| {
        if flush && !pending.is_empty() {
            let n = resampler.input_frames_next();
            pending.resize(pending.len().div_ceil(n) * n, 0.0);
        }
        while pending.len() >= resampler.input_frames_next() {
            let n = resampler.input_frames_next();
            if let Ok(input) = InterleavedSlice::new(&pending[..n], 1, n) {
                if let Ok(out) = resampler.process(&input, None) {
                    queue.lock().unwrap().extend(out.take_data());
                }
            }
            pending.drain(..n);
        }
    };
    for chunk in stream {
        if !live() {
            break;
        }
        pending.extend(stretch.push(&chunk.map_err(|e| format!("Speech failed: {e}"))?));
        push(&mut pending, false);
    }
    pending.extend(stretch.flush());
    push(&mut pending, true);
    while live() && !queue.lock().unwrap().is_empty() {
        std::thread::sleep(Duration::from_millis(30));
    }
    queue.lock().unwrap().clear();
    std::thread::sleep(Duration::from_millis(150));
    Ok(())
}

#[tauri::command]
pub async fn tts_speak(app: AppHandle, text: String, voice: String, speed: Option<f32>) -> Result<(), String> {
    let id = CURRENT.fetch_add(1, Ordering::SeqCst) + 1;
    SPEAKING.store(true, Ordering::SeqCst);
    let speed = speed.unwrap_or(1.0);
    let result = tauri::async_runtime::spawn_blocking(move || speak(&app, &text, &voice, speed, id)).await.map_err(|e| e.to_string());
    if CURRENT.load(Ordering::SeqCst) == id {
        tokio::time::sleep(Duration::from_millis(300)).await;
        if CURRENT.load(Ordering::SeqCst) == id {
            SPEAKING.store(false, Ordering::SeqCst);
        }
    }
    result?
}

#[tauri::command]
pub fn tts_stop() {
    CURRENT.fetch_add(1, Ordering::SeqCst);
    SPEAKING.store(false, Ordering::SeqCst);
}

/// A speech server the user runs, reached through the OpenAI `/v1/audio/speech` API.
/// vLLM-Omni and llama.cpp-omni both serve VoxCPM2 this way, which speaks languages Phonon does not.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpeechServer {
    url: String,
    model: String,
    /// A WAV file whose voice every answer is read in. Without one the server picks a voice per request.
    reference: Option<String>,
    /// What is said in the reference file; servers that accept it copy the voice more closely.
    reference_text: Option<String>,
    #[serde(skip)]
    api_key: Option<String>,
}

impl SpeechServer {
    pub(crate) fn local(url: String, model: &str, reference: String, api_key: String) -> Self {
        Self { url, model: model.into(), reference: Some(reference), reference_text: None, api_key: Some(api_key) }
    }
}

/// Sentences joined up to about 300 characters, so the first one plays while the rest are made.
fn sentences(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        cur.push(c);
        // Chinese and Japanese end a sentence without a space, and carry more per character.
        let cjk = matches!(c, '。' | '！' | '？');
        let end = cjk || (matches!(c, '.' | '!' | '?' | '…') && chars.peek().is_none_or(|n| n.is_whitespace()));
        if end && cur.trim().chars().count() >= if cjk { 12 } else { 40 } {
            out.push(cur.trim().to_string());
            cur.clear();
        }
    }
    if !cur.trim().is_empty() {
        out.push(cur.trim().to_string());
    }
    let mut joined: Vec<String> = Vec::new();
    for s in out {
        // The first sentence goes alone so it starts playing sooner.
        let merge = joined.len() > 1;
        match joined.last_mut() {
            Some(last) if merge && last.chars().count() + s.chars().count() < 300 => {
                last.push(' ');
                last.push_str(&s);
            }
            _ => joined.push(s),
        }
    }
    joined
}

/// Mono samples and their rate from a WAV file: 16, 24 or 32-bit PCM, or 32-bit float.
fn wav_samples(bytes: &[u8]) -> Result<(Vec<f32>, u32), String> {
    let bad = || "The speech server did not send a WAV file.".to_string();
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err(bad());
    }
    let u16_at = |i: usize| u16::from_le_bytes([bytes[i], bytes[i + 1]]);
    let u32_at = |i: usize| u32::from_le_bytes([bytes[i], bytes[i + 1], bytes[i + 2], bytes[i + 3]]);
    let mut fmt: Option<(u16, u16, u32, u16)> = None;
    let mut i = 12;
    while i + 8 <= bytes.len() {
        let size = u32_at(i + 4) as usize;
        let body = i + 8;
        if &bytes[i..i + 4] == b"fmt " && body + 16 <= bytes.len() {
            let mut format = u16_at(body);
            if format == 0xFFFE && body + 26 <= bytes.len() {
                format = u16_at(body + 24);
            }
            fmt = Some((format, u16_at(body + 2).max(1), u32_at(body + 4), u16_at(body + 14)));
        } else if &bytes[i..i + 4] == b"data" {
            let (format, channels, rate, bits) = fmt.ok_or_else(bad)?;
            let data = &bytes[body..body.saturating_add(size).min(bytes.len())];
            let width = (bits / 8) as usize;
            let frame = width * channels as usize;
            if width == 0 || frame == 0 {
                return Err(bad());
            }
            let sample = |s: &[u8]| -> Option<f32> {
                match (format, bits) {
                    (1, 16) => Some(i16::from_le_bytes([s[0], s[1]]) as f32 / 32768.0),
                    (1, 24) => Some((i32::from_le_bytes([0, s[0], s[1], s[2]]) >> 8) as f32 / 8_388_608.0),
                    (1, 32) => Some(i32::from_le_bytes([s[0], s[1], s[2], s[3]]) as f32 / 2_147_483_648.0),
                    (3, 32) => Some(f32::from_le_bytes([s[0], s[1], s[2], s[3]])),
                    _ => None,
                }
            };
            let mut out = Vec::with_capacity(data.len() / frame);
            for f in data.chunks_exact(frame) {
                let mut sum = 0.0;
                for c in f.chunks_exact(width) {
                    sum += sample(c).ok_or_else(|| format!("The speech server sent WAV audio this app cannot read (format {format}, {bits}-bit)."))?;
                }
                out.push(sum / channels as f32);
            }
            return Ok((out, rate));
        }
        i = body + size + (size & 1);
    }
    Err(bad())
}

fn speech_request(model: &str, input: &str, reference: Option<&str>, reference_text: Option<&str>) -> serde_json::Value {
    let mut body = serde_json::json!({ "model": model.trim(), "input": input, "voice": "default", "response_format": "wav" });
    if let Some(b64) = reference {
        // vLLM-Omni, llama.cpp-omni and llama.cpp's own llama-server each name the sample differently.
        body["ref_audio"] = format!("data:audio/wav;base64,{b64}").into();
        body["reference_audio"] = b64.into();
        body["speaker_ref_b64"] = b64.into();
        if let Some(t) = reference_text {
            body["ref_text"] = t.into();
            body["speaker_ref_text"] = t.into();
        }
    }
    body
}

fn server_error(body: &[u8]) -> String {
    let v: serde_json::Value = serde_json::from_slice(body).unwrap_or_default();
    let text = v["error"]["message"].as_str().or(v["error"].as_str()).or(v["detail"].as_str()).or(v["message"].as_str());
    let text = text.map(str::to_string).unwrap_or_else(|| String::from_utf8_lossy(body).into_owned());
    text.trim().chars().take(300).collect()
}

async fn fetch_speech(client: &reqwest::Client, url: &str, body: &serde_json::Value) -> Result<(Vec<f32>, u32), String> {
    let res = client.post(url).json(body).send().await.map_err(|e| format!("The speech server could not be reached: {e}"))?;
    let status = res.status();
    let bytes = res.bytes().await.map_err(|e| format!("The speech server stopped answering: {e}"))?;
    if !status.is_success() {
        return Err(format!("The speech server returned {status}: {}", server_error(&bytes)));
    }
    wav_samples(&bytes)
}

fn speak_server(text: &str, server: &SpeechServer, speed: f32, id: u64) -> Result<(), String> {
    use base64::Engine;
    let live = || CURRENT.load(Ordering::SeqCst) == id;
    let url = server.url.trim();
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err("Enter the speech server address, starting with http:// or https://.".into());
    }
    let reference = match server.reference.as_deref().map(str::trim).filter(|p| !p.is_empty()) {
        Some(path) => {
            let p = Path::new(path);
            if !p.extension().is_some_and(|e| e.eq_ignore_ascii_case("wav")) {
                return Err("The voice reference must be a .wav file.".into());
            }
            let meta = std::fs::symlink_metadata(p).map_err(|e| format!("{path}: {e}"))?;
            if meta.file_type().is_symlink() || !meta.is_file() {
                return Err(format!("{path}: not a regular .wav file"));
            }
            if meta.len() > 25 * 1024 * 1024 {
                return Err("The voice reference file is larger than 25 MB.".into());
            }
            let bytes = std::fs::read(p).map_err(|e| format!("{path}: {e}"))?;
            if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
                return Err(format!("{path}: not a valid WAV file"));
            }
            Some(base64::engine::general_purpose::STANDARD.encode(bytes))
        }
        None => None,
    };
    let reference_text = server.reference_text.as_deref().map(str::trim).filter(|t| !t.is_empty());
    let mut headers = reqwest::header::HeaderMap::new();
    if let Some(key) = &server.api_key {
        let mut value = reqwest::header::HeaderValue::from_str(&format!("Bearer {key}")).map_err(|e| e.to_string())?;
        value.set_sensitive(true);
        headers.insert(reqwest::header::AUTHORIZATION, value);
    }
    let client = reqwest::Client::builder()
        .default_headers(headers)
        .user_agent(concat!("pob-redux/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(180))
        .build()
        .map_err(|e| e.to_string())?;
    let runtime = tokio::runtime::Handle::current();
    let queue: Queue = Arc::new(Mutex::new(VecDeque::new()));
    let (_stream, out_rate) = open_output(queue.clone())?;
    let mut resampler: Option<(usize, Fft<f32>)> = None;
    for sentence in sentences(text) {
        if !live() {
            break;
        }
        let body = speech_request(&server.model, &sentence, reference.as_deref(), reference_text);
        // Stop must not wait for the server: while a request is open the queued sentence keeps
        // playing, and the wake word would hear it once SPEAKING is cleared.
        let fetch = fetch_speech(&client, url, &body);
        let got = runtime.block_on(async {
            tokio::pin!(fetch);
            loop {
                tokio::select! {
                    r = &mut fetch => break Some(r),
                    _ = tokio::time::sleep(Duration::from_millis(50)) => if !live() { break None },
                }
            }
        });
        let Some(got) = got else { break };
        let (samples, in_rate) = got?;
        if !live() {
            break;
        }
        let mut stretch = Stretcher::new(in_rate, speed);
        let mut samples = stretch.push(&samples);
        samples.extend(stretch.flush());
        let in_rate = in_rate as usize;
        if resampler.as_ref().is_none_or(|(r, _)| *r != in_rate) {
            resampler = Some((in_rate, Fft::<f32>::new(in_rate, out_rate as usize, 1024, 1, FixedSync::Input).map_err(|e| e.to_string())?));
        }
        let (_, rs) = resampler.as_mut().unwrap();
        let mut pending = samples;
        let n = rs.input_frames_next();
        pending.resize(pending.len().div_ceil(n) * n, 0.0);
        for block in pending.chunks_exact(n) {
            if let Ok(input) = InterleavedSlice::new(block, 1, n) {
                if let Ok(out) = rs.process(&input, None) {
                    queue.lock().unwrap().extend(out.take_data());
                }
            }
        }
    }
    while live() && !queue.lock().unwrap().is_empty() {
        std::thread::sleep(Duration::from_millis(30));
    }
    queue.lock().unwrap().clear();
    std::thread::sleep(Duration::from_millis(150));
    Ok(())
}

#[tauri::command]
pub async fn tts_speak_server(text: String, server: SpeechServer, speed: Option<f32>) -> Result<(), String> {
    speak_with(text, server, speed.unwrap_or(1.0)).await
}

pub(crate) async fn speak_with(text: String, server: SpeechServer, speed: f32) -> Result<(), String> {
    let id = CURRENT.fetch_add(1, Ordering::SeqCst) + 1;
    SPEAKING.store(true, Ordering::SeqCst);
    let result = tauri::async_runtime::spawn_blocking(move || speak_server(&text, &server, speed, id)).await.map_err(|e| e.to_string());
    if CURRENT.load(Ordering::SeqCst) == id {
        tokio::time::sleep(Duration::from_millis(300)).await;
        if CURRENT.load(Ordering::SeqCst) == id {
            SPEAKING.store(false, Ordering::SeqCst);
        }
    }
    result?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn failed_download_removes_partial_data() {
        use std::io::{Read, Write};
        let root = std::env::temp_dir().join(format!("tts-download-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("model.gguf");
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let url = format!("http://{}/model", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            let mut request = [0; 1024];
            socket.read(&mut request).unwrap();
            socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\npartial").unwrap();
        });
        pob_engine::install_tls_provider();
        let client = client().unwrap();
        assert!(download(&client, &url, &path, 100, "", |_| {}).await.is_err());
        server.join().unwrap();
        assert!(!path.exists());
        assert!(!path.with_extension("part").exists());
        std::fs::write(path.with_extension("part"), b"stale partial").unwrap();
        assert!(download(&client, &url, &path, 100, "", |_| {}).await.is_err());
        assert!(!path.with_extension("part").exists());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn a_stalled_download_times_out_and_can_be_cancelled_without_partial_data() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        pob_engine::install_tls_provider();
        let client = reqwest::Client::builder().no_proxy().read_timeout(Duration::from_millis(100)).build().unwrap();
        for cancel in [false, true] {
            let root = std::env::temp_dir().join(format!("tts-stall-{}-{cancel}", std::process::id()));
            let path = root.join("model.gguf");
            let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
            let url = format!("http://{}/model", listener.local_addr().unwrap());
            let server = tokio::spawn(async move {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut request = [0; 1024];
                socket.read(&mut request).await.unwrap();
                socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\npartial").await.unwrap();
                std::future::pending::<()>().await;
            });
            {
                let (sent, mut received) = tokio::sync::mpsc::unbounded_channel();
                let future = download(&client, &url, &path, 100, "", |n| { sent.send(n).unwrap(); });
                tokio::pin!(future);
                tokio::select! {
                    _ = &mut future => panic!("download should be waiting for the body"),
                    n = received.recv() => assert_eq!(n, Some(7)),
                }
                let has_part = || {
                    std::fs::read_dir(&root)
                        .into_iter()
                        .flatten()
                        .flatten()
                        .any(|e| e.file_name().to_string_lossy().contains(".part"))
                };
                assert!(has_part());
                if !cancel {
                    assert!(future.as_mut().await.unwrap_err().contains("download stopped"));
                }
            }
            server.abort();
            let leftover = std::fs::read_dir(&root)
                .into_iter()
                .flatten()
                .flatten()
                .any(|e| e.file_name().to_string_lossy().contains(".part"));
            assert!(!leftover);
            assert!(!root.join("model.gguf").exists());
            std::fs::remove_dir_all(root).unwrap();
        }
    }

    fn wav(format: u16, bits: u16, channels: u16, data: &[u8]) -> Vec<u8> {
        let mut v = b"RIFF\0\0\0\0WAVEfmt ".to_vec();
        v.extend(16u32.to_le_bytes());
        v.extend(format.to_le_bytes());
        v.extend(channels.to_le_bytes());
        v.extend(48_000u32.to_le_bytes());
        v.extend((48_000 * (bits / 8 * channels) as u32).to_le_bytes());
        v.extend((bits / 8 * channels).to_le_bytes());
        v.extend(bits.to_le_bytes());
        v.extend(b"LIST");
        v.extend(3u32.to_le_bytes());
        v.extend([1, 2, 3, 0]);
        v.extend(b"data");
        v.extend(u32::MAX.to_le_bytes());
        v.extend(data);
        v
    }

    #[test]
    fn reads_pcm_and_float_wav() {
        let pcm: Vec<u8> = [16384i16, -16384].iter().flat_map(|s| s.to_le_bytes()).collect();
        assert_eq!(wav_samples(&wav(1, 16, 1, &pcm)).unwrap(), (vec![0.5, -0.5], 48_000));
        assert_eq!(wav_samples(&wav(1, 16, 2, &pcm)).unwrap().0, vec![0.0]);
        let float: Vec<u8> = [0.25f32].iter().flat_map(|s| s.to_le_bytes()).collect();
        assert_eq!(wav_samples(&wav(3, 32, 1, &float)).unwrap().0, vec![0.25]);
        assert!(wav_samples(b"not a wav").is_err());
    }

    #[test]
    fn request_suits_every_server() {
        let plain = speech_request(" voxcpm ", "Merhaba.", None, Some("ignored"));
        assert_eq!(plain, serde_json::json!({ "model": "voxcpm", "input": "Merhaba.", "voice": "default", "response_format": "wav" }));
        let clone = speech_request("openbmb/VoxCPM2", "Merhaba.", Some("UklGRg=="), Some("Bir iki."));
        assert_eq!(clone["ref_audio"], "data:audio/wav;base64,UklGRg==");
        assert_eq!(clone["reference_audio"], "UklGRg==");
        assert_eq!(clone["ref_text"], "Bir iki.");
        assert_eq!(clone["speaker_ref_b64"], "UklGRg==");
        assert_eq!(clone["speaker_ref_text"], "Bir iki.");
    }

    #[test]
    fn server_errors_read_plainly() {
        let llama = br#"{"error":{"message":"unknown model: \"openbmb/VoxCPM2\", expected \"voxcpm\"","type":"invalid_request_error"}}"#;
        assert_eq!(server_error(llama), r#"unknown model: "openbmb/VoxCPM2", expected "voxcpm""#);
        assert_eq!(server_error(br#"{"detail":"Not Found"}"#), "Not Found");
        assert_eq!(server_error(b"Bad Gateway\n"), "Bad Gateway");
    }

    #[test]
    fn splits_chinese_and_japanese_sentences() {
        let zh = "你的火焰抗性是百分之五十，比上限低二十五点，建议在腰带和戒指上补足抗性。你的生命值对于这个等级来说偏低，请在装备上增加生命，并检查护甲和闪避的平衡。";
        assert_eq!(sentences(zh).len(), 2);
        let ja = "火耐性は50%で、上限より25ポイント低いので、ベルトと指輪で耐性を補ってください。このレベルではライフが低めなので、装備でライフを増やし、アーマーと回避のバランスも確認してください。";
        assert_eq!(sentences(ja).len(), 2);
    }

    #[test]
    fn splits_into_sentences() {
        let s = sentences("Kısa. Ateş direnciniz yüzde elli, sınırın yirmi beş puan altında. Canınız bu seviye için düşük; kemere ve yüzüklere can ekleyin. v0.8 sürümü.");
        assert_eq!(s.len(), 2);
        assert!(s[0].starts_with("Kısa. Ateş"));
        assert!(s[1].ends_with("v0.8 sürümü."));
    }
}
