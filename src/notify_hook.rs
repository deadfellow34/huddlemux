//! Outbound notifications to Telegram, Discord, or custom HTTPS webhooks when a turn
//! finishes, fails, or waits for approval.
use crate::{
    json::{self, Value, quote},
    model::clean,
    system,
};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NotifyHook {
    pub enabled: bool,
    /// `"telegram"`, `"discord"`, or `"webhook"`.
    pub kind: String,
    /// Discord or custom HTTPS webhook URL.
    pub url: String,
    /// Telegram Bot Token (`123456:ABC...`).
    pub bot_token: String,
    /// Telegram target chat ID.
    pub chat_id: String,
    pub on_done: bool,
    pub on_error: bool,
    pub on_approval: bool,
}

impl NotifyHook {
    fn file(base: &Path) -> PathBuf {
        base.join("notify-hook.json")
    }

    pub fn load() -> Self {
        let Ok(base) = system::own() else {
            return Self::default();
        };
        Self::load_in(&base)
    }

    pub fn load_in(base: &Path) -> Self {
        let Ok(data) = fs::read(Self::file(base)) else {
            return Self {
                on_done: true,
                on_error: true,
                on_approval: true,
                ..Self::default()
            };
        };
        let Some(v) = json::parse(&data) else {
            return Self::default();
        };
        Self::decode(&v)
    }

    pub fn save(&self) -> Result<(), String> {
        let base = system::own()?;
        self.save_in(&base)
    }

    pub fn save_in(&self, base: &Path) -> Result<(), String> {
        system::private(base).map_err(|e| e.to_string())?;
        system::atomic(&Self::file(base), self.encode().as_bytes()).map_err(|e| e.to_string())
    }

    pub fn encode(&self) -> String {
        format!(
            r#"{{"enabled":{},"kind":{},"url":{},"bot_token":{},"chat_id":{},"on_done":{},"on_error":{},"on_approval":{}}}"#,
            self.enabled,
            quote(&self.kind),
            quote(&self.url),
            quote(&self.bot_token),
            quote(&self.chat_id),
            self.on_done,
            self.on_error,
            self.on_approval
        )
    }

    pub fn decode(v: &Value<'_>) -> Self {
        Self {
            enabled: v["enabled"].yes(),
            kind: clean(v["kind"].text()),
            url: v["url"].text().trim().to_owned(),
            bot_token: v["bot_token"].text().trim().to_owned(),
            chat_id: v["chat_id"].text().trim().to_owned(),
            on_done: !v["on_done"].exists() || v["on_done"].yes(),
            on_error: !v["on_error"].exists() || v["on_error"].yes(),
            on_approval: !v["on_approval"].exists() || v["on_approval"].yes(),
        }
    }

    pub fn configured(&self) -> bool {
        match self.kind.as_str() {
            "telegram" => !self.bot_token.is_empty() && !self.chat_id.is_empty(),
            "discord" | "webhook" => self.url.starts_with("https://"),
            _ => false,
        }
    }

    /// Builds `(target_url, json_body)` for the configured provider.
    pub fn payload(&self, title: &str, body: &str) -> Result<(String, String), String> {
        let summary = format!("[Huddlemux] {}: {}", clean(title), clean(body));
        let summary: String = summary.chars().take(1500).collect();
        match self.kind.as_str() {
            "telegram" => {
                if self.bot_token.is_empty() || self.chat_id.is_empty() {
                    return Err("Telegram bot token ve chat ID gerekli.".into());
                }
                if !self
                    .bot_token
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b':' | b'-' | b'_'))
                {
                    return Err("Geçersiz Telegram bot token.".into());
                }
                let url = format!("https://api.telegram.org/bot{}/sendMessage", self.bot_token);
                let json = format!(
                    r#"{{"chat_id":{},"text":{}}}"#,
                    quote(&self.chat_id),
                    quote(&summary)
                );
                Ok((url, json))
            }
            "discord" => {
                if !self.url.starts_with("https://") {
                    return Err("Discord webhook adresi https:// ile başlamalı.".into());
                }
                Ok((
                    self.url.clone(),
                    format!(r#"{{"content":{}}}"#, quote(&summary)),
                ))
            }
            "webhook" => {
                if !self.url.starts_with("https://") {
                    return Err("Webhook adresi https:// ile başlamalı.".into());
                }
                Ok((
                    self.url.clone(),
                    format!(
                        r#"{{"app":"huddlemux","title":{},"message":{}}}"#,
                        quote(&clean(title)),
                        quote(&clean(body))
                    ),
                ))
            }
            _ => Err("Bildirim kanalı olarak telegram, discord veya webhook seç.".into()),
        }
    }

    /// Delivers a notification synchronously (intended for background threads).
    pub fn send(&self, title: &str, body: &str) -> Result<(), String> {
        let (url, json_body) = self.payload(title, body)?;
        if cfg!(test) {
            return Ok(());
        }
        let mut cmd = Command::new("curl");
        system::background(&mut cmd)
            .args([
                "-fsS",
                "--max-time",
                "8",
                "-H",
                "Content-Type: application/json",
                "-d",
                &json_body,
                &url,
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        let out = cmd
            .output()
            .map_err(|e| format!("Webhook gönderilemedi: {e}"))?;
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr);
            return Err(format!("Webhook hatası: {}", clean(&err)));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_telegram_discord_and_webhook_payloads() {
        let tg = NotifyHook {
            enabled: true,
            kind: "telegram".into(),
            bot_token: "123456:ABC_def".into(),
            chat_id: "998877".into(),
            ..Default::default()
        };
        let (url, body) = tg.payload("Bitti", "Testler geçti").unwrap();
        assert!(url.contains("api.telegram.org/bot123456:ABC_def/sendMessage"));
        assert!(body.contains("998877") && body.contains("Testler geçti"));

        let dc = NotifyHook {
            enabled: true,
            kind: "discord".into(),
            url: "https://discord.com/api/webhooks/1/x".into(),
            ..Default::default()
        };
        let (url, body) = dc.payload("Hata", "Derleme kırıldı").unwrap();
        assert!(url.starts_with("https://discord.com"));
        assert!(body.contains("\"content\""));

        let bad = NotifyHook {
            enabled: true,
            kind: "webhook".into(),
            url: "http://insecure.example".into(),
            ..Default::default()
        };
        assert!(bad.payload("x", "y").is_err());
    }
}
