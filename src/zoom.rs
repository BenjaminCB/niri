//! Output zoom (screen magnifier).
//!
//! The zoom is applied to the final render elements of an output, cursor included, so input needs
//! no special handling: the pointer keeps its unzoomed position.

use smithay::backend::renderer::element::utils::{
    CropRenderElement, Relocate, RelocateRenderElement, RescaleRenderElement,
};
use smithay::backend::renderer::element::Element;
use smithay::utils::{Logical, Physical, Point, Rectangle, Scale, Size};

use crate::render_helpers::boxed::BoxedRenderElement;

pub const ZOOM_STEP: f64 = 1.1;
pub const MAX_ZOOM_LEVEL: f64 = 32.;

pub type ZoomedRenderElement<E> =
    CropRenderElement<RelocateRenderElement<RescaleRenderElement<BoxedRenderElement<E>>>>;

#[derive(Debug, Clone, PartialEq)]
pub struct OutputZoom {
    level: f64,
    /// Top-left corner of the visible area in output-local logical coordinates.
    view: Point<f64, Logical>,
    last_pointer: Option<Point<f64, Logical>>,
}

impl Default for OutputZoom {
    fn default() -> Self {
        Self {
            level: 1.,
            view: Point::from((0., 0.)),
            last_pointer: None,
        }
    }
}

impl OutputZoom {
    pub fn is_active(&self) -> bool {
        self.level > 1.
    }

    pub fn level(&self) -> f64 {
        self.level
    }

    pub fn view(&self) -> Point<f64, Logical> {
        self.view
    }

    fn view_size(&self, output_size: Size<f64, Logical>) -> Size<f64, Logical> {
        output_size.downscale(self.level)
    }

    pub fn set_level(
        &mut self,
        level: f64,
        output_size: Size<f64, Logical>,
        anchor: Option<Point<f64, Logical>>,
    ) -> bool {
        let mut level = level.clamp(1., MAX_ZOOM_LEVEL);
        // Snap to exactly 1 to avoid lingering tiny zoom levels due to float imprecision.
        if level < 1.001 {
            level = 1.;
        }

        let before = self.clone();

        let anchor = anchor.unwrap_or_else(|| {
            let size = self.view_size(output_size);
            self.view + Point::from((size.w / 2., size.h / 2.))
        });
        // Position of the anchor on screen, relative to the output size (0 to 1).
        let rel = (anchor - self.view).upscale(self.level);
        let rel = Point::<f64, Logical>::from((rel.x / output_size.w, rel.y / output_size.h));

        self.level = level;
        let size = self.view_size(output_size);
        self.view = anchor - Point::from((rel.x * size.w, rel.y * size.h));
        self.clamp(output_size);

        if !self.is_active() {
            self.view = Point::from((0., 0.));
        }

        *self != before
    }

    pub fn zoom_in(
        &mut self,
        output_size: Size<f64, Logical>,
        anchor: Option<Point<f64, Logical>>,
    ) -> bool {
        self.set_level(self.level * ZOOM_STEP, output_size, anchor)
    }

    pub fn zoom_out(
        &mut self,
        output_size: Size<f64, Logical>,
        anchor: Option<Point<f64, Logical>>,
    ) -> bool {
        self.set_level(self.level / ZOOM_STEP, output_size, anchor)
    }

    pub fn update_pointer(
        &mut self,
        output_size: Size<f64, Logical>,
        pointer: Option<Point<f64, Logical>>,
        panning: bool,
    ) -> bool {
        let last_pointer = std::mem::replace(&mut self.last_pointer, pointer);

        if !self.is_active() {
            return false;
        }

        let Some(pointer) = pointer else {
            return false;
        };

        let before = self.view;

        if panning {
            if let Some(last_pointer) = last_pointer {
                self.view += pointer - last_pointer;
            }
        }

        // Push the view so that the pointer stays inside.
        let size = self.view_size(output_size);
        if pointer.x < self.view.x {
            self.view.x = pointer.x;
        } else if pointer.x > self.view.x + size.w {
            self.view.x = pointer.x - size.w;
        }
        if pointer.y < self.view.y {
            self.view.y = pointer.y;
        } else if pointer.y > self.view.y + size.h {
            self.view.y = pointer.y - size.h;
        }

        self.clamp(output_size);

        self.view != before
    }

