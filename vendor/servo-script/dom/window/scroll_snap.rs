/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Cambio local de Oxido: <https://drafts.csswg.org/css-scroll-snap-1/>
//!
//! The destination of every scroll of a snap container goes through [`SnapContainer::destination`]:
//! right away when a script scrolls, once the user stops when it is them, and after a layout that
//! moves what the container was snapped to.

use std::time::{Duration, Instant};

use js::context::JSContext;
use layout_api::{
    BoxAreaType, FragmentType, ScrollContainerQueryFlags, WritingModeExt, combine_id_with_fragment_type,
};
use script_bindings::codegen::GenericBindings::WindowBinding::ScrollBehavior;
use script_bindings::inheritance::Castable;
use script_bindings::root::{Dom, DomRoot};
use style::logical_geometry::WritingMode;
use style::properties::ComputedValues;
use style::values::computed::{Length, ScrollSnapAxis, ScrollSnapStop, ScrollSnapStrictness};
use style::values::generics::length::GenericLengthPercentageOrAuto;
use style::values::specified::box_::ScrollSnapAlignKeyword;
use stylo_dom::ElementState;
use webrender_api::ExternalScrollId;

use crate::dom::bindings::codegen::Bindings::DocumentBinding::DocumentMethods;
use crate::dom::bindings::codegen::Bindings::WindowBinding::WindowMethods;
use crate::dom::iterators::ShadowIncluding;
use crate::dom::node::Node;
use crate::dom::types::Element;
use crate::dom::window::Window;
use crate::dom::window::scrolling_box::ScrollingBoxSource;

const X: usize = 0;
const Y: usize = 1;

/// How long the user has to stop scrolling for before the container snaps.
const SCROLL_END: Duration = Duration::from_millis(150);

/// With `proximity`, how far a snap position can be, as a fraction of the snapport.
const PROXIMITY: f32 = 0.3;

/// A snap container, or another box while the user scrolls it, and what it is snapped to in each
/// axis.
#[derive(JSTraceable, MallocSizeOf)]
#[cfg_attr(crown, crown::unrooted_must_root_lint::must_root)]
pub(crate) struct ScrolledBox {
    /// `None` for the viewport.
    element: Option<Dom<Element>>,
    /// Where it was the last time it was not moving.
    resting: (f32, f32),
    snapped_x: Vec<Dom<Element>>,
    snapped_y: Vec<Dom<Element>>,
    /// The user has scrolled it and may not have finished.
    #[ignore_malloc_size_of = "Instant"]
    user_scrolled_at: Option<Instant>,
}

impl ScrolledBox {
    pub(crate) fn is_waiting_to_snap(&self) -> bool {
        self.user_scrolled_at.is_some()
    }

    pub(crate) fn is_being_scrolled_by_the_user(&self, element: Option<&Element>) -> bool {
        self.is_waiting_to_snap() && self.element.as_deref() == element
    }
}

/// An element with `scroll-snap-align`. Edges are relative to the origin of the scrolled content.
struct SnapArea {
    element: DomRoot<Element>,
    start: [f32; 2],
    end: [f32; 2],
    /// The scroll position that aligns it, in the axes it snaps in.
    position: [Option<f32>; 2],
    always_stop: bool,
}

struct SnapContainer {
    is_proximity: bool,
    /// The scrollport minus `scroll-padding`, relative to the scroll position.
    snapport_start: [f32; 2],
    snapport_size: [f32; 2],
    range: [(f32, f32); 2],
    block_axis: usize,
    offset: [f32; 2],
    areas: Vec<SnapArea>,
}

impl SnapContainer {
    fn clamp(&self, axis: usize, position: f32) -> f32 {
        position.clamp(self.range[axis].0, self.range[axis].1)
    }

    /// Whether an area can be seen in this axis at this scroll position. One that cannot is not
    /// something to snap to in the other axis.
    fn is_visible(&self, area: &SnapArea, axis: usize, position: f32) -> bool {
        let start = position + self.snapport_start[axis];
        let end = start + self.snapport_size[axis];
        if area.end[axis] - area.start[axis] <= 0. {
            return area.start[axis] >= start && area.start[axis] <= end;
        }
        area.end[axis] > start + 0.01 && area.start[axis] < end - 0.01
    }

