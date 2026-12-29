use std::cell::RefCell;
use std::rc::Rc;
use std::time::Instant;

use windows::core::PCWSTR;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_POINT_2F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{
    ID2D1RenderTarget, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::{
    IDWriteFactory, IDWriteTextFormat, DWRITE_FONT_WEIGHT_NORMAL,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING,
    DWRITE_TEXT_ALIGNMENT_TRAILING,
};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMNCRP_ENABLED, DWMWA_NCRENDERING_POLICY,
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, InvalidateRect, MonitorFromPoint, ValidateRect, MONITORINFO,
    MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_DOWN, VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT,
    VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetCursorPos, GetMessageW,
    GetWindowLongPtrW, GetWindowRect, LoadCursorW, PeekMessageW, RegisterClassExW,
    SetForegroundWindow, SetLayeredWindowAttributes, SetWindowLongPtrW, ShowWindow,
    TranslateMessage, GWL_EXSTYLE, GWLP_USERDATA, IDC_ARROW, LWA_ALPHA, MSG, PM_REMOVE,
    SW_SHOWNOACTIVATE, WM_ACTIVATEAPP, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN,
    WM_MOUSEMOVE, WM_PAINT, WM_RBUTTONDOWN, WNDCLASSEXW, WS_EX_LAYERED, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP,
};
use zero_core::{UiLang, UiTheme};

use crate::glass::{capture_screen_bgra, draw_glass_text, GlassQuad, Spring1D, StandaloneGlassSurface};
use crate::typography::create_text_format_for_lang;

const WM_MOUSELEAVE: u32 = 0x02A3;

#[derive(Debug, Clone)]
pub enum MenuEntry {
    Item {
        id: u32,
        label: String,
        shortcut: String,
        checked: bool,
        radio: bool,
    },
    SubMenu {
        label: String,
        children: Vec<MenuEntry>,
    },
    Separator,
}

impl MenuEntry {
    pub fn item(id: u32, label: &str, shortcut: &str) -> Self {
        Self::Item {
            id,
            label: label.to_string(),
            shortcut: shortcut.to_string(),
            checked: false,
            radio: false,
        }
    }

    pub fn check(id: u32, label: &str, shortcut: &str, checked: bool) -> Self {
        Self::Item {
            id,
            label: label.to_string(),
            shortcut: shortcut.to_string(),
            checked,
            radio: false,
        }
    }

    pub fn radio(id: u32, label: &str, shortcut: &str, checked: bool) -> Self {
        Self::Item {
            id,
            label: label.to_string(),
            shortcut: shortcut.to_string(),
            checked,
            radio: true,
        }
    }

    pub fn sub(label: &str, children: Vec<MenuEntry>) -> Self {
        Self::SubMenu {
            label: label.to_string(),
            children,
        }
    }
}

struct MenuShared {
    theme: UiTheme,
    lang: UiLang,
    card_is_dark: bool,
    accent_rgb: [f32; 3],
    dpi_scale: f32,
    done: bool,
    chosen: Option<u32>,
    root_hwnd: HWND,
    sub_hwnd: Option<HWND>,
    open_sub_index: Option<usize>,
}

struct MenuPanel {
    is_sub: bool,
    entries: Vec<MenuEntry>,
    hover_idx: Option<usize>,
    pressed_idx: Option<usize>,
    mouse_tracked: bool,
    width: i32,
    height: i32,
    row_rects: Vec<(f32, f32)>,
    // 120Hz damped-spring selection pill + entrance fade
    pill_active: bool,
    pill_y: Spring1D,
    pill_h: Spring1D,
    pill_alpha: Spring1D,
    press_spring: Spring1D,
    enter_alpha: f32,
    layered_active: bool,
    surface: StandaloneGlassSurface,
    fmt_left: IDWriteTextFormat,
    fmt_right: IDWriteTextFormat,
    shared: Rc<RefCell<MenuShared>>,
}

impl MenuPanel {
    fn is_animating(&self) -> bool {
        self.enter_alpha < 0.995
            || self.pill_y.is_active()
            || self.pill_h.is_active()
            || self.pill_alpha.is_active()
            || self.press_spring.is_active()
    }

