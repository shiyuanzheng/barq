//! Lenovo public driver/firmware/BIOS catalog scanner & safe verified installer.
//! Clean-room Rust implementation following public Lenovo catalog XML conventions
//! (https://download.lenovo.com/catalog/{MTM}_{Win11|Win10}.xml) and rule semantics:
//! - Win10 checks `_Win10.xml` first; if missing/empty, falls back to `_Win11.xml`
//!   with explicit compatibility notice and exclusion from "Install All".
//! - Build/version numbers with trailing `^` (e.g. `26100^`, `13.55.48.647^`) mean
//!   minimum (`>=`), trailing `-` means maximum (`<=`), plain values mean exact (`==`).
//! - Installed PnP drivers are enumerated directly via SetupAPI + Control\Class registry
//!   (read-only, no PowerShell/WMI overhead) and compared against each descriptor's
//!   `<DetectInstall>` and `<Dependencies>` rules so already-installed/newer drivers
//!   and absent hardware are never falsely flagged as updates.
//! - Unknown applicability rules or hidden packages are shown read-only (never installable).
//! - Every install verifies file SHA-256/CRC integrity AND Windows Authenticode signature
//!   before launching; BIOS updates require an explicit high-risk confirmation.

use crate::ffi::{
    GetLastError, HANDLE, HKEY_LOCAL_MACHINE, KEY_READ, RegCloseKey, RegOpenKeyExW,
    RegQueryValueExW, wide,
};
use std::ffi::c_void;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RuleStatus {
    /// Applicable & newer than installed (or missing driver for present hardware).
    UpdateAvailable,
    /// Verified as already installed at the same or newer version.
    UpToDate,
    /// Required hardware is not present or OS does not match (read-only, hidden by default).
    NotApplicable,
    /// Hardware matches, but OS build/BIOS/prerequisite driver rule mismatched.
    PrereqMismatch,
    /// Unknown applicability rule or hidden package (read-only, cannot install).
    ReadOnlyUnknown,
}

impl RuleStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::UpdateAvailable => "可更新",
            Self::UpToDate => "无需更新",
            Self::NotApplicable => "不适用",
            Self::PrereqMismatch => "前置条件不符",
            Self::ReadOnlyUnknown => "只读/隐藏",
        }
    }
}

#[derive(Clone, Debug)]
pub struct CatalogEntry {
    pub id: String,
    pub title: String,
    pub category: String,
    pub version: String,
    pub installed_version: Option<String>,
    pub release_date: String,
    pub is_bios: bool,
    pub is_hidden: bool,
    pub installer_url: Option<String>,
    pub installer_sha256: Option<String>,
    pub installer_size_bytes: Option<u64>,
    pub status: RuleStatus,
    pub notice: Option<String>,
}

impl CatalogEntry {
    pub fn can_install_individually(&self) -> bool {
        !self.is_hidden
            && self.installer_url.is_some()
            && matches!(
                self.status,
                RuleStatus::UpdateAvailable | RuleStatus::PrereqMismatch | RuleStatus::UpToDate
            )
    }
}

#[derive(Clone, Debug, Default)]
pub struct CatalogScanResult {
    pub mtm: String,
    pub os_tag: String,
    pub os_build: u32,
    pub used_win11_fallback: bool,
    pub entries: Vec<CatalogEntry>,
}

// ---------------------------------------------------------------------------
// Minimal SetupAPI + Registry reader for installed PnP drivers (read-only)
// ---------------------------------------------------------------------------

const INVALID_HANDLE_VALUE: HANDLE = -1isize as HANDLE;
const DIGCF_PRESENT: u32 = 0x0000_0002;
const DIGCF_ALLCLASSES: u32 = 0x0000_0004;
const SPDRP_HARDWAREID: u32 = 0x0000_0001;
const SPDRP_COMPATIBLEIDS: u32 = 0x0000_0002;
const SPDRP_DRIVER: u32 = 0x0000_0009;
const ERROR_INSUFFICIENT_BUFFER: u32 = 122;

#[repr(C)]
#[derive(Clone, Copy)]
struct SpDevInfoData {
    cb_size: u32,
    class_guid: [u8; 16],
    dev_inst: u32,
    reserved: usize,
}

#[link(name = "setupapi")]
extern "system" {
    fn SetupDiGetClassDevsW(
        class_guid: *const crate::telemetry::battery::GUID,
        enumerator: *const u16,
        hwnd_parent: HANDLE,
        flags: u32,
    ) -> HANDLE;
    fn SetupDiEnumDeviceInfo(
        dev_info_set: HANDLE,
        member_index: u32,
        dev_info_data: *mut SpDevInfoData,
    ) -> i32;
    fn SetupDiGetDeviceInstanceIdW(
        dev_info_set: HANDLE,
        dev_info_data: *const SpDevInfoData,
        device_instance_id: *mut u16,
        device_instance_id_size: u32,
        required_size: *mut u32,
    ) -> i32;
    fn SetupDiGetDeviceRegistryPropertyW(
        dev_info_set: HANDLE,
        dev_info_data: *const SpDevInfoData,
        property: u32,
        property_reg_data_type: *mut u32,
        property_buffer: *mut u8,
        property_buffer_size: u32,
        required_size: *mut u32,
    ) -> i32;
    fn SetupDiDestroyDeviceInfoList(dev_info_set: HANDLE) -> i32;
}

#[derive(Clone, Debug)]
struct InstalledDriver {
    /// Uppercase instance ID + HardwareIDs + CompatibleIDs for substring matching.
    ids: Vec<String>,
    /// Installed `DriverVersion` from Control\Class\{driver_key} (empty if missing).
    version: String,
    /// Normalized `YYYY-MM-DD` `DriverDate` if available.
    date: Option<String>,
}

impl InstalledDriver {
    fn matches_hwid(&self, rule_hwid: &str) -> bool {
        let needle = rule_hwid.trim().to_ascii_uppercase();
        if needle.is_empty() {
            return false;
        }
        self.ids.iter().any(|id| id.contains(&needle))
    }
}

fn decode_utf16_multi(bytes: &[u8]) -> Vec<String> {
    let words: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    words
        .split(|&w| w == 0)
        .filter(|slice| !slice.is_empty())
        .map(String::from_utf16_lossy)
        .collect()
}

fn decode_utf16_sz(bytes: &[u8]) -> String {
    let words: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    let end = words.iter().position(|&w| w == 0).unwrap_or(words.len());
    String::from_utf16_lossy(&words[..end])
}

fn reg_read_sz(subkey: &str, value_name: &str) -> Option<String> {
    let mut key: HANDLE = std::ptr::null_mut();
    let sub_w = wide(subkey);
    let val_w = wide(value_name);
    unsafe {
        if RegOpenKeyExW(HKEY_LOCAL_MACHINE, sub_w.as_ptr(), 0, KEY_READ, &mut key) != 0 {
            return None;
        }
        let mut kind = 0u32;
        let mut size = 0u32;
        let r = RegQueryValueExW(
            key,
            val_w.as_ptr(),
            std::ptr::null_mut(),
            &mut kind,
            std::ptr::null_mut(),
            &mut size,
        );
        if r != 0 || size == 0 || size > 65536 {
            RegCloseKey(key);
            return None;
        }
        let mut buf = vec![0u8; size as usize];
        let r2 = RegQueryValueExW(
            key,
            val_w.as_ptr(),
            std::ptr::null_mut(),
            &mut kind,
            buf.as_mut_ptr(),
            &mut size,
        );
        RegCloseKey(key);
        if r2 != 0 {
            return None;
        }
        // REG_SZ = 1, REG_EXPAND_SZ = 2
        if kind != 1 && kind != 2 {
            return None;
        }
        let s = decode_utf16_sz(&buf[..size as usize]).trim().to_string();
        if s.is_empty() { None } else { Some(s) }
    }
}

/// Normalize Windows `DriverDate` (`M-D-YYYY` or `MM/DD/YYYY`) to `YYYY-MM-DD`.
fn normalize_driver_date(raw: &str) -> Option<String> {
    let parts: Vec<&str> = raw.trim().split(['-', '/']).collect();
    if parts.len() != 3 {
        return None;
    }
    if parts[0].len() == 4 {
        let y: u32 = parts[0].parse().ok()?;
        let m: u32 = parts[1].parse().ok()?;
        let d: u32 = parts[2].parse().ok()?;
        return Some(format!("{y:04}-{m:02}-{d:02}"));
    }
    let m: u32 = parts[0].parse().ok()?;
    let d: u32 = parts[1].parse().ok()?;
    let y: u32 = parts[2].parse().ok()?;
    if y < 1900 || m == 0 || m > 12 || d == 0 || d > 31 {
        return None;
    }
    Some(format!("{y:04}-{m:02}-{d:02}"))
}

