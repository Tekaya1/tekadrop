use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::{text, Database, Error, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    Dark,
    Light,
    System,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    En,
    Fr,
}

/// The colour that marks everything coming from one device.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DeviceColor {
    Apricot,
    Lemon,
    Mint,
    Sky,
    Lilac,
    Rose,
}

/// Fields missing from an older version take their default, so a new setting
/// never needs a database migration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub device_id: String,
    pub device_name: String,
    pub device_color: DeviceColor,
    pub theme: Theme,
    pub language: Language,
    /// `None` means the system download folder.
    pub download_dir: Option<PathBuf>,
    /// Unpinned clipboard entries kept. Older ones are deleted.
    pub clipboard_keep: u32,
    /// True once the person has been through the welcome step.
    pub welcomed: bool,
    /// Announce this device on the local network.
    pub discoverable: bool,
    pub notifications: bool,
    /// Share what is copied with the devices that are allowed to.
    pub clipboard_sync: bool,
    /// Save everything that is copied, not only on request.
    pub clipboard_record: bool,
    /// Closing the window leaves TekaDrop running next to the clock.
    pub background: bool,
    /// The person was told once that it keeps running.
    pub background_told: bool,
}

impl DeviceColor {
    pub fn name(self) -> &'static str {
        match self {
            Self::Apricot => "apricot",
            Self::Lemon => "lemon",
            Self::Mint => "mint",
            Self::Sky => "sky",
            Self::Lilac => "lilac",
            Self::Rose => "rose",
        }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            device_id: String::new(),
            device_name: String::new(),
            device_color: DeviceColor::Apricot,
            theme: Theme::Dark,
            language: Language::En,
            download_dir: None,
            clipboard_keep: 100,
            welcomed: false,
            discoverable: true,
            notifications: true,
            clipboard_sync: false,
            clipboard_record: false,
            background: true,
            background_told: false,
        }
    }
}

/// What the interface may change. The device id and folder are not part of it:
/// the first never changes, the second only through the system folder dialog.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields, default)]
pub struct SettingsPatch {
    pub device_name: Option<String>,
    pub device_color: Option<DeviceColor>,
    pub theme: Option<Theme>,
    pub language: Option<Language>,
    pub clipboard_keep: Option<u32>,
    pub welcomed: Option<bool>,
    pub discoverable: Option<bool>,
    pub notifications: Option<bool>,
    pub clipboard_sync: Option<bool>,
    pub clipboard_record: Option<bool>,
    pub background: Option<bool>,
    pub background_told: Option<bool>,
}

pub const DEVICE_NAME_MAX: usize = 40;
pub const CLIPBOARD_KEEP_MAX: u32 = 1000;

impl Database {
    /// Reads the settings, creating this device's identity on first start.
    pub async fn settings(&self) -> Result<Settings> {
        let stored: Option<String> = sqlx::query_scalar("SELECT json FROM settings WHERE id = 1")
            .fetch_optional(&self.pool)
            .await?;
        if let Some(json) = stored {
            return Ok(serde_json::from_str(&json)?);
        }
        let settings = Settings {
            device_id: crate::database::new_id(),
            device_name: crate::system::default_device_name(),
            ..Settings::default()
        };
        self.write_settings(&settings).await?;
        Ok(settings)
    }

    pub async fn update_settings(&self, patch: SettingsPatch) -> Result<Settings> {
        let _guard = self.settings_lock.lock().await;
        let mut s = self.settings().await?;
        if let Some(name) = patch.device_name {
            let name = text::clean_label(&name, DEVICE_NAME_MAX);
            if name.is_empty() {
                return Err(Error::Empty);
            }
            s.device_name = name;
        }
        if let Some(keep) = patch.clipboard_keep {
            if keep == 0 || keep > CLIPBOARD_KEEP_MAX {
                return Err(Error::Invalid("clipboardKeep"));
            }
            s.clipboard_keep = keep;
        }
        if let Some(v) = patch.device_color {
            s.device_color = v;
        }
        if let Some(v) = patch.theme {
            s.theme = v;
        }
        if let Some(v) = patch.language {
            s.language = v;
        }
        if let Some(v) = patch.welcomed {
            s.welcomed = v;
        }
        if let Some(v) = patch.discoverable {
            s.discoverable = v;
        }
        if let Some(v) = patch.notifications {
            s.notifications = v;
        }
        if let Some(v) = patch.clipboard_sync {
            s.clipboard_sync = v;
        }
        if let Some(v) = patch.clipboard_record {
            s.clipboard_record = v;
        }
        if let Some(v) = patch.background {
            s.background = v;
        }
        if let Some(v) = patch.background_told {
            s.background_told = v;
        }
        self.write_settings(&s).await?;
        if patch.clipboard_keep.is_some() {
            self.clipboard_trim(s.clipboard_keep).await?;
        }
        Ok(s)
    }

    /// The device is named after its key.
    pub async fn set_device_id(&self, id: &str) -> Result<()> {
        let _guard = self.settings_lock.lock().await;
        let mut s = self.settings().await?;
        if s.device_id != id {
            s.device_id = id.to_string();
            self.write_settings(&s).await?;
        }
        Ok(())
    }

    /// Accepts a download folder only after really writing in it.
    pub async fn set_download_dir(&self, folder: &Path) -> Result<Settings> {
        let probe = folder.join(format!(".tekadrop-{}", crate::database::new_id()));
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&probe)
            .map_err(|_| Error::FolderNotWritable)?;
        std::fs::remove_file(&probe)?;
        let _guard = self.settings_lock.lock().await;
        let mut s = self.settings().await?;
        s.download_dir = Some(folder.to_path_buf());
        self.write_settings(&s).await?;
        Ok(s)
    }

    async fn write_settings(&self, settings: &Settings) -> Result<()> {
        sqlx::query("INSERT INTO settings (id, json) VALUES (1, ?1) ON CONFLICT (id) DO UPDATE SET json = ?1")
            .bind(serde_json::to_string(settings)?)
            .execute(&self.pool)
            .await?;
        Ok(())
    }
}
