//! The Notes window's own title area: where the macOS traffic lights sit and what each point near
//! the top is to Windows (resize edge, drag strip or client), so drawing, clicks and
//! WM_NCHITTEST agree. DIP, client-relative.

use crate::control_layout::Rect;

/// The lights' centre line, level with the list title and its + button.
pub const LIGHT_Y: f32 = 30.0;
pub const LIGHT_R: f32 = 6.0;
const FIRST_X: f32 = 22.0;
const PITCH: f32 = 20.0;
/// The drag strip over the sidebar and list (their headers), and over the detail (its top margin).
const STRIP: f32 = 52.0;
const DETAIL_STRIP: f32 = 18.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Light {
    Close,
    Minimize,
    Zoom,
}

pub const LIGHTS: [Light; 3] = [Light::Close, Light::Minimize, Light::Zoom];

pub fn light_center(l: Light) -> (f32, f32) {
    (FIRST_X + PITCH * l as usize as f32, LIGHT_Y)
}

/// A light's click box: a pitch-wide square, so the three touch and the group hovers as one.
pub fn light_rect(l: Light) -> Rect {
    let (x, y) = light_center(l);
    let h = PITCH / 2.0;
    (x - h, y - h, x + h, y + h)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Hit {
    /// The top resize edge (the native frame has no top border any more).
    Top,
    Caption,
    Client,
}

/// What client point `p` is: within `edge` of the top a resize edge (not when maximized), then
/// anything clickable (`on_spot`) is client, then the drag strip (sidebar and list headers left of
/// `list_end`, the detail's top margin right of it), else client.
pub fn hit(p: (f32, f32), list_end: f32, edge: f32, maximized: bool, on_spot: bool) -> Hit {
    if !maximized && p.1 < edge {
        return Hit::Top;
    }
    if on_spot {
        return Hit::Client;
    }
    let strip = if p.0 < list_end { STRIP } else { DETAIL_STRIP };
    if p.1 < strip {
        Hit::Caption
    } else {
        Hit::Client
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lights_sit_in_a_row_and_touch() {
        assert_eq!(light_center(Light::Close), (22.0, LIGHT_Y));
        assert_eq!(light_center(Light::Zoom), (62.0, LIGHT_Y));
        assert_eq!(light_rect(Light::Close).2, light_rect(Light::Minimize).0);
        let (x, y) = light_center(Light::Minimize);
        let r = light_rect(Light::Minimize);
        assert!(r.0 < x - LIGHT_R && r.2 > x + LIGHT_R && r.1 < y - LIGHT_R && r.3 > y + LIGHT_R);
    }

    #[test]
    fn top_edge_resizes_unless_maximized() {
        assert_eq!(hit((300.0, 3.0), 520.0, 6.0, false, false), Hit::Top);
        assert_eq!(hit((300.0, 3.0), 520.0, 6.0, false, true), Hit::Top, "the edge wins over a spot");
        assert_eq!(hit((300.0, 3.0), 520.0, 6.0, true, false), Hit::Caption);
    }

    #[test]
    fn headers_drag_spots_and_content_do_not() {
        assert_eq!(hit((300.0, 30.0), 520.0, 6.0, false, false), Hit::Caption, "list header");
        assert_eq!(hit((100.0, 40.0), 520.0, 6.0, false, false), Hit::Caption, "above the sidebar search");
        assert_eq!(hit((22.0, 30.0), 520.0, 6.0, false, true), Hit::Client, "a light");
        assert_eq!(hit((300.0, 60.0), 520.0, 6.0, false, false), Hit::Client, "list rows");
        assert_eq!(hit((700.0, 12.0), 520.0, 6.0, false, false), Hit::Caption, "detail top margin");
        assert_eq!(hit((700.0, 30.0), 520.0, 6.0, false, false), Hit::Client, "detail content");
    }
}
