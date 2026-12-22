//! Graphics memory for the faces of all sections, shared out in ranges.

use crate::mesh::FaceBits;

const PAGE: u32 = 1 << 20;
/// Bytes for all faces. Windows swaps to the disk long before a card says that it is full.
const MOST: u64 = 2 << 30;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Range {
    pub page: u32,
    pub start: u32,
    pub len: u32,
}
/// Free ranges of one page, sorted and never touching.
#[derive(Debug, PartialEq)]
struct Free(Vec<(u32, u32)>);
impl Free {
    fn take(&mut self, len: u32) -> Option<u32> {
        let i = self.0.iter().position(|(_, free)| *free >= len)?;
        let (start, free) = self.0[i];
        if free == len {
            self.0.remove(i);
        } else {
            self.0[i] = (start + len, free - len);
        }
        Some(start)
    }
    fn give(&mut self, start: u32, len: u32) {
        let i = self.0.partition_point(|(s, _)| *s < start);
        self.0.insert(i, (start, len));
        if i + 1 < self.0.len() && self.0[i].0 + self.0[i].1 == self.0[i + 1].0 {
            self.0[i].1 += self.0.remove(i + 1).1;
        }
        if i > 0 && self.0[i - 1].0 + self.0[i - 1].1 == self.0[i].0 {
            self.0[i - 1].1 += self.0.remove(i).1;
        }
    }
}
struct Page {
    buffer: wgpu::Buffer,
    size: u32,
    free: Free,
}
#[derive(Default)]
pub struct FaceStore {
    pages: Vec<Page>,
}
impl FaceStore {
    /// None when there is nothing to store, or no room.
    pub fn add(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, faces: &[FaceBits]) -> Option<Range> {
        let len = u32::try_from(faces.len()).ok().filter(|n| *n > 0)?;
        let found = self.pages.iter_mut().enumerate().find_map(|(i, p)| Some((i, p.free.take(len)?)));
        if found.is_none() && self.reserved() >= MOST {
            return None;
        }
        let (page, start) = found.unwrap_or_else(|| {
            let size = len.max(PAGE);
            let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("faces"),
                size: u64::from(size) * 8,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let mut free = Free(vec![(0, size)]);
            let start = free.take(len).expect("a new page has room");
            self.pages.push(Page { buffer, size, free });
            (self.pages.len() - 1, start)
        });
        queue.write_buffer(&self.pages[page].buffer, u64::from(start) * 8, bytemuck::cast_slice(faces));
        Some(Range { page: page as u32, start, len })
    }
    pub fn remove(&mut self, range: Option<Range>) {
        if let Some(r) = range {
            self.pages[r.page as usize].free.give(r.start, r.len);
        }
    }
    pub fn buffer(&self, page: u32) -> &wgpu::Buffer {
        &self.pages[page as usize].buffer
    }
    /// Bytes reserved on the card.
    pub fn reserved(&self) -> u64 {
        self.pages.iter().map(|p| u64::from(p.size) * 8).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges_join_again() {
        let mut free = Free(vec![(0, 100)]);
        let starts = [10, 20, 30, 40].map(|n| free.take(n).unwrap());
        assert_eq!((starts, free.take(1)), ([0, 10, 30, 60], None));
        free.give(10, 20);
        free.give(60, 40);
        assert_eq!(free.0, [(10, 20), (60, 40)]);
        free.give(30, 30);
        free.give(0, 10);
        assert_eq!(free, Free(vec![(0, 100)]));
    }
}
