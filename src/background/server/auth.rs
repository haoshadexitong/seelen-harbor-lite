//! Per-boot loopback API bearer token (`%LOCALAPPDATA%\com.harbor.seelen-lite\api.token`)
//! protected by a strict current-user-only NTFS DACL and constant-time comparison.
//!
//! SECURITY INVARIANT: The token value must NEVER be logged, printed, or echoed back in HTTP responses.

use std::{
    fs::OpenOptions,
    io::Write,
    path::{Path, PathBuf},
    sync::OnceLock,
};

use rand::Rng;
use salvo::prelude::*;

use crate::error::Result;

static BOOT_TOKEN: OnceLock<String> = OnceLock::new();

/// Resolves `%LOCALAPPDATA%\com.harbor.seelen-lite\api.token`.
pub fn token_file_path() -> PathBuf {
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        return PathBuf::from(local)
            .join("com.harbor.seelen-lite")
            .join("api.token");
    }
    crate::utils::constants::SEELEN_COMMON
        .app_cache_dir()
        .join("api.token")
}

/// Generates a 256-bit random hex token (64 hex chars).
fn generate_random_token() -> String {
    let mut bytes = [0u8; 32];
    rand::rng().fill_bytes(&mut bytes);
    let mut out = String::with_capacity(64);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

/// Initializes the per-boot API token once and persists it with a protected user-only DACL.
pub fn init_boot_token() -> Result<()> {
    let token = BOOT_TOKEN.get_or_init(generate_random_token);
    let path = token_file_path();
    write_protected_token_file(&path, token)?;
    log::info!("Harbor Lite API token initialized at {}", path.display());
    Ok(())
}

/// Removes the per-boot token file on clean shutdown (best effort).
#[allow(dead_code)]
pub fn cleanup_token_file() {
    let _ = std::fs::remove_file(token_file_path());
}

/// Constant-time comparison against the active per-boot API token.
pub fn verify_token(candidate: &str) -> bool {
    let Some(expected) = BOOT_TOKEN.get() else {
        return false;
    };
    constant_time_eq(expected.as_bytes(), candidate.as_bytes())
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() || a.is_empty() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

/// Extracts bearer token from `Authorization: Bearer <token>` or `X-Harbor-Token: <token>`.
pub fn extract_header_token(req: &Request) -> Option<String> {
    if let Some(auth) = req
        .headers()
        .get("authorization")
        .and_then(|v| v.to_str().ok())
    {
        let trimmed = auth.trim();
        if let Some(rest) = trimmed.strip_prefix("Bearer ").or_else(|| trimmed.strip_prefix("bearer ")) {
            let tok = rest.trim();
            if !tok.is_empty() {
                return Some(tok.to_string());
            }
        }
    }

    if let Some(custom) = req
        .headers()
        .get("x-harbor-token")
        .and_then(|v| v.to_str().ok())
    {
        let tok = custom.trim();
        if !tok.is_empty() {
            return Some(tok.to_string());
        }
    }

    None
}

/// Extracts token for `/api/v1/events` WebSocket upgrade: checks headers first, then `?token=`.
/// Never log the returned token or request query string.
pub fn extract_ws_token(req: &Request) -> Option<String> {
    extract_header_token(req).or_else(|| {
        req.query::<String>("token")
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
    })
}

/// Validates request authentication for mutating `POST /api/v1/*` endpoints.
/// On failure writes `401 Unauthorized` JSON and returns `false`.
pub fn require_auth(req: &Request, res: &mut Response) -> bool {
    if let Some(candidate) = extract_header_token(req)
        && verify_token(&candidate)
    {
        return true;
    }
    res.status_code(StatusCode::UNAUTHORIZED);
    res.render(Json(serde_json::json!({
        "ok": false,
        "error": "unauthorized"
    })));
    false
}

/// Creates/truncates `path`, locks down its NTFS DACL to SYSTEM + Builtin Admins + Current User
/// *before* writing the secret token bytes so there is no window with inherited permissions.
fn write_protected_token_file(path: &Path, token: &str) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }

    // Create/truncate empty file first.
    {
        let file = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(path)?;
        drop(file);
    }

    #[cfg(windows)]
    apply_current_user_only_dacl(path)?;

    let mut file = OpenOptions::new()
        .write(true)
        .truncate(true)
        .open(path)?;
    file.write_all(token.as_bytes())?;
    file.flush()?;
    file.sync_all()?;
    Ok(())
}

