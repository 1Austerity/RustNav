/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Cambio local de Oxido: <https://drafts.csswg.org/css-break/>, only for printed sheets.
//!
//! The page is laid out as a single column and this decides where to cut it, so that no line, image
//! or box with `break-inside: avoid` is split when it fits in one sheet. As nothing moves after the
//! layout, a sheet can end with white space, but what is drawn is the same as on the screen.

use app_units::Au;
use style::color::AbsoluteColor;
use style::values::computed::{BreakBetween, BreakWithin};

use crate::fragment_tree::{Fragment, FragmentTree};
use crate::geom::PhysicalRect;

/// Sheets shorter than this do not have room for anything.
const SHORTEST_SHEET: Au = Au(20 * app_units::AU_PER_PX);

/// No document needs more: it is a protection against sizes that make no sense.
const MOST_SHEETS: usize = 2000;

/// What decides where the sheets end. The positions are vertical, from the start of the document.
#[derive(Default)]
struct Breaks {
    /// Where a new sheet starts whatever happens.
    forced: Vec<Au>,
    /// Start and end of what cannot be cut.
    whole: Vec<(Au, Au)>,
    /// Start and end of the last box that must stay with what comes after it.
    keep_with_next: Option<(Au, Au)>,
}

impl Breaks {
    fn add_whole(&mut self, start: Au, end: Au) {
        if let Some((kept_start, kept_end)) = self.keep_with_next &&
            start >= kept_end
        {
            self.keep_with_next = None;
            self.whole.push((kept_start, end));
        }
        if end > start {
            self.whole.push((start, end));
        }
    }

    fn visit(&mut self, fragment: &Fragment, containing_block: &PhysicalRect<Au>) {
        let vertical_range = |rect: &PhysicalRect<Au>| {
            let start = rect.origin.y + containing_block.origin.y;
            (start, start + rect.size.height)
        };
        match fragment {
            Fragment::Box(box_fragment) | Fragment::Float(box_fragment) => {
                let style = box_fragment.style();
                let (start, end) = vertical_range(&box_fragment.border_rect());
                let is_forced = |value| matches!(
                    value,
                    BreakBetween::Always |
                        BreakBetween::Page |
                        BreakBetween::Left |
                        BreakBetween::Right
                );
                let style = style.get_box();
                if is_forced(style.break_before) {
                    self.forced.push(start);
                }
                if is_forced(style.break_after) {
                    self.forced.push(end);
                }
                if matches!(
                    style.break_inside,
                    BreakWithin::Avoid | BreakWithin::AvoidPage
                ) {
                    self.add_whole(start, end);
                }
                if style.break_after == BreakBetween::Avoid {
                    let start = match self.keep_with_next {
                        Some((kept_start, kept_end)) if start >= kept_end => kept_start,
                        _ => start,
                    };
                    self.keep_with_next = Some((start, end));
                }
            },
            Fragment::Text(fragment) => {
                let (start, end) = vertical_range(&fragment.base.rect());
                self.add_whole(start, end);
            },
            Fragment::Image(fragment) => {
                let (start, end) = vertical_range(&fragment.base.rect());
                self.add_whole(start, end);
            },
            Fragment::IFrame(fragment) => {
                let (start, end) = vertical_range(&fragment.base.rect());
                self.add_whole(start, end);
            },
            _ => {},
        }
    }

    /// The positions where each sheet starts.
    fn sheets(mut self, content_height: Au, sheet_height: Au) -> Vec<Au> {
        let mut sheets = vec![Au(0)];
        let sheet_height = sheet_height.max(SHORTEST_SHEET);
        self.forced.sort_unstable();
        self.whole
            .retain(|(start, end)| *end - *start <= sheet_height);
        self.whole.sort_unstable();

        let mut current = Au(0);
        while sheets.len() < MOST_SHEETS {
            let limit = current + sheet_height;
            let forced = self
                .forced
                .iter()
                .find(|position| **position > current && **position <= limit);
            let next = match forced {
                Some(position) => *position,
                None => self.last_place_to_cut(current, limit),
            };
            if next >= content_height {
                break;
            }
            sheets.push(next);
            current = next;
        }
        sheets
    }

    /// The last position between `start` and `limit` that does not cut anything.
    fn last_place_to_cut(&self, start: Au, limit: Au) -> Au {
        let mut position = limit;
        // What starts before the position is looked at from the last one. As everything is shorter
        // than a sheet, there is nothing to look at before the current one starts.
        let end = self.whole.partition_point(|(top, _)| *top < position);
        for (top, bottom) in self.whole[..end].iter().rev() {
            if *top <= start {
                break;
            }
            if *top < position && *bottom > position {
                position = *top;
            }
        }
        position
    }
}

