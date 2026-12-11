//! UNCパスからサーバー名を取り出す.

pub fn unc_server(path: &str) -> Option<&str> {
    let tail = if let Some(tail) = path.strip_prefix(r"\\?\") {
        if !tail.get(..4)?.eq_ignore_ascii_case(r"UNC\") {
            return None;
        }
        tail.get(4..)?
    } else {
        path.strip_prefix(r"\\")?
    };
    server_from_tail(tail)
}

/// SMBに割り当てられたドライブのDOSデバイス名からサーバー名を取る.
pub fn lanman_server(device: &str) -> Option<&str> {
    let lower = device.to_ascii_lowercase();
    let tail = [r"\device\lanmanredirector\", r"\device\mup\;lanmanredirector\"]
        .into_iter()
        .find_map(|prefix| lower.starts_with(prefix).then(|| &device[prefix.len()..]))?;
    let tail = if tail.starts_with(';') {
        tail.split_once('\\')?.1
    } else {
        tail
    };
    server_from_tail(tail)
}

fn server_from_tail(tail: &str) -> Option<&str> {
    let server = tail.split(['\\', '/']).next()?;
    (!matches!(server, "" | "." | "?" | "..")).then_some(server)
}

#[cfg(test)]
mod tests {
    use super::{lanman_server, unc_server};

    #[test]
    fn gets_the_host_from_unc_paths() {
        assert_eq!(unc_server(r"\\nas\media\films"), Some("nas"));
        assert_eq!(unc_server(r"\\192.0.2.1\share"), Some("192.0.2.1"));
        assert_eq!(unc_server(r"\\?\unc\SERVER\share"), Some("SERVER"));
    }

    #[test]
    fn local_paths_and_device_names_have_no_unc_server() {
        assert_eq!(unc_server(r"C:\Windows"), None);
        assert_eq!(unc_server(r"\\?\C:\Windows"), None);
        assert_eq!(unc_server(r"\\.\PhysicalDrive0"), None);
        assert_eq!(unc_server(r"\\\"), None);
    }

    #[test]
    fn gets_the_host_from_a_drive_mapped_to_smb() {
        assert_eq!(
            lanman_server(r"\Device\LanmanRedirector\;Z:0000000000012345\nas\media"),
            Some("nas")
        );
        assert_eq!(
            lanman_server(r"\Device\Mup\;LanmanRedirector\;Z:0000000000012345\SERVER\share"),
            Some("SERVER")
        );
        assert_eq!(lanman_server(r"\Device\WinFsp.Mup\;X:\Cloud\Files"), None);
    }
}
