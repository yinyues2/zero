use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;

use zero_core::{
    dynamic_wallpaper_index, strings, BackdropStyle, SortOrder, UiLang, UiTheme,
};

use crate::popup_menu::{show_popup_menu, MenuEntry};

pub const CMD_OPEN_FILE: u32 = 1001;
pub const CMD_OPEN_FOLDER: u32 = 1002;
pub const CMD_REOPEN_CURRENT: u32 = 1003;
pub const CMD_CLOSE_MEDIA: u32 = 1004;
pub const CMD_COPY_IMAGE: u32 = 1005;
pub const CMD_SET_WALLPAPER: u32 = 1006;
pub const CMD_REVEAL_EXPLORER: u32 = 1007;
pub const CMD_DELETE_FILE: u32 = 1008;
pub const CMD_PRINT_IMAGE: u32 = 1009;

pub const CMD_PREV_IMAGE: u32 = 1010;
pub const CMD_NEXT_IMAGE: u32 = 1011;
pub const CMD_FIRST_IMAGE: u32 = 1012;
pub const CMD_LAST_IMAGE: u32 = 1013;
pub const CMD_PLAY_PAUSE: u32 = 1014;
pub const CMD_PREV_FRAME: u32 = 1015;
pub const CMD_NEXT_FRAME: u32 = 1016;
pub const CMD_SORT_NAME: u32 = 1017;
pub const CMD_SORT_TIME: u32 = 1018;
pub const CMD_SORT_SIZE: u32 = 1019;
pub const CMD_TOGGLE_LOOP: u32 = 1020;

pub const CMD_ROTATE_0: u32 = 1030;
pub const CMD_ROTATE_CW: u32 = 1031;
pub const CMD_ROTATE_CCW: u32 = 1033;
pub const CMD_FLIP_H: u32 = 1034;
pub const CMD_FLIP_V: u32 = 1035;
pub const CMD_BG_BLACK: u32 = 1037;
pub const CMD_BG_CHECKER: u32 = 1039;
pub const CMD_BG_WHITE: u32 = 1040;
pub const CMD_BG_TRANSPARENT: u32 = 1041;

pub const CMD_MINIMIZE: u32 = 1050;
pub const CMD_SCALE_50: u32 = 1051;
pub const CMD_SCALE_100: u32 = 1052;
pub const CMD_SCALE_200: u32 = 1054;
pub const CMD_ZOOM_FIT: u32 = 1055;
pub const CMD_CENTER_WIN: u32 = 1057;
pub const CMD_FULLSCREEN: u32 = 1058;

pub const CMD_TOGGLE_OSD: u32 = 1066;
pub const CMD_ALWAYS_ON_TOP: u32 = 1067;
pub const CMD_THEME_LIGHT_CARD: u32 = 1068;
pub const CMD_THEME_LIQUID_GLASS: u32 = 1069;
pub const CMD_PICK_WALLPAPER: u32 = 1070;
pub const CMD_CLEAR_WALLPAPER: u32 = 1071;
pub const CMD_NEXT_WALLPAPER: u32 = 1075;

pub const CMD_OPEN_PREFS: u32 = 1080;
pub const CMD_TOGGLE_PLAYLIST: u32 = 1081;
pub const CMD_OPEN_PROPERTIES: u32 = 1082;
pub const CMD_OPEN_ABOUT: u32 = 1083;
pub const CMD_EXIT: u32 = 1099;

/// Base command IDs for dynamic wallpapers (`1100..1116`) and studio card backgrounds (`1200..1206`).
pub const CMD_DYN_WALLPAPER_BASE: u32 = 1100;
pub const CMD_CARD_BG_BASE: u32 = 1200;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuKind {
    AppDropdown,
    Context,
}

pub struct MenuState {
    pub lang: UiLang,
    pub has_image: bool,
    pub can_delete: bool,
    pub ui_theme: UiTheme,
    pub card_is_dark: bool,
    pub accent_rgb: [f32; 3],
    pub dynamic_wallpaper: String,
    pub card_bg_preset: u8,
    pub has_custom_wallpaper: bool,
    pub is_animated: bool,
    pub is_fullscreen: bool,
    pub always_on_top: bool,
    pub show_osd: bool,
    pub playlist_visible: bool,
    pub rotation_quarters: u8,
    pub flip_h: bool,
    pub flip_v: bool,
    pub backdrop: BackdropStyle,
    pub sort_order: SortOrder,
    pub loop_folder: bool,
}