    unsafe fn step_anim(&mut self, hwnd: HWND, dt: f32) -> bool {
        let mut changed = false;
        if self.enter_alpha < 1.0 {
            self.enter_alpha = (self.enter_alpha + dt / 0.095).min(1.0);
            let eased = 1.0 - (1.0 - self.enter_alpha).powi(3);
            let a = (eased * 255.0).round().clamp(1.0, 255.0) as u8;
            if self.enter_alpha >= 0.999 && self.layered_active {
                let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex & !(WS_EX_LAYERED.0 as isize));
                self.layered_active = false;
            } else if self.layered_active {
                let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), a, LWA_ALPHA);
            }
            changed = true;
        }
        if self.pill_y.step(520.0, 29.0, dt, -30.0, self.height as f32 + 30.0) {
            changed = true;
        }
        if self.pill_h.step(520.0, 30.0, dt, 10.0, 96.0) {
            changed = true;
        }
        if self.pill_alpha.step(420.0, 28.0, dt, 0.0, 1.0) {
            changed = true;
        }
        if self.press_spring.step(560.0, 29.0, dt, 0.0, 1.05) {
            changed = true;
        }
        if self.pill_alpha.val <= 0.005 && self.pill_alpha.target <= 0.005 {
            self.pill_active = false;
        }
        changed
    }
}

fn c(r: u8, g: u8, b: u8, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: r as f32 / 255.0,
        g: g as f32 / 255.0,
        b: b as f32 / 255.0,
        a,
    }
}

fn measure_panel(entries: &[MenuEntry], s: f32, is_glass: bool) -> (i32, i32, Vec<(f32, f32)>) {
    let pad_y = if is_glass { (6.0 * s).round() } else { (5.0 * s).round() };
    let row_h = if is_glass { (30.0 * s).round() } else { (26.0 * s).round() };
    let sep_h = if is_glass { (11.0 * s).round() } else { (9.0 * s).round() };

    let mut max_label_px = 102.0 * s;
    let mut max_short_px = 18.0 * s;
    let mut y = pad_y;
    let mut rects = Vec::with_capacity(entries.len());

    for e in entries {
        match e {
            MenuEntry::Separator => {
                rects.push((y, y + sep_h));
                y += sep_h;
            }
            MenuEntry::Item { label, shortcut, .. } => {
                let lw = estimate_text_width(label, 12.5 * s);
                let sw = estimate_text_width(shortcut, 11.5 * s);
                if lw > max_label_px {
                    max_label_px = lw;
                }
                if sw > max_short_px {
                    max_short_px = sw;
                }
                rects.push((y, y + row_h));
                y += row_h;
            }
            MenuEntry::SubMenu { label, .. } => {
                let lw = estimate_text_width(label, 12.5 * s);
                if lw > max_label_px {
                    max_label_px = lw;
                }
                rects.push((y, y + row_h));
                y += row_h;
            }
        }
    }
    y += pad_y;
    let total_w = (30.0 * s + max_label_px + 24.0 * s + max_short_px + 18.0 * s)
        .round()
        .clamp(188.0 * s, 396.0 * s) as i32;
    (total_w, y.round() as i32, rects)
}

fn estimate_text_width(text: &str, font_px: f32) -> f32 {
    let mut w = 0.0f32;
    for ch in text.chars() {
        let cp = ch as u32;
        if cp < 0x80 {
            w += font_px * 0.56;
        } else if (0x1100..=0x11FF).contains(&cp)
            || (0x2E80..=0xA4CF).contains(&cp)
            || (0xAC00..=0xD7AF).contains(&cp)
            || (0xF900..=0xFAFF).contains(&cp)
            || (0xFE10..=0xFE6F).contains(&cp)
            || (0xFF00..=0xFF60).contains(&cp)
            || (0x20000..=0x2FA1F).contains(&cp)
        {
            w += font_px * 1.02;
        } else {
            // Latin extended (Spanish/French accents), Cyrillic (Russian), Greek, punctuation
            w += font_px * 0.60;
        }
    }
    w
}