fn setupdi_prop_bytes(
    set: HANDLE,
    info: &SpDevInfoData,
    prop: u32,
    buf: &mut Vec<u8>,
) -> Option<usize> {
    let mut reg_type = 0u32;
    let mut req = 0u32;
    if buf.is_empty() {
        buf.resize(512, 0);
    }
    loop {
        let ok = unsafe {
            SetupDiGetDeviceRegistryPropertyW(
                set,
                info,
                prop,
                &mut reg_type,
                buf.as_mut_ptr(),
                buf.len() as u32,
                &mut req,
            )
        };
        if ok != 0 {
            return Some((req as usize).min(buf.len()));
        }
        let err = unsafe { GetLastError() };
        if err == ERROR_INSUFFICIENT_BUFFER && req > 0 && req <= 131_072 {
            buf.resize(req as usize, 0);
            continue;
        }
        return None;
    }
}

fn enumerate_installed_drivers() -> Vec<InstalledDriver> {
    let set = unsafe {
        SetupDiGetClassDevsW(
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null_mut(),
            DIGCF_PRESENT | DIGCF_ALLCLASSES,
        )
    };
    if set == INVALID_HANDLE_VALUE || set.is_null() {
        return Vec::new();
    }

    let mut out = Vec::new();
    let mut idx = 0u32;
    let mut id_buf = vec![0u16; 512];
    let mut prop_buf = vec![0u8; 2048];

    loop {
        let mut info = SpDevInfoData {
            cb_size: std::mem::size_of::<SpDevInfoData>() as u32,
            class_guid: [0; 16],
            dev_inst: 0,
            reserved: 0,
        };
        if unsafe { SetupDiEnumDeviceInfo(set, idx, &mut info) } == 0 {
            break;
        }
        idx += 1;

        let mut ids = Vec::new();
        let mut req_chars = 0u32;
        if unsafe {
            SetupDiGetDeviceInstanceIdW(
                set,
                &info,
                id_buf.as_mut_ptr(),
                id_buf.len() as u32,
                &mut req_chars,
            )
        } != 0
        {
            let end = id_buf.iter().position(|&w| w == 0).unwrap_or(id_buf.len());
            if end > 0 {
                ids.push(String::from_utf16_lossy(&id_buf[..end]).to_ascii_uppercase());
            }
        }

        if let Some(len) = setupdi_prop_bytes(set, &info, SPDRP_HARDWAREID, &mut prop_buf) {
            for s in decode_utf16_multi(&prop_buf[..len]) {
                ids.push(s.to_ascii_uppercase());
            }
        }
        if let Some(len) = setupdi_prop_bytes(set, &info, SPDRP_COMPATIBLEIDS, &mut prop_buf) {
            for s in decode_utf16_multi(&prop_buf[..len]) {
                ids.push(s.to_ascii_uppercase());
            }
        }

        if ids.is_empty() {
            continue;
        }

        let (version, date) =
            if let Some(len) = setupdi_prop_bytes(set, &info, SPDRP_DRIVER, &mut prop_buf) {
                let drv_key = decode_utf16_sz(&prop_buf[..len]);
                let drv_key = drv_key.trim();
                if drv_key.is_empty() {
                    (String::new(), None)
                } else {
                    let class_path =
                        format!(r"SYSTEM\CurrentControlSet\Control\Class\{drv_key}");
                    let ver = reg_read_sz(&class_path, "DriverVersion").unwrap_or_default();
                    let dt = reg_read_sz(&class_path, "DriverDate")
                        .and_then(|d| normalize_driver_date(&d));
                    (ver, dt)
                }
            } else {
                (String::new(), None)
            };

        out.push(InstalledDriver { ids, version, date });
    }

    unsafe {
        SetupDiDestroyDeviceInfoList(set);
    }
    out
}

// ---------------------------------------------------------------------------
// Version, BIOS, and OS build rule matching
// ---------------------------------------------------------------------------

/// Parse dotted numeric version string (leading zeros stripped naturally).
fn parse_version(s: &str) -> Option<Vec<u64>> {
    let trimmed = s.trim();
    if trimmed.is_empty() {
        return None;
    }
    let mut parts = Vec::new();
    for seg in trimmed.split('.') {
        let seg = seg.trim();
        if seg.is_empty() || !seg.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        parts.push(seg.parse::<u64>().ok()?);
    }
    if parts.is_empty() { None } else { Some(parts) }
}

/// Compare two dotted numeric versions, treating missing trailing segments as 0.
pub fn cmp_versions(a: &str, b: &str) -> Option<std::cmp::Ordering> {
    let va = parse_version(a)?;
    let vb = parse_version(b)?;
    let len = va.len().max(vb.len());
    for i in 0..len {
        let pa = *va.get(i).unwrap_or(&0);
        let pb = *vb.get(i).unwrap_or(&0);
        match pa.cmp(&pb) {
            std::cmp::Ordering::Equal => continue,
            ord => return Some(ord),
        }
    }
    Some(std::cmp::Ordering::Equal)
}

/// Evaluate Lenovo version constraint (`13.55.48.647^` => `>=`, `x-` => `<=`, plain => `==`).
pub fn matches_version_rule(installed: &str, rule: &str) -> Option<bool> {
    let r = rule.trim();
    if r.is_empty() {
        return None;
    }
    if let Some(base) = r.strip_suffix('^') {
        Some(cmp_versions(installed, base)?.is_ge())
    } else if let Some(base) = r.strip_suffix('-') {
        Some(cmp_versions(installed, base)?.is_le())
    } else {
        Some(cmp_versions(installed, r)?.is_eq())
    }
}

/// Evaluate Lenovo build rule (`26100^` => `current >= 26100`, `22631` => `current == 22631`).
pub fn matches_build_rule(rule: &str, current_build: u32) -> Option<bool> {
    let r = rule.trim();
    if r.is_empty() {
        return None;
    }
    if let Some(base) = r.strip_suffix('^') {
        let min_b: u32 = base.trim().parse().ok()?;
        Some(current_build >= min_b)
    } else if let Some(base) = r.strip_suffix('-') {
        let max_b: u32 = base.trim().parse().ok()?;
        Some(current_build <= max_b)
    } else {
        let exact_b: u32 = r.parse().ok()?;
        Some(current_build == exact_b)
    }
}

/// Evaluate Lenovo BIOS level pattern (`HYCN54*`, `HYCN53W*`, `HYCN54WW`).
pub fn matches_bios_level(installed: &str, pattern: &str) -> bool {
    let inst = installed.trim().to_ascii_uppercase();
    let pat = pattern.trim().to_ascii_uppercase();
    if inst.is_empty() || pat.is_empty() {
        return false;
    }
    if let Some(prefix) = pat.strip_suffix('*') {
        inst.starts_with(prefix)
    } else {
        inst == pat
    }
}

/// Compare Lenovo BIOS identifiers sharing the same alpha prefix (e.g. `HYCN55WW` vs `HYCN54WW`).
fn cmp_bios_version(installed: &str, target: &str) -> Option<std::cmp::Ordering> {
    fn split_bios(s: &str) -> Option<(String, u32)> {
        let up = s.trim().to_ascii_uppercase();
        let bytes = up.as_bytes();
        let prefix_end = bytes.iter().position(|b| b.is_ascii_digit())?;
        if prefix_end == 0 {
            return None;
        }
        let digit_end = bytes[prefix_end..]
            .iter()
            .position(|b| !b.is_ascii_digit())
            .map(|rel| prefix_end + rel)
            .unwrap_or(bytes.len());
        let prefix = up[..prefix_end].to_string();
        let num = up[prefix_end..digit_end].parse::<u32>().ok()?;
        Some((prefix, num))
    }
    let (ip, inum) = split_bios(installed)?;
    let (tp, tnum) = split_bios(target)?;
    if ip != tp {
        return None;
    }
    Some(inum.cmp(&tnum))
}

// ---------------------------------------------------------------------------
// Minimal XML DOM parser for Lenovo PCD descriptor XMLs
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct XmlNode {
    tag: String,
    attrs: Vec<(String, String)>,
    text: String,
    children: Vec<XmlNode>,
}

impl XmlNode {
    fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    fn child(&self, tag: &str) -> Option<&XmlNode> {
        self.children.iter().find(|c| c.tag.eq_ignore_ascii_case(tag))
    }

    fn children_by_tag<'a>(&'a self, tag: &'a str) -> impl Iterator<Item = &'a XmlNode> {
        self.children.iter().filter(move |c| c.tag.eq_ignore_ascii_case(tag))
    }

    fn child_text(&self, tag: &str) -> Option<String> {
        let t = self.child(tag)?.text.trim();
        if t.is_empty() { None } else { Some(t.to_string()) }
    }
}

fn unescape_xml(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
}

