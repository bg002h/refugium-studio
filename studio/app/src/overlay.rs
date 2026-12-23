//! Studio's marks over the app: what the pointer is on, what is selected, and
//! where dragged art would go. Drawn after the app, so nothing in the app moves.

use std::cell::RefCell;
use std::rc::Rc;

use glow::HasContext;
use i_slint_core::lengths::LogicalRect;
use slint::{GraphicsAPI, RenderingState};

#[derive(Clone, Debug, Default)]
pub struct Marks {
    pub hover: Option<LogicalRect>,
    pub selected: Vec<LogicalRect>,
    pub insert: Option<LogicalRect>,
}

pub struct Overlay {
    marks: Rc<RefCell<Marks>>,
    gl: Option<glow::Context>,
}

impl Overlay {
    pub fn new(marks: Rc<RefCell<Marks>>) -> Overlay {
        Overlay { marks, gl: None }
    }

    pub fn event(&mut self, state: &RenderingState, api: &GraphicsAPI<'_>, w: &slint::Window) {
        match state {
            RenderingState::RenderingSetup => {
                if let GraphicsAPI::NativeOpenGL { get_proc_address } = api {
                    // SAFETY: the loader is the current context's own, and the
                    // context is current during this callback.
                    self.gl = Some(unsafe {
                        glow::Context::from_loader_function_cstr(|s| get_proc_address(s))
                    });
                }
            }
            RenderingState::AfterRendering => self.draw(w),
            RenderingState::RenderingTeardown => self.gl = None,
            _ => {}
        }
    }

    fn draw(&self, w: &slint::Window) {
        let Some(gl) = &self.gl else { return };
        let m = self.marks.borrow();
        let s = w.scale_factor();
        let h = w.size().height as i32;
        let fill = |x: f32, y: f32, ww: f32, hh: f32, c: [f32; 3]| {
            let (x0, y0) = ((x * s).round() as i32, (y * s).round() as i32);
            let (ww, hh) = (
                (ww * s).round().max(1.0) as i32,
                (hh * s).round().max(1.0) as i32,
            );
            // SAFETY: plain state calls on the current context; the scissor is
            // switched off again below.
            unsafe {
                gl.scissor(x0, h - y0 - hh, ww, hh);
                gl.clear_color(c[0], c[1], c[2], 1.0);
                gl.clear(glow::COLOR_BUFFER_BIT);
            }
        };
        let frame = |r: &LogicalRect, t: f32, c: [f32; 3]| {
            // A frame stands around its element, and inside the window.
            let z = w.size().to_logical(s);
            let (x, y) = (r.origin.x.max(t), r.origin.y.max(t));
            let ww = r.max_x().min(z.width - t) - x;
            let hh = r.max_y().min(z.height - t) - y;
            if ww <= 0.0 || hh <= 0.0 {
                return;
            }
            fill(x - t, y - t, ww + 2.0 * t, t, c);
            fill(x - t, y + hh, ww + 2.0 * t, t, c);
            fill(x - t, y, t, hh, c);
            fill(x + ww, y, t, hh, c);
        };
        // SAFETY: as above.
        unsafe { gl.enable(glow::SCISSOR_TEST) };
        if let Some(r) = &m.hover {
            frame(r, 1.0, [0.2, 0.75, 1.0]);
        }
        for r in &m.selected {
            frame(r, 2.5, [1.0, 0.45, 0.1]);
        }
        if let Some(r) = &m.insert {
            fill(
                r.origin.x,
                r.origin.y,
                r.size.width,
                r.size.height,
                [0.1, 0.85, 0.3],
            );
        }
        // SAFETY: as above.
        unsafe { gl.disable(glow::SCISSOR_TEST) };
    }
}
