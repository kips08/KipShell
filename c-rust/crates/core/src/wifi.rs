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

/// Room for every fixed part of the profile XML below (about 570 bytes).
const XML_FIXED: usize = 640;

/// The profile XML's exact buffer size: escaping is at most 6 bytes per byte, the hex 2.
fn xml_capacity(name: &str, ssid: &str, pw: Option<&Secret>) -> usize {
    XML_FIXED + 6 * (name.len() + ssid.len() + pw.map_or(0, |p| p.0.len())) + 2 * ssid.len()
}

fn push_escaped(out: &mut String, s: &str) {
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c => out.push(c),
        }
    }
}

/// A WLAN profile named `name` for an open or Personal network; None for Enterprise or a missing
/// password. It holds the key, so it is a `Secret`, written into one buffer sized up front so no
/// partial copy of the key is left behind by a reallocation.
pub fn profile_xml(name: &str, ssid: &str, security: Security, sae: bool, pw: Option<&Secret>) -> Option<Secret> {
    use std::fmt::Write;
    let key = match (security, pw) {
        (Security::Open, _) => None,
        (Security::Personal, Some(pw)) => Some(pw),
        _ => return None,
    };
    let mut x = String::with_capacity(xml_capacity(name, ssid, key));
    x.push_str("<?xml version=\"1.0\"?><WLANProfile xmlns=\"http://www.microsoft.com/networking/WLAN/profile/v1\"><name>");
    push_escaped(&mut x, name);
    x.push_str("</name><SSIDConfig><SSID><hex>");
    for b in ssid.bytes() {
        let _ = write!(x, "{b:02X}");
    }
    x.push_str("</hex><name>");
    push_escaped(&mut x, ssid);
    x.push_str("</name></SSID></SSIDConfig><connectionType>ESS</connectionType><connectionMode>auto</connectionMode><MSM><security>");
    match key {
        None => x.push_str("<authEncryption><authentication>open</authentication><encryption>none</encryption><useOneX>false</useOneX></authEncryption>"),
        Some(pw) => {
            x.push_str("<authEncryption><authentication>");
            x.push_str(if sae { "WPA3SAE" } else { "WPA2PSK" });
            x.push_str("</authentication><encryption>AES</encryption><useOneX>false</useOneX></authEncryption><sharedKey><keyType>passPhrase</keyType><protected>false</protected><keyMaterial>");
            push_escaped(&mut x, pw.as_str());
            x.push_str("</keyMaterial></sharedKey>");
        }
    }
    x.push_str("</security></MSM></WLANProfile>");
    Some(Secret::new(x))
}

/// The text between `<tag>` and `</tag>` (byte range), first occurrence.
fn inner(xml: &str, tag: &str) -> Option<(usize, usize)> {
    let (open, close) = (format!("<{tag}>"), format!("</{tag}>"));
    let a = xml.find(&open)? + open.len();
    Some((a, a + xml[a..].find(&close)?))
}

/// The user's saved profile with only its key changed: the new passphrase in plain text
/// (Windows protects it again when it stores it), and WPA2/WPA3 set to what the network uses.
/// Everything else the user set (connect automatically, MAC randomization, metered) stays.
/// None when the saved profile has no shared key to change.
pub fn patch_key(saved: &str, pw: &Secret, sae: bool) -> Option<Secret> {
    let mut spans = [
        (inner(saved, "authentication")?, Some(if sae { "WPA3SAE" } else { "WPA2PSK" })),
        (inner(saved, "keyType")?, Some("passPhrase")),
        (inner(saved, "protected")?, Some("false")),
        (inner(saved, "keyMaterial")?, None),
    ];
    spans.sort_by_key(|s| s.0 .0);
    if spans.windows(2).any(|w| w[1].0 .0 < w[0].0 .1) {
        return None;
    }
    let mut x = String::with_capacity(saved.len() + 6 * pw.0.len() + 32);
    let mut at = 0;
    for ((a, b), text) in spans {
        x.push_str(&saved[at..a]);
        match text {
            Some(t) => x.push_str(t),
            None => push_escaped(&mut x, pw.as_str()),
        }
        at = b;
    }
    x.push_str(&saved[at..]);
    Some(Secret::new(x))
}