fn parse_attrs(raw: &str) -> Vec<(String, String)> {
    let mut attrs = Vec::new();
    let bytes = raw.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let k_start = i;
        while i < bytes.len() && !bytes[i].is_ascii_whitespace() && bytes[i] != b'=' {
            i += 1;
        }
        if i == k_start {
            break;
        }
        let key = raw[k_start..i].to_string();
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] != b'=' {
            continue;
        }
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let quote = bytes[i];
        if quote == b'"' || quote == b'\'' {
            i += 1;
            let v_start = i;
            while i < bytes.len() && bytes[i] != quote {
                i += 1;
            }
            let val = unescape_xml(&raw[v_start..i]);
            if i < bytes.len() {
                i += 1;
            }
            attrs.push((key, val));
        } else {
            let v_start = i;
            while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            attrs.push((key, unescape_xml(&raw[v_start..i])));
        }
    }
    attrs
}

fn strip_signature_block(xml: &str) -> String {
    if let Some(start) = xml.find("<Signature") {
        if let Some(end_rel) = xml[start..].find("</Signature>") {
            let end = start + end_rel + "</Signature>".len();
            let mut out = String::with_capacity(xml.len() - (end - start));
            out.push_str(&xml[..start]);
            out.push_str(&xml[end..]);
            return out;
        }
    }
    xml.to_string()
}

fn parse_xml_nodes(src: &str) -> Vec<XmlNode> {
    let mut nodes = Vec::new();
    let mut pos = 0usize;
    let s = src.trim_start_matches('\u{feff}');
    while pos < s.len() {
        let rest = &s[pos..];
        let Some(lt_rel) = rest.find('<') else { break };
        let lt = pos + lt_rel;
        if s[lt..].starts_with("<?") {
            let Some(end) = s[lt..].find("?>") else { break };
            pos = lt + end + 2;
            continue;
        }
        if s[lt..].starts_with("<!--") {
            let Some(end) = s[lt..].find("-->") else { break };
            pos = lt + end + 3;
            continue;
        }
        if s[lt..].starts_with("</") {
            break;
        }
        let Some((node, next_pos)) = parse_single_element(s, lt) else {
            break;
        };
        nodes.push(node);
        pos = next_pos;
    }
    nodes
}

fn parse_single_element(s: &str, start: usize) -> Option<(XmlNode, usize)> {
    debug_assert!(s.as_bytes().get(start) == Some(&b'<'));
    let after_lt = start + 1;
    let gt_rel = s[after_lt..].find('>')?;
    let raw_head = &s[after_lt..after_lt + gt_rel];
    let self_closing = raw_head.trim_end().ends_with('/');
    let head = if self_closing {
        raw_head.trim_end().strip_suffix('/')?.trim()
    } else {
        raw_head.trim()
    };
    let name_end = head
        .find(|c: char| c.is_ascii_whitespace())
        .unwrap_or(head.len());
    let tag = head[..name_end].to_string();
    let attrs = parse_attrs(&head[name_end..]);
    let mut pos = after_lt + gt_rel + 1;

    if self_closing {
        return Some((
            XmlNode {
                tag,
                attrs,
                text: String::new(),
                children: Vec::new(),
            },
            pos,
        ));
    }

    let mut text = String::new();
    let mut children = Vec::new();
    let close_tag = format!("</{tag}>");

    while pos < s.len() {
        if s[pos..].starts_with(&close_tag) {
            pos += close_tag.len();
            return Some((
                XmlNode {
                    tag,
                    attrs,
                    text,
                    children,
                },
                pos,
            ));
        }
        if s[pos..].starts_with("<![CDATA[") {
            let cstart = pos + 9;
            let cend_rel = s[cstart..].find("]]>")?;
            text.push_str(&s[cstart..cstart + cend_rel]);
            pos = cstart + cend_rel + 3;
            continue;
        }
        if s[pos..].starts_with("<!--") {
            let cend_rel = s[pos..].find("-->")?;
            pos += cend_rel + 3;
            continue;
        }
        if s[pos..].starts_with('<') {
            if s[pos..].starts_with("</") {
                // Mismatched close tag; stop cleanly.
                let end_gt = s[pos..].find('>')?;
                pos += end_gt + 1;
                break;
            }
            let (child, next_pos) = parse_single_element(s, pos)?;
            children.push(child);
            pos = next_pos;
            continue;
        }
        let next_lt = s[pos..].find('<').map(|r| pos + r).unwrap_or(s.len());
        text.push_str(&unescape_xml(&s[pos..next_lt]));
        pos = next_lt;
    }

    Some((
        XmlNode {
            tag,
            attrs,
            text,
            children,
        },
        pos,
    ))
}

// ---------------------------------------------------------------------------
// Rule evaluation engine for <DetectInstall> and <Dependencies>
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Tri {
    True,
    False,
    Unknown,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum FailKind {
    None,
    OsMismatch,
    OsBuild,
    BiosPrereq,
    DriverPrereq,
}

struct SysContext<'a> {
    drivers: &'a [InstalledDriver],
    bios_version: &'a str,
    os_build: u32,
    is_win11: bool,
    cpu_bits: u32,
}

#[derive(Default)]
struct EvalDetails {
    installed_version: Option<String>,
    matched_rule_version: Option<String>,
    fail_kind: FailKind,
    fail_detail: Option<String>,
}

impl Default for FailKind {
    fn default() -> Self {
        Self::None
    }
}

fn eval_and(results: impl Iterator<Item = Tri>) -> Tri {
    let mut has_unknown = false;
    for r in results {
        match r {
            Tri::False => return Tri::False,
            Tri::Unknown => has_unknown = true,
            Tri::True => {}
        }
    }
    if has_unknown { Tri::Unknown } else { Tri::True }
}

fn eval_or(results: impl Iterator<Item = Tri>) -> Tri {
    let mut has_unknown = false;
    for r in results {
        match r {
            Tri::True => return Tri::True,
            Tri::Unknown => has_unknown = true,
            Tri::False => {}
        }
    }
    if has_unknown { Tri::Unknown } else { Tri::False }
}

fn eval_driver_node(node: &XmlNode, ctx: &SysContext, details: &mut EvalDetails) -> Tri {
    let hwids: Vec<&str> = node
        .children_by_tag("HardwareID")
        .map(|n| n.text.trim())
        .filter(|s| !s.is_empty())
        .collect();
    if hwids.is_empty() {
        return Tri::Unknown;
    }

    let ver_rule = node.child_text("Version");
    let date_rule = node.child_text("Date");
    let clean_ver = ver_rule
        .as_deref()
        .map(|v| v.trim_end_matches(['^', '-']).trim().to_string());

    let matched: Vec<&InstalledDriver> = ctx
        .drivers
        .iter()
        .filter(|d| hwids.iter().any(|h| d.matches_hwid(h)))
        .collect();

    if matched.is_empty() {
        return Tri::False;
    }

    if details.matched_rule_version.is_none() {
        details.matched_rule_version = clean_ver.clone();
    }

    // Track oldest failing version if any, else newest installed version.
    let mut all_ok = true;
    let mut any_unknown = false;
    let mut best_ver: Option<&str> = None;
    let mut oldest_fail: Option<&str> = None;

    for dev in matched {
        if !dev.version.is_empty() {
            best_ver = match best_ver {
                None => Some(dev.version.as_str()),
                Some(prev) => match cmp_versions(&dev.version, prev) {
                    Some(std::cmp::Ordering::Greater) => Some(dev.version.as_str()),
                    _ => Some(prev),
                },
            };
        }

        let dev_ok = if let Some(vr) = ver_rule.as_deref() {
            if dev.version.is_empty() {
                Some(false)
            } else {
                matches_version_rule(&dev.version, vr)
            }
        } else if let Some(dr) = date_rule.as_deref() {
            match &dev.date {
                Some(installed_dt) => Some(installed_dt.as_str() >= dr.trim()),
                None => None,
            }
        } else {
            Some(true)
        };

        match dev_ok {
            Some(true) => {}
            Some(false) => {
                all_ok = false;
                if !dev.version.is_empty() {
                    oldest_fail = match oldest_fail {
                        None => Some(dev.version.as_str()),
                        Some(prev) => match cmp_versions(&dev.version, prev) {
                            Some(std::cmp::Ordering::Less) => Some(dev.version.as_str()),
                            _ => Some(prev),
                        },
                    };
                }
            }
            None => any_unknown = true,
        }
    }

    if all_ok && !any_unknown {
        if let Some(v) = best_ver {
            details.installed_version = Some(v.to_string());
        }
        Tri::True
    } else if !all_ok {
        if let Some(v) = oldest_fail.or(best_ver) {
            details.installed_version = Some(v.to_string());
        }
        Tri::False
    } else {
        Tri::Unknown
    }
}