unsafe fn create_text_formats(
    dw: &IDWriteFactory,
    s: f32,
    lang: UiLang,
) -> Option<(IDWriteTextFormat, IDWriteTextFormat)> {
    let left = create_text_format_for_lang(
        dw,
        lang,
        12.5 * s,
        DWRITE_FONT_WEIGHT_NORMAL,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        true,
    )?;
    let right = create_text_format_for_lang(
        dw,
        lang,
        11.0 * s,
        DWRITE_FONT_WEIGHT_NORMAL,
        DWRITE_TEXT_ALIGNMENT_TRAILING,
        DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        true,
    )?;
    Some((left, right))
}

unsafe fn ensure_menu_class() -> Vec<u16> {
    let class_name: Vec<u16> = "ZeroPopupMenuClass\0".encode_utf16().collect();
    let hinst = GetModuleHandleW(None).unwrap_or_default();
    let wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        lpfnWndProc: Some(menu_wnd_proc),
        hInstance: hinst.into(),
        hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
        lpszClassName: PCWSTR(class_name.as_ptr()),
        ..Default::default()
    };
    RegisterClassExW(&wc);
    class_name
}

unsafe fn apply_menu_dwm_chrome(hwnd: HWND) {
    let policy = DWMNCRP_ENABLED.0;
    let _ = DwmSetWindowAttribute(
        hwnd,
        DWMWA_NCRENDERING_POLICY,
        &policy as *const _ as *const _,
        std::mem::size_of::<i32>() as u32,
    );
    let corner = DWMWCP_ROUND;
    let _ = DwmSetWindowAttribute(
        hwnd,
        DWMWA_WINDOW_CORNER_PREFERENCE,
        &corner as *const _ as *const _,
        std::mem::size_of_val(&corner) as u32,
    );
}

unsafe fn spawn_panel(
    owner: HWND,
    x: i32,
    y: i32,
    entries: Vec<MenuEntry>,
    is_sub: bool,
    shared: Rc<RefCell<MenuShared>>,
) -> Option<HWND> {
    let (s, is_glass, lang) = {
        let sh = shared.borrow();
        (sh.dpi_scale, sh.theme == UiTheme::LiquidGlass, sh.lang)
    };
    let (w, h, row_rects) = measure_panel(&entries, s, is_glass);

    let hmon = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
    let mut mi = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let work = if GetMonitorInfoW(hmon, &mut mi).as_bool() {
        mi.rcWork
    } else {
        RECT { left: 0, top: 0, right: 1920, bottom: 1040 }
    };
    let px = if x + w > work.right {
        (x - w).max(work.left)
    } else {
        x.max(work.left)
    };
    let py = if y + h > work.bottom {
        (work.bottom - h).max(work.top)
    } else {
        y.max(work.top)
    };

    let captured = if is_glass {
        capture_screen_bgra(px, py, w, h)
    } else {
        None
    };

    let class_name = ensure_menu_class();
    let hinst = GetModuleHandleW(None).ok()?;
    let ex_style = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED;
    let hwnd = CreateWindowExW(
        ex_style,
        PCWSTR(class_name.as_ptr()),
        PCWSTR::null(),
        WS_POPUP,
        px,
        py,
        w,
        h,
        owner,
        None,
        hinst,
        None,
    )
    .ok()?;
    apply_menu_dwm_chrome(hwnd);
    let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 24, LWA_ALPHA);

    let mut surface = StandaloneGlassSurface::new(hwnd, w as u32, h as u32).ok()?;
    if is_glass {
        if let Some(bgra) = captured {
            surface.set_captured_backdrop(&bgra);
        } else {
            surface.render_silk_backdrop(0.35, 1.0);
        }
    }
    let (fmt_left, fmt_right) = create_text_formats(&surface.dwrite, s, lang)?;

    let panel = Box::new(MenuPanel {
        is_sub,
        entries,
        hover_idx: None,
        pressed_idx: None,
        mouse_tracked: false,
        width: w,
        height: h,
        row_rects,
        pill_active: false,
        pill_y: Spring1D::new(0.0),
        pill_h: Spring1D::new(28.0 * s),
        pill_alpha: Spring1D::new(0.0),
        press_spring: Spring1D::new(0.0),
        enter_alpha: 0.08,
        layered_active: true,
        surface,
        fmt_left,
        fmt_right,
        shared,
    });
    let ptr = Box::into_raw(panel);
    SetWindowLongPtrW(hwnd, GWLP_USERDATA, ptr as isize);
    paint_panel(&mut *ptr, 0);
    let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    Some(hwnd)
}