    /// The snap position in one axis, if there is any, for a scroll that would end in
    /// `destination`. With `start`, the scroll has a direction that has to be respected.
    fn choose(
        &self,
        axis: usize,
        destination: f32,
        start: Option<f32>,
        other_axis_position: f32,
    ) -> Option<f32> {
        let size = self.snapport_size[axis];
        let mut positions = Vec::new();
        let mut edges = Vec::new();
        let mut is_covered = false;
        for area in &self.areas {
            let Some(position) = area.position[axis] else {
                continue;
            };
            if !self.is_visible(area, 1 - axis, other_axis_position) {
                continue;
            }
            positions.push((position, area.always_stop));
            let first = area.start[axis] - self.snapport_start[axis];
            let last = area.end[axis] - self.snapport_start[axis] - size;
            if last > first {
                is_covered |= destination >= first && destination <= last;
                edges.extend([self.clamp(axis, first), self.clamp(axis, last)]);
            }
        }

        // Going back to an area larger than the snapport stops at its closest edge.
        let all = || {
            positions
                .iter()
                .map(|(position, _)| *position)
                .chain(edges.iter().copied())
        };
        let closer = |a: &f32, b: &f32| {
            (a - destination)
                .abs()
                .total_cmp(&(b - destination).abs())
                .then(a.total_cmp(b))
        };
        let mut chosen = None;
        if let Some(start) = start.filter(|start| (destination - start).abs() > 0.5) {
            let direction = (destination - start).signum();
            let ahead = |position: f32| (position - start) * direction > 0.5;
            // > If a scroll-snap-stop: always snap position is passed over, snap to it instead.
            let stop = positions
                .iter()
                .filter(|(position, always_stop)| {
                    *always_stop && ahead(*position) && (position - destination) * direction <= 0.
                })
                .map(|(position, _)| *position)
                .min_by(|a, b| (a - start).abs().total_cmp(&(b - start).abs()));
            if stop.is_some() {
                return stop;
            }
            chosen = all().filter(|position| ahead(*position)).min_by(closer);
        }

        // > If a snap area is larger than the snapport, the container can be scrolled freely within
        // > it, unless another snap position is closer than the snapport.
        if is_covered {
            let previous = positions
                .iter()
                .map(|(position, _)| *position)
                .filter(|position| *position <= destination)
                .fold(f32::NEG_INFINITY, f32::max);
            let next = positions
                .iter()
                .map(|(position, _)| *position)
                .filter(|position| *position >= destination)
                .fold(f32::INFINITY, f32::min);
            if next - previous > size {
                return Some(destination);
            }
        }

        chosen
            .or_else(|| {
                positions
                    .iter()
                    .map(|(position, _)| *position)
                    .min_by(closer)
            })
            .filter(|position| {
                !self.is_proximity || (position - destination).abs() <= size * PROXIMITY
            })
    }