fn eval_rule_node(node: &XmlNode, ctx: &SysContext, details: &mut EvalDetails) -> Tri {
    match node.tag.as_str() {
        "And" | "DetectInstall" | "Dependencies" => {
            let kids: Vec<Tri> = node
                .children
                .iter()
                .map(|c| eval_rule_node(c, ctx, details))
                .collect();
            eval_and(kids.into_iter())
        }
        "Or" => {
            let kids: Vec<Tri> = node
                .children
                .iter()
                .map(|c| eval_rule_node(c, ctx, details))
                .collect();
            eval_or(kids.into_iter())
        }
        "Not" => {
            if node.children.is_empty() {
                return Tri::Unknown;
            }
            match eval_rule_node(&node.children[0], ctx, details) {
                Tri::True => Tri::False,
                Tri::False => Tri::True,
                Tri::Unknown => Tri::Unknown,
            }
        }
        "_Driver" => {
            let r = eval_driver_node(node, ctx, details);
            if r == Tri::False && details.fail_kind == FailKind::None {
                details.fail_kind = FailKind::DriverPrereq;
                if let Some(vr) = node.child_text("Version") {
                    details.fail_detail = Some(format!("前置驱动要求版本 {vr}"));
                }
            }
            r
        }
        "_PnPID" => {
            let hwid = node.text.trim();
            if hwid.is_empty() {
                return Tri::Unknown;
            }
            if ctx.drivers.iter().any(|d| d.matches_hwid(hwid)) {
                Tri::True
            } else {
                Tri::False
            }
        }
        "_Bios" => {
            let levels: Vec<&str> = node
                .children_by_tag("Level")
                .map(|n| n.text.trim())
                .filter(|s| !s.is_empty())
                .collect();
            if levels.is_empty() || ctx.bios_version.is_empty() {
                return Tri::Unknown;
            }
            if levels.iter().any(|l| matches_bios_level(ctx.bios_version, l)) {
                Tri::True
            } else {
                if details.fail_kind == FailKind::None {
                    details.fail_kind = FailKind::BiosPrereq;
                    details.fail_detail = Some(format!(
                        "当前 BIOS 版本（{}）不在该包的前置适用范围内",
                        ctx.bios_version
                    ));
                }
                Tri::False
            }
        }
        "_OS" => {
            let os_list: Vec<String> = node
                .children_by_tag("OS")
                .map(|n| n.text.trim().to_ascii_uppercase())
                .collect();
            if os_list.is_empty() {
                return Tri::Unknown;
            }
            let target = if ctx.is_win11 { "WIN11" } else { "WIN10" };
            if os_list.iter().any(|o| o.starts_with(target)) {
                Tri::True
            } else {
                if details.fail_kind == FailKind::None {
                    details.fail_kind = FailKind::OsMismatch;
                    details.fail_detail = Some(format!("不适用于当前操作系统（{target}）"));
                }
                Tri::False
            }
        }
        "_WindowsBuildVersion" => {
            let Some(ver) = node.child_text("Version") else {
                return Tri::Unknown;
            };
            match matches_build_rule(&ver, ctx.os_build) {
                Some(true) => Tri::True,
                Some(false) => {
                    if details.fail_kind == FailKind::None {
                        details.fail_kind = FailKind::OsBuild;
                        details.fail_detail = Some(format!(
                            "Windows Build 不匹配（要求 {ver}，当前 {}）",
                            ctx.os_build
                        ));
                    }
                    Tri::False
                }
                None => Tri::Unknown,
            }
        }
        "_CPUAddressWidth" => {
            let Some(w) = node.child_text("AddressWidth").and_then(|s| s.parse::<u32>().ok())
            else {
                return Tri::Unknown;
            };
            if w == ctx.cpu_bits { Tri::True } else { Tri::False }
        }
        _ => Tri::Unknown,
    }
}

/// Returns `Some(true)` if the package declares `_PnPID` dependencies and at least one
/// matching device is present; `Some(false)` if `_PnPID` dependencies exist and NONE match;
/// `None` if no `_PnPID` rule appears in `<Dependencies>`.
fn check_pnp_presence(dep_node: &XmlNode, drivers: &[InstalledDriver]) -> Option<bool> {
    fn collect(node: &XmlNode, out: &mut Vec<String>) {
        if node.tag == "_PnPID" {
            let t = node.text.trim();
            if !t.is_empty() {
                out.push(t.to_string());
            }
        } else {
            for c in &node.children {
                collect(c, out);
            }
        }
    }
    let mut hwids = Vec::new();
    collect(dep_node, &mut hwids);
    if hwids.is_empty() {
        return None;
    }
    Some(
        hwids
            .iter()
            .any(|h| drivers.iter().any(|d| d.matches_hwid(h))),
    )
}

fn eval_package_status(
    pkg_node: &XmlNode,
    pkg_version: &str,
    is_bios: bool,
    is_hidden: bool,
    has_installer: bool,
    used_fallback: bool,
    ctx: &SysContext,
) -> (RuleStatus, Option<String>, Option<String>, Option<String>) {
    if is_hidden || !has_installer {
        return (
            RuleStatus::ReadOnlyUnknown,
            None,
            None,
            Some("隐藏包或缺少安装元数据，仅只读展示不可安装".into()),
        );
    }

    let detect_node = pkg_node.child("DetectInstall");
    let dep_node = pkg_node.child("Dependencies");

    // 1. Hardware presence check first (absent SKU devices like dGPU / fingerprint reader).
    if let Some(dep) = dep_node {
        if matches!(check_pnp_presence(dep, ctx.drivers), Some(false)) {
            return (
                RuleStatus::NotApplicable,
                None,
                None,
                Some("本机未检测到对应硬件设备".into()),
            );
        }
    }

    // 2. Check <DetectInstall> BEFORE <Dependencies> BIOS/driver prereqs so an already-installed
    //    BIOS (e.g. HYCN54WW whose Dependencies list only HYCN30..HYCN53) reports UpToDate.
    let mut detect_details = EvalDetails::default();
    if let Some(det) = detect_node {
        let detect_res = eval_rule_node(det, ctx, &mut detect_details);
        let inst_ver = if is_bios && !ctx.bios_version.is_empty() {
            Some(ctx.bios_version.to_string())
        } else {
            detect_details.installed_version.clone()
        };
        let matched_rule = detect_details.matched_rule_version.clone();

        if detect_res == Tri::True {
            let note = if is_bios {
                Some("本机已安装该 BIOS 版本".into())
            } else {
                Some("已安装相同或更新版本".into())
            };
            return (RuleStatus::UpToDate, inst_ver, matched_rule, note);
        }

        if is_bios && !ctx.bios_version.is_empty() {
            if let Some(ord) = cmp_bios_version(ctx.bios_version, pkg_version) {
                if ord.is_ge() {
                    return (
                        RuleStatus::UpToDate,
                        Some(ctx.bios_version.to_string()),
                        None,
                        Some("本机已安装更新或相同版本 BIOS".into()),
                    );
                }
            }
        }

        if detect_res == Tri::Unknown {
            return (
                RuleStatus::ReadOnlyUnknown,
                inst_ver,
                matched_rule,
                Some("包含暂不支持的检测规则，仅只读展示".into()),
            );
        }
    } else if is_bios && !ctx.bios_version.is_empty() {
        if let Some(ord) = cmp_bios_version(ctx.bios_version, pkg_version) {
            if ord.is_ge() {
                return (
                    RuleStatus::UpToDate,
                    Some(ctx.bios_version.to_string()),
                    None,
                    Some("本机已安装更新或相同版本 BIOS".into()),
                );
            }
        }
    }

    let inst_ver = if is_bios && !ctx.bios_version.is_empty() {
        Some(ctx.bios_version.to_string())
    } else {
        detect_details.installed_version.clone()
    };
    let matched_rule = detect_details.matched_rule_version.clone();

    // 3. Check <Dependencies> for OS / build / BIOS / prerequisite driver rules.
    if let Some(dep) = dep_node {
        let mut dep_details = EvalDetails::default();
        let dep_res = eval_rule_node(dep, ctx, &mut dep_details);
        match dep_res {
            Tri::False => {
                let status = match dep_details.fail_kind {
                    FailKind::OsMismatch => RuleStatus::NotApplicable,
                    _ => RuleStatus::PrereqMismatch,
                };
                return (
                    status,
                    inst_ver,
                    matched_rule,
                    dep_details
                        .fail_detail
                        .or_else(|| Some("不满足前置依赖条件".into())),
                );
            }
            Tri::Unknown => {
                return (
                    RuleStatus::ReadOnlyUnknown,
                    inst_ver,
                    matched_rule,
                    Some("包含暂不支持的适用性规则，仅只读展示".into()),
                );
            }
            Tri::True => {}
        }
    }

    // 4. Win10 fallback notice.
    if used_fallback {
        return (
            RuleStatus::PrereqMismatch,
            inst_ver,
            matched_rule,
            Some("Win10 目录为空，当前条目来自 Win11 兼容回退，仅支持单独确认安装".into()),
        );
    }

    let notice = if is_bios {
        Some("BIOS 固件更新：需单独强确认，刷写期间请保持外接电源且切勿断电".into())
    } else if inst_ver.is_none() {
        Some("本机设备尚未安装该驱动".into())
    } else {
        None
    };

    (RuleStatus::UpdateAvailable, inst_ver, matched_rule, notice)
}