unsafe fn close_submenu(shared: &Rc<RefCell<MenuShared>>) {
    let sub = {
        let mut sh = shared.borrow_mut();
        sh.open_sub_index = None;
        sh.sub_hwnd.take()
    };
    if let Some(shwnd) = sub {
        let ptr = GetWindowLongPtrW(shwnd, GWLP_USERDATA) as *mut MenuPanel;
        if !ptr.is_null() {
            SetWindowLongPtrW(shwnd, GWLP_USERDATA, 0);
            drop(Box::from_raw(ptr));
        }
        let _ = DestroyWindow(shwnd);
    }
}

unsafe fn open_submenu_for(root_hwnd: HWND, panel: &MenuPanel, idx: usize) {
    if panel.shared.borrow().open_sub_index == Some(idx) {
        return;
    }
    close_submenu(&panel.shared);
    let Some(MenuEntry::SubMenu { children, .. }) = panel.entries.get(idx) else {
        return;
    };
    let mut rc = RECT::default();
    let _ = GetWindowRect(root_hwnd, &mut rc);
    let row_top = panel.row_rects.get(idx).map(|r| r.0 as i32).unwrap_or(0);
    let (s, is_glass) = {
        let sh = panel.shared.borrow();
        (sh.dpi_scale, sh.theme == UiTheme::LiquidGlass)
    };
    let (sw, _, _) = measure_panel(children, s, true);

    let hmon = MonitorFromPoint(POINT { x: rc.right, y: rc.top + row_top }, MONITOR_DEFAULTTONEAREST);
    let mut mi = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let work_r = if GetMonitorInfoW(hmon, &mut mi).as_bool() {
        mi.rcWork.right
    } else {
        1920
    };
    let gap = (4.0 * s).round() as i32;
    let _ = is_glass;
    let sub_x = if rc.right + gap + sw <= work_r {
        rc.right + gap
    } else {
        rc.left - sw - gap
    };
    let sub_y = rc.top + row_top - (6.0 * s).round() as i32;

    if let Some(shwnd) = spawn_panel(
        root_hwnd,
        sub_x,
        sub_y,
        children.clone(),
        true,
        Rc::clone(&panel.shared),
    ) {
        let mut sh = panel.shared.borrow_mut();
        sh.sub_hwnd = Some(shwnd);
        sh.open_sub_index = Some(idx);
    }
}

unsafe fn set_hover_target(hwnd: HWND, panel: &mut MenuPanel, idx: Option<usize>) {
    panel.hover_idx = idx;
    if let Some(i) = idx {
        let (y0, y1) = panel.row_rects[i];
        panel.pill_y.target = y0;
        panel.pill_h.target = y1 - y0;
        panel.pill_alpha.target = 1.0;
        if !panel.pill_active {
            panel.pill_y.snap(y0);
            panel.pill_h.snap(y1 - y0);
            panel.pill_alpha.val = 0.0;
            panel.pill_active = true;
        }
    } else {
        let open_sub = if !panel.is_sub { panel.shared.borrow().open_sub_index } else { None };
        if open_sub.is_none() {
            panel.pill_alpha.target = 0.0;
        }
    }
    let _ = InvalidateRect(hwnd, None, false);
}