    /// <https://drafts.csswg.org/css-scroll-snap-1/#choosing>
    fn destination(&self, destination: [f32; 2], start: Option<[f32; 2]>) -> [f32; 2] {
        let destination = [self.clamp(X, destination[X]), self.clamp(Y, destination[Y])];
        let choose = |axis: usize, other_axis_position: f32| {
            self.choose(
                axis,
                destination[axis],
                start.map(|start| start[axis]),
                other_axis_position,
            )
        };
        let x = choose(X, destination[Y]);
        let y = choose(Y, destination[X]);
        let snaps = |axis: usize| self.areas.iter().any(|area| area.position[axis].is_some());
        if !snaps(X) || !snaps(Y) {
            return [x.unwrap_or(destination[X]), y.unwrap_or(destination[Y])];
        }
        // What can be seen in one axis depends on where the other one ends.
        let mut rows: Vec<f32> = self
            .areas
            .iter()
            .filter_map(|area| area.position[Y])
            .chain(y)
            .collect();
        rows.sort_by(f32::total_cmp);
        rows.dedup();
        let distance = |position: [f32; 2]| {
            (position[X] - destination[X]).hypot(position[Y] - destination[Y])
        };
        rows.into_iter()
            .filter_map(|y| {
                let x = choose(X, y)?;
                (choose(Y, x) == Some(y)).then_some([x, y])
            })
            .min_by(|a, b| distance(*a).total_cmp(&distance(*b)))
            .unwrap_or_else(|| match (x, y) {
                (Some(x), Some(y))
                    if (x - destination[X]).abs() > (y - destination[Y]).abs() =>
                {
                    [destination[X], y]
                },
                (Some(x), _) => [x, destination[Y]],
                (None, y) => [destination[X], y.unwrap_or(destination[Y])],
            })
    }

    fn is_aligned(&self, area: &SnapArea, axis: usize, position: [f32; 2]) -> bool {
        area.position[axis].is_some_and(|aligned| (aligned - position[axis]).abs() <= 1.) &&
            self.is_visible(area, 1 - axis, position[1 - axis])
    }

    fn aligned_elements(&self, axis: usize, position: [f32; 2]) -> Vec<Dom<Element>> {
        self.areas
            .iter()
            .filter(|area| self.is_aligned(area, axis, position))
            .map(|area| Dom::from_ref(&*area.element))
            .collect()
    }

    /// <https://drafts.csswg.org/css-scroll-snap-1/#re-snap>
    ///
    /// Which of the areas the container was snapped to it has to follow: the one with the focus,
    /// the target of the URL, the innermost one, the one common to both axes or the first one.
    fn followed<'a>(
        &'a self,
        axis: usize,
        snapped: &[DomRoot<Element>],
        snapped_in_other_axis: &[DomRoot<Element>],
    ) -> Option<(&'a SnapArea, u8)> {
        let candidates: Vec<&'a SnapArea> = self
            .areas
            .iter()
            .filter(|area| area.position[axis].is_some() && snapped.contains(&area.element))
            .collect();
        for (state, priority) in [
            (ElementState::FOCUS_WITHIN | ElementState::FOCUS, 2),
            (ElementState::URLTARGET, 1),
        ] {
            if let Some(area) = candidates
                .iter()
                .rev()
                .find(|area| area.element.state().intersects(state))
            {
                return Some((*area, priority));
            }
        }
        let innermost: Vec<&'a SnapArea> = candidates
            .iter()
            .copied()
            .filter(|area| {
                !candidates.iter().any(|other| {
                    other.element != area.element &&
                        area.element
                            .upcast::<Node>()
                            .is_shadow_including_inclusive_ancestor_of(other.element.upcast())
                })
            })
            .collect();
        innermost
            .iter()
            .find(|area| snapped_in_other_axis.contains(&area.element))
            .or(innermost.first())
            .map(|area| (*area, 0))
    }

    /// Where to go after a layout to stay with what the container was snapped to, and whether each
    /// axis does.
    fn followed_destination(&self, snapped: &[Vec<DomRoot<Element>>; 2]) -> ([f32; 2], [bool; 2]) {
        let followed =
            [X, Y].map(|axis| self.followed(axis, &snapped[axis], &snapped[1 - axis]));
        let position = |axis: usize, area: &SnapArea| area.position[axis].unwrap_or(self.offset[axis]);
        if let [Some((area_x, _)), Some((area_y, _))] = followed {
            let (x, y) = (position(X, area_x), position(Y, area_y));
            if self.is_visible(area_x, Y, y) && self.is_visible(area_y, X, x) {
                return ([x, y], [true, true]);
            }
        }

        // It cannot stay with both, or there is only one.
        let axis = match followed {
            [None, None] => return (self.destination(self.offset, None), [false, false]),
            [Some(_), None] => X,
            [None, Some(_)] => Y,
            [Some((_, x)), Some((_, y))] if x != y => {
                if x > y {
                    X
                } else {
                    Y
                }
            },
            _ => self.block_axis,
        };
        let other_axis = 1 - axis;
        let Some((area, _)) = followed[axis] else {
            return (self.destination(self.offset, None), [false, false]);
        };
        let mut destination = self.offset;
        destination[axis] = position(axis, area);
        let mut is_followed = [false, false];
        is_followed[axis] = true;
        let offset = self.clamp(other_axis, self.offset[other_axis]);
        destination[other_axis] = offset;
        if let Some(chosen) = self.choose(other_axis, offset, None, destination[axis]) {
            destination[other_axis] = chosen;
            if !self.is_visible(area, other_axis, chosen) &&
                let Some(position) = area.position[other_axis]
            {
                destination[other_axis] = position;
                is_followed[other_axis] = true;
            }
        }
        (destination, is_followed)
    }
}