// ---------------------------------------------------------------------------
// Networking & machine metadata helpers
// ---------------------------------------------------------------------------

fn curl_text(url: &str, timeout_secs: u32) -> Result<String, String> {
    let out = Command::new("curl.exe")
        .args([
            "-s",
            "-L",
            "--fail",
            "-A",
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36",
            "--connect-timeout",
            "6",
            "--max-time",
            &timeout_secs.to_string(),
            url,
        ])
        .creation_flags(0x0800_0000)
        .output()
        .map_err(|e| format!("无法启动 curl.exe: {e}"))?;
    if !out.status.success() {
        let reason = match out.status.code() {
            Some(6) => "无法解析域名（请检查 DNS 或网络连接）",
            Some(7) => "无法连接到服务器",
            Some(22) => "服务器返回 404/拒绝访问（未找到该机型目录）",
            Some(28) => "请求超时",
            Some(35) | Some(60) => "TLS/SSL 握手失败",
            Some(_) => "网络请求异常",
            None => "请求被中断",
        };
        return Err(format!("拉取驱动目录失败：{reason}（{url}）"));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Read current Windows build number from registry (read-only).
pub fn current_windows_build() -> u32 {
    if let Some(s) = reg_read_sz(
        r"SOFTWARE\Microsoft\Windows NT\CurrentVersion",
        "CurrentBuildNumber",
    ) {
        if let Ok(n) = s.parse::<u32>() {
            if n >= 10000 {
                return n;
            }
        }
    }
    22631
}

/// Read exact Lenovo Machine Type Model directly from SMBIOS registry.
fn read_bios_product_name() -> Option<String> {
    reg_read_sz(r"HARDWARE\DESCRIPTION\System\BIOS", "SystemProductName")
}

/// Read BIOS version string directly from SMBIOS registry when `hwinfo` isn't ready yet.
fn read_bios_version() -> Option<String> {
    reg_read_sz(r"HARDWARE\DESCRIPTION\System\BIOS", "BIOSVersion")
}

fn is_lenovo_mtm_prefix(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() >= 4
        && b[0].is_ascii_digit()
        && b[1..4].iter().all(|c| c.is_ascii_alphanumeric())
}

/// Extract 4-char Machine Type Model prefix (e.g. `21CX` from
/// `ThinkBook 14 G4+ IAP (21CX000ACD)` or `21CX000ACD`).
pub fn extract_mtm(machine_model: &str) -> String {
    if let (Some(l), Some(r)) = (machine_model.rfind('('), machine_model.rfind(')')) {
        if r > l + 1 {
            let inner: String = machine_model[l + 1..r]
                .chars()
                .filter(|c| c.is_ascii_alphanumeric())
                .collect();
            if is_lenovo_mtm_prefix(&inner) {
                return inner[..4].to_ascii_uppercase();
            }
        }
    }
    for tok in machine_model.split(|c: char| !c.is_ascii_alphanumeric()) {
        if is_lenovo_mtm_prefix(tok) {
            return tok[..4].to_ascii_uppercase();
        }
    }
    if let Some(bios_model) = read_bios_product_name() {
        let cleaned: String = bios_model
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .collect();
        if cleaned.len() >= 4 {
            return cleaned[..4].to_ascii_uppercase();
        }
    }
    "21CX".to_string()
}

/// Parse `<package><location>...</location><category>...</category></package>` from catalog XML.
fn parse_catalog_items(xml: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let cleaned = strip_signature_block(xml);
    for root in parse_xml_nodes(&cleaned) {
        if !root.tag.eq_ignore_ascii_case("packages") {
            continue;
        }
        for pkg in root.children_by_tag("package") {
            let Some(loc) = pkg.child_text("location") else {
                continue;
            };
            let cat = pkg
                .child_text("category")
                .unwrap_or_else(|| "驱动与固件".into());
            out.push((loc, cat));
        }
    }
    out
}

fn friendly_category(raw: &str) -> String {
    let lo = raw.to_ascii_lowercase();
    if lo.contains("bios") {
        "BIOS / UEFI".into()
    } else if lo.contains("audio") {
        "音频".into()
    } else if lo.contains("display") || lo.contains("graphics") {
        "显卡".into()
    } else if lo.contains("wireless") {
        "无线网卡".into()
    } else if lo.contains("bluetooth") {
        "蓝牙".into()
    } else if lo.contains("ethernet") || lo.contains("lan") {
        "有线网卡".into()
    } else if lo.contains("camera") || lo.contains("card reader") {
        "摄像头/读卡器".into()
    } else if lo.contains("fingerprint") {
        "指纹识别".into()
    } else if lo.contains("mouse") || lo.contains("keyboard") || lo.contains("pen") {
        "输入与热键".into()
    } else if lo.contains("chipset") || lo.contains("motherboard") {
        "主板与芯片组".into()
    } else if lo.contains("software") || lo.contains("utilities") {
        "系统工具".into()
    } else {
        raw.to_string()
    }
}


fn parse_descriptor_entry(
    loc: &str,
    catalog_category: &str,
    desc_xml: &str,
    used_fallback: bool,
    ctx: &SysContext,
) -> Option<CatalogEntry> {
    let cleaned = strip_signature_block(desc_xml);
    let root = parse_xml_nodes(&cleaned)
        .into_iter()
        .find(|n| n.tag.eq_ignore_ascii_case("Package"))?;

    let id = root
        .attr("id")
        .map(|s| s.to_string())
        .or_else(|| {
            loc.rsplit('/')
                .next()
                .map(|s| s.trim_end_matches(".xml").to_string())
        })
        .unwrap_or_else(|| "unknown".into());
    let title = root
        .child("Title")
        .and_then(|t| t.child_text("Desc").or_else(|| {
            let txt = t.text.trim();
            if txt.is_empty() { None } else { Some(txt.to_string()) }
        }))
        .unwrap_or_else(|| id.clone());
    let pkg_version = root.attr("version").unwrap_or("—").trim().to_string();
    let release_date = root.child_text("ReleaseDate").unwrap_or_else(|| "—".into());
    let category = friendly_category(catalog_category);

    let is_bios = catalog_category.to_ascii_lowercase().contains("bios")
        || title.to_ascii_lowercase().contains("bios");
    let is_hidden = root
        .attr("hide")
        .map(|v| v.eq_ignore_ascii_case("true") || v == "1")
        .unwrap_or(false)
        || root
            .child_text("Hide")
            .map(|v| v.eq_ignore_ascii_case("true"))
            .unwrap_or(false);

    let base_dir = loc.rsplit_once('/').map(|(d, _)| d).unwrap_or("");
    let file_node = root
        .child("Files")
        .and_then(|f| f.child("Installer"))
        .and_then(|i| i.child("File"));
    let installer_name = file_node.and_then(|f| f.child_text("Name")).filter(|n| {
        let lo = n.to_ascii_lowercase();
        lo.ends_with(".exe") || lo.ends_with(".msi")
    });
    let installer_url = installer_name.map(|n| format!("{base_dir}/{n}"));
    let installer_sha256 = file_node
        .and_then(|f| f.child_text("CRC"))
        .filter(|c| c.len() == 64 && c.chars().all(|ch| ch.is_ascii_hexdigit()));
    let installer_size_bytes = file_node
        .and_then(|f| f.child_text("Size"))
        .and_then(|s| s.parse::<u64>().ok());

    let (status, installed_version, matched_rule_ver, notice) = eval_package_status(
        &root,
        &pkg_version,
        is_bios,
        is_hidden,
        installer_url.is_some(),
        used_fallback,
        ctx,
    );

    // For multi-vendor packages (e.g. "23.32.2.558/6001.15.123.306/23.70.2.3"), prefer the
    // specific target version matched to the user's installed hardware when available.
    let display_version = matched_rule_ver.unwrap_or(pkg_version);

    Some(CatalogEntry {
        id,
        title,
        category,
        version: display_version,
        installed_version,
        release_date,
        is_bios,
        is_hidden,
        installer_url,
        installer_sha256,
        installer_size_bytes,
        status,
        notice,
    })
}

/// Read-only scan of Lenovo public catalog for this machine's MTM & Windows version,
/// compared against all currently installed PnP drivers and BIOS version.
pub fn scan_catalog() -> Result<CatalogScanResult, String> {
    let hw = crate::hwinfo::hw();
    let mtm = extract_mtm(&hw.machine);
    let build = current_windows_build();
    let is_win11 = build >= 22000;
    let bios_installed = {
        let b = hw.bios.trim();
        if !b.is_empty() {
            b.to_string()
        } else {
            read_bios_version().unwrap_or_default()
        }
    };
    let cpu_bits = if cfg!(target_pointer_width = "64") {
        64
    } else {
        32
    };

    let (os_tag, catalog_xml, used_fallback) = if is_win11 {
        let url = format!("https://download.lenovo.com/catalog/{mtm}_Win11.xml");
        let xml = curl_text(&url, 15).map_err(|e| sanitize_catalog_error(&e))?;
        ("Win11".to_string(), xml, false)
    } else {
        let u10 = format!("https://download.lenovo.com/catalog/{mtm}_Win10.xml");
        match curl_text(&u10, 12) {
            Ok(xml) if xml.contains("<location>") => ("Win10".to_string(), xml, false),
            _ => {
                let u11 = format!("https://download.lenovo.com/catalog/{mtm}_Win11.xml");
                let xml = curl_text(&u11, 15).map_err(|e| sanitize_catalog_error(&e))?;
                ("Win11 (兼容回退)".to_string(), xml, true)
            }
        }
    };

    let items = parse_catalog_items(&catalog_xml);
    if items.is_empty() {
        return Err(format!("Lenovo 公共目录（{mtm}_{os_tag}）未返回任何更新包条目"));
    }

    // Enumerate installed PnP drivers natively via SetupAPI (<15ms).
    let installed_drivers = enumerate_installed_drivers();
    let ctx = SysContext {
        drivers: &installed_drivers,
        bios_version: &bios_installed,
        os_build: build,
        is_win11,
        cpu_bits,
    };

    // Fetch descriptors concurrently in small batches so scanning stays fast.
    let mut entries = Vec::new();
    let items_slice: Vec<(String, String)> = items.into_iter().take(40).collect();
    for chunk in items_slice.chunks(6) {
        let fetched: Vec<(String, String, Option<String>)> = std::thread::scope(|s| {
            let handles: Vec<_> = chunk
                .iter()
                .map(|(loc, cat)| {
                    s.spawn(move || {
                        let xml = curl_text(loc, 10).ok();
                        (loc.clone(), cat.clone(), xml)
                    })
                })
                .collect();
            handles
                .into_iter()
                .filter_map(|h| h.join().ok())
                .collect()
        });
        for (loc, cat, xml_opt) in fetched {
            let Some(desc_xml) = xml_opt else { continue };
            if let Some(entry) = parse_descriptor_entry(&loc, &cat, &desc_xml, used_fallback, &ctx)
            {
                entries.push(entry);
            }
        }
    }

    // Sort so actionable updates appear first, then prereq mismatches, read-only, up-to-date, absent.
    entries.sort_by_key(|e| match e.status {
        RuleStatus::UpdateAvailable => 0,
        RuleStatus::PrereqMismatch => 1,
        RuleStatus::ReadOnlyUnknown => 2,
        RuleStatus::UpToDate => 3,
        RuleStatus::NotApplicable => 4,
    });

    Ok(CatalogScanResult {
        mtm,
        os_tag,
        os_build: build,
        used_win11_fallback: used_fallback,
        entries,
    })
}

#[link(name = "bcrypt")]
extern "system" {
    fn BCryptOpenAlgorithmProvider(
        ph_algorithm: *mut *mut c_void,
        psz_alg_id: *const u16,
        psz_implementation: *const u16,
        dw_flags: u32,
    ) -> i32;
    fn BCryptCloseAlgorithmProvider(h_algorithm: *mut c_void, dw_flags: u32) -> i32;
    fn BCryptGetProperty(
        h_object: *mut c_void,
        psz_property: *const u16,
        pb_output: *mut u8,
        cb_output: u32,
        pcb_result: *mut u32,
        dw_flags: u32,
    ) -> i32;
    fn BCryptCreateHash(
        h_algorithm: *mut c_void,
        ph_hash: *mut *mut c_void,
        pb_hash_object: *mut u8,
        cb_hash_object: u32,
        pb_secret: *const u8,
        cb_secret: u32,
        dw_flags: u32,
    ) -> i32;
    fn BCryptHashData(
        h_hash: *mut c_void,
        pb_input: *const u8,
        cb_input: u32,
        dw_flags: u32,
    ) -> i32;
    fn BCryptFinishHash(
        h_hash: *mut c_void,
        pb_output: *mut u8,
        cb_output: u32,
        dw_flags: u32,
    ) -> i32;
    fn BCryptDestroyHash(h_hash: *mut c_void) -> i32;
}

#[repr(C)]
struct Guid {
    data1: u32,
    data2: u16,
    data3: u16,
    data4: [u8; 8],
}

#[repr(C)]
struct WintrustFileInfo {
    cb_struct: u32,
    pcwsz_file_path: *const u16,
    h_file: HANDLE,
    pg_known_subject: *const Guid,
}

#[repr(C)]
struct WintrustData {
    cb_struct: u32,
    p_policy_callback_data: *mut c_void,
    p_sip_client_data: *mut c_void,
    dw_ui_choice: u32,
    fdw_revocation_checks: u32,
    dw_union_choice: u32,
    p_file: *mut WintrustFileInfo,
    dw_state_action: u32,
    h_wvt_state_data: HANDLE,
    pwsz_url_reference: *mut u16,
    dw_prov_flags: u32,
    dw_ui_context: u32,
    p_signature_settings: *mut c_void,
}

#[link(name = "wintrust")]
extern "system" {
    fn WinVerifyTrust(hwnd: *mut c_void, pg_action_id: *const Guid, p_wvt_data: *mut c_void) -> i32;
}

/// Stream-hash a local file using native Windows CNG (`bcrypt.dll`) SHA-256.
fn sha256_file_hex(path: &std::path::Path) -> Result<String, String> {
    use std::io::Read;

    struct AlgGuard(*mut c_void);
    impl Drop for AlgGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { let _ = BCryptCloseAlgorithmProvider(self.0, 0); }
            }
        }
    }
    struct HashGuard(*mut c_void);
    impl Drop for HashGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { let _ = BCryptDestroyHash(self.0); }
            }
        }
    }

    let mut alg_ptr: *mut c_void = std::ptr::null_mut();
    let alg_name = wide("SHA256");
    let st = unsafe {
        BCryptOpenAlgorithmProvider(&mut alg_ptr, alg_name.as_ptr(), std::ptr::null(), 0)
    };
    if st != 0 {
        return Err(format!("CNG SHA256 初始化失败 (0x{:08X})", st as u32));
    }
    let _alg = AlgGuard(alg_ptr);

    let prop_name = wide("ObjectLength");
    let mut obj_len: u32 = 0;
    let mut cb_out: u32 = 0;
    let st = unsafe {
        BCryptGetProperty(
            alg_ptr,
            prop_name.as_ptr(),
            (&mut obj_len as *mut u32).cast::<u8>(),
            std::mem::size_of::<u32>() as u32,
            &mut cb_out,
            0,
        )
    };
    if st != 0 || obj_len == 0 {
        return Err(format!("CNG ObjectLength 查询失败 (0x{:08X})", st as u32));
    }

    let mut hash_obj = vec![0u8; obj_len as usize];
    let mut hash_ptr: *mut c_void = std::ptr::null_mut();
    let st = unsafe {
        BCryptCreateHash(
            alg_ptr,
            &mut hash_ptr,
            hash_obj.as_mut_ptr(),
            obj_len,
            std::ptr::null(),
            0,
            0,
        )
    };
    if st != 0 {
        return Err(format!("CNG 创建哈希上下文失败 (0x{:08X})", st as u32));
    }
    let _hash = HashGuard(hash_ptr);

    let mut file = std::fs::File::open(path).map_err(|e| format!("无法打开待校验文件: {e}"))?;
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf).map_err(|e| format!("读取待校验文件失败: {e}"))?;
        if n == 0 {
            break;
        }
        let st = unsafe { BCryptHashData(hash_ptr, buf.as_ptr(), n as u32, 0) };
        if st != 0 {
            return Err(format!("CNG 计算哈希失败 (0x{:08X})", st as u32));
        }
    }

    let mut digest = [0u8; 32];
    let st = unsafe { BCryptFinishHash(hash_ptr, digest.as_mut_ptr(), digest.len() as u32, 0) };
    if st != 0 {
        return Err(format!("CNG 完成哈希失败 (0x{:08X})", st as u32));
    }
    let mut hex = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{b:02X}");
    }
    Ok(hex)
}

