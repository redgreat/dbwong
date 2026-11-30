use crate::Failure;
use std::path::Path;
use tao::{
    dpi::LogicalSize,
    event_loop::{EventLoop, EventLoopProxy, EventLoopWindowTarget},
    platform::windows::WindowExtWindows,
    window::{Window, WindowBuilder},
};
use tray_icon::{
    Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
    menu::{Menu, MenuEvent, MenuItem, Submenu},
};
use wry::{WebView, WebViewBuilder};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CloseMode {
    Tray,
    #[default]
    Exit,
}

impl CloseMode {
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim() {
            "tray" => Some(Self::Tray),
            "exit" => Some(Self::Exit),
            _ => None,
        }
    }

    pub fn value(self) -> &'static str {
        match self {
            Self::Tray => "tray",
            Self::Exit => "exit",
        }
    }

    pub fn load(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|value| Self::parse(&value))
            .unwrap_or_default()
    }

    pub fn save(self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let temp = path.with_extension(format!("{}.tmp", std::process::id()));
        let result = std::fs::write(&temp, self.value()).and_then(|_| std::fs::rename(&temp, path));
        if result.is_err() {
            let _ = std::fs::remove_file(temp);
        }
        result
    }
}

#[derive(Clone, Copy)]
pub enum Action {
    Restore,
    Settings,
    Save(CloseMode),
    Quit,
}

pub fn window_icon() -> Result<tao::window::Icon, Failure> {
    Ok(tao::window::Icon::from_rgba(
        include_bytes!("../assets/tray.rgba").to_vec(),
        32,
        32,
    )?)
}

pub fn tray(window: &Window, events: &EventLoop<Action>) -> Result<(TrayIcon, Menu), Failure> {
    let tray_menu = Menu::new();
    let show = MenuItem::new("显示主窗口", true, None);
    let settings = MenuItem::new("客户端设置", true, None);
    let quit = MenuItem::new("退出客户端", true, None);
    tray_menu.append_items(&[&show, &settings, &quit])?;

    let window_menu = Menu::new();
    let options = Submenu::new("设置", true);
    let window_settings = MenuItem::new("客户端设置", true, None);
    options.append(&window_settings)?;
    window_menu.append(&options)?;
    // The menu and HWND are created and retained on the Tao event loop thread.
    unsafe { window_menu.init_for_hwnd(window.hwnd())? };

    let ids = [
        show.id().clone(),
        settings.id().clone(),
        window_settings.id().clone(),
        quit.id().clone(),
    ];
    let proxy = events.create_proxy();
    MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
        let action = if event.id == ids[0] {
            Action::Restore
        } else if event.id == ids[1] || event.id == ids[2] {
            Action::Settings
        } else if event.id == ids[3] {
            Action::Quit
        } else {
            return;
        };
        let _ = proxy.send_event(action);
    }));
    let proxy = events.create_proxy();
    TrayIconEvent::set_event_handler(Some(move |event| {
        if matches!(
            event,
            TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            }
        ) {
            let _ = proxy.send_event(Action::Restore);
        }
    }));
    let icon = Icon::from_rgba(include_bytes!("../assets/tray.rgba").to_vec(), 32, 32)?;
    let tray = TrayIconBuilder::new()
        .with_menu(Box::new(tray_menu))
        .with_menu_on_left_click(false)
        .with_icon(icon)
        .with_tooltip("数据库工作台")
        .build()?;
    Ok((tray, window_menu))
}

pub fn settings(
    events: &EventLoopWindowTarget<Action>,
    proxy: EventLoopProxy<Action>,
    mode: CloseMode,
    visible: bool,
) -> Result<(WebView, Window), Failure> {
    let window = WindowBuilder::new()
        .with_title("客户端设置")
        .with_window_icon(Some(window_icon()?))
        .with_visible(visible)
        .with_inner_size(LogicalSize::new(660, 690))
        .with_min_inner_size(LogicalSize::new(400, 400))
        .build(events)?;
    let agreement = include_str!("../assets/agreement.zh.txt")
        .trim_start_matches('\u{feff}')
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    let html = include_str!("../assets/settings.html")
        .replace(
            "__TRAY__",
            if mode == CloseMode::Tray {
                "checked"
            } else {
                ""
            },
        )
        .replace(
            "__EXIT__",
            if mode == CloseMode::Exit {
                "checked"
            } else {
                ""
            },
        )
        .replace("__AGREEMENT__", &agreement);
    let webview = WebViewBuilder::new()
        .with_html(html)
        .with_navigation_handler(|url| url == "about:blank")
        .with_ipc_handler(move |request| {
            if let Some(mode) = CloseMode::parse(request.body()) {
                let _ = proxy.send_event(Action::Save(mode));
            }
        })
        .build(&window)?;
    Ok((webview, window))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_and_restores_the_close_preference() {
        let path =
            std::env::temp_dir().join(format!("dbwong-close-mode-{}.test", std::process::id()));
        assert_eq!(CloseMode::load(&path), CloseMode::Exit);
        CloseMode::Tray.save(&path).unwrap();
        assert_eq!(CloseMode::load(&path), CloseMode::Tray);
        CloseMode::Exit.save(&path).unwrap();
        assert_eq!(CloseMode::load(&path), CloseMode::Exit);
        std::fs::remove_file(path).unwrap();
    }
}
