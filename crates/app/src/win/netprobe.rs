//! 一覧を取る前にSMBサーバーへつながるかを確かめる(rustyfilesの netprobe.rs より).

use super::{diag, util::wide_os, within::within};
use std::collections::HashMap;
use std::ffi::OsStr;
use std::net::{TcpStream, ToSocketAddrs};
use std::path::{Component, Path, Prefix};
use std::sync::{mpsc, LazyLock, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use tana_core::network::{lanman_server, unc_server};
use windows::core::{w, PCWSTR, PWSTR};
use windows::Win32::NetworkManagement::WNet::WNetGetConnectionW;
use windows::Win32::Storage::FileSystem::{GetDriveTypeW, QueryDosDeviceW};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_SZ};
use windows::Win32::System::WindowsProgramming::{
    DRIVE_NO_ROOT_DIR, DRIVE_REMOTE, DRIVE_UNKNOWN,
};

const ASK_FOR: Duration = Duration::from_secs(2);
const MAPPING_WAIT: Duration = Duration::from_millis(400);
const KEEP_SILENT: Duration = Duration::from_secs(5);
const KEEP_ANSWERED: Duration = Duration::from_secs(60);
const PORTS: [u16; 2] = [445, 139];

struct Answer {
    reachable: bool,
    expires: Instant,
}

static ANSWERS: LazyLock<Mutex<HashMap<String, Answer>>> = LazyLock::new(Mutex::default);

enum Location {
    Local,
    OtherNetwork,
    Smb(String),
}

/// 作業スレッドから呼ぶ. ネットワークの一覧を取る前にSMBへの接続を試す.
/// 成功時はネットワーク上かを返す. 接続できないときはサーバー名を返す.
pub fn check(path: &Path) -> Result<bool, String> {
    match location(path) {
        Location::Local => Ok(false),
        Location::OtherNetwork => Ok(true),
        Location::Smb(server) if answers(&server) => Ok(true),
        Location::Smb(server) => Err(server),
    }
}

fn location(path: &Path) -> Location {
    if let Some(server) = unc_server(&path.to_string_lossy()) {
        return network_location(server);
    }
    let Some(Component::Prefix(prefix)) = path.components().next() else {
        return Location::Local;
    };
    let letter = match prefix.kind() {
        Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) => letter as char,
        _ => return Location::Local,
    };
    // リダイレクターの応答が返らなければ, 監視を始めずに読み込みの時間制限に任せる.
    within(MAPPING_WAIT, move || mapped_location(letter)).unwrap_or(Location::OtherNetwork)
}

fn network_location(server: &str) -> Location {
    // WSL, リモートデスクトップの共有と WebDAV は SMB のポートで判定できない.
    if server.contains('@')
        || matches!(server.to_ascii_lowercase().as_str(), "wsl$" | "wsl.localhost" | "tsclient")
    {
        Location::OtherNetwork
    } else {
        Location::Smb(server.to_owned())
    }
}

fn mapped_location(letter: char) -> Location {
    let name = wide_os(OsStr::new(&format!("{letter}:")));
    let mut target = [0u16; 1024];
    let written = unsafe { QueryDosDeviceW(PCWSTR(name.as_ptr()), Some(&mut target)) };
    let device = from_wide(&target[..written as usize]);
    if let Some(server) = lanman_server(&device) {
        return network_location(server);
    }

    let root = wide_os(OsStr::new(&format!("{letter}:\\")));
    let drive_type = unsafe { GetDriveTypeW(PCWSTR(root.as_ptr())) };
    match drive_type {
        DRIVE_REMOTE if device.is_empty() || device.to_ascii_lowercase().starts_with(r"\device\mup\") => {
            mapped_server(&name).or_else(|| remembered_server(letter)).unwrap_or(Location::OtherNetwork)
        }
        DRIVE_REMOTE => Location::OtherNetwork,
        DRIVE_NO_ROOT_DIR | DRIVE_UNKNOWN => remembered_server(letter).unwrap_or(Location::Local),
        _ => Location::Local,
    }
}

fn mapped_server(name: &[u16]) -> Option<Location> {
    let mut target = vec![0u16; 32_768];
    let mut len = target.len() as u32;
    let status = unsafe {
        WNetGetConnectionW(PCWSTR(name.as_ptr()), Some(PWSTR(target.as_mut_ptr())), &mut len)
    };
    if status.0 == 0 {
        unc_server(&from_wide(&target)).map(network_location)
    } else {
        None
    }
}

fn remembered_server(letter: char) -> Option<Location> {
    // 切断中はドライブのデバイスがなくても, Windowsに割り当て先が残る.
    let key = wide_os(OsStr::new(&format!(r"Network\{letter}")));
    let mut target = vec![0u16; 32_768];
    let mut bytes = (target.len() * size_of::<u16>()) as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER, PCWSTR(key.as_ptr()), w!("RemotePath"), RRF_RT_REG_SZ,
            None, Some(target.as_mut_ptr().cast()), Some(&mut bytes),
        )
    };
    if status.0 == 0 {
        unc_server(&from_wide(&target)).map(network_location)
    } else {
        None
    }
}

fn from_wide(text: &[u16]) -> String {
    let end = text.iter().position(|&ch| ch == 0).unwrap_or(text.len());
    String::from_utf16_lossy(&text[..end])
}

fn answers(server: &str) -> bool {
    let key = server.to_ascii_lowercase();
    if let Some(answer) = ANSWERS.lock().unwrap().get(&key) {
        if Instant::now() < answer.expires {
            return answer.reachable;
        }
    }
    let reachable = ask(server.to_owned());
    let now = Instant::now();
    let keep = if reachable { KEEP_ANSWERED } else { KEEP_SILENT };
    {
        let mut cache = ANSWERS.lock().unwrap();
        cache.retain(|_, answer| now < answer.expires);
        cache.insert(key, Answer { reachable, expires: now + keep });
    }
    if !reachable {
        diag::log(&format!("net: unreachable {server}"));
    }
    reachable
}

fn ask(server: String) -> bool {
    let deadline = Instant::now() + ASK_FOR;
    // DNSと両方のポートに同じ期限を使う. DNSが返らなくても呼び出し元は待ち続けない.
    within(ASK_FOR, move || {
        let Ok(addresses) = (server.as_str(), PORTS[0]).to_socket_addrs() else {
            return false;
        };
        let (send, receive) = mpsc::channel();
        for address in addresses {
            for port in PORTS {
                let mut address = address;
                address.set_port(port);
                let send = send.clone();
                // IPv6や片方のポートが応答しなくても, ほかの接続を待たせない.
                let _ = thread::Builder::new().name("tana-smb".into()).spawn(move || {
                    let left = deadline.saturating_duration_since(Instant::now());
                    if !left.is_zero() && TcpStream::connect_timeout(&address, left).is_ok() {
                        let _ = send.send(());
                    }
                });
            }
        }
        drop(send);
        receive.recv_timeout(deadline.saturating_duration_since(Instant::now())).is_ok()
    }).unwrap_or(false)
}
