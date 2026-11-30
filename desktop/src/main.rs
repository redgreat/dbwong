#![windows_subsystem = "windows"]

mod preferences;

use preferences::{Action, CloseMode};
use reqwest::Url;
use semver::Version;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    error::Error,
    io::{Read, Write},
    path::PathBuf,
    process::Command,
    time::Duration,
};
use tao::{
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder},
    window::WindowBuilder,
};
use wry::WebViewBuilder;

const ORIGIN: &str = "https://dbwong.wongcw.cn/";
const RELEASES: &str = "https://api.github.com/repos/redgreat/dbwong/releases";
const DOWNLOADS: &str = "https://github.com/redgreat/dbwong/releases/download/";
const INSTALLER: &str = "dbwong-client-windows-x64.msi";
const MAX_INSTALLER: u64 = 100 * 1024 * 1024;
type Failure = Box<dyn Error + Send + Sync>;

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
    size: u64,
    digest: Option<String>,
}

fn dialog(message: &str, flags: u32) -> i32 {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn MessageBoxW(owner: isize, text: *const u16, title: *const u16, flags: u32) -> i32;
    }
    let wide = |value: &str| value.encode_utf16().chain([0]).collect::<Vec<_>>();
    unsafe {
        MessageBoxW(
            0,
            wide(message).as_ptr(),
            wide("数据库工作台").as_ptr(),
            flags,
        )
    }
}

fn main() {
    let smoke = std::env::args().nth(1).as_deref() == Some("--smoke-test");
    if let Err(error) = run(smoke) {
        if let Some(base) = std::env::var_os("LOCALAPPDATA") {
            let dir = PathBuf::from(base).join("dbwong-client");
            let _ = std::fs::create_dir_all(&dir);
            let _ = std::fs::write(
                dir.join("startup-error.log"),
                format!("{:?} {error:#}\n", std::time::SystemTime::now()),
            );
        }
        if smoke {
            std::process::exit(1);
        }
        dialog(&format!("无法启动工作台\n{error}"), 0x10);
    }
}

fn ensure_runtime() -> Result<(), Failure> {
    if wry::webview_version().is_ok() {
        return Ok(());
    }
    let bootstrap = std::env::current_exe()?.with_file_name("MicrosoftEdgeWebview2Setup.exe");
    if dialog("工作台需要 Microsoft Edge WebView2。现在安装运行库？", 0x24) != 6 {
        return Err("安装 WebView2 后可重新打开工作台。".into());
    }
    if !Command::new(bootstrap)
        .args(["/silent", "/install"])
        .status()?
        .success()
        || wry::webview_version().is_err()
    {
        return Err("WebView2 安装未完成。请检查网络或联系 IT 管理员。".into());
    }
    Ok(())
}

fn run(smoke: bool) -> Result<(), Failure> {
    let mut args = std::env::args().skip(1);
    let manual = args.next().as_deref() == Some("--update");
    if manual {
        return update(true).map(|_| ());
    }
    if !smoke {
        ensure_runtime()?;
    }
    let events = EventLoopBuilder::<Action>::with_user_event().build();
    let proxy = events.create_proxy();
    let window = WindowBuilder::new()
        .with_title("数据库工作台 · dbwong")
        .with_window_icon(Some(preferences::window_icon()?))
        .with_visible(!smoke)
        .with_inner_size(tao::dpi::LogicalSize::new(1280, 820))
        .build(&events)?;
    let origin = Url::parse(ORIGIN)?.origin();
    let profile = std::env::var_os("LOCALAPPDATA").ok_or("缺少用户应用目录")?;
    let root = PathBuf::from(profile).join("dbwong-client");
    let preference_path = root.join("close-mode");
    let profile = root.join("WebView2");
    std::fs::create_dir_all(&profile)?;
    let mut context = wry::WebContext::new(Some(profile));
    let settings_proxy = proxy.clone();
    let settings_origin = origin.clone();
    let _view = WebViewBuilder::new_with_web_context(&mut context)
        .with_url(if smoke { "about:blank" } else { ORIGIN })
        .with_navigation_handler(move |url| {
            Url::parse(&url).is_ok_and(|url| url.origin() == origin)
        })
        .with_ipc_handler(move |request| {
            if request.body() == "open-client-settings"
                && Url::parse(&request.uri().to_string())
                    .is_ok_and(|url| url.origin() == settings_origin)
            {
                let _ = settings_proxy.send_event(Action::Settings);
            }
        })
        .build(&window)?;
    let _tray = preferences::tray(&window, &events)?;
    if smoke {
        let _settings = preferences::settings(&events, proxy, CloseMode::Tray, false)?;
        return Ok(());
    }
    let update_proxy = proxy.clone();
    std::thread::spawn(move || {
        if update(false).is_ok_and(|started| started) {
            let _ = update_proxy.send_event(Action::Quit);
        }
    });
    let mut mode = CloseMode::load(&preference_path);
    let mut settings: Option<(wry::WebView, tao::window::Window)> = None;
    events.run(move |event, target, flow| {
        let _keep_alive = (&_view, &context, &_tray);
        *flow = ControlFlow::Wait;
        match event {
            Event::UserEvent(Action::Restore) => {
                window.set_visible(true);
                window.set_minimized(false);
                window.set_focus();
            }
            Event::UserEvent(Action::Settings) => {
                if let Some((_, panel)) = &settings {
                    panel.set_focus();
                } else {
                    match preferences::settings(target, proxy.clone(), mode, true) {
                        Ok(panel) => settings = Some(panel),
                        Err(error) => {
                            dialog(&format!("无法打开客户端设置：{error}"), 0x10);
                        }
                    }
                }
            }
            Event::UserEvent(Action::Save(next)) if settings.is_some() => {
                let saved = next.save(&preference_path).is_ok();
                if saved {
                    mode = next;
                }
                if let Some((view, _)) = &settings {
                    let _ = view
                        .evaluate_script(&format!("window.saveStatus({saved},'{}')", mode.value()));
                }
            }
            Event::UserEvent(Action::Quit) => *flow = ControlFlow::Exit,
            Event::WindowEvent {
                window_id,
                event: WindowEvent::CloseRequested,
                ..
            } => {
                if window_id == window.id() {
                    if mode == CloseMode::Tray {
                        window.set_visible(false);
                    } else {
                        *flow = ControlFlow::Exit;
                    }
                } else if settings
                    .as_ref()
                    .is_some_and(|(_, panel)| panel.id() == window_id)
                {
                    settings = None;
                }
            }
            _ => {}
        }
    });
}