unsafe fn paint_panel(panel: &mut MenuPanel, sync_interval: u32) {
    let (s, is_glass, card_dark, accent_rgb, open_sub) = {
        let sh = panel.shared.borrow();
        (
            sh.dpi_scale,
            sh.theme == UiTheme::LiquidGlass,
            sh.card_is_dark,
            sh.accent_rgb,
            if !panel.is_sub { sh.open_sub_index } else { None },
        )
    };
    let w = panel.width as f32;
    let h = panel.height as f32;
    let active_row = panel.hover_idx.or(open_sub);

    let mut quads = Vec::with_capacity(1);
    if is_glass {
        quads.push(GlassQuad::v2_frosted_sheet(
            0.0,
            0.0,
            w,
            h,
            10.0 * s,
            18.0 * s,
            0.88,
            0.0,
        ));
    }

    let flat_clear = if is_glass {
        None
    } else if card_dark {
        Some([28.0 / 255.0, 31.0 / 255.0, 40.0 / 255.0, 1.0])
    } else {
        Some([250.0 / 255.0, 251.0 / 255.0, 253.0 / 255.0, 1.0])
    };

    let entries = &panel.entries;
    let row_rects = &panel.row_rects;
    let fmt_left = &panel.fmt_left;
    let fmt_right = &panel.fmt_right;
    let pill_active = panel.pill_active;
    let pill_y = panel.pill_y.val;
    let pill_vy = panel.pill_y.vel;
    let pill_h = panel.pill_h.val;
    let pill_alpha = panel.pill_alpha.val.clamp(0.0, 1.0);
    let press_amt = panel.press_spring.val.clamp(0.0, 1.0);
    let [ar, ag, ab] = accent_rgb;

    panel.surface.render_frame_vsync(s, flat_clear, &quads, sync_interval, |rt: &ID2D1RenderTarget| {
        let Ok(border_br) = rt.CreateSolidColorBrush(
            &if card_dark { c(255, 255, 255, 0.14) } else { c(15, 23, 42, 0.12) },
            None,
        ) else { return; };
        let Ok(sep_br) = rt.CreateSolidColorBrush(
            &if is_glass || card_dark { c(255, 255, 255, 0.10) } else { c(15, 23, 42, 0.07) },
            None,
        ) else { return; };
        let Ok(hov_br) = rt.CreateSolidColorBrush(
            &if is_glass {
                c(255, 255, 255, (0.14 + 0.08 * press_amt) * pill_alpha)
            } else {
                D2D1_COLOR_F { r: ar, g: ag, b: ab, a: (if card_dark { 0.22 } else { 0.12 } + 0.06 * press_amt) * pill_alpha }
            },
            None,
        ) else { return; };
        let Ok(accent_br) = rt.CreateSolidColorBrush(
            &if is_glass { c(10, 132, 255, 1.0) } else { D2D1_COLOR_F { r: ar, g: ag, b: ab, a: 1.0 } },
            None,
        ) else { return; };
        let Ok(text_br) = rt.CreateSolidColorBrush(
            &if is_glass || card_dark { c(244, 247, 252, 0.96) } else { c(31, 35, 40, 0.96) },
            None,
        ) else { return; };
        let Ok(muted_br) = rt.CreateSolidColorBrush(
            &if is_glass || card_dark { c(226, 232, 240, 0.58) } else { c(112, 117, 121, 0.90) },
            None,
        ) else { return; };

        if !is_glass {
            rt.DrawRectangle(
                &D2D_RECT_F { left: 0.5, top: 0.5, right: w - 0.5, bottom: h - 0.5 },
                &border_br,
                1.0,
                None,
            );
        }
        if pill_active && pill_alpha > 0.015 {
            let stretch = (pill_vy.abs() * 0.0022 * s).min(4.0 * s);
            let squash_x = press_amt * 3.0 * s;
            let squash_y = press_amt * 1.1 * s;
            let rr = D2D_RECT_F {
                left: 6.0 * s + squash_x,
                top: pill_y + 1.5 * s - stretch * 0.5 + squash_y,
                right: w - 6.0 * s - squash_x,
                bottom: (pill_y + pill_h - 1.5 * s + stretch * 0.5 - squash_y).max(pill_y + 14.0),
            };
            rt.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT { rect: rr, radiusX: 9.0 * s, radiusY: 9.0 * s },
                &hov_br,
            );
        }

        let sh_a = if is_glass { 0.30 } else { 0.0 };

        for (idx, entry) in entries.iter().enumerate() {
            let (y0, y1) = row_rects[idx];
            match entry {
                MenuEntry::Separator => {
                    let ym = ((y0 + y1) * 0.5).round() + 0.5;
                    rt.DrawLine(
                        D2D_POINT_2F { x: 12.0 * s, y: ym },
                        D2D_POINT_2F { x: w - 12.0 * s, y: ym },
                        &sep_br,
                        0.9,
                        None,
                    );
                }
                MenuEntry::Item { label, shortcut, checked, radio, .. } => {
                    if *checked {
                        let cy = (y0 + y1) * 0.5;
                        let gx = 16.0 * s;
                        if *radio {
                            rt.FillEllipse(
                                &D2D1_ELLIPSE {
                                    point: D2D_POINT_2F { x: gx, y: cy },
                                    radiusX: 3.0 * s,
                                    radiusY: 3.0 * s,
                                },
                                &accent_br,
                            );
                        } else {
                            rt.DrawLine(
                                D2D_POINT_2F { x: gx - 3.3 * s, y: cy },
                                D2D_POINT_2F { x: gx - 0.8 * s, y: cy + 2.8 * s },
                                &accent_br,
                                1.65 * s,
                                None,
                            );
                            rt.DrawLine(
                                D2D_POINT_2F { x: gx - 0.8 * s, y: cy + 2.8 * s },
                                D2D_POINT_2F { x: gx + 4.0 * s, y: cy - 3.0 * s },
                                &accent_br,
                                1.65 * s,
                                None,
                            );
                        }
                    }

                    draw_glass_text(
                        rt,
                        label,
                        fmt_left,
                        &D2D_RECT_F { left: 28.0 * s, top: y0, right: w - 14.0 * s, bottom: y1 },
                        &text_br,
                        sh_a,
                        s,
                    );

                    if !shortcut.is_empty() {
                        draw_glass_text(
                            rt,
                            shortcut,
                            fmt_right,
                            &D2D_RECT_F { left: 28.0 * s, top: y0, right: w - 14.0 * s, bottom: y1 },
                            &muted_br,
                            sh_a * 0.6,
                            s,
                        );
                    }
                }
                MenuEntry::SubMenu { label, .. } => {
                    let is_hov = active_row == Some(idx);
                    draw_glass_text(
                        rt,
                        label,
                        fmt_left,
                        &D2D_RECT_F { left: 28.0 * s, top: y0, right: w - 24.0 * s, bottom: y1 },
                        &text_br,
                        sh_a,
                        s,
                    );
                    let cy = (y0 + y1) * 0.5;
                    let ax = w - 15.0 * s;
                    let ch_br = if is_hov { &accent_br } else { &muted_br };
                    rt.DrawLine(
                        D2D_POINT_2F { x: ax - 2.5 * s, y: cy - 3.5 * s },
                        D2D_POINT_2F { x: ax + 1.5 * s, y: cy },
                        ch_br,
                        1.35 * s,
                        None,
                    );
                    rt.DrawLine(
                        D2D_POINT_2F { x: ax + 1.5 * s, y: cy },
                        D2D_POINT_2F { x: ax - 2.5 * s, y: cy + 3.5 * s },
                        ch_br,
                        1.35 * s,
                        None,
                    );
                }
            }
        }
        let _ = D2D1_DRAW_TEXT_OPTIONS_CLIP;
    });
}