/// What can be reached by scrolling the document. On paper, the last sheet starts where it has to
/// even if there is not enough content to fill it.
pub(crate) fn scroll_area(fragment_tree: &FragmentTree, is_printing: bool) -> PhysicalRect<Au> {
    let viewport = &fragment_tree.initial_containing_block;
    let mut area = fragment_tree.scrollable_overflow().union(viewport);
    if is_printing {
        area.size.height += viewport.size.height;
    }
    area
}

/// The size of what `fragment_tree` draws and the position where each sheet starts.
pub(crate) fn sheets(
    fragment_tree: &FragmentTree,
    sheet_height: Au,
) -> (euclid::default::Size2D<Au>, Vec<Au>) {
    let overflow = fragment_tree.scrollable_overflow();
    let content = euclid::default::Size2D::new(
        overflow.max_x().max(Au(0)),
        overflow.max_y().max(Au(0)),
    );

    let mut breaks = Breaks::default();
    // What has a fixed position is in the same place of every sheet.
    fragment_tree
        .find_in_flow(|fragment, containing_block| breaks.visit(fragment, containing_block));
    let sheets = breaks.sheets(content.height, sheet_height);
    (content, sheets)
}

/// The color for a text that has lost its background: the light ones cannot be read on paper.
pub(crate) fn text_color_for_paper(color: AbsoluteColor) -> AbsoluteColor {
    let srgb = color.into_srgb_legacy();
    let [red, green, blue] = *srgb.raw_components().first_chunk::<3>().unwrap();
    let luminance = 0.2126 * red + 0.7152 * green + 0.0722 * blue;
    const LIGHTEST: f32 = 0.55;
    if luminance <= LIGHTEST {
        return color;
    }
    let scale = LIGHTEST / luminance * 0.8;
    AbsoluteColor::srgb_legacy(
        (red * scale * 255.).clamp(0., 255.) as u8,
        (green * scale * 255.).clamp(0., 255.) as u8,
        (blue * scale * 255.).clamp(0., 255.) as u8,
        srgb.alpha,
    )
}

#[cfg(test)]
mod tests {
    use app_units::Au;

    use super::Breaks;

    fn sheets(forced: &[i32], whole: &[(i32, i32)], content: i32, sheet: i32) -> Vec<i32> {
        Breaks {
            forced: forced.iter().map(|px| Au::from_px(*px)).collect(),
            whole: whole
                .iter()
                .map(|(start, end)| (Au::from_px(*start), Au::from_px(*end)))
                .collect(),
            keep_with_next: None,
        }
        .sheets(Au::from_px(content), Au::from_px(sheet))
        .into_iter()
        .map(|position| position.to_px())
        .collect()
    }

    #[test]
    fn a_short_document_is_one_sheet() {
        assert_eq!(sheets(&[], &[(0, 20)], 100, 100), [0]);
        assert_eq!(sheets(&[], &[], 0, 100), [0]);
    }

    #[test]
    fn lines_are_not_cut() {
        let lines: Vec<_> = (0..20).map(|line| (line * 30, line * 30 + 30)).collect();
        assert_eq!(sheets(&[], &lines, 600, 100), [0, 90, 180, 270, 360, 450, 540]);
    }

    #[test]
    fn what_is_next_to_a_line_moves_the_cut_too() {
        // The image starts before the line that is cut first.
        assert_eq!(sheets(&[], &[(90, 110), (60, 95)], 150, 100), [0, 60]);
    }

    #[test]
    fn what_is_taller_than_a_sheet_is_cut() {
        assert_eq!(sheets(&[], &[(10, 250)], 250, 100), [0, 100, 200]);
    }

    #[test]
    fn forced_breaks_come_first() {
        assert_eq!(sheets(&[40, 140], &[(130, 150)], 200, 100), [0, 40, 140]);
        // At the end of the document there is nothing left to print.
        assert_eq!(sheets(&[0, 200], &[], 200, 100), [0, 100]);
    }

    #[test]
    fn a_heading_stays_with_its_text() {
        let px = Au::from_px;
        let mut breaks = Breaks::default();
        breaks.add_whole(px(80), px(95));
        breaks.keep_with_next = Some((px(80), px(95)));
        breaks.add_whole(px(95), px(110));
        assert_eq!(breaks.sheets(px(150), px(100)), [px(0), px(80)]);
    }
}
