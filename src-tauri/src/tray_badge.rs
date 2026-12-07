//! Unread badge for the tray icon. The Linux tray (StatusNotifierItem via AppIndicator)
//! ignores tooltips, so unread state is shown by swapping in an icon with a dot.

/// What the tray should show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayState {
    Idle,
    /// Unread channel messages.
    Unread,
    /// Highlights or private messages.
    Mention,
}

impl TrayState {
    pub fn from_counts(counts: [u32; 4]) -> Self {
        if counts[2] + counts[3] > 0 {
            TrayState::Mention
        } else if counts[1] > 0 {
            TrayState::Unread
        } else {
            TrayState::Idle
        }
    }

    fn color(self) -> Option<[u8; 4]> {
        match self {
            TrayState::Idle => None,
            TrayState::Unread => Some([0x8b, 0x7c, 0xff, 0xff]),
            TrayState::Mention => Some([0xef, 0x44, 0x44, 0xff]),
        }
    }
}

/// Copy of `rgba` (`w`×`h`) with a filled dot in the bottom-right corner, separated from
/// the icon by a transparent ring so it stays visible on any panel color.
pub fn with_badge(rgba: &[u8], w: u32, h: u32, state: TrayState) -> Vec<u8> {
    let mut out = rgba.to_vec();
    let Some(color) = state.color() else { return out };
    let size = w.min(h) as f32;
    let r = size * 0.24;
    let ring = size * 0.07;
    let (cx, cy) = (w as f32 - r - 0.5, h as f32 - r - 0.5);
    for y in 0..h {
        for x in 0..w {
            let d = ((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt();
            let i = ((y * w + x) * 4) as usize;
            if d <= r {
                // Anti-aliased edge.
                let a = (r - d).clamp(0.0, 1.0);
                for c in 0..3 {
                    out[i + c] = (color[c] as f32 * a + out[i + c] as f32 * (1.0 - a)) as u8;
                }
                out[i + 3] = out[i + 3].max((255.0 * a) as u8).max(if a >= 1.0 { 255 } else { 0 });
            } else if d <= r + ring {
                out[i + 3] = 0;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_from_hotlist_counts() {
        assert_eq!(TrayState::from_counts([5, 0, 0, 0]), TrayState::Idle);
        assert_eq!(TrayState::from_counts([0, 2, 0, 0]), TrayState::Unread);
        assert_eq!(TrayState::from_counts([0, 2, 1, 0]), TrayState::Mention);
        assert_eq!(TrayState::from_counts([0, 0, 0, 1]), TrayState::Mention);
    }

    #[test]
    fn badge_is_drawn_bottom_right_only() {
        let (w, h) = (32, 32);
        let base = vec![10u8; (w * h * 4) as usize];
        assert_eq!(with_badge(&base, w, h, TrayState::Idle), base);
        let red = with_badge(&base, w, h, TrayState::Mention);
        let px = |x: u32, y: u32| &red[((y * w + x) * 4) as usize..((y * w + x) * 4 + 4) as usize];
        assert_eq!(px(w - 8, h - 8), &[0xef, 0x44, 0x44, 0xff]);
        assert_eq!(px(2, 2), &[10, 10, 10, 10], "top-left untouched");
        // Transparent ring around the dot.
        assert_eq!(px(w - 18, h - 8)[3], 0);
        let purple = with_badge(&base, w, h, TrayState::Unread);
        assert_eq!(&purple[(((h - 8) * w + (w - 8)) * 4) as usize..][..3], &[0x8b, 0x7c, 0xff]);
    }
}
