//! 只存当前服务实例的完整译文。容量按条数限制，单条的字节预算由各适配器控制。
use std::collections::VecDeque;

const CAPACITY: usize = 32;

#[derive(Default)]
pub(super) struct Cache<T>(VecDeque<(String, T)>);

impl<T> Cache<T> {
    pub(super) fn get(&mut self, text: &str) -> Option<&T> {
        let index = self.0.iter().position(|(key, _)| key == text)?;
        let entry = self.0.remove(index)?;
        self.0.push_front(entry);
        self.0.front().map(|(_, value)| value)
    }

    pub(super) fn insert(&mut self, text: &str, value: T) {
        self.0.retain(|(key, _)| key != text);
        self.0.push_front((text.to_owned(), value));
        self.0.truncate(CAPACITY);
    }
}
