use gpui::{px, ScrollHandle, Window};
use std::time::Instant;

pub(super) struct TabPreview {
    pub from: usize,
    pub to: usize,
    pub offsets: Vec<f32>,
    widths: Vec<f32>,
    updated: Instant,
}

impl TabPreview {
    pub fn new(from: usize, widths: Vec<f32>) -> Self {
        Self {
            from,
            to: from,
            offsets: vec![0.; widths.len()],
            widths,
            updated: Instant::now(),
        }
    }

    // Measure against the unshifted strip even while neighbors are moving.
    // Continue scrolling on animation frames while the pointer is stationary.
    pub fn animate(&mut self, scroll: &ScrollHandle, window: &mut Window) {
        let now = Instant::now();
        let elapsed = now.duration_since(self.updated).as_secs_f32().min(0.05);
        self.updated = now;
        let bounds = scroll.bounds();
        let pointer = window.mouse_position();
        if !bounds.contains(&pointer) {
            return;
        }
        let left = f32::from(pointer.x - bounds.left());
        let right = f32::from(bounds.right() - pointer.x);
        let velocity = (28. - left).max(0.) - (28. - right).max(0.);
        let mut offset = scroll.offset();
        let x = (offset.x + px(velocity * elapsed * 18.)).clamp(-scroll.max_offset().width, px(0.));
        if x != offset.x {
            offset.x = x;
            scroll.set_offset(offset);
            window.request_animation_frame();
        }
        let x = left - f32::from(offset.x);
        self.to = if self.from == self.widths.len() {
            kea_app::tabs::drag_slot_external(&self.widths, x)
        } else {
            kea_app::tabs::drag_slot(&self.widths, self.from, x)
        }
        .unwrap_or(self.from);
        let width = self
            .widths
            .get(self.from)
            .or(self.widths.last())
            .copied()
            .unwrap_or_default();
        let step = elapsed / 0.11 * width;
        for (i, offset) in self.offsets.iter_mut().enumerate() {
            let target = if self.from < i && i <= self.to {
                -width
            } else if self.to <= i && i < self.from {
                width
            } else {
                0.
            };
            *offset += (target - *offset).clamp(-step, step);
            if (*offset - target).abs() > 0.1 {
                window.request_animation_frame();
            }
        }
    }
}
