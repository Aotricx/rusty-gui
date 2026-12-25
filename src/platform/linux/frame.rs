//! What a window without system decorations has to do itself: edges to resize it by, and the hints
//! that tell the desktop which program it belongs to.

use crate::{Point, Size};

/// Points from the edge within which a press resizes the window.
pub(super) const BORDER: f32 = 6.;
/// Points along an edge that belong to its corner.
const CORNER: f32 = 16.;

/// A window edge or corner. The numbers are the directions of `_NET_WM_MOVERESIZE`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Edge {
    TopLeft = 0,
    Top = 1,
    TopRight = 2,
    Right = 3,
    BottomRight = 4,
    Bottom = 5,
    BottomLeft = 6,
    Left = 7,
}

impl Edge {
    /// The edge of a window of `size` that `pos` is on.
    pub(super) fn at(pos: Point, size: Size) -> Option<Self> {
        let (right, bottom) = (size.width - pos.x, size.height - pos.y);
        if pos.x < 0. || pos.y < 0. || right <= 0. || bottom <= 0. {
            return None;
        }
        if pos.x >= BORDER && pos.y >= BORDER && right > BORDER && bottom > BORDER {
            return None;
        }
        // A small window keeps a side between its corners.
        let (across, down) = (CORNER.min(size.width / 3.), CORNER.min(size.height / 3.));
        Some(
            match (
                pos.x < across,
                right <= across,
                pos.y < down,
                bottom <= down,
            ) {
                (true, _, true, _) => Self::TopLeft,
                (_, true, true, _) => Self::TopRight,
                (true, _, _, true) => Self::BottomLeft,
                (_, true, _, true) => Self::BottomRight,
                _ if pos.x < BORDER => Self::Left,
                _ if right <= BORDER => Self::Right,
                _ if pos.y < BORDER => Self::Top,
                _ => Self::Bottom,
            },
        )
    }

    /// The pointer shape of the X11 cursor font.
    pub(super) fn cursor(self) -> u32 {
        match self {
            Self::TopLeft => 134,
            Self::Top => 138,
            Self::TopRight => 136,
            Self::Right => 96,
            Self::BottomRight => 14,
            Self::Bottom => 16,
            Self::BottomLeft => 12,
            Self::Left => 70,
        }
    }
}

/// `_NET_WM_ICON`: each picture as its width, its height and its pixels as `0xAARRGGBB`.
pub(super) fn icon_words(icons: &[crate::Pixmap]) -> Vec<std::ffi::c_ulong> {
    let mut words = Vec::new();
    for icon in icons {
        if icon.width == 0
            || icon.height == 0
            || icon.data.len() != icon.width as usize * icon.height as usize * 4
        {
            continue;
        }
        words.push(std::ffi::c_ulong::from(icon.width));
        words.push(std::ffi::c_ulong::from(icon.height));
        words.extend(
            icon.data
                .chunks_exact(4)
                .map(|p| std::ffi::c_ulong::from(u32::from_be_bytes([p[3], p[0], p[1], p[2]]))),
        );
    }
    words
}

/// The `WM_CLASS` property: the instance and the class, each ended by a zero byte. Desktops match
/// it with the name of the `.desktop` file to find the icon and to group windows.
pub(super) fn class_property(id: &str) -> Vec<u8> {
    let id: String = id.chars().filter(|c| *c != '\0').collect();
    format!("{id}\0{id}\0").into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_edge_and_corner_of_a_window_resizes_it_and_its_inside_does_not() {
        let size = Size::new(800., 600.);
        for (x, y, edge) in [
            (0., 0., Some(Edge::TopLeft)),
            (12., 2., Some(Edge::TopLeft)),
            (2., 12., Some(Edge::TopLeft)),
            (400., 3., Some(Edge::Top)),
            (799., 1., Some(Edge::TopRight)),
            (797., 300., Some(Edge::Right)),
            (799., 599., Some(Edge::BottomRight)),
            (400., 597., Some(Edge::Bottom)),
            (1., 599., Some(Edge::BottomLeft)),
            (3., 300., Some(Edge::Left)),
            (12., 12., None),
            (400., 300., None),
            (-1., 300., None),
            (800., 300., None),
        ] {
            assert_eq!(Edge::at(Point::new(x, y), size), edge, "{x} {y}");
        }
    }

    #[test]
    fn an_icon_is_its_size_and_then_its_pixels_with_the_opacity_first() {
        let mut icon = crate::Pixmap::with_physical_size(2, 1, 1.);
        icon.data = vec![1, 2, 3, 255, 4, 5, 6, 128];
        assert_eq!(icon_words(&[icon]), [2, 1, 0xff01_0203, 0x8004_0506]);
        assert!(icon_words(&[]).is_empty());
    }

    #[test]
    fn the_class_names_the_program_twice() {
        assert_eq!(class_property("sample\0app"), b"sampleapp\0sampleapp\0");
    }
}