/// Classify WinVerifyTrust failure HRESULTs, explicitly distinguishing
/// invalid/revoked signatures from offline/unreachable CRL/OCSP checks.
fn classify_wintrust_status(code: u32) -> &'static str {
    match code {
        0x800B_0100 => "未包含数字签名",
        0x800B_0101 => "签名证书已过期",
        0x800B_0109 | 0x800B_010A => "签名证书链或根证书不受信任",
        0x800B_010C | 0x8009_2010 => "签名证书已被吊销",
        0x800B_010E | 0x8009_2012 | 0x8009_2013 => {
            "无法核验吊销状态（可能处于离线状态或 CRL/OCSP 服务器不可达）"
        }
        0x800B_0111 => "签名证书被系统明确拒绝信任",
        0x8009_6010 => "文件摘要与签名不匹配",
        _ => "签名无效或不受信任",
    }
}

/// Verify Windows Authenticode signature natively via `wintrust.dll::WinVerifyTrust`
/// with full-chain certificate revocation checking (`WTD_REVOKE_WHOLECHAIN`).
/// Offline / unreachable CRL or OCSP checks fail closed and block installation.
fn verify_authenticode_signature(path: &std::path::Path) -> Result<(), String> {
    const WTD_UI_NONE: u32 = 2;
    const WTD_REVOKE_WHOLECHAIN: u32 = 1;
    const WTD_CHOICE_FILE: u32 = 1;
    const WTD_STATEACTION_VERIFY: u32 = 1;
    const WTD_STATEACTION_CLOSE: u32 = 2;
    const WINTRUST_ACTION_GENERIC_VERIFY_V2: Guid = Guid {
        data1: 0x00AA_C56B,
        data2: 0xCD44,
        data3: 0x11D0,
        data4: [0x8C, 0xC2, 0x00, 0xC0, 0x4F, 0xC2, 0x95, 0xEE],
    };

    let path_w = wide(&path.to_string_lossy());
    let mut file_info = WintrustFileInfo {
        cb_struct: std::mem::size_of::<WintrustFileInfo>() as u32,
        pcwsz_file_path: path_w.as_ptr(),
        h_file: std::ptr::null_mut(),
        pg_known_subject: std::ptr::null(),
    };
    let mut data = WintrustData {
        cb_struct: std::mem::size_of::<WintrustData>() as u32,
        p_policy_callback_data: std::ptr::null_mut(),
        p_sip_client_data: std::ptr::null_mut(),
        dw_ui_choice: WTD_UI_NONE,
        fdw_revocation_checks: WTD_REVOKE_WHOLECHAIN,
        dw_union_choice: WTD_CHOICE_FILE,
        p_file: &mut file_info,
        dw_state_action: WTD_STATEACTION_VERIFY,
        h_wvt_state_data: std::ptr::null_mut(),
        pwsz_url_reference: std::ptr::null_mut(),
        dw_prov_flags: 0,
        dw_ui_context: 0,
        p_signature_settings: std::ptr::null_mut(),
    };

    let status = unsafe {
        WinVerifyTrust(
            INVALID_HANDLE_VALUE,
            &WINTRUST_ACTION_GENERIC_VERIFY_V2,
            (&mut data as *mut WintrustData).cast::<c_void>(),
        )
    };
    // Always release WVT state data before returning.
    data.dw_state_action = WTD_STATEACTION_CLOSE;
    unsafe {
        let _ = WinVerifyTrust(
            INVALID_HANDLE_VALUE,
            &WINTRUST_ACTION_GENERIC_VERIFY_V2,
            (&mut data as *mut WintrustData).cast::<c_void>(),
        );
    }

    if status == 0 {
        return Ok(());
    }
    let code = status as u32;
    let reason = classify_wintrust_status(code);
    Err(format!("{reason} (0x{code:08X})"))
}

