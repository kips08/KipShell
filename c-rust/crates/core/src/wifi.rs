//! Wi-Fi networks for the popover: merging scan results, profile XML, and the password buffer.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Security {
    Open,
    Personal,
    Enterprise,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Network {
    /// Lossy UTF-8 of the SSID bytes; empty for hidden networks.
    pub ssid: String,
    pub signal: u32,
    pub security: Security,
    /// WPA3-only (SAE) rather than WPA2-Personal.
    pub sae: bool,
    /// The Windows profile for it, when one exists.
    pub profile: Option<String>,
    pub connected: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConnectState {
    Connecting,
    WrongPassword,
    Failed,
    Connected,
}

/// One row per SSID (best signal, any profile, connected if any copy is); connected first, then
/// by signal, then by name. Hidden networks are dropped.
pub fn merge(raw: Vec<Network>) -> Vec<Network> {
    let mut out: Vec<Network> = Vec::new();
    for n in raw.into_iter().filter(|n| !n.ssid.is_empty()) {
        match out.iter_mut().find(|o| o.ssid == n.ssid) {
            Some(o) => {
                o.signal = o.signal.max(n.signal);
                o.connected |= n.connected;
                if o.profile.is_none() {
                    o.profile = n.profile;
                }
            }
            None => out.push(n),
        }
    }
    out.sort_by(|a, b| b.connected.cmp(&a.connected).then(b.signal.cmp(&a.signal)).then(a.ssid.cmp(&b.ssid)));
    out
}

/// WPA2/WPA3-Personal passphrases are at most 63 bytes.
const MAX_PASSWORD: usize = 63;

/// A Wi-Fi password: never printed, zeroed when dropped.
pub struct Secret(Vec<u8>);

impl Secret {
    pub fn new(s: String) -> Secret {
        Secret(s.into_bytes())
    }

    /// An empty password with room for the longest passphrase, so typing never reallocates
    /// (a reallocation would leave an unzeroed copy behind).
    pub fn empty() -> Secret {
        Secret(Vec::with_capacity(MAX_PASSWORD + 4))
    }

    /// Adds a character; false when it would go past 63 bytes.
    pub fn push(&mut self, c: char) -> bool {
        let mut buf = [0u8; 4];
        let bytes = c.encode_utf8(&mut buf).as_bytes();
        if self.0.len() + bytes.len() > MAX_PASSWORD {
            return false;
        }
        self.0.extend_from_slice(bytes);
        buf.fill(0);
        true
    }

    /// Removes the last character, zeroing its bytes.
    pub fn pop(&mut self) {
        let keep = self.as_str().char_indices().last().map_or(0, |(i, _)| i);
        self.0[keep..].fill(0);
        self.0.truncate(keep);
    }

    pub fn chars(&self) -> usize {
        self.as_str().chars().count()
    }

    pub fn as_str(&self) -> &str {
        // Built only from a String, so always UTF-8.
        std::str::from_utf8(&self.0).unwrap_or("")
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret(***)")
    }
}

/// Never equal, so two connect requests are never merged as duplicates.
impl PartialEq for Secret {
    fn eq(&self, _: &Secret) -> bool {
        false
    }
}

impl Drop for Secret {
    fn drop(&mut self) {
        self.0.fill(0);
        std::hint::black_box(&self.0);
    }
}

/// WPA2/WPA3-Personal passphrases are 8..=63 bytes; open networks take none.
pub fn password_ok(security: Security, pw: &str) -> bool {
    match security {
        Security::Open => pw.is_empty(),
        Security::Personal => (8..=63).contains(&pw.len()),
        Security::Enterprise => false,
    }
}

fn escape(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '&' => "&amp;".to_string(),
            '<' => "&lt;".to_string(),
            '>' => "&gt;".to_string(),
            '"' => "&quot;".to_string(),
            '\'' => "&apos;".to_string(),
            c => c.to_string(),
        })
        .collect()
}