/// Whether the start of a box is at its right or bottom edge.
fn is_flipped(writing_mode: WritingMode, axis: usize) -> bool {
    if (axis == X) != writing_mode.is_vertical() {
        !writing_mode.is_bidi_ltr()
    } else {
        writing_mode.is_block_flipped()
    }
}

/// `scroll-padding` of a scroll container: top, right, bottom and left.
pub(crate) fn scroll_padding(style: &ComputedValues, width: f32, height: f32) -> [f32; 4] {
    let padding = style.get_padding();
    let resolve = |value: &style::values::computed::NonNegativeLengthPercentageOrAuto, basis| {
        match value {
            GenericLengthPercentageOrAuto::LengthPercentage(value) => {
                value.0.resolve(Length::new(basis)).px()
            },
            GenericLengthPercentageOrAuto::Auto => 0.,
        }
    };
    [
        resolve(&padding.scroll_padding_top, height),
        resolve(&padding.scroll_padding_right, width),
        resolve(&padding.scroll_padding_bottom, height),
        resolve(&padding.scroll_padding_left, width),
    ]
}

/// `scroll-margin` of an element: top, right, bottom and left.
pub(crate) fn scroll_margin(style: &ComputedValues) -> [f32; 4] {
    let margin = style.get_margin();
    [
        margin.scroll_margin_top.px(),
        margin.scroll_margin_right.px(),
        margin.scroll_margin_bottom.px(),
        margin.scroll_margin_left.px(),
    ]
}

impl Window {
    pub(crate) fn external_scroll_id(&self, element: Option<&Element>) -> ExternalScrollId {
        match element {
            Some(element) => ExternalScrollId(
                combine_id_with_fragment_type(
                    element.upcast::<Node>().to_opaque().id(),
                    FragmentType::FragmentBody,
                ),
                self.pipeline_id().into(),
            ),
            None => self.pipeline_id().root_scroll_id(),
        }
    }

    /// The viewport uses the properties of the root element.
    fn has_snap_type_without_reflow(&self, element: Option<&Element>) -> bool {
        element
            .map(DomRoot::from_ref)
            .or_else(|| self.Document().GetDocumentElement())
            .and_then(|element| element.style_without_reflow())
            .is_some_and(|style| {
                style.get_box().scroll_snap_type.strictness != ScrollSnapStrictness::None
            })
    }

    pub(crate) fn is_snap_container_without_reflow(&self, element: Option<&Element>) -> bool {
        self.has_snap_type_without_reflow(element) &&
            element.is_none_or(|element| element.establishes_scroll_container_without_reflow())
    }

