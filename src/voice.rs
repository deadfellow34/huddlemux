//! Local Push-to-Talk speech-to-text helper.
//! - Windows: uses built-in `System.Speech.Recognition` via PowerShell (zero extra install)
//!   or `whisper-cli` if installed.
//! - macOS / Linux: uses local `whisper-cli` / `whisper` + `rec`/`ffmpeg` when installed.
use crate::{model::clean, system};
use std::process::{Command, Stdio};
#[cfg(not(windows))]
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backend {
    WindowsSpeech,
    WhisperCli,
    None,
}

/// Detects the best local speech-to-text backend available on this machine.
pub fn detect() -> Backend {
    if which("whisper-cli") {
        return Backend::WhisperCli;
    }
    #[cfg(windows)]
    {
        return Backend::WindowsSpeech;
    }
    #[cfg(not(windows))]
    {
        Backend::None
    }
}

fn which(bin: &str) -> bool {
    let Some(path) = std::env::var_os("PATH") else {
        return false;
    };
    std::env::split_paths(&path).any(|d| {
        let p = d.join(bin);
        p.is_file() || cfg!(windows) && d.join(format!("{bin}.exe")).is_file()
    })
}

/// Records a single spoken phrase (up to `seconds` seconds) and returns transcribed text.
pub fn dictate_once(english: bool, seconds: u8) -> Result<String, String> {
    let secs = seconds.clamp(2, 30);
    #[cfg(windows)]
    {
        let lang = if english { "en-US" } else { "tr-TR" };
        let script = format!(
            "Add-Type -AssemblyName System.Speech; \
             $c = [System.Globalization.CultureInfo]::GetCultureInfo('{lang}'); \
             $r = New-Object System.Speech.Recognition.SpeechRecognitionEngine($c); \
             $r.LoadGrammar((New-Object System.Speech.Recognition.DictationGrammar)); \
             $r.SetInputToDefaultAudioDevice(); \
             $res = $r.Recognize([TimeSpan]::FromSeconds({secs})); \
             if ($res) {{ [Console]::Write($res.Text) }}"
        );
        let mut cmd = Command::new("powershell");
        system::background(&mut cmd)
            .args(["-NoProfile", "-NonInteractive", "-Command", &script])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let out = cmd
            .output()
            .map_err(|e| format!("Ses tanıma başlatılamadı: {e}"))?;
        let text = clean(&String::from_utf8_lossy(&out.stdout));
        if text.is_empty() {
            return Err("Ses algılanamadı veya Windows konuşma paketi kurulu değil.".into());
        }
        return Ok(text);
    }
    #[cfg(not(windows))]
    {
        let _ = (english, Duration::from_secs(u64::from(secs)));
        if which("whisper-cli") && which("ffmpeg") {
            let wav =
                std::env::temp_dir().join(format!("huddlemux-voice-{}.wav", std::process::id()));
            let _ = std::fs::remove_file(&wav);
            let mut rec = Command::new("ffmpeg");
            system::background(&mut rec)
                .args([
                    "-y",
                    "-f",
                    if cfg!(target_os = "macos") {
                        "avfoundation"
                    } else {
                        "pulse"
                    },
                    "-i",
                    if cfg!(target_os = "macos") {
                        ":0"
                    } else {
                        "default"
                    },
                    "-t",
                    &secs.to_string(),
                    "-ar",
                    "16000",
                    "-ac",
                    "1",
                    wav.to_str().unwrap_or_default(),
                ])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            let _ = rec.status();
            let mut w = Command::new("whisper-cli");
            system::background(&mut w)
                .args(["-nt", "-f", wav.to_str().unwrap_or_default()])
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::null());
            let out = w
                .output()
                .map_err(|e| format!("whisper-cli çalıştırılamadı: {e}"))?;
            let _ = std::fs::remove_file(&wav);
            let text = clean(&String::from_utf8_lossy(&out.stdout));
            if text.is_empty() {
                return Err("Ses algılanamadı.".into());
            }
            return Ok(text);
        }
        Err("Yerel ses tanıma için `whisper-cli` + `ffmpeg` kur veya Windows/telefon tarayıcısındaki mikrofonu kullan.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_backend_without_panicking() {
        let _ = detect();
    }
}