fn build_theme_submenu(st: &MenuState) -> Vec<MenuEntry> {
    let t = strings(st.lang);
    let mut items = vec![
        MenuEntry::radio(
            CMD_THEME_LIGHT_CARD,
            t.theme_light_card,
            "",
            st.ui_theme == UiTheme::LightCard,
        ),
        MenuEntry::radio(
            CMD_THEME_LIQUID_GLASS,
            t.theme_liquid_glass,
            "",
            st.ui_theme == UiTheme::LiquidGlass,
        ),
        MenuEntry::Separator,
    ];
    match st.ui_theme {
        UiTheme::LiquidGlass => {
            let active_dyn = dynamic_wallpaper_index(&st.dynamic_wallpaper);
            for &idx in &[0usize, 1, 12, 8, 14] {
                let name = t.dyn_wp_names[idx];
                let active = !st.has_custom_wallpaper && active_dyn == idx;
                items.push(MenuEntry::radio(CMD_DYN_WALLPAPER_BASE + idx as u32, name, "", active));
            }
        }
        UiTheme::LightCard => {
            for &idx in &[0usize, 1, 2, 5] {
                let name = t.card_bg_names[idx];
                let active = !st.has_custom_wallpaper && st.card_bg_preset as usize == idx;
                items.push(MenuEntry::radio(CMD_CARD_BG_BASE + idx as u32, name, "", active));
            }
        }
    }
    items.push(MenuEntry::Separator);
    items.push(MenuEntry::item(CMD_NEXT_WALLPAPER, t.menu_next_wallpaper, ""));
    items.push(MenuEntry::item(CMD_PICK_WALLPAPER, t.menu_custom_wallpaper, ""));
    if st.has_custom_wallpaper {
        items.push(MenuEntry::item(CMD_CLEAR_WALLPAPER, t.menu_default_wallpaper, ""));
    }
    items.push(MenuEntry::Separator);
    items.push(MenuEntry::item(CMD_OPEN_PREFS, t.menu_more_appearance, ""));
    items
}

