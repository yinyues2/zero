use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, VK_ADD, VK_CONTROL, VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_F1, VK_F11, VK_F12,
    VK_HOME, VK_LEFT, VK_MENU, VK_NEXT, VK_OEM_3, VK_OEM_COMMA, VK_OEM_MINUS, VK_OEM_PERIOD,
    VK_OEM_PLUS, VK_PRIOR, VK_RETURN, VK_RIGHT, VK_SHIFT, VK_SPACE, VK_SUBTRACT, VK_TAB, VK_UP,
};

use zero_core::{Action, ZeroConfig};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResizeEdge {
    Left,
    Right,
    Top,
    Bottom,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DragMode {
    None,
    Pending,
    WindowDrag,
    CanvasPan,
    EdgeResize(ResizeEdge),
}

#[derive(Debug, Clone, Copy)]
pub struct MouseDragState {
    pub mode: DragMode,
    pub start_screen_x: i32,
    pub start_screen_y: i32,
    pub start_win_x: i32,
    pub start_win_y: i32,
    pub start_pan_x: f64,
    pub start_pan_y: f64,
    pub start_center: (f64, f64),
    pub start_bounds: [f64; 4],
    pub start_locked_vp: Option<[f64; 4]>,
}

impl Default for MouseDragState {
    fn default() -> Self {
        Self {
            mode: DragMode::None,
            start_screen_x: 0,
            start_screen_y: 0,
            start_win_x: 0,
            start_win_y: 0,
            start_pan_x: 0.0,
            start_pan_y: 0.0,
            start_center: (0.0, 0.0),
            start_bounds: [0.0; 4],
            start_locked_vp: None,
        }
    }
}

pub fn format_vk_combo(vk: u16) -> Option<String> {
    let key_name: String = match vk {
        x if x == VK_ESCAPE.0 => "Escape".into(),
        x if x == VK_RETURN.0 => "Enter".into(),
        x if x == VK_TAB.0 => "Tab".into(),
        x if x == VK_SPACE.0 => "Space".into(),
        x if x == VK_LEFT.0 => "Left".into(),
        x if x == VK_RIGHT.0 => "Right".into(),
        x if x == VK_UP.0 => "Up".into(),
        x if x == VK_DOWN.0 => "Down".into(),
        x if x == VK_PRIOR.0 => "PageUp".into(),
        x if x == VK_NEXT.0 => "PageDown".into(),
        x if x == VK_HOME.0 => "Home".into(),
        x if x == VK_END.0 => "End".into(),
        x if x == VK_DELETE.0 => "Delete".into(),
        x if x == VK_OEM_3.0 => "Backtick".into(),
        x if x == VK_OEM_PLUS.0 || x == VK_ADD.0 => "Plus".into(),
        x if x == VK_OEM_MINUS.0 || x == VK_SUBTRACT.0 => "Minus".into(),
        x if x == VK_OEM_PERIOD.0 => "Period".into(),
        x if x == VK_OEM_COMMA.0 => "Comma".into(),
        x if (VK_F1.0..=VK_F12.0).contains(&x) => format!("F{}", x - VK_F1.0 + 1),
        x if x == VK_F11.0 => "F11".into(),
        x if (0x30..=0x39).contains(&x) => ((x as u8) as char).to_string(),
        x if (0x41..=0x5A).contains(&x) => ((x as u8) as char).to_string(),
        _ => return None,
    };

    let ctrl = unsafe { GetKeyState(VK_CONTROL.0 as i32) < 0 };
    let shift = unsafe { GetKeyState(VK_SHIFT.0 as i32) < 0 };
    let alt = unsafe { GetKeyState(VK_MENU.0 as i32) < 0 };

    let mut parts = Vec::new();
    if ctrl {
        parts.push("Ctrl");
    }
    if shift {
        parts.push("Shift");
    }
    if alt {
        parts.push("Alt");
    }
    parts.push(&key_name);
    Some(parts.join("+"))
}

pub fn resolve_keyboard_action(cfg: &ZeroConfig, vk: u16) -> Action {
    format_vk_combo(vk)
        .map(|combo| cfg.lookup_key(&combo))
        .unwrap_or(Action::None)
}