    fn snap_container(
        &self,
        cx: &mut JSContext,
        element: Option<&Element>,
    ) -> Option<SnapContainer> {
        let document = self.Document();
        let styled = element
            .map(DomRoot::from_ref)
            .or_else(|| document.GetDocumentElement())?;
        let style = styled.style(cx)?;
        if !self.is_snap_container_without_reflow(element) {
            return None;
        }

        let snap_type = style.get_box().scroll_snap_type;
        let writing_mode = style.writing_mode;
        let block_axis = if writing_mode.is_vertical() { X } else { Y };
        let snaps = |axis: usize| match snap_type.axis {
            ScrollSnapAxis::X => axis == X,
            ScrollSnapAxis::Y => axis == Y,
            ScrollSnapAxis::Block => axis == block_axis,
            ScrollSnapAxis::Inline => axis != block_axis,
            ScrollSnapAxis::Both => true,
        };

        let content = self
            .scrolling_area_query(cx, element.map(|element| element.upcast()))
            .size
            .to_f32();
        let (size, offset, origin, scale) = match element {
            Some(element) => {
                let size = element.client_rect(cx).size.to_f32();
                let transformed = element.upcast::<Node>().padding_box(cx)?;
                let untransformed = self
                    .box_area_query(cx, element.upcast(), BoxAreaType::Padding, true)?
                    .size;
                let scale = [
                    transformed.size.width.to_f32_px() / untransformed.width.to_f32_px(),
                    transformed.size.height.to_f32_px() / untransformed.height.to_f32_px(),
                ];
                (
                    [size.width, size.height],
                    self.scroll_offset_query(cx, element.upcast()),
                    [
                        transformed.origin.x.to_f32_px(),
                        transformed.origin.y.to_f32_px(),
                    ],
                    scale.map(|scale| if scale.is_normal() { scale } else { 1. }),
                )
            },
            None => {
                let size = self.viewport_details().size;
                (
                    [size.width, size.height],
                    self.scroll_offset(cx),
                    [0., 0.],
                    [1., 1.],
                )
            },
        };
        let offset = [offset.x, offset.y];
        let padding = scroll_padding(&style, size[X], size[Y]);
        let snapport_start = [padding[3], padding[0]];
        let snapport_size = [
            (size[X] - padding[1] - padding[3]).max(0.),
            (size[Y] - padding[0] - padding[2]).max(0.),
        ];
        let range = [(X, content.width), (Y, content.height)].map(|(axis, content)| {
            let hidden = (content - size[axis]).max(0.);
            if is_flipped(writing_mode, axis) {
                (-hidden, 0.)
            } else {
                (0., hidden)
            }
        });

        let root: &Node = styled.upcast();
        let aligned: Vec<_> = root
            .traverse_preorder(ShadowIncluding::Yes)
            .filter_map(DomRoot::downcast::<Element>)
            .filter(|candidate| *candidate != styled)
            .filter_map(|candidate| {
                let style = candidate.style_without_reflow()?;
                let align = style.get_box().scroll_snap_align;
                (align.block != ScrollSnapAlignKeyword::None ||
                    align.inline != ScrollSnapAlignKeyword::None)
                    .then_some((candidate, style, align))
            })
            .collect();

        let mut areas = Vec::with_capacity(aligned.len());
        for (candidate, style, align) in aligned {
            // Only the nearest scroll container captures it.
            let is_captured = candidate
                .scrolling_box(cx, ScrollContainerQueryFlags::empty())
                .is_some_and(|scrolling_box| match scrolling_box.target() {
                    ScrollingBoxSource::Element(container) => Some::<&Element>(container) == element,
                    ScrollingBoxSource::Viewport(_) => element.is_none(),
                });
            if !is_captured {
                continue;
            }
            let Some(rect) = candidate.upcast::<Node>().border_box(cx) else {
                continue;
            };
            let margin = scroll_margin(&style);
            let start = [
                (rect.min_x().to_f32_px() - origin[X]) / scale[X] - margin[3] + offset[X],
                (rect.min_y().to_f32_px() - origin[Y]) / scale[Y] - margin[0] + offset[Y],
            ];
            let end = [
                (rect.max_x().to_f32_px() - origin[X]) / scale[X] + margin[1] + offset[X],
                (rect.max_y().to_f32_px() - origin[Y]) / scale[Y] + margin[2] + offset[Y],
            ];
            let position = [X, Y].map(|axis| {
                let align = if axis == block_axis {
                    align.block
                } else {
                    align.inline
                };
                if !snaps(axis) {
                    return None;
                }
                let length = end[axis] - start[axis];
                // > Start and end alignments are resolved with respect to the writing mode of the
                // > snap container unless the scroll snap area is larger than the snapport.
                let flipped = if length > snapport_size[axis] {
                    is_flipped(style.writing_mode, axis)
                } else {
                    is_flipped(writing_mode, axis)
                };
                let at_start = start[axis] - snapport_start[axis];
                let at_end = end[axis] - snapport_start[axis] - snapport_size[axis];
                let position = match (align, flipped) {
                    (ScrollSnapAlignKeyword::None, _) => return None,
                    (ScrollSnapAlignKeyword::Center, _) => (at_start + at_end) / 2.,
                    (ScrollSnapAlignKeyword::Start, false) |
                    (ScrollSnapAlignKeyword::End, true) => at_start,
                    (ScrollSnapAlignKeyword::Start, true) |
                    (ScrollSnapAlignKeyword::End, false) => at_end,
                };
                Some(position.clamp(range[axis].0, range[axis].1))
            });
            areas.push(SnapArea {
                element: candidate,
                start,
                end,
                position,
                always_stop: style.get_box().scroll_snap_stop == ScrollSnapStop::Always,
            });
        }

        Some(SnapContainer {
            is_proximity: snap_type.strictness == ScrollSnapStrictness::Proximity,
            snapport_start,
            snapport_size,
            range,
            block_axis,
            offset,
            areas,
        })
    }