/// Concise cascading menu for Zero (distinct App Dropdown vs Context Menu, localized across 7 languages).
pub fn show_context_menu(
    hwnd: HWND,
    st: &MenuState,
    kind: MenuKind,
    anchor: Option<(i32, i32)>,
) -> Option<u32> {
    let t = strings(st.lang);
    let (sx, sy) = if let Some(pt) = anchor {
        pt
    } else {
        let mut pt = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut pt);
        }
        (pt.x, pt.y)
    };

    let entries = match kind {
        MenuKind::AppDropdown => {
            if st.has_image {
                vec![
                    MenuEntry::item(CMD_OPEN_FILE, t.menu_open_file, "F3"),
                    MenuEntry::item(CMD_OPEN_FOLDER, t.menu_open_folder, "F2"),
                    MenuEntry::item(CMD_REOPEN_CURRENT, t.menu_reopen, "Ctrl+Y"),
                    MenuEntry::item(CMD_CLOSE_MEDIA, t.menu_close_image, "F4"),
                    MenuEntry::Separator,
                    MenuEntry::item(CMD_OPEN_PROPERTIES, t.menu_properties, "Ctrl+F1"),
                    MenuEntry::item(CMD_OPEN_PREFS, t.menu_settings, "F5"),
                    MenuEntry::Separator,
                    MenuEntry::item(CMD_EXIT, t.menu_exit, "Esc"),
                ]
            } else {
                vec![
                    MenuEntry::item(CMD_OPEN_FILE, t.menu_open_file, "F3"),
                    MenuEntry::item(CMD_OPEN_FOLDER, t.menu_open_folder, "F2"),
                    MenuEntry::Separator,
                    MenuEntry::item(CMD_OPEN_PREFS, t.menu_settings, "F5"),
                    MenuEntry::item(CMD_OPEN_ABOUT, t.menu_about, ""),
                    MenuEntry::Separator,
                    MenuEntry::item(CMD_EXIT, t.menu_exit, "Esc"),
                ]
            }
        }
        MenuKind::Context if !st.has_image => {
            vec![
                MenuEntry::item(CMD_OPEN_FILE, t.menu_open_file, "F3"),
                MenuEntry::item(CMD_OPEN_FOLDER, t.menu_open_folder, "F2"),
                MenuEntry::Separator,
                MenuEntry::sub(t.menu_sub_theme, build_theme_submenu(st)),
                MenuEntry::check(CMD_ALWAYS_ON_TOP, t.menu_always_on_top, "Ctrl+T", st.always_on_top),
                MenuEntry::check(CMD_FULLSCREEN, t.menu_fullscreen, "Enter", st.is_fullscreen),
                MenuEntry::item(CMD_OPEN_PREFS, t.menu_settings, "F5"),
                MenuEntry::Separator,
                MenuEntry::item(CMD_EXIT, t.menu_exit, "Esc"),
            ]
        }
        MenuKind::Context => {
            let mut browse_items = vec![
                MenuEntry::item(CMD_PREV_IMAGE, t.menu_prev, "PgUp"),
                MenuEntry::item(CMD_NEXT_IMAGE, t.menu_next, "PgDn"),
                MenuEntry::item(CMD_FIRST_IMAGE, t.menu_first, "Home"),
                MenuEntry::item(CMD_LAST_IMAGE, t.menu_last, "End"),
            ];
            if st.is_animated {
                browse_items.push(MenuEntry::Separator);
                browse_items.push(MenuEntry::item(CMD_PLAY_PAUSE, t.menu_play_pause, "Space"));
                browse_items.push(MenuEntry::item(CMD_PREV_FRAME, t.menu_prev_frame, ","));
                browse_items.push(MenuEntry::item(CMD_NEXT_FRAME, t.menu_next_frame, "."));
            }
            browse_items.extend([
                MenuEntry::Separator,
                MenuEntry::radio(CMD_SORT_NAME, t.menu_sort_name, "", st.sort_order == SortOrder::NaturalName),
                MenuEntry::radio(CMD_SORT_TIME, t.menu_sort_time, "", st.sort_order == SortOrder::ModifiedTime),
                MenuEntry::radio(CMD_SORT_SIZE, t.menu_sort_size, "", st.sort_order == SortOrder::FileSize),
                MenuEntry::check(CMD_TOGGLE_LOOP, t.menu_loop_folder, "", st.loop_folder),
            ]);

            let mut view_items = vec![
                MenuEntry::item(CMD_ZOOM_FIT, t.menu_zoom_fit, "0"),
                MenuEntry::item(CMD_SCALE_100, t.menu_scale_100, "2"),
                MenuEntry::item(CMD_SCALE_50, "50%", "1"),
                MenuEntry::item(CMD_SCALE_200, "200%", "4"),
                MenuEntry::Separator,
                MenuEntry::item(CMD_ROTATE_CW, t.menu_rotate_cw, "R"),
                MenuEntry::item(CMD_ROTATE_CCW, t.menu_rotate_ccw, "L"),
                MenuEntry::check(CMD_FLIP_H, t.menu_flip_h, "H", st.flip_h),
                MenuEntry::check(CMD_FLIP_V, t.menu_flip_v, "V", st.flip_v),
            ];
            if st.rotation_quarters != 0 || st.flip_h || st.flip_v {
                view_items.push(MenuEntry::item(CMD_ROTATE_0, t.menu_reset_orient, ""));
            }
            view_items.extend([
                MenuEntry::Separator,
                MenuEntry::radio(CMD_BG_TRANSPARENT, t.menu_bg_transparent, "", st.backdrop == BackdropStyle::Transparent),
                MenuEntry::radio(CMD_BG_CHECKER, t.menu_bg_checker, "", st.backdrop == BackdropStyle::Checkerboard),
                MenuEntry::radio(CMD_BG_BLACK, t.menu_bg_black, "", st.backdrop == BackdropStyle::PureBlack),
                MenuEntry::radio(CMD_BG_WHITE, t.menu_bg_white, "", st.backdrop == BackdropStyle::PureWhite),
            ]);

            let window_items = vec![
                MenuEntry::check(CMD_FULLSCREEN, t.menu_fullscreen, "Enter", st.is_fullscreen),
                MenuEntry::item(CMD_CENTER_WIN, t.menu_center_win, ""),
                MenuEntry::item(CMD_MINIMIZE, t.menu_minimize, ""),
                MenuEntry::Separator,
                MenuEntry::check(CMD_ALWAYS_ON_TOP, t.menu_always_on_top, "Ctrl+T", st.always_on_top),
            ];

            let mut ctx = vec![
                MenuEntry::item(CMD_OPEN_FILE, t.menu_open_file, "F3"),
                MenuEntry::item(CMD_COPY_IMAGE, t.menu_copy_image, "Ctrl+C"),
                MenuEntry::item(CMD_SET_WALLPAPER, t.menu_set_wallpaper, ""),
                MenuEntry::item(CMD_PRINT_IMAGE, t.menu_print_image, "Ctrl+P"),
                MenuEntry::item(CMD_REVEAL_EXPLORER, t.menu_reveal_file, "Ctrl+E"),
            ];
            if st.can_delete {
                ctx.push(MenuEntry::item(CMD_DELETE_FILE, t.menu_delete_file, "Delete"));
            }
            ctx.extend([
                MenuEntry::Separator,
                MenuEntry::sub(t.menu_sub_browse, browse_items),
                MenuEntry::sub(t.menu_sub_view, view_items),
                MenuEntry::sub(t.menu_sub_window, window_items),
                MenuEntry::sub(t.menu_sub_theme, build_theme_submenu(st)),
                MenuEntry::Separator,
                MenuEntry::check(CMD_TOGGLE_PLAYLIST, t.menu_file_list, "F6", st.playlist_visible),
                MenuEntry::check(CMD_TOGGLE_OSD, t.menu_image_info, "Tab", st.show_osd),
                MenuEntry::item(CMD_OPEN_PROPERTIES, t.menu_properties, "Ctrl+F1"),
                MenuEntry::item(CMD_OPEN_PREFS, t.menu_settings, "F5"),
                MenuEntry::Separator,
                MenuEntry::item(CMD_CLOSE_MEDIA, t.menu_close_image, "F4"),
                MenuEntry::item(CMD_EXIT, t.menu_exit, "Esc"),
            ]);
            ctx
        }
    };

    show_popup_menu(
        hwnd,
        sx,
        sy,
        entries,
        st.ui_theme,
        st.lang,
        st.card_is_dark,
        st.accent_rgb,
    )
}