    fn clamp(&mut self, output_size: Size<f64, Logical>) {
        let size = self.view_size(output_size);
        let max_x = f64::max(0., output_size.w - size.w);
        let max_y = f64::max(0., output_size.h - size.h);
        self.view.x = self.view.x.clamp(0., max_x);
        self.view.y = self.view.y.clamp(0., max_y);
    }

    pub fn apply<E: Element>(
        &self,
        elem: E,
        output_size: Size<f64, Logical>,
        scale: Scale<f64>,
    ) -> Option<ZoomedRenderElement<E>> {
        let offset: Point<i32, Physical> = self
            .view
            .upscale(self.level)
            .to_physical_precise_round(scale);
        let output_rect = Rectangle::from_size(output_size.to_physical_precise_round(scale));

        let elem = BoxedRenderElement::new(elem);
        let elem = RescaleRenderElement::from_element(elem, Point::from((0, 0)), self.level);
        let offset = Point::<i32, Physical>::from((-offset.x, -offset.y));
        let elem = RelocateRenderElement::from_element(elem, offset, Relocate::Relative);
        CropRenderElement::from_element(elem, scale, output_rect)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn size() -> Size<f64, Logical> {
        Size::from((1000., 500.))
    }

    #[test]
    fn zoom_keeps_anchor_in_place() {
        let mut zoom = OutputZoom::default();
        let anchor = Point::from((300., 200.));
        assert!(zoom.set_level(2., size(), Some(anchor)));

        // The anchor should still be drawn at (300, 200).
        let on_screen = (anchor - zoom.view()).upscale(zoom.level());
        assert_eq!(on_screen, anchor);
        assert_eq!(zoom.view(), Point::from((150., 100.)));
    }

    #[test]
    fn zoom_clamps_to_output() {
        let mut zoom = OutputZoom::default();
        zoom.set_level(4., size(), Some(Point::from((1000., 500.))));
        assert_eq!(zoom.view(), Point::from((750., 375.)));

        let mut zoom = OutputZoom::default();
        zoom.set_level(4., size(), Some(Point::from((0., 0.))));
        assert_eq!(zoom.view(), Point::from((0., 0.)));
    }

    #[test]
    fn zoom_out_to_one_resets() {
        let mut zoom = OutputZoom::default();
        zoom.set_level(2., size(), Some(Point::from((900., 400.))));
        assert!(zoom.is_active());
        zoom.set_level(0.5, size(), None);
        assert!(!zoom.is_active());
        assert_eq!(zoom, OutputZoom::default());
    }

    #[test]
    fn pointer_pushes_view() {
        let mut zoom = OutputZoom::default();
        zoom.set_level(2., size(), Some(Point::from((0., 0.))));
        // Visible area is (0, 0) to (500, 250).

        assert!(!zoom.update_pointer(size(), Some(Point::from((100., 100.))), false));
        assert!(!zoom.update_pointer(size(), Some(Point::from((400., 200.))), false));

        assert!(zoom.update_pointer(size(), Some(Point::from((600., 300.))), false));
        assert_eq!(zoom.view(), Point::from((100., 50.)));
    }

    #[test]
    fn panning_moves_view_with_pointer() {
        let mut zoom = OutputZoom::default();
        zoom.set_level(2., size(), Some(Point::from((0., 0.))));

        zoom.update_pointer(size(), Some(Point::from((100., 100.))), true);
        assert!(zoom.update_pointer(size(), Some(Point::from((150., 120.))), true));
        assert_eq!(zoom.view(), Point::from((50., 20.)));

        // Panning stops at the output edges.
        zoom.update_pointer(size(), Some(Point::from((999., 499.))), true);
        assert_eq!(zoom.view(), Point::from((500., 250.)));
    }
}