/// A WLAN profile named `name` for an open or Personal network; None for Enterprise or a missing
/// password.
pub fn profile_xml(name: &str, ssid: &str, security: Security, sae: bool, pw: Option<&Secret>) -> Option<String> {
    let security_xml = match (security, pw) {
        (Security::Open, _) => "<authEncryption><authentication>open</authentication><encryption>none</encryption><useOneX>false</useOneX></authEncryption>".to_string(),
        (Security::Personal, Some(pw)) => format!(
            "<authEncryption><authentication>{}</authentication><encryption>AES</encryption><useOneX>false</useOneX></authEncryption><sharedKey><keyType>passPhrase</keyType><protected>false</protected><keyMaterial>{}</keyMaterial></sharedKey>",
            if sae { "WPA3SAE" } else { "WPA2PSK" },
            escape(pw.as_str())
        ),
        _ => return None,
    };
    let hex: String = ssid.bytes().map(|b| format!("{b:02X}")).collect();
    let (name, ssid_name) = (escape(name), escape(ssid));
    Some(format!(
        "<?xml version=\"1.0\"?><WLANProfile xmlns=\"http://www.microsoft.com/networking/WLAN/profile/v1\"><name>{name}</name><SSIDConfig><SSID><hex>{hex}</hex><name>{ssid_name}</name></SSID></SSIDConfig><connectionType>ESS</connectionType><connectionMode>auto</connectionMode><MSM><security>{security_xml}</security></MSM></WLANProfile>"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn net(ssid: &str, signal: u32, connected: bool, profile: Option<&str>) -> Network {
        Network { ssid: ssid.into(), signal, security: Security::Personal, sae: false, profile: profile.map(Into::into), connected }
    }

    #[test]
    fn merge_keeps_best_signal_and_orders_connected_first() {
        let got = merge(vec![net("B", 40, false, None), net("A", 90, false, None), net("B", 70, false, Some("B")), net("C", 20, true, None)]);
        let names: Vec<&str> = got.iter().map(|n| n.ssid.as_str()).collect();
        assert_eq!(names, ["C", "A", "B"]);
        assert_eq!(got[2].signal, 70);
        assert_eq!(got[2].profile.as_deref(), Some("B"));
    }

    #[test]
    fn hidden_ssids_are_dropped() {
        assert!(merge(vec![net("", 99, false, None)]).is_empty());
    }

    #[test]
    fn secret_debug_hides_text() {
        let s = Secret::new("hunter22".to_string());
        assert_eq!(format!("{s:?}"), "Secret(***)");
        assert_eq!(s.as_str(), "hunter22");
    }

    #[test]
    fn secret_typing_caps_at_63_bytes_and_pops_whole_chars() {
        let mut s = Secret::empty();
        for c in "pass".chars() {
            assert!(s.push(c));
        }
        assert!(s.push('é'));
        assert_eq!(s.as_str(), "passé");
        s.pop();
        assert_eq!(s.as_str(), "pass");
        assert_eq!(s.chars(), 4);
        let mut long = Secret::empty();
        let pushed = (0..100).filter(|_| long.push('a')).count();
        assert_eq!(pushed, 63);
        assert!(!long.push('a'));
        let mut multi = Secret::empty();
        while multi.push('é') {}
        assert_eq!(multi.as_str().len(), 62);
    }

    #[test]
    fn password_length_rules() {
        assert!(!password_ok(Security::Personal, "1234567"));
        assert!(password_ok(Security::Personal, "12345678"));
        assert!(!password_ok(Security::Personal, &"a".repeat(64)));
        assert!(password_ok(Security::Personal, &"é".repeat(31))); // 62 bytes
        assert!(!password_ok(Security::Personal, &"é".repeat(32))); // 64 bytes
        assert!(password_ok(Security::Open, ""));
        assert!(!password_ok(Security::Enterprise, "12345678"));
    }

    #[test]
    fn profile_xml_escapes_and_hexes() {
        let pw = Secret::new("p&ss<word".to_string());
        let x = profile_xml("a&b<\"", "a&b<\"", Security::Personal, false, Some(&pw)).unwrap();
        assert!(x.contains("<name>a&amp;b&lt;&quot;</name>"));
        assert!(x.contains("<hex>6126623C22</hex>"));
        assert!(x.contains("<keyMaterial>p&amp;ss&lt;word</keyMaterial>"));
        assert!(x.contains("WPA2PSK"));
        assert!(profile_xml("x", "x", Security::Personal, true, Some(&pw)).unwrap().contains("WPA3SAE"));
        let open = profile_xml("x", "x", Security::Open, false, None).unwrap();
        assert!(open.contains("<authentication>open</authentication>") && !open.contains("sharedKey"));
    }

    #[test]
    fn enterprise_has_no_profile() {
        assert_eq!(profile_xml("x", "x", Security::Enterprise, false, None), None);
        assert_eq!(profile_xml("x", "x", Security::Personal, false, None), None);
    }
}
