use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NetworkSummary {
    pub ssid: String,
    pub security: String,
    pub has_password: bool,
    pub current: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SelectedNetwork {
    pub ssid: String,
    pub security: String,
    pub password: Option<String>,
    pub qr: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShareInfo {
    pub current: Option<String>,
    pub networks: Vec<NetworkSummary>,
    pub selected: Option<SelectedNetwork>,
}

pub fn share_info(selected: Option<&str>) -> Result<ShareInfo, String> {
    platform::share_info(selected)
}

pub fn connect(ssid: &str, password: &str, security: &str) -> Result<(), String> {
    validate_connect(ssid, password, security)?;
    platform::connect(ssid, password, security)
}

fn validate_connect(ssid: &str, password: &str, security: &str) -> Result<(), String> {
    if ssid.trim().is_empty() {
        return Err("network name cannot be empty".into());
    }
    if ssid.len() > 32 {
        return Err("network name is too long (max 32 bytes)".into());
    }
    if ssid.chars().any(char::is_control) {
        return Err("network name contains invalid characters".into());
    }

    match security {
        "open" => Ok(()),
        "wpa2" | "wpa3" => {
            if password.chars().any(char::is_control) {
                return Err("password contains invalid characters".into());
            }
            let len = password.chars().count();
            let is_hex = len == 64 && password.chars().all(|c| c.is_ascii_hexdigit());
            if (8..=63).contains(&len) || is_hex {
                Ok(())
            } else {
                Err("password must be 8-63 characters (or 64 hex digits)".into())
            }
        }
        other => Err(format!("unsupported security type: {other}")),
    }
}

fn qr_payload(ssid: &str, password: Option<&str>, security: &str) -> String {
    let lower = security.to_ascii_lowercase();
    let auth = if lower.contains("open") {
        "nopass"
    } else if lower.contains("wep") {
        "WEP"
    } else {
        "WPA"
    };
    let password = password.map(escape_wifi).unwrap_or_default();
    format!(
        "WIFI:T:{auth};S:{};P:{password};H:false;;",
        escape_wifi(ssid)
    )
}

fn escape_wifi(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        if matches!(ch, '\\' | ';' | ',' | ':' | '"') {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

fn qr_svg(payload: &str) -> Option<String> {
    let code = qrcode::QrCode::new(payload.as_bytes()).ok()?;
    let svg = code
        .render::<qrcode::render::svg::Color>()
        .min_dimensions(220, 220)
        .dark_color(qrcode::render::svg::Color("#000000"))
        .light_color(qrcode::render::svg::Color("#FFFFFF"))
        .build();
    Some(
        svg.strip_prefix(r#"<?xml version="1.0" standalone="yes"?>"#)
            .unwrap_or(&svg)
            .to_string(),
    )
}

fn display_security(authentication: &str) -> String {
    let lower = authentication.to_ascii_lowercase();
    if lower.contains("wpa3") || lower.contains("sae") {
        "WPA3".into()
    } else if lower.contains("wpa2") {
        "WPA2".into()
    } else if lower.contains("wpa") {
        "WPA".into()
    } else if lower.contains("wep") {
        "WEP".into()
    } else if lower.contains("open") {
        "Open".into()
    } else {
        authentication.to_string()
    }
}

fn is_open(authentication: &str) -> bool {
    authentication.eq_ignore_ascii_case("open")
}

fn same_ssid(left: &str, right: &str) -> bool {
    left == right || left.trim() == right.trim()
}

#[cfg(windows)]
mod platform {
    use super::*;
    use std::fs;
    use std::os::windows::process::CommandExt;
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::Duration;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    static PROFILE_DIR_SEQ: AtomicU64 = AtomicU64::new(0);
    static CONNECT_FILE_SEQ: AtomicU64 = AtomicU64::new(0);

    struct Profile {
        ssid: String,
        authentication: String,
        password: Option<String>,
    }

    pub fn share_info(selected: Option<&str>) -> Result<ShareInfo, String> {
        let current = current_ssid();
        let profiles = load_profiles()?;

        let mut networks: Vec<NetworkSummary> = profiles
            .iter()
            .map(|profile| NetworkSummary {
                ssid: profile.ssid.clone(),
                security: display_security(&profile.authentication),
                has_password: profile.password.is_some(),
                current: current
                    .as_deref()
                    .is_some_and(|current| same_ssid(current, &profile.ssid)),
            })
            .collect();
        networks.sort_by_key(|network| network.ssid.to_lowercase());

        let requested = selected
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string);
        let selected_ssid = requested.clone().or_else(|| current.clone());

        let selected = match selected_ssid {
            Some(ssid) => {
                let profile = profiles
                    .iter()
                    .find(|profile| profile.ssid == ssid)
                    .or_else(|| {
                        profiles
                            .iter()
                            .find(|profile| same_ssid(&profile.ssid, &ssid))
                    });
                match profile {
                    Some(profile) => {
                        let security = display_security(&profile.authentication);
                        let qr = (profile.password.is_some() || is_open(&profile.authentication))
                            .then(|| {
                                qr_payload(&profile.ssid, profile.password.as_deref(), &security)
                            })
                            .and_then(|payload| qr_svg(&payload));
                        Some(SelectedNetwork {
                            ssid: profile.ssid.clone(),
                            security,
                            password: profile.password.clone(),
                            qr,
                        })
                    }
                    None if requested.is_some() => {
                        return Err(format!("network \"{ssid}\" is not saved on this PC"));
                    }
                    None => None,
                }
            }
            None => None,
        };

        Ok(ShareInfo {
            current,
            networks,
            selected,
        })
    }

    pub fn connect(ssid: &str, password: &str, security: &str) -> Result<(), String> {
        let path = connect_profile_path();
        fs::write(&path, profile_xml(ssid, password, security))
            .map_err(|error| format!("cannot write Wi-Fi profile: {error}"))?;

        let add = netsh(&[
            "wlan",
            "add",
            "profile",
            &format!("filename={}", path.display()),
            "user=current",
        ]);
        let _ = fs::remove_file(&path);
        add?;

        let _ = netsh(&[
            "wlan",
            "connect",
            &format!("name={ssid}"),
            &format!("ssid={ssid}"),
        ])?;

        for _ in 0..20 {
            std::thread::sleep(Duration::from_millis(500));
            if current_ssid()
                .as_deref()
                .is_some_and(|current| same_ssid(current, ssid))
            {
                return Ok(());
            }
        }

        Err(format!(
            "the PC did not connect to \"{ssid}\"; check the password and that the network is in range"
        ))
    }

    fn profile_dir() -> PathBuf {
        let seq = PROFILE_DIR_SEQ.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!("hotspotlink-profiles-{}-{seq}", std::process::id()))
    }

    fn connect_profile_path() -> PathBuf {
        let seq = CONNECT_FILE_SEQ.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!(
            "hotspotlink-connect-{}-{seq}.xml",
            std::process::id()
        ))
    }

    fn load_profiles() -> Result<Vec<Profile>, String> {
        let dir = profile_dir();
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).map_err(|error| format!("cannot create temp folder: {error}"))?;

        let export = netsh(&[
            "wlan",
            "export",
            "profile",
            &format!("folder={}", dir.display()),
            "key=clear",
        ]);
        let profiles = match export {
            Ok(_) => read_profiles(&dir),
            Err(error) => Err(error),
        };
        let _ = fs::remove_dir_all(&dir);
        profiles
    }

    fn read_profiles(dir: &Path) -> Result<Vec<Profile>, String> {
        let mut profiles = Vec::new();
        let entries = fs::read_dir(dir).map_err(|error| error.to_string())?;
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|extension| extension.to_str()) != Some("xml") {
                continue;
            }
            let Ok(xml) = fs::read_to_string(&path) else {
                continue;
            };
            if let Some(profile) = parse_profile(&xml) {
                profiles.push(profile);
            }
        }
        profiles.sort_by_key(|profile| profile.ssid.to_lowercase());
        profiles.dedup_by(|left, right| left.ssid == right.ssid);
        Ok(profiles)
    }

    fn parse_profile(xml: &str) -> Option<Profile> {
        let ssid = xml_tag(xml, "name")?;
        if ssid.trim().is_empty() {
            return None;
        }
        Some(Profile {
            ssid,
            authentication: xml_tag(xml, "authentication").unwrap_or_else(|| "unknown".into()),
            password: xml_tag(xml, "keyMaterial").filter(|password| !password.is_empty()),
        })
    }

    fn current_ssid() -> Option<String> {
        let output = netsh(&["wlan", "show", "interfaces"]).ok()?;
        for line in output.lines() {
            let line = line.trim();
            let Some(rest) = line.strip_prefix("SSID") else {
                continue;
            };
            let rest = rest.trim_start();
            let Some(value) = rest.strip_prefix(':') else {
                continue;
            };
            let value = value.trim();
            if !value.is_empty() {
                return Some(value.to_string());
            }
        }
        None
    }

    fn netsh(args: &[&str]) -> Result<String, String> {
        let output = Command::new("netsh")
            .args(args)
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|error| format!("failed to run netsh: {error}"))?;

        let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();

        if !output.status.success() {
            let message = if stderr.is_empty() { stdout } else { stderr };
            return Err(format!("netsh failed: {message}"));
        }

        Ok(stdout)
    }

    fn profile_xml(ssid: &str, password: &str, security: &str) -> String {
        let ssid = xml_escape(ssid);
        let (authentication, encryption, shared_key) = match security {
            "open" => ("open", "none", String::new()),
            "wpa3" => ("WPA3SAE", "AES", shared_key_xml(password)),
            _ => ("WPA2PSK", "AES", shared_key_xml(password)),
        };

        format!(
            r#"<?xml version="1.0"?>
<WLANProfile xmlns="http://www.microsoft.com/networking/WLAN/profile/v1">
  <name>{ssid}</name>
  <SSIDConfig>
    <SSID>
      <name>{ssid}</name>
    </SSID>
  </SSIDConfig>
  <connectionType>ESS</connectionType>
  <connectionMode>auto</connectionMode>
  <MSM>
    <security>
      <authEncryption>
        <authentication>{authentication}</authentication>
        <encryption>{encryption}</encryption>
        <useOneX>false</useOneX>
      </authEncryption>
      {shared_key}
    </security>
  </MSM>
</WLANProfile>
"#
        )
    }

    fn shared_key_xml(password: &str) -> String {
        let is_network_key = password.len() == 64
            && password
                .chars()
                .all(|character| character.is_ascii_hexdigit());
        let key_type = if is_network_key {
            "networkKey"
        } else {
            "passPhrase"
        };
        format!(
            "<sharedKey><keyType>{key_type}</keyType><protected>false</protected><keyMaterial>{}</keyMaterial></sharedKey>",
            xml_escape(password)
        )
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn profile_dirs_are_unique() {
            assert_ne!(profile_dir(), profile_dir());
        }

        #[test]
        fn connect_profile_paths_are_unique() {
            assert_ne!(connect_profile_path(), connect_profile_path());
        }

        #[test]
        fn parse_profile_ignores_empty_key_material() {
            let xml = "<WLANProfile><name>Cafe</name><authentication>WPA2PSK</authentication><sharedKey><keyMaterial></keyMaterial></sharedKey></WLANProfile>";
            let profile = parse_profile(xml).unwrap();
            assert_eq!(profile.ssid, "Cafe");
            assert!(profile.password.is_none());
        }

        #[test]
        fn shared_key_uses_network_key_for_64_hex_digits() {
            let hex = "00112233445566778899AABBCCDDEEFF00112233445566778899AABBCCDDEEFF";
            assert!(shared_key_xml(hex).contains("<keyType>networkKey</keyType>"));
            assert!(shared_key_xml("password123").contains("<keyType>passPhrase</keyType>"));
        }

        #[test]
        fn profile_xml_preserves_ssid_whitespace() {
            let xml = profile_xml(" Galaxy A24 ", "password123", "wpa2");
            assert!(xml.contains("<name> Galaxy A24 </name>"));
        }
    }
}