    /// Where a scroll made by a script has to end. Also remembers it, to keep the container
    /// snapped when its content moves.
    pub(crate) fn snap_scroll_destination(
        &self,
        cx: &mut JSContext,
        element: Option<&Element>,
        x: f32,
        y: f32,
    ) -> (f32, f32) {
        let has_direction = self.take_next_scroll_has_direction();
        let Some(container) = self.snap_container(cx, element) else {
            self.remember_scroll(element, [x, y], None);
            return (x, y);
        };
        let destination = container.destination([x, y], has_direction.then_some(container.offset));
        self.remember_scroll(element, destination, Some(&container));
        (destination[X], destination[Y])
    }

    fn remember_scroll(
        &self,
        element: Option<&Element>,
        position: [f32; 2],
        container: Option<&SnapContainer>,
    ) {
        let Some(container) = container else {
            self.Document()
                .scrolled_boxes()
                .borrow_mut()
                .retain(|scrolled| scrolled.element.as_deref() != element);
            return;
        };
        self.update_scrolled_box(element, |scrolled| {
            scrolled.resting = (position[X], position[Y]);
            scrolled.snapped_x = container.aligned_elements(X, position);
            scrolled.snapped_y = container.aligned_elements(Y, position);
            scrolled.user_scrolled_at = None;
        });
    }

    fn update_scrolled_box(
        &self,
        element: Option<&Element>,
        update: impl FnOnce(&mut ScrolledBox),
    ) {
        let document = self.Document();
        let mut boxes = document.scrolled_boxes().borrow_mut();
        let index = boxes
            .iter()
            .position(|scrolled| scrolled.element.as_deref() == element)
            .unwrap_or_else(|| {
                boxes.push(ScrolledBox {
                    element: element.map(Dom::from_ref),
                    resting: (0., 0.),
                    snapped_x: Vec::new(),
                    snapped_y: Vec::new(),
                    user_scrolled_at: None,
                });
                boxes.len() - 1
            });
        update(&mut boxes[index]);
    }

    /// The user has scrolled a box. Once they stop it fires `scrollend`, after snapping if it has to.
    pub(crate) fn user_scrolled(&self, element: Option<&Element>) {
        self.Document().run_with_animation_frames(|| {
            self.update_scrolled_box(element, |scrolled| {
                scrolled.user_scrolled_at = Some(Instant::now());
            })
        });
    }

