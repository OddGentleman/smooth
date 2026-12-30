//! Listening to the user, and reading aloud. Both only while somebody asked for it.
use std::time::Duration;
use windows::core::*;
use windows::Media::SpeechSynthesis::SpeechSynthesizer;
use windows::Storage::Streams::DataReader;
use windows::Win32::Foundation::{ERROR_NOT_FOUND, E_ACCESSDENIED, RPC_E_DISCONNECTED};
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::*;

/// Samples a second; what speech needs and no more.
pub const RATE: u32 = 16000;

/// Why nothing can be heard.
#[derive(Clone, Debug, PartialEq)]
pub enum Deaf {
    /// There is no microphone.
    None,
    /// The privacy settings of Windows do not allow it.
    Forbidden,
    Other(String),
}
impl From<Error> for Deaf {
    fn from(e: Error) -> Deaf {
        match e.code() {
            // Windows with a permission for each desktop app says the second to one that has none yet.
            c if c == E_ACCESSDENIED || c == RPC_E_DISCONNECTED => Deaf::Forbidden,
            c if c == ERROR_NOT_FOUND.to_hresult() || c == AUDCLNT_E_DEVICE_INVALIDATED => Deaf::None,
            _ => Deaf::Other(e.message()),
        }
    }
}

/// Listens to the default microphone. `hear` gets what is new about twenty times a second, also when
/// that is nothing, and returns whether to go on.
pub fn listen(mut hear: impl FnMut(&[i16]) -> bool) -> std::result::Result<(), Deaf> {
    unsafe {
        let e: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let c: IAudioClient = e.GetDefaultAudioEndpoint(eCapture, eConsole)?.Activate(CLSCTX_ALL, None)?;
        let f = WAVEFORMATEX { wFormatTag: WAVE_FORMAT_PCM as u16, nChannels: 1, nSamplesPerSec: RATE, nAvgBytesPerSec: RATE * 2, nBlockAlign: 2, wBitsPerSample: 16, cbSize: 0 };
        // Windows turns whatever the microphone gives into this.
        c.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, 5_000_000, 0, &f, None)?;
        let cap: IAudioCaptureClient = c.GetService()?;
        c.Start()?;
        let mut new = vec![];
        loop {
            std::thread::sleep(Duration::from_millis(50));
            new.clear();
            while cap.GetNextPacketSize()? > 0 {
                let (mut p, mut n, mut flags) = (std::ptr::null_mut(), 0u32, 0u32);
                cap.GetBuffer(&mut p, &mut n, &mut flags, None, None)?;
                if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || p.is_null() {
                    new.resize(new.len() + n as usize, 0);
                } else {
                    new.extend_from_slice(std::slice::from_raw_parts(p as *const i16, n as usize));
                }
                cap.ReleaseBuffer(n)?;
            }
            if !hear(&new) {
                let _ = c.Stop();
                return Ok(());
            }
        }
    }
}

/// Reads aloud with a voice of Windows, on this thread, until it is through or `go_on` says no.
/// `language`: a tag such as `pl-PL`; without a voice for it the one chosen in Windows speaks.
pub fn say(text: &str, language: &str, go_on: impl Fn() -> bool) -> Result<()> {
    let s = SpeechSynthesizer::new()?;
    let short = |t: &str| t.split('-').next().unwrap_or("").to_lowercase();
    let own = SpeechSynthesizer::DefaultVoice().and_then(|v| v.Language()).map(|l| short(&l.to_string())).unwrap_or_default();
    if own != short(language) {
        if let Some(v) = SpeechSynthesizer::AllVoices()?.into_iter().find(|v| v.Language().is_ok_and(|l| short(&l.to_string()) == short(language))) {
            s.SetVoice(&v)?;
        }
    }
    let sound = s.SynthesizeTextToStreamAsync(&HSTRING::from(text))?.join()?;
    let n = sound.Size()? as u32;
    let r = DataReader::CreateDataReader(&sound.GetInputStreamAt(0)?)?;
    r.LoadAsync(n)?.join()?;
    let mut wav = vec![0u8; n as usize];
    r.ReadBytes(&mut wav)?;
    if !go_on() {
        return Ok(());
    }
    let long = length(&wav);
    let begun = std::time::Instant::now();
    unsafe {
        // The sound is read from `wav` while it plays, so it has to end before this function does.
        if !PlaySoundW(PCWSTR(wav.as_ptr() as _), None, SND_MEMORY | SND_ASYNC | SND_NODEFAULT).as_bool() {
            return Err(Error::from_thread());
        }
        while begun.elapsed() < long && go_on() {
            std::thread::sleep(Duration::from_millis(50));
        }
        let _ = PlaySoundW(PCWSTR::null(), None, SND_FLAGS(0));
    }
    Ok(())
}
/// How long a WAV file plays, with a moment to spare.
fn length(wav: &[u8]) -> Duration {
    let rate = wav.get(28..32).map_or(0, |b| u32::from_le_bytes(b.try_into().unwrap()));
    Duration::from_secs_f32(wav.len() as f32 / rate.max(1) as f32 + 0.3).min(Duration::from_secs(1800))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_missing_permission_is_told_from_a_missing_microphone() {
        let why = |c: HRESULT| Deaf::from(Error::from(c));
        assert_eq!([E_ACCESSDENIED, RPC_E_DISCONNECTED].map(why), [Deaf::Forbidden, Deaf::Forbidden]);
        assert_eq!([ERROR_NOT_FOUND.to_hresult(), AUDCLNT_E_DEVICE_INVALIDATED].map(why), [Deaf::None, Deaf::None]);
        assert!(matches!(why(AUDCLNT_E_DEVICE_IN_USE), Deaf::Other(_)));
    }
    #[test]
    fn how_long_it_speaks() {
        let v = smooth_core::gemini::wav(&vec![0; RATE as usize * 2], RATE);
        assert!((2.2..2.4).contains(&length(&v).as_secs_f32()));
        assert!(length(&[]) < Duration::from_secs(1));
    }
}
