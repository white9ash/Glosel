//! 只存完整的系统合成音频，按最近使用顺序淘汰。仅播放线程持有，退出后释放。
use super::{Action, Language, SpeechError};
use std::collections::VecDeque;
use windows::{
    Storage::Streams::{
        Buffer, DataReader, DataWriter, IRandomAccessStream, InMemoryRandomAccessStream,
        InputStreamOptions,
    },
    core::Interface,
};

const MAX_BYTES: usize = 4 * 1024 * 1024;
const MAX_ITEMS: usize = 8;

#[derive(PartialEq, Eq)]
pub(super) struct Key {
    pub(super) text: String,
    pub(super) language: Language,
    pub(super) action: Action,
    pub(super) voice: String,
}

#[derive(PartialEq, Eq)]
pub(super) struct Audio {
    pub(super) bytes: Vec<u8>,
    pub(super) content_type: String,
}

impl Audio {
    pub(super) fn capture(stream: &IRandomAccessStream, content_type: String) -> Option<Self> {
        let size = stream.Size().ok()?;
        if !(45..=MAX_BYTES as u64).contains(&size) {
            return None;
        }
        let size = size as u32;
        // 单独的读取位置不能影响随后从头播放。
        let input = stream.GetInputStreamAt(0).ok()?;
        let data = input
            .ReadAsync(&Buffer::Create(size).ok()?, size, InputStreamOptions::None)
            .ok()?
            .join()
            .ok()?;
        if data.Length().ok()? != size {
            return None;
        }
        let mut bytes = vec![0; size as usize];
        DataReader::FromBuffer(&data)
            .ok()?
            .ReadBytes(&mut bytes)
            .ok()?;
        if !bytes.starts_with(b"RIFF") || &bytes[8..12] != b"WAVE" {
            return None;
        }
        Some(Self {
            bytes,
            content_type,
        })
    }

    pub(super) fn open(&self) -> Result<IRandomAccessStream, SpeechError> {
        let writer = DataWriter::new()?;
        writer.WriteBytes(&self.bytes)?;
        let stream = InMemoryRandomAccessStream::new()?;
        if stream.WriteAsync(&writer.DetachBuffer()?)?.join()? as usize != self.bytes.len() {
            return Err(SpeechError::Unavailable);
        }
        stream.Seek(0)?;
        Ok(stream.cast()?)
    }
}

/// 每个语音会话独享的内存缓存。无磁盘或网络路径。
#[derive(Default)]
pub(super) struct AudioCache {
    entries: VecDeque<(Key, Audio)>,
    used: usize,
}

impl AudioCache {
    pub(super) fn take(&mut self, key: &Key) -> Option<Audio> {
        let index = self.entries.iter().position(|(k, _)| k == key)?;
        let (_, audio) = self.entries.remove(index)?;
        self.used -= audio.bytes.len();
        Some(audio)
    }

    pub(super) fn finish(&mut self, key: Key, audio: Option<Audio>, success: bool) {
        let Some(audio) =
            audio.filter(|a| success && a.bytes.len() <= MAX_BYTES && key.text.len() <= 4096)
        else {
            return;
        };
        self.take(&key);
        while self.entries.len() >= MAX_ITEMS || self.used + audio.bytes.len() > MAX_BYTES {
            if let Some((_, old)) = self.entries.pop_front() {
                self.used -= old.bytes.len();
            } else {
                return;
            }
        }
        self.used += audio.bytes.len();
        self.entries.push_back((key, audio));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn key(n: usize) -> Key {
        Key {
            text: n.to_string(),
            language: Language::parse("en").unwrap(),
            action: Action::British,
            voice: "one".into(),
        }
    }
    fn audio(n: usize) -> Option<Audio> {
        Some(Audio {
            bytes: vec![0; n],
            content_type: "audio/wav".into(),
        })
    }
    #[test]
    fn cache_separates_accent_voice_language_and_skips_failed_or_cancelled_playback() {
        let mut cache = AudioCache::default();
        cache.finish(key(1), audio(128), true);
        for other in [
            key(2),
            Key {
                action: Action::American,
                ..key(1)
            },
            Key {
                voice: "two".into(),
                ..key(1)
            },
            Key {
                language: Language::parse("ja").unwrap(),
                ..key(1)
            },
        ] {
            assert!(cache.take(&other).is_none());
        }
        let hit = cache.take(&key(1));
        assert!(hit.is_some());
        cache.finish(key(1), hit, false);
        assert_eq!(cache.used, 0);
        assert!(cache.take(&key(1)).is_none());
    }
    #[test]
    fn b09_text_limit_counts_utf8_bytes_and_rejected_audio_preserves_other_entries() {
        let mut cache = AudioCache::default();
        let entry = |text: String| Key { text, ..key(0) };
        let limit = "📖".repeat(1024);
        let over = format!("{limit}a");
        cache.finish(entry(limit.clone()), audio(MAX_BYTES), true);
        cache.finish(entry(over.clone()), audio(100), true);
        cache.finish(key(2), None, true);
        cache.finish(key(3), audio(128), false);
        assert_eq!(cache.used, MAX_BYTES);
        assert!(cache.take(&entry(over)).is_none());
        assert!(cache.take(&entry(limit)).is_some());
        assert_eq!(cache.used, 0);
    }

    #[test]
    fn cache_limits_count_and_bytes_and_refreshes_recency() {
        let mut cache = AudioCache::default();
        for i in 0..MAX_ITEMS {
            cache.finish(key(i), audio(100), true);
        }
        let hit = cache.take(&key(0));
        cache.finish(key(0), hit, true);
        cache.finish(key(MAX_ITEMS), audio(100), true);
        assert!(cache.take(&key(1)).is_none());
        assert!(cache.take(&key(0)).is_some());
        cache.finish(key(88), audio(MAX_BYTES), true);
        cache.finish(key(89), audio(MAX_BYTES + 1), true);
        assert_eq!(cache.used, MAX_BYTES);
        assert_eq!(cache.entries.len(), 1);
        assert!(cache.take(&key(88)).is_some());
        assert!(AudioCache::default().take(&key(88)).is_none());
    }
}