#[cfg(not(windows))]
mod platform {
    use super::*;

    pub fn share_info(_selected: Option<&str>) -> Result<ShareInfo, String> {
        Err("Wi-Fi sharing is only supported on Windows in this build".into())
    }

    pub fn connect(_ssid: &str, _password: &str, _security: &str) -> Result<(), String> {
        Err("Wi-Fi control is only supported on Windows in this build".into())
    }
}

fn xml_escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

#[cfg_attr(not(windows), allow(dead_code))]
fn xml_tag(xml: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = xml.find(&open)? + open.len();
    let end = xml[start..].find(&close)? + start;
    Some(decode_entities(strip_cdata(&xml[start..end])))
}

#[cfg_attr(not(windows), allow(dead_code))]
fn strip_cdata(value: &str) -> &str {
    let trimmed = value.trim();
    match trimmed
        .strip_prefix("<![CDATA[")
        .and_then(|rest| rest.strip_suffix("]]>"))
    {
        Some(inner) => inner,
        None => value,
    }
}

#[cfg_attr(not(windows), allow(dead_code))]
fn decode_entities(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut rest = value;

    while let Some(index) = rest.find('&') {
        out.push_str(&rest[..index]);
        rest = &rest[index..];

        let Some(end) = rest.find(';') else {
            out.push_str(rest);
            return out;
        };

        let entity = &rest[1..end];
        let decoded = match entity {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ if entity.starts_with("#x") || entity.starts_with("#X") => {
                u32::from_str_radix(&entity[2..], 16)
                    .ok()
                    .and_then(char::from_u32)
            }
            _ if entity.starts_with('#') => {
                entity[1..].parse::<u32>().ok().and_then(char::from_u32)
            }
            _ => None,
        };

        match decoded {
            Some(ch) => out.push(ch),
            None => out.push_str(&rest[..=end]),
        }
        rest = &rest[end + 1..];
    }

    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wifi_qr_escapes_special_characters() {
        let payload = qr_payload("Cafe;Free", Some("pa:ss,word\\"), "WPA2");
        assert_eq!(
            payload,
            "WIFI:T:WPA;S:Cafe\\;Free;P:pa\\:ss\\,word\\\\;H:false;;"
        );
    }

    #[test]
    fn open_network_uses_nopass() {
        let payload = qr_payload("Guest", None, "Open");
        assert_eq!(payload, "WIFI:T:nopass;S:Guest;P:;H:false;;");
    }

    #[test]
    fn qr_svg_is_generated() {
        let svg = qr_svg("WIFI:T:WPA;S:Test;P:password123;H:false;;").unwrap();
        assert!(svg.starts_with("<svg"));
    }

    #[test]
    fn xml_tag_decodes_entities() {
        let xml = "<name>Tom &amp; Jerry &#35;1</name>";
        assert_eq!(xml_tag(xml, "name").as_deref(), Some("Tom & Jerry #1"));
    }

    #[test]
    fn xml_tag_unwraps_cdata() {
        let xml = "<name><![CDATA[Galaxy A24 ]]></name>";
        assert_eq!(xml_tag(xml, "name").as_deref(), Some("Galaxy A24 "));
    }

    #[test]
    fn connect_validation_accepts_wpa2_and_open() {
        assert!(validate_connect("MyWiFi", "password123", "wpa2").is_ok());
        assert!(validate_connect("MyWiFi", "", "open").is_ok());
        assert!(
            validate_connect(
                "MyWiFi",
                "00112233445566778899AABBCCDDEEFF00112233445566778899AABBCCDDEEFF",
                "wpa2"
            )
            .is_ok()
        );
        assert!(validate_connect("MyWiFi", "short", "wpa2").is_err());
        assert!(validate_connect("MyWiFi", "pass\nword", "wpa2").is_err());
        assert!(validate_connect("", "password123", "wpa2").is_err());
        assert!(validate_connect("Cafe\n", "password123", "wpa2").is_err());
        assert!(validate_connect(" Galaxy A24 ", "password123", "wpa2").is_ok());
        assert!(validate_connect("MyWiFi", "password123", "wep").is_err());
    }

    #[test]
    fn xml_escape_covers_reserved_characters() {
        assert_eq!(
            xml_escape("A&B <C> \"D\" 'E'"),
            "A&amp;B &lt;C&gt; &quot;D&quot; &apos;E&apos;"
        );
    }

    #[test]
    fn same_ssid_ignores_surrounding_whitespace() {
        assert!(same_ssid("Galaxy A24 ", "Galaxy A24"));
        assert!(same_ssid("Cafe", " Cafe "));
        assert!(!same_ssid("Cafe", "Cafe Guest"));
    }
}