#[cfg(windows)]
fn apply_current_user_only_dacl(path: &Path) -> Result<()> {
    use slu_utils::windows::WindowsString;
    use windows::Win32::{
        Foundation::{HLOCAL, LocalFree},
        Security::{
            Authorization::{
                ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
                SDDL_REVISION_1, SE_FILE_OBJECT, SetNamedSecurityInfoW,
            },
            DACL_SECURITY_INFORMATION, GetSecurityDescriptorDacl, GetTokenInformation,
            PROTECTED_DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, TOKEN_QUERY, TOKEN_USER,
            TokenUser,
        },
        System::Threading::{GetCurrentProcess, OpenProcessToken},
    };
    use windows_core::{BOOL, PWSTR};

    unsafe {
        // 1. Obtain current user SID string.
        let mut token_handle = windows::Win32::Foundation::HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token_handle)?;
        let token_owned = windows_core::Owned::new(token_handle);

        let mut required_len = 0u32;
        let _ = GetTokenInformation(*token_owned, TokenUser, None, 0, &mut required_len);
        if required_len == 0 {
            return Err("GetTokenInformation(TokenUser) returned zero length".into());
        }
        let mut buf = vec![0u8; required_len as usize];
        GetTokenInformation(
            *token_owned,
            TokenUser,
            Some(buf.as_mut_ptr() as *mut _),
            required_len,
            &mut required_len,
        )?;
        let token_user = &*(buf.as_ptr() as *const TOKEN_USER);
        let mut sid_pwstr = PWSTR::null();
        ConvertSidToStringSidW(token_user.User.Sid, &mut sid_pwstr)?;
        let user_sid = sid_pwstr.to_string()?;
        let _ = LocalFree(Some(HLOCAL(sid_pwstr.0 as *mut _)));

        // 2. Build protected DACL granting Full Control strictly to SYSTEM, Administrators, and current user.
        let sddl = format!("D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;GA;;;{user_sid})");
        let sddl_w = WindowsString::from_str(&sddl);
        let mut sd = PSECURITY_DESCRIPTOR::default();
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl_w.as_pcwstr(),
            SDDL_REVISION_1,
            &mut sd,
            None,
        )?;

        let mut dacl_present = BOOL(0);
        let mut dacl_defaulted = BOOL(0);
        let mut dacl_ptr = std::ptr::null_mut();
        let dacl_res = GetSecurityDescriptorDacl(
            sd,
            &mut dacl_present,
            &mut dacl_ptr,
            &mut dacl_defaulted,
        );

        let path_w = WindowsString::from_str(&path.to_string_lossy());
        let set_res = if dacl_res.is_ok() && dacl_present.as_bool() {
            SetNamedSecurityInfoW(
                path_w.as_pcwstr(),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
                None,
                None,
                Some(dacl_ptr),
                None,
            )
            .ok()
        } else {
            Err(windows::core::Error::from_hresult(
                windows::Win32::Foundation::E_FAIL,
            ))
        };

        let _ = LocalFree(Some(HLOCAL(sd.0)));
        dacl_res?;
        set_res?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constant_time_eq_handles_exact_mismatch_and_lengths() {
        assert!(constant_time_eq(b"abcdef0123456789", b"abcdef0123456789"));
        assert!(!constant_time_eq(b"abcdef0123456789", b"abcdef0123456788"));
        assert!(!constant_time_eq(b"abcdef", b"abcdef0"));
        assert!(!constant_time_eq(b"", b""));
    }

    #[test]
    fn generated_token_is_64_lowercase_hex_chars() {
        let a = generate_random_token();
        let b = generate_random_token();
        assert_eq!(a.len(), 64);
        assert!(a.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));
        assert_ne!(a, b);
    }

    #[test]
    fn write_protected_token_file_persists_exact_token() {
        let dir = std::env::temp_dir().join(format!(
            "harbor_token_test_{}",
            uuid::Uuid::new_v4()
        ));
        let path = dir.join("api.token");
        let tok = generate_random_token();
        write_protected_token_file(&path, &tok).unwrap();
        let read_back = std::fs::read_to_string(&path).unwrap();
        assert_eq!(read_back, tok);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