/// What a connect result becomes when the Wi-Fi page closes: an attempt still running stays,
/// a finished one ("Password salah", "Tidak bisa tersambung") is forgotten.
pub fn pending_only(c: Option<(String, ConnectState)>) -> Option<(String, ConnectState)> {
    c.filter(|(_, state)| *state == ConnectState::Connecting)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closing_the_page_forgets_finished_results_only() {
        let wrong = Some(("Rumah".to_string(), ConnectState::WrongPassword));
        assert_eq!(pending_only(wrong), None);
        let busy = Some(("Rumah".to_string(), ConnectState::Connecting));
        assert_eq!(pending_only(busy.clone()), busy);
    }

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
        let x = x.as_str();
        assert!(x.contains("<name>a&amp;b&lt;&quot;</name>"));
        assert!(x.contains("<hex>6126623C22</hex>"));
        assert!(x.contains("<keyMaterial>p&amp;ss&lt;word</keyMaterial>"));
        assert!(x.contains("WPA2PSK"));
        assert!(profile_xml("x", "x", Security::Personal, true, Some(&pw)).unwrap().as_str().contains("WPA3SAE"));
        let open = profile_xml("x", "x", Security::Open, false, None).unwrap();
        assert!(open.as_str().contains("<authentication>open</authentication>") && !open.as_str().contains("sharedKey"));
    }

    #[test]
    fn profile_xml_holds_the_key_as_a_secret() {
        let pw = Secret::new("hunter2hunter2".to_string());
        let x = profile_xml("x", "x", Security::Personal, false, Some(&pw)).unwrap();
        assert_eq!(format!("{x:?}"), "Secret(***)");
        // Built in place: the buffer never grew, so no copy of the key was left behind.
        assert_eq!(x.0.capacity(), xml_capacity("x", "x", Some(&pw)));
    }

    const SAVED: &str = "<?xml version=\"1.0\"?>\n<WLANProfile xmlns=\"x\">\n\t<name>Home</name>\n\t<connectionMode>manual</connectionMode>\n\t<MSM>\n\t\t<security>\n\t\t\t<authEncryption>\n\t\t\t\t<authentication>WPA2PSK</authentication>\n\t\t\t\t<encryption>AES</encryption>\n\t\t\t</authEncryption>\n\t\t\t<sharedKey>\n\t\t\t\t<keyType>passPhrase</keyType>\n\t\t\t\t<protected>true</protected>\n\t\t\t\t<keyMaterial>01000000D08C9DDF</keyMaterial>\n\t\t\t</sharedKey>\n\t\t</security>\n\t</MSM>\n\t<MacRandomization xmlns=\"y\"><enableRandomization>true</enableRandomization></MacRandomization>\n</WLANProfile>";

    #[test]
    fn patch_key_keeps_the_users_settings() {
        let pw = Secret::new("a&bcdefgh".to_string());
        let x = patch_key(SAVED, &pw, true).unwrap();
        let x = x.as_str();
        assert!(x.contains("<connectionMode>manual</connectionMode>"));
        assert!(x.contains("<enableRandomization>true</enableRandomization>"));
        assert!(x.contains("<protected>false</protected>"));
        assert!(x.contains("<keyMaterial>a&amp;bcdefgh</keyMaterial>"));
        assert!(x.contains("<authentication>WPA3SAE</authentication>"));
        assert!(!x.contains("01000000D08C9DDF"));
    }

    #[test]
    fn patch_key_needs_a_shared_key() {
        let open = SAVED.replace("<keyMaterial>01000000D08C9DDF</keyMaterial>", "");
        assert!(patch_key(&open, &Secret::new("abcdefgh".into()), false).is_none());
    }

    #[test]
    fn enterprise_has_no_profile() {
        assert!(profile_xml("x", "x", Security::Enterprise, false, None).is_none());
        assert!(profile_xml("x", "x", Security::Personal, false, None).is_none());
    }
}