fn find_release(pages: Vec<Release>, current: &Version) -> Option<(Version, Asset)> {
    pages
        .into_iter()
        .filter_map(|release| {
            if release.draft || release.prerelease {
                return None;
            }
            let version = Version::parse(release.tag_name.strip_prefix("client-v")?).ok()?;
            if &version <= current {
                return None;
            }
            let expected = format!("{DOWNLOADS}{}/{INSTALLER}", release.tag_name);
            let asset = release.assets.into_iter().find(|asset| {
                asset.name == INSTALLER
                    && asset.browser_download_url == expected
                    && (1..=MAX_INSTALLER).contains(&asset.size)
                    && asset.digest.as_deref().is_some_and(|digest| {
                        digest.strip_prefix("sha256:").is_some_and(|hex| {
                            hex.len() == 64 && hex.bytes().all(|byte| byte.is_ascii_hexdigit())
                        })
                    })
            })?;
            Some((version, asset))
        })
        .max_by(|(a, _), (b, _)| a.cmp(b))
}

fn update(manual: bool) -> Result<bool, Failure> {
    let http = reqwest::blocking::Client::builder()
        .user_agent("dbwong-client")
        .https_only(true)
        .timeout(Duration::from_secs(30))
        .build()?;
    let current = Version::parse(env!("CARGO_PKG_VERSION"))?;
    let mut releases = Vec::new();
    for page in 1..=3 {
        let items: Vec<Release> = http
            .get(RELEASES)
            .query(&[("per_page", 50), ("page", page)])
            .send()?
            .error_for_status()?
            .json()?;
        let last = items.len() < 50;
        releases.extend(items);
        if last {
            break;
        }
    }
    let Some((version, asset)) = find_release(releases, &current) else {
        if manual {
            dialog("当前已安装最新客户端。", 0x40);
        }
        return Ok(false);
    };
    let prompt = format!("发现客户端 {version}，是否下载安装？本地工作台窗口将关闭。");
    if dialog(&prompt, 0x24) != 6 {
        return Ok(false);
    }
    let result = download_and_install(&http, &version, asset);
    if result.is_err() {
        dialog(
            "下载或启动更新失败，请通过 GitHub Release 手动下载安装。",
            0x10,
        );
    }
    result.map(|_| true)
}

fn download_and_install(
    http: &reqwest::blocking::Client,
    version: &Version,
    asset: Asset,
) -> Result<(), Failure> {
    let root = PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("缺少用户应用目录")?)
        .join("dbwong-client")
        .join("Updates")
        .join(version.to_string());
    std::fs::create_dir_all(&root)?;
    let file = root.join(INSTALLER);
    let temp = root.join(format!("update-{}.tmp", std::process::id()));
    let result = (|| -> Result<(), Failure> {
        let mut response = http
            .get(&asset.browser_download_url)
            .send()?
            .error_for_status()?
            .take(asset.size + 1);
        let mut output = std::fs::File::create(&temp)?;
        let mut hasher = Sha256::new();
        let mut size = 0;
        let mut buffer = [0; 65536];
        loop {
            let read = response.read(&mut buffer)?;
            if read == 0 {
                break;
            }
            output.write_all(&buffer[..read])?;
            hasher.update(&buffer[..read]);
            size += read as u64;
        }
        output.sync_all()?;
        drop(output);
        let digest = format!("sha256:{:x}", hasher.finalize());
        if size != asset.size
            || !asset
                .digest
                .as_ref()
                .is_some_and(|expected| expected.eq_ignore_ascii_case(&digest))
        {
            return Err("安装包校验失败".into());
        }
        if file.exists() {
            std::fs::remove_file(&file)?;
        }
        std::fs::rename(&temp, &file)?;
        let system = PathBuf::from(std::env::var_os("SystemRoot").ok_or("缺少系统目录")?);
        Command::new(system.join("System32").join("msiexec.exe"))
            .arg("/i")
            .arg(file)
            .spawn()?;
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(temp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(tag: &str) -> Release {
        Release {
            tag_name: tag.into(),
            draft: false,
            prerelease: false,
            assets: vec![Asset {
                name: INSTALLER.into(),
                browser_download_url: format!("{DOWNLOADS}{tag}/{INSTALLER}"),
                size: 100,
                digest: Some(format!("sha256:{}", "a".repeat(64))),
            }],
        }
    }

    #[test]
    fn picks_only_newer_client_installers_with_valid_release_metadata() {
        let mut invalid = release("client-v2.0.0");
        invalid.assets[0].browser_download_url = "https://example.com/update.msi".into();
        let best = find_release(
            vec![release("v9.0.0"), release("client-v0.1.1"), invalid],
            &Version::new(0, 1, 0),
        )
        .unwrap();
        assert_eq!(best.0, Version::new(0, 1, 1));
    }
}
