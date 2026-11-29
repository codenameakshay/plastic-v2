use super::Request;
use std::collections::VecDeque;

#[derive(Default)]
pub(super) struct Queue {
    next_id: u64,
    entries: VecDeque<(u64, Request)>,
}

impl Queue {
    pub fn add(&mut self, request: Request) -> bool {
        if self.entries.len() >= 10 {
            return false;
        }
        self.entries.push_back((self.next_id, request));
        self.next_id += 1;
        true
    }

    pub fn steer(&mut self, id: u64) -> bool {
        if let Some(index) = self.index(id)
            && let Some(entry) = self.entries.remove(index)
        {
            self.entries.push_front(entry);
            return true;
        }
        false
    }

    pub fn withdraw(&mut self, id: u64) {
        if let Some(index) = self.index(id) {
            self.entries.remove(index);
        }
    }

    pub fn next(&mut self) -> Option<Request> {
        self.entries.pop_front().map(|(_, request)| request)
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    pub fn iter(&self) -> impl Iterator<Item = &(u64, Request)> {
        self.entries.iter()
    }

    fn index(&self, id: u64) -> Option<usize> {
        self.entries.iter().position(|(entry, _)| *entry == id)
    }
}
