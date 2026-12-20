use std::path::{Path, PathBuf};

use lofty::config::WriteOptions;
use lofty::file::{AudioFile, TaggedFileExt};
use lofty::picture::{MimeType, Picture, PictureType};
use lofty::probe::Probe;
use lofty::tag::{Accessor, ItemKey, Tag, TagExt};

#[derive(Debug, Clone)]
pub struct AudioTrack {
    pub path: PathBuf,
    pub file_name: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub album_artist: String,
    pub track_number: String,
    pub track_total: String,
    pub year: String,
    pub genre: String,
    pub comment: String,
    pub cover_bytes: Option<Vec<u8>>,
    pub cover_changed: bool,
    pub cover_removed: bool,
    pub duration_str: String,
    pub properties_summary: String,
    pub dirty: bool,
}

pub fn is_supported_audio_file(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|s| s.to_str()) else {
        return false;
    };
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "mp3" | "flac" | "ogg" | "oga" | "opus" | "m4a" | "mp4" | "aac" | "wav" | "aiff" | "wv"
    )
}

impl AudioTrack {
    pub fn load(path: &Path) -> Result<Self, String> {
        let tagged = Probe::open(path)
            .map_err(|e| format!("Failed opening '{}': {e}", path.display()))?
            .read()
            .map_err(|e| format!("Failed reading tags from '{}': {e}", path.display()))?;

        let props = tagged.properties();
        let secs = props.duration().as_secs();
        let duration_str = format_duration(secs);
        let bitrate = props.audio_bitrate().unwrap_or(0);
        let sample_rate = props.sample_rate().unwrap_or(0);
        let channels = props.channels().unwrap_or(0);
        let properties_summary = format!(
            "{:?} · {} · {} kbps · {} Hz · {} ch",
            tagged.file_type(),
            duration_str,
            bitrate,
            sample_rate,
            channels
        );

        let tag = tagged.primary_tag().or_else(|| tagged.first_tag());

        let (
            title,
            artist,
            album,
            album_artist,
            track_number,
            track_total,
            year,
            genre,
            comment,
            cover_bytes,
        ) = if let Some(t) = tag {
            let cover = t
                .pictures()
                .iter()
                .find(|p| p.pic_type() == PictureType::CoverFront)
                .or_else(|| t.pictures().first())
                .map(|p| p.data().to_vec());

            (
                t.title().map(|s| s.into_owned()).unwrap_or_default(),
                t.artist().map(|s| s.into_owned()).unwrap_or_default(),
                t.album().map(|s| s.into_owned()).unwrap_or_default(),
                t.get_string(&ItemKey::AlbumArtist)
                    .unwrap_or_default()
                    .to_string(),
                t.track().map(|n| n.to_string()).unwrap_or_default(),
                t.track_total().map(|n| n.to_string()).unwrap_or_default(),
                t.year().map(|n| n.to_string()).unwrap_or_default(),
                t.genre().map(|s| s.into_owned()).unwrap_or_default(),
                t.comment().map(|s| s.into_owned()).unwrap_or_default(),
                cover,
            )
        } else {
            Default::default()
        };

        let file_name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("unknown")
            .to_string();

        Ok(Self {
            path: path.to_path_buf(),
            file_name,
            title,
            artist,
            album,
            album_artist,
            track_number,
            track_total,
            year,
            genre,
            comment,
            cover_bytes,
            cover_changed: false,
            cover_removed: false,
            duration_str,
            properties_summary,
            dirty: false,
        })
    }

    pub fn save(&mut self) -> Result<(), String> {
        let mut tagged = Probe::open(&self.path)
            .map_err(|e| format!("Failed opening '{}': {e}", self.path.display()))?
            .read()
            .map_err(|e| format!("Failed reading '{}': {e}", self.path.display()))?;

        let primary_type = tagged.primary_tag_type();
        if tagged.primary_tag().is_none() {
            tagged.insert_tag(Tag::new(primary_type));
        }

        let tag = tagged
            .primary_tag_mut()
            .ok_or_else(|| "Could not initialize primary tag".to_string())?;

        set_or_remove_text(tag, ItemKey::TrackTitle, &self.title);
        set_or_remove_text(tag, ItemKey::TrackArtist, &self.artist);
        set_or_remove_text(tag, ItemKey::AlbumTitle, &self.album);
        set_or_remove_text(tag, ItemKey::AlbumArtist, &self.album_artist);
        set_or_remove_text(tag, ItemKey::Genre, &self.genre);
        set_or_remove_text(tag, ItemKey::Comment, &self.comment);

        set_or_remove_u32(tag, |t, v| t.set_track(v), |t| t.remove_track(), &self.track_number)?;
        set_or_remove_u32(
            tag,
            |t, v| t.set_track_total(v),
            |t| t.remove_track_total(),
            &self.track_total,
        )?;
        set_or_remove_u32(tag, |t, v| t.set_year(v), |t| t.remove_year(), &self.year)?;

        if self.cover_removed {
            tag.remove_picture_type(PictureType::CoverFront);
        } else if self.cover_changed {
            if let Some(bytes) = &self.cover_bytes {
                let mime = detect_mime(bytes);
                let pic = Picture::new_unchecked(
                    PictureType::CoverFront,
                    Some(mime),
                    None,
                    bytes.clone(),
                );
                tag.remove_picture_type(PictureType::CoverFront);
                tag.push_picture(pic);
            }
        }

        tagged
            .save_to_path(&self.path, WriteOptions::default())
            .map_err(|e| format!("Failed saving '{}': {e}", self.path.display()))?;

        self.dirty = false;
        self.cover_changed = false;
        self.cover_removed = false;
        Ok(())
    }
}

fn set_or_remove_text(tag: &mut Tag, key: ItemKey, value: &str) {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        tag.remove_key(&key);
    } else {
        tag.insert_text(key, trimmed.to_string());
    }
}

fn set_or_remove_u32<S, R>(tag: &mut Tag, set_fn: S, rem_fn: R, value: &str) -> Result<(), String>
where
    S: Fn(&mut Tag, u32),
    R: Fn(&mut Tag),
{
    let trimmed = value.trim();
    if trimmed.is_empty() {
        rem_fn(tag);
        Ok(())
    } else {
        let num = trimmed
            .parse::<u32>()
            .map_err(|_| format!("Invalid numeric value: '{trimmed}'"))?;
        set_fn(tag, num);
        Ok(())
    }
}

fn detect_mime(bytes: &[u8]) -> MimeType {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        MimeType::Png
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        MimeType::Jpeg
    } else {
        MimeType::Unknown("image/webp".to_string())
    }
}

pub fn format_duration(secs: u64) -> String {
    let mins = secs / 60;
    let rem = secs % 60;
    format!("{mins:02}:{rem:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audio_extensions_recognized() {
        assert!(is_supported_audio_file(Path::new("song.opus")));
        assert!(is_supported_audio_file(Path::new("track.FLAC")));
        assert!(is_supported_audio_file(Path::new("demo.mp3")));
        assert!(!is_supported_audio_file(Path::new("cover.png")));
    }

    #[test]
    fn formats_duration_mm_ss() {
        assert_eq!(format_duration(185), "03:05");
    }
}