/// Download a verified catalog package to `%TEMP%\BarqDrivers\`, check SHA-256
/// (when declared) AND Windows Authenticode digital signature, then launch.
pub fn download_verify_and_launch(entry: &CatalogEntry) -> Result<PathBuf, String> {
    if !entry.can_install_individually() {
        return Err("该条目属于只读/隐藏或缺少安装元数据，拒绝安装".into());
    }
    let url = entry.installer_url.as_deref().ok_or("缺少安装包下载地址")?;
    let file_name = url.rsplit('/').next().unwrap_or("lenovo_pkg.exe");
    let dir = std::env::temp_dir().join("BarqDrivers");
    std::fs::create_dir_all(&dir).map_err(|e| format!("无法创建下载目录: {e}"))?;
    let dest = dir.join(file_name);

    // 1. Download via HTTPS
    let dl = Command::new("curl.exe")
        .args([
            "-s",
            "-L",
            "--fail",
            "--connect-timeout",
            "10",
            "--max-time",
            "180",
            "-o",
            &dest.to_string_lossy(),
            url,
        ])
        .creation_flags(0x0800_0000)
        .output()
        .map_err(|e| format!("下载失败: {e}"))?;
    if !dl.status.success() {
        let _ = std::fs::remove_file(&dest);
        return Err("安装包下载失败".into());
    }

    // 2. Verify SHA-256 natively via Win32 CNG (bcrypt.dll) if declared in Lenovo descriptor XML
    if let Some(expected) = &entry.installer_sha256 {
        let actual = sha256_file_hex(&dest).inspect_err(|_| {
            let _ = std::fs::remove_file(&dest);
        })?;
        if !actual.eq_ignore_ascii_case(expected) {
            let _ = std::fs::remove_file(&dest);
            return Err("安装包 SHA-256 完整性校验失败（已自动删除文件）".into());
        }
    }

    // 3. Mandatory Windows Authenticode digital signature check via wintrust.dll
    if let Err(reason) = verify_authenticode_signature(&dest) {
        let _ = std::fs::remove_file(&dest);
        return Err(format!("安装包数字签名校验未通过（{reason}），已拒绝执行并删除"));
    }

    // 4. Launch verified official installer (interactive so user sees vendor progress)
    Command::new(&dest)
        .spawn()
        .map_err(|e| format!("无法启动安装程序: {e}"))?;
    Ok(dest)
}

#[cfg(test)]
mod tests {
    use super::{
        InstalledDriver, RuleStatus, SysContext, classify_wintrust_status, cmp_versions,
        extract_mtm, matches_bios_level, matches_build_rule, matches_version_rule,
        normalize_driver_date, parse_descriptor_entry, sanitize_catalog_error, sha256_file_hex,
        verify_authenticode_signature,
    };

    #[test]
    fn build_rule_caret_and_exact_semantics() {
        assert_eq!(matches_build_rule("26100^", 26300), Some(true));
        assert_eq!(matches_build_rule("26100^", 26100), Some(true));
        assert_eq!(matches_build_rule("26100^", 22631), Some(false));
        assert_eq!(matches_build_rule("22631", 22631), Some(true));
        assert_eq!(matches_build_rule("22631", 26100), Some(false));
        assert_eq!(extract_mtm("21CX000ACD"), "21CX");
    }

    #[test]
    fn version_comparison_handles_leading_zeros_and_caret() {
        assert_eq!(
            cmp_versions("3.0.0.1457", "03.00.00.1457"),
            Some(std::cmp::Ordering::Equal)
        );
        assert_eq!(
            cmp_versions("24.90.0.3", "23.70.2.3"),
            Some(std::cmp::Ordering::Greater)
        );
        assert_eq!(
            cmp_versions("2.0.5.1", "2.0.6.78"),
            Some(std::cmp::Ordering::Less)
        );
        assert_eq!(matches_version_rule("4.0.5.234", "3.0.3.127^"), Some(true));
        assert_eq!(matches_version_rule("3.0.3.126", "3.0.3.127^"), Some(false));
        assert_eq!(matches_version_rule("3.0.3.127", "3.0.3.127"), Some(true));
        assert_eq!(matches_bios_level("HYCN54WW", "HYCN54*"), true);
        assert_eq!(matches_bios_level("HYCN54WW", "HYCN53W*"), false);
        assert_eq!(normalize_driver_date("9-18-2026").as_deref(), Some("2026-09-18"));
    }