fn hit_row(panel: &MenuPanel, y: f32) -> Option<usize> {
    for (i, &(y0, y1)) in panel.row_rects.iter().enumerate() {
        if y >= y0 && y < y1 {
            if matches!(panel.entries[i], MenuEntry::Separator) {
                return None;
            }
            return Some(i);
        }
    }
    None
}

unsafe extern "system" fn menu_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut MenuPanel;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let panel = &mut *ptr;

    match msg {
        WM_PAINT => {
            paint_panel(panel, 0);
            let _ = ValidateRect(hwnd, None);
            return LRESULT(0);
        }
        WM_MOUSEMOVE => {
            if !panel.mouse_tracked {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                if TrackMouseEvent(&mut tme).is_ok() {
                    panel.mouse_tracked = true;
                }
            }
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
            let hit = hit_row(panel, y);
            if hit != panel.hover_idx {
                set_hover_target(hwnd, panel, hit);
                if !panel.is_sub {
                    if let Some(i) = hit {
                        if matches!(panel.entries[i], MenuEntry::SubMenu { .. }) {
                            open_submenu_for(hwnd, panel, i);
                        } else {
                            close_submenu(&panel.shared);
                        }
                    }
                }
            }
            return LRESULT(0);
        }
        WM_MOUSELEAVE => {
            panel.mouse_tracked = false;
            panel.pressed_idx = None;
            panel.press_spring.target = 0.0;
            set_hover_target(hwnd, panel, None);
            return LRESULT(0);
        }
        WM_LBUTTONDOWN => {
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
            panel.pressed_idx = hit_row(panel, y);
            if panel.pressed_idx.is_some() {
                panel.press_spring.target = 1.0;
                let _ = InvalidateRect(hwnd, None, false);
            }
            return LRESULT(0);
        }
        WM_LBUTTONUP => {
            panel.press_spring.target = 0.0;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
            if let Some(i) = hit_row(panel, y) {
                match panel.entries[i] {
                    MenuEntry::Item { id, .. } => {
                        let mut sh = panel.shared.borrow_mut();
                        sh.chosen = Some(id);
                        sh.done = true;
                    }
                    MenuEntry::SubMenu { .. } => {
                        if !panel.is_sub {
                            open_submenu_for(hwnd, panel, i);
                        }
                    }
                    MenuEntry::Separator => {}
                }
            }
            panel.pressed_idx = None;
            return LRESULT(0);
        }
        WM_KEYDOWN => {
            let vk = (wparam.0 & 0xFFFF) as u16;
            if vk == VK_ESCAPE.0 {
                panel.shared.borrow_mut().done = true;
            } else if vk == VK_DOWN.0 || vk == VK_UP.0 {
                let n = panel.entries.len();
                if n > 0 {
                    let step: isize = if vk == VK_DOWN.0 { 1 } else { -1 };
                    let mut cur = panel.hover_idx.map(|i| i as isize).unwrap_or(if step > 0 { -1 } else { n as isize });
                    for _ in 0..n {
                        cur = (cur + step).rem_euclid(n as isize);
                        if !matches!(panel.entries[cur as usize], MenuEntry::Separator) {
                            set_hover_target(hwnd, panel, Some(cur as usize));
                            break;
                        }
                    }
                }
            } else if vk == VK_RIGHT.0 && !panel.is_sub {
                if let Some(i) = panel.hover_idx {
                    if matches!(panel.entries[i], MenuEntry::SubMenu { .. }) {
                        open_submenu_for(hwnd, panel, i);
                    }
                }
            } else if vk == VK_LEFT.0 {
                close_submenu(&panel.shared);
            } else if vk == VK_RETURN.0 {
                if let Some(i) = panel.hover_idx {
                    if let MenuEntry::Item { id, .. } = panel.entries[i] {
                        let mut sh = panel.shared.borrow_mut();
                        sh.chosen = Some(id);
                        sh.done = true;
                    }
                }
            }
            return LRESULT(0);
        }
        WM_ACTIVATEAPP => {
            if wparam.0 == 0 {
                panel.shared.borrow_mut().done = true;
            }
            return LRESULT(0);
        }
        _ => {}
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

fn pt_in_hwnd(hwnd: HWND, pt: POINT) -> bool {
    let mut rc = RECT::default();
    if unsafe { GetWindowRect(hwnd, &mut rc).is_ok() } {
        pt.x >= rc.left && pt.x < rc.right && pt.y >= rc.top && pt.y < rc.bottom
    } else {
        false
    }
}

/// Display Zero cascading popup menu in Light/Dark Card or Liquid Glass style.
pub fn show_popup_menu(
    owner: HWND,
    screen_x: i32,
    screen_y: i32,
    entries: Vec<MenuEntry>,
    theme: UiTheme,
    lang: UiLang,
    card_is_dark: bool,
    accent_rgb: [f32; 3],
) -> Option<u32> {
    unsafe {
        let dpi = GetDpiForWindow(owner).max(96);
        let dpi_scale = (dpi as f32 / 96.0).clamp(1.0, 2.5);

        let shared = Rc::new(RefCell::new(MenuShared {
            theme,
            lang,
            card_is_dark,
            accent_rgb,
            dpi_scale,
            done: false,
            chosen: None,
            root_hwnd: HWND::default(),
            sub_hwnd: None,
            open_sub_index: None,
        }));

        let root_hwnd = spawn_panel(owner, screen_x, screen_y, entries, false, Rc::clone(&shared))?;
        shared.borrow_mut().root_hwnd = root_hwnd;
        let _ = SetForegroundWindow(owner);

        let mut msg = MSG::default();
        let mut last_tick = Instant::now();
        while !shared.borrow().done {
            let sub_opt = shared.borrow().sub_hwnd;
            let root_anim = {
                let p = GetWindowLongPtrW(root_hwnd, GWLP_USERDATA) as *mut MenuPanel;
                !p.is_null() && (*p).is_animating()
            };
            let sub_anim = sub_opt
                .map(|sh| {
                    let p = GetWindowLongPtrW(sh, GWLP_USERDATA) as *mut MenuPanel;
                    !p.is_null() && (*p).is_animating()
                })
                .unwrap_or(false);

            if root_anim || sub_anim {
                while !shared.borrow().done && PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    if matches!(msg.message, WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN) {
                        let mut sp = POINT::default();
                        let _ = GetCursorPos(&mut sp);
                        let in_root = pt_in_hwnd(root_hwnd, sp);
                        let in_sub = shared
                            .borrow()
                            .sub_hwnd
                            .map(|sh| pt_in_hwnd(sh, sp))
                            .unwrap_or(false);
                        if !in_root && !in_sub {
                            shared.borrow_mut().done = true;
                            break;
                        }
                    }
                    if msg.message == WM_KEYDOWN && (msg.wParam.0 & 0xFFFF) as u16 == VK_ESCAPE.0 {
                        shared.borrow_mut().done = true;
                        break;
                    }
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                if shared.borrow().done {
                    break;
                }
                let now = Instant::now();
                let dt = now.duration_since(last_tick).as_secs_f32().clamp(0.001, 0.034);
                last_tick = now;

                let mut synced = false;
                if let Some(sh) = shared.borrow().sub_hwnd {
                    let sp = GetWindowLongPtrW(sh, GWLP_USERDATA) as *mut MenuPanel;
                    if !sp.is_null() && (*sp).step_anim(sh, dt) {
                        paint_panel(&mut *sp, 1);
                        synced = true;
                    }
                }
                let rp = GetWindowLongPtrW(root_hwnd, GWLP_USERDATA) as *mut MenuPanel;
                if !rp.is_null() && (*rp).step_anim(root_hwnd, dt) {
                    paint_panel(&mut *rp, if synced { 0 } else { 1 });
                }
            } else {
                if !GetMessageW(&mut msg, None, 0, 0).as_bool() {
                    break;
                }
                if matches!(msg.message, WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN) {
                    let mut sp = POINT::default();
                    let _ = GetCursorPos(&mut sp);
                    let in_root = pt_in_hwnd(root_hwnd, sp);
                    let in_sub = shared
                        .borrow()
                        .sub_hwnd
                        .map(|sh| pt_in_hwnd(sh, sp))
                        .unwrap_or(false);
                    if !in_root && !in_sub {
                        shared.borrow_mut().done = true;
                        break;
                    }
                }
                if msg.message == WM_KEYDOWN && (msg.wParam.0 & 0xFFFF) as u16 == VK_ESCAPE.0 {
                    shared.borrow_mut().done = true;
                    break;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
                last_tick = Instant::now();
            }
        }

        let result = shared.borrow().chosen;
        close_submenu(&shared);
        let ptr = GetWindowLongPtrW(root_hwnd, GWLP_USERDATA) as *mut MenuPanel;
        if !ptr.is_null() {
            SetWindowLongPtrW(root_hwnd, GWLP_USERDATA, 0);
            drop(Box::from_raw(ptr));
        }
        let _ = DestroyWindow(root_hwnd);
        result
    }
}