    /// Deals with the boxes that the user has finished scrolling.
    pub(crate) fn snap_after_user_scroll(&self, cx: &mut JSContext) {
        let document = self.Document();
        if document.event_handler().has_active_touches() {
            return;
        }
        let finished: Vec<_> = document
            .scrolled_boxes()
            .borrow_mut()
            .iter_mut()
            .filter(|scrolled| {
                scrolled
                    .user_scrolled_at
                    .is_some_and(|instant| instant.elapsed() >= SCROLL_END)
            })
            .map(|scrolled| {
                scrolled.user_scrolled_at = None;
                let element = scrolled.element.as_ref().map(|element| element.as_rooted());
                (element, scrolled.resting)
            })
            .collect();
        for (element, resting) in finished {
            let element = element.as_deref();
            let Some(container) = self.snap_container(cx, element) else {
                self.remember_scroll(element, [0., 0.], None);
                document.queue_scrollend(element);
                continue;
            };
            let destination =
                container.destination(container.offset, Some([resting.0, resting.1]));
            self.remember_scroll(element, destination, Some(&container));
            if destination == container.offset {
                document.queue_scrollend(element);
                continue;
            }
            let scroll_id = self.external_scroll_id(element);
            document.abort_smooth_scroll(scroll_id);
            self.scroll_to_snapped_position(
                cx,
                destination[X],
                destination[Y],
                scroll_id,
                ScrollBehavior::Smooth,
                element,
            );
        }
    }

    /// <https://drafts.csswg.org/css-scroll-snap-1/#re-snap>
    pub(crate) fn snap_after_layout(&self, cx: &mut JSContext) {
        if !self.take_layout_changed() {
            return;
        }
        let document = self.Document();
        document.scrolled_boxes().borrow_mut().retain(|scrolled| {
            scrolled.is_waiting_to_snap() ||
                self.is_snap_container_without_reflow(scrolled.element.as_deref())
        });

        let mut containers = Vec::new();
        if self.is_snap_container_without_reflow(None) {
            containers.push(None);
        }
        if self.layout_has_snap_containers() {
            let root = document.GetDocumentElement();
            containers.extend(
                document
                    .upcast::<Node>()
                    .traverse_preorder(ShadowIncluding::Yes)
                    .filter_map(DomRoot::downcast::<Element>)
                    .filter(|element| {
                        root.as_ref() != Some(element) &&
                            self.is_snap_container_without_reflow(Some(element))
                    })
                    .map(Some),
            );
        }

        for element in containers {
            let element = element.as_deref();
            let scroll_id = self.external_scroll_id(element);
            if document.has_smooth_scroll(scroll_id) {
                continue;
            }
            let root = |elements: &[Dom<Element>]| -> Vec<DomRoot<Element>> {
                elements.iter().map(|element| element.as_rooted()).collect()
            };
            let known = document
                .scrolled_boxes()
                .borrow()
                .iter()
                .find(|scrolled| scrolled.element.as_deref() == element)
                .map(|scrolled| {
                    (
                        scrolled.is_waiting_to_snap(),
                        [root(&scrolled.snapped_x), root(&scrolled.snapped_y)],
                    )
                });
            let is_known = known.is_some();
            let (is_waiting, snapped) = known.unwrap_or_default();
            if is_waiting {
                continue;
            }
            let Some(container) = self.snap_container(cx, element) else {
                continue;
            };

            let (destination, is_followed) = container.followed_destination(&snapped);
            // Following what it was snapped to is immediate. Going somewhere else is not.
            let is_instant = !is_known ||
                (0..2).all(|axis| {
                    is_followed[axis] ||
                        (destination[axis] - container.offset[axis]).abs() <= 0.5
                });
            self.remember_scroll(element, destination, Some(&container));
            if (0..2).any(|axis| (destination[axis] - container.offset[axis]).abs() > 0.01) {
                self.scroll_to_snapped_position(
                    cx,
                    destination[X],
                    destination[Y],
                    scroll_id,
                    if is_instant {
                        ScrollBehavior::Instant
                    } else {
                        ScrollBehavior::Auto
                    },
                    element,
                );
            }
        }
    }
}