    #[test]
    fn descriptor_uses_package_version_and_detect_install() {
        let xml = r#"<?xml version="1.0" encoding="utf-8"?>
<Package name="EAUD" id="acth010fh8mrx7d0_21cx_11" version="3.0.3.127" hide="False">
  <Title default="EN"><Desc id="EN">Elevoc Audio Driver - 11</Desc></Title>
  <SeverityOverride type="2"><Not><_Driver>
    <HardwareID><![CDATA[SWC\VEN_ELEVOC&AID_0001]]></HardwareID>
    <Version>0.1^</Version>
  </_Driver></Not></SeverityOverride>
  <ReleaseDate>2023-10-07</ReleaseDate>
  <DetectInstall>
    <_Driver>
      <HardwareID><![CDATA[SWC\VEN_ELEVOC&AID_0001]]></HardwareID>
      <Date>2022-09-02</Date>
      <Version>3.0.3.127^</Version>
    </_Driver>
  </DetectInstall>
  <Dependencies>
    <And>
      <_OS><OS>WIN11</OS></_OS>
      <_WindowsBuildVersion><Version>22000^</Version></_WindowsBuildVersion>
      <_Driver>
        <HardwareID><![CDATA[VEN_10EC&DEV_0257]]></HardwareID>
        <Version>6.0.9441.1^</Version>
      </_Driver>
    </And>
  </Dependencies>
  <Files><Installer><File>
    <Name>acth010fh8mrx7d0.exe</Name>
    <CRC>14A3F62985D38CD2A406E77FFD2D81B7A3AA6A7F626800595A5E0128F5BC9F91</CRC>
    <Size>116358776</Size>
  </File></Installer></Files>
</Package>"#;

        let drivers = vec![
            InstalledDriver {
                ids: vec!["SWC\\VEN_ELEVOC&AID_0001".into()],
                version: "4.0.5.234".into(),
                date: Some("2024-12-30".into()),
            },
            InstalledDriver {
                ids: vec!["INTELAUDIO\\FUNC_01&VEN_10EC&DEV_0257&SUBSYS_17AA3960".into()],
                version: "6.0.9597.1".into(),
                date: Some("2023-10-31".into()),
            },
        ];
        let ctx = SysContext {
            drivers: &drivers,
            bios_version: "HYCN54WW",
            os_build: 26300,
            is_win11: true,
            cpu_bits: 64,
        };
        let e = parse_descriptor_entry(
            "https://download.lenovo.com/consumer/mobiles/x.xml",
            "Audio",
            xml,
            false,
            &ctx,
        )
        .expect("should parse");
        assert_eq!(e.version, "3.0.3.127");
        assert_eq!(e.installed_version.as_deref(), Some("4.0.5.234"));
        assert_eq!(e.status, RuleStatus::UpToDate);
        assert_eq!(e.category, "音频");
        assert!(e.installer_url.is_some());

        // Older installed driver -> UpdateAvailable
        let old_drivers = vec![
            InstalledDriver {
                ids: vec!["SWC\\VEN_ELEVOC&AID_0001".into()],
                version: "2.0.0.1".into(),
                date: Some("2021-01-01".into()),
            },
            drivers[1].clone(),
        ];
        let ctx_old = SysContext {
            drivers: &old_drivers,
            ..ctx
        };
        let e_old = parse_descriptor_entry(
            "https://download.lenovo.com/consumer/mobiles/x.xml",
            "Audio",
            xml,
            false,
            &ctx_old,
        )
        .expect("should parse");
        assert_eq!(e_old.status, RuleStatus::UpdateAvailable);
        assert_eq!(e_old.installed_version.as_deref(), Some("2.0.0.1"));
    }

    #[test]
    fn bios_detect_install_takes_precedence_over_older_prereq_list() {
        let xml = r#"<?xml version="1.0" encoding="utf-8"?>
<Package name="BIOS_HYCN" id="hycn54ww" version="HYCN54WW" hide="False">
  <Title default="EN"><Desc id="EN">BIOS Update Utility - 10/11</Desc></Title>
  <ReleaseDate>2025-01-01</ReleaseDate>
  <DetectInstall><_Bios><Level>HYCN54*</Level></_Bios></DetectInstall>
  <Dependencies><And>
    <_OS><OS>WIN11</OS></_OS>
    <_Bios><Level>HYCN53W*</Level><Level>HYCN52W*</Level></_Bios>
  </And></Dependencies>
  <Files><Installer><File>
    <Name>hycn54ww.exe</Name>
    <CRC>8303D39612F96E3689DB1832544A102DEB19A30C0CA9F13AD77B352162D884A8</CRC>
    <Size>12588104</Size>
  </File></Installer></Files>
</Package>"#;
        let ctx = SysContext {
            drivers: &[],
            bios_version: "HYCN54WW",
            os_build: 26300,
            is_win11: true,
            cpu_bits: 64,
        };
        let e = parse_descriptor_entry(
            "https://download.lenovo.com/consumer/mobiles/hycn54ww_2_.xml",
            "BIOS UEFI",
            xml,
            false,
            &ctx,
        )
        .expect("should parse");
        assert_eq!(e.status, RuleStatus::UpToDate);
        assert_eq!(e.installed_version.as_deref(), Some("HYCN54WW"));
    }

    #[test]
    fn absent_pnp_hardware_marks_not_applicable() {
        let xml = r#"<?xml version="1.0" encoding="utf-8"?>
<Package name="FP" id="fp_1" version="3.4.12213.10501" hide="False">
  <Title default="EN"><Desc id="EN">FingerPrinter Driver - 11</Desc></Title>
  <DetectInstall><Or><_Driver>
    <HardwareID><![CDATA[USB\VID_04F3&PID_0C4B]]></HardwareID>
    <Version>3.4.12213.10501^</Version>
  </_Driver></Or></DetectInstall>
  <Dependencies><And>
    <_OS><OS>WIN11</OS></_OS>
    <Or><Or><_PnPID><![CDATA[USB\VID_04F3&PID_0C4B]]></_PnPID></Or></Or>
  </And></Dependencies>
  <Files><Installer><File>
    <Name>fp.exe</Name>
    <CRC>A24FCFDF3838BC196B7E5269DC392D390B811D8DD8A43A5DE9872EC3D7EB92E1</CRC>
    <Size>8580648</Size>
  </File></Installer></Files>
</Package>"#;
        let ctx = SysContext {
            drivers: &[],
            bios_version: "HYCN54WW",
            os_build: 26300,
            is_win11: true,
            cpu_bits: 64,
        };
        let e = parse_descriptor_entry(
            "https://download.lenovo.com/consumer/mobiles/fp.xml",
            "Fingerprint reader",
            xml,
            false,
            &ctx,
        )
        .expect("should parse");
        assert_eq!(e.status, RuleStatus::NotApplicable);
        assert!(!e.can_install_individually());
    }

    #[test]
    fn sanitize_catalog_error_hides_rust_debug_codes() {
        let msg = sanitize_catalog_error("HTTP 请求失败 (code=Some(22)): 21CX_Win11.xml");
        assert!(!msg.contains("Some("), "leaked Debug Option: {msg}");
        assert!(!msg.contains("code="), "leaked raw code=: {msg}");
        assert!(msg.contains("重试") || msg.contains("目录"));

        let timeout = sanitize_catalog_error("curl timeout (code=Some(28))");
        assert!(!timeout.contains("Some("));
        assert!(timeout.contains("超时"));

        let dns = sanitize_catalog_error("Could not resolve host (code=Some(6))");
        assert!(!dns.contains("Some("));
        assert!(dns.contains("网络") || dns.contains("解析"));
    }

    #[test]
    fn sha256_file_hex_matches_nist_vector() {
        let tmp = std::env::temp_dir().join(format!("barq_sha256_test_{}.bin", std::process::id()));
        std::fs::write(&tmp, b"abc").expect("write temp test file");
        let digest = sha256_file_hex(&tmp).expect("cng sha256 should succeed");
        let _ = std::fs::remove_file(&tmp);
        assert_eq!(
            digest,
            "BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD"
        );
    }

    #[test]
    fn classify_wintrust_distinguishes_revoked_and_offline_revocation() {
        assert_eq!(classify_wintrust_status(0x800B_010C), "签名证书已被吊销");
        assert_eq!(classify_wintrust_status(0x8009_2010), "签名证书已被吊销");
        for offline_code in [0x800B_010E, 0x8009_2012, 0x8009_2013] {
            let msg = classify_wintrust_status(offline_code);
            assert!(msg.contains("离线") && msg.contains("CRL/OCSP"), "unexpected: {msg}");
            assert!(!msg.contains("已被吊销"), "must not conflate offline with revoked: {msg}");
        }
        assert_eq!(classify_wintrust_status(0x800B_0100), "未包含数字签名");
        assert_eq!(classify_wintrust_status(0x8009_6010), "文件摘要与签名不匹配");
    }

    #[test]
    fn verify_authenticode_rejects_unsigned_file() {
        let tmp = std::env::temp_dir().join(format!("barq_unsigned_test_{}.exe", std::process::id()));
        std::fs::write(&tmp, b"not a signed PE").expect("write unsigned test file");
        let err = verify_authenticode_signature(&tmp).expect_err("unsigned file must be rejected");
        let _ = std::fs::remove_file(&tmp);
        assert!(err.contains("0x800B0100") && err.contains("未包含数字签名"), "unexpected err: {err}");
    }
}

/// Convert raw curl/HTTP/Win32 errors into clean Chinese user-facing copy
/// without leaking Rust Debug formatting such as `code=Some(22)`.
pub fn sanitize_catalog_error(raw: &str) -> String {
    let lower = raw.to_ascii_lowercase();
    if lower.contains("some(22)") || lower.contains("404") || lower.contains("403") {
        return "Lenovo 公共驱动目录暂不可访问（服务器返回 404/403），请稍后点击重试，或检查本机 MTM 型号目录。"
            .into();
    }
    if lower.contains("some(28)") || lower.contains("timeout") || lower.contains("timed out") {
        return "连接 Lenovo 驱动目录超时，请检查网络或代理设置后重试。".into();
    }
    if lower.contains("some(6)")
        || lower.contains("some(7)")
        || lower.contains("resolve")
        || lower.contains("connect")
    {
        return "无法连接 Lenovo 驱动服务器（域名解析或网络连接失败），请检查网络后重试。".into();
    }
    if lower.contains("code=") || lower.contains("some(") || lower.contains("none") {
        return "获取 Lenovo 驱动目录失败，请稍后重试。".into();
    }
    raw.trim().to_string()
}
