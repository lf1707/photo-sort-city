use crate::config::{ProxyMode, ProxyOverride, ProxySettings, Settings};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProviderGroup {
    Domestic,
    Nominatim,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ProxyRoute {
    Direct,
    System,
    Custom(String),
}

#[derive(Debug, Clone)]
pub struct GeocodeRequest {
    pub url: String,
    pub route: ProxyRoute,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransportFailure {
    Network,
    Payload,
}

#[derive(Debug, Clone)]
pub struct TransportError {
    pub kind: TransportFailure,
}

impl TransportError {
    pub const fn network() -> Self {
        Self {
            kind: TransportFailure::Network,
        }
    }

    pub const fn payload() -> Self {
        Self {
            kind: TransportFailure::Payload,
        }
    }
}

pub trait HttpTransport {
    fn get_json(&self, request: &GeocodeRequest) -> Result<Value, TransportError>;
}

pub struct ReqwestTransport {
    clients: RefCell<HashMap<ProxyRoute, reqwest::blocking::Client>>,
}

impl Default for ReqwestTransport {
    fn default() -> Self {
        Self {
            clients: RefCell::new(HashMap::new()),
        }
    }
}

impl ReqwestTransport {
    fn client(&self, route: &ProxyRoute) -> Result<reqwest::blocking::Client, TransportError> {
        if let Some(client) = self.clients.borrow().get(route) {
            return Ok(client.clone());
        }
        let mut builder = reqwest::blocking::Client::builder()
            .timeout(Duration::from_secs(10))
            .user_agent(format!("photo-sort-city/{}", crate::cli::app_version()));
        match route {
            ProxyRoute::Direct => {
                builder = builder.no_proxy();
            }
            ProxyRoute::System => {}
            ProxyRoute::Custom(address) => {
                let proxy = reqwest::Proxy::all(address).map_err(|_| TransportError::payload())?;
                builder = builder.proxy(proxy);
            }
        }
        let client = builder.build().map_err(|_| TransportError::network())?;
        self.clients
            .borrow_mut()
            .insert(route.clone(), client.clone());
        Ok(client)
    }
}

impl HttpTransport for ReqwestTransport {
    fn get_json(&self, request: &GeocodeRequest) -> Result<Value, TransportError> {
        let client = self.client(&request.route)?;
        let response = client.get(&request.url).send().map_err(|error| {
            if error.is_timeout() || error.is_connect() || error.is_request() {
                TransportError::network()
            } else {
                TransportError::payload()
            }
        })?;
        if !response.status().is_success() {
            return Err(TransportError::payload());
        }
        response.json().map_err(|_| TransportError::payload())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct GeocodeCache {
    values: BTreeMap<String, String>,
}

impl GeocodeCache {
    pub fn load(path: Option<&Path>) -> Self {
        let Some(path) = path else {
            return Self::default();
        };
        let Ok(text) = std::fs::read_to_string(path) else {
            return Self::default();
        };
        serde_json::from_str(&text).unwrap_or_default()
    }

    pub fn get(&self, key: &str) -> Option<&String> {
        self.values.get(key)
    }

    pub fn insert_success(&mut self, key: &str, city: &str) {
        self.values.insert(key.to_string(), city.to_string());
    }

    pub fn save(&self, path: Option<&Path>) -> anyhow::Result<()> {
        let Some(path) = path else {
            return Ok(());
        };
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let temporary = path.with_extension("json.tmp");
        std::fs::write(&temporary, serde_json::to_vec_pretty(self)?)?;
        std::fs::rename(&temporary, path)?;
        Ok(())
    }
}

pub trait Sleeper {
    fn sleep(&mut self, duration: Duration);
}

pub struct ThreadSleeper;

impl Sleeper for ThreadSleeper {
    fn sleep(&mut self, duration: Duration) {
        std::thread::sleep(duration);
    }
}

pub struct ReverseGeocoder<'a, T> {
    settings: &'a Settings,
    transport: &'a T,
    cache: &'a mut GeocodeCache,
    sleeper: &'a mut dyn Sleeper,
    last_request: HashMap<&'static str, Instant>,
}

impl<'a, T: HttpTransport> ReverseGeocoder<'a, T> {
    pub fn new(
        settings: &'a Settings,
        transport: &'a T,
        cache: &'a mut GeocodeCache,
        sleeper: &'a mut dyn Sleeper,
    ) -> Self {
        Self {
            settings,
            transport,
            cache,
            sleeper,
            last_request: HashMap::new(),
        }
    }

    pub fn reverse_city(&mut self, lat: f64, lon: f64) -> Option<String> {
        let key = format!("{lat:.4},{lon:.4}");
        if let Some(city) = self.cache.get(&key) {
            return Some(city.clone());
        }
        let city = self
            .amap(lat, lon)
            .or_else(|| self.tianditu(lat, lon))
            .or_else(|| self.nominatim(lat, lon));
        if let Some(city) = city.as_ref() {
            self.cache.insert_success(&key, city);
        }
        city
    }

    pub(crate) fn amap(&mut self, lat: f64, lon: f64) -> Option<String> {
        if self.settings.amap_key.is_empty() {
            return None;
        }
        let url = format!(
            "https://restapi.amap.com/v3/geocode/regeo?location={lon},{lat}&key={}&output=json&extensions=base",
            percent_encode(&self.settings.amap_key)
        );
        let value = self.request(Provider::AMAP, ProviderGroup::Domestic, url)?;
        amap_city(&value)
    }

    pub(crate) fn tianditu(&mut self, lat: f64, lon: f64) -> Option<String> {
        if self.settings.tianditu_key.is_empty() {
            return None;
        }
        let post = format!("{{\"lon\":{lon},\"lat\":{lat},\"ver\":1}}");
        let url = format!(
            "http://api.tianditu.gov.cn/geocoder?postStr={}&type=geocode&tk={}",
            percent_encode(&post),
            percent_encode(&self.settings.tianditu_key)
        );
        for attempt in 0..=2 {
            let value = self.request(Provider::TIANDITU, ProviderGroup::Domestic, url.clone())?;
            if tianditu_rate_limited(&value) && attempt < 2 {
                self.sleeper.sleep(Duration::from_millis(500));
                continue;
            }
            return tianditu_city(&value);
        }
        None
    }

    pub(crate) fn nominatim(&mut self, lat: f64, lon: f64) -> Option<String> {
        let url = format!(
            "https://nominatim.openstreetmap.org/reverse?format=jsonv2&lat={lat}&lon={lon}&accept-language=zh"
        );
        let value = self.request(Provider::NOMINATIM, ProviderGroup::Nominatim, url)?;
        nominatim_city(&value)
    }

    fn request(
        &mut self,
        provider: &'static str,
        group: ProviderGroup,
        url: String,
    ) -> Option<Value> {
        let primary = resolve_route(&self.settings.proxy, group);
        match self.send_once(provider, url.clone(), primary.clone()) {
            Ok(value) => return Some(value),
            Err(error) => {
                if error.kind != TransportFailure::Network {
                    return None;
                }
                if self.settings.proxy.auto_failover {
                    let alternate = alternate_route(&self.settings.proxy, &primary, group);
                    if alternate != primary {
                        if let Ok(value) = self.send_once(provider, url, alternate) {
                            return Some(value);
                        }
                    }
                }
            }
        }
        None
    }

    fn send_once(
        &mut self,
        provider: &'static str,
        url: String,
        route: ProxyRoute,
    ) -> Result<Value, TransportError> {
        self.rate_limit(provider);
        let request = GeocodeRequest { url, route };
        self.transport.get_json(&request)
    }

    fn rate_limit(&mut self, provider: &'static str) {
        let delay = match provider {
            Provider::AMAP => Duration::from_millis(200),
            Provider::TIANDITU => Duration::from_millis(300),
            _ => Duration::from_secs(1),
        };
        if let Some(last) = self.last_request.get(provider).copied() {
            let elapsed = last.elapsed();
            if elapsed < delay {
                self.sleeper.sleep(delay - elapsed);
            }
        }
        self.last_request.insert(provider, Instant::now());
    }
}

struct Provider;

impl Provider {
    const AMAP: &'static str = "amap";
    const TIANDITU: &'static str = "tianditu";
    const NOMINATIM: &'static str = "nominatim";
}

pub fn cache_path() -> Option<PathBuf> {
    crate::config::cache_dir().map(|path| path.join("geocode_cache.json"))
}

pub fn amap_city(data: &Value) -> Option<String> {
    if status_text(data).as_deref() != Some("1") {
        return None;
    }
    let component = data.pointer("/regeocode/addressComponent")?;
    let city = string_value(component.get("city"));
    let province = string_value(component.get("province"));
    let country = string_value(component.get("country"));
    if city.as_deref().is_some_and(|value| !value.is_empty()) {
        return cleaned_nonempty(city.as_deref()?);
    }
    fallback_city(province.as_deref(), country.as_deref())
}

pub fn tianditu_city(data: &Value) -> Option<String> {
    if status_text(data).as_deref() != Some("0") {
        return None;
    }
    let component = data.pointer("/result/addressComponent")?;
    let city = string_value(component.get("city"));
    let province = string_value(component.get("province"));
    let country = string_value(component.get("nation"));
    if city.as_deref().is_some_and(|value| !value.is_empty()) {
        return cleaned_nonempty(city.as_deref()?);
    }
    fallback_city(province.as_deref(), country.as_deref())
}

pub fn nominatim_city(data: &Value) -> Option<String> {
    let address = data.get("address")?;
    for key in [
        "city",
        "state_district",
        "region",
        "county",
        "town",
        "village",
        "municipality",
        "name",
    ] {
        let Some(value) = string_value(address.get(key)) else {
            continue;
        };
        if value.ends_with(['区', '县', '旗']) {
            if let Some(state) = string_value(address.get("state")) {
                return Some(clean_city(&state));
            }
        }
        let cleaned = clean_city(&value);
        return (!cleaned.is_empty()).then_some(cleaned);
    }
    None
}

fn cleaned_nonempty(value: &str) -> Option<String> {
    let cleaned = clean_city(value);
    (!cleaned.is_empty()).then_some(cleaned)
}

pub fn validate_proxy_settings(settings: &ProxySettings) -> anyhow::Result<()> {
    if settings.mode == ProxyMode::Custom && !settings.custom_url.is_empty() {
        validate_proxy_address(&settings.custom_url)?;
    }
    if matches!(settings.domestic, ProxyOverride::Proxy) && !settings.custom_url.is_empty() {
        validate_proxy_address(&settings.custom_url)?;
    }
    if matches!(settings.nominatim, ProxyOverride::Proxy) && !settings.custom_url.is_empty() {
        validate_proxy_address(&settings.custom_url)?;
    }
    Ok(())
}

#[cfg_attr(not(feature = "gui"), allow(dead_code))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ConnectionProvider {
    Amap,
    Tianditu,
    Nominatim,
}

#[cfg_attr(not(feature = "gui"), allow(dead_code))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectionStatus {
    Ok,
    MissingKey,
    Failed,
}

#[cfg_attr(not(feature = "gui"), allow(dead_code))]
pub fn test_connections(settings: &Settings) -> BTreeMap<ConnectionProvider, ConnectionStatus> {
    let transport = ReqwestTransport::default();
    let mut sleeper = ThreadSleeper;
    let mut cache = GeocodeCache::default();
    let mut geocoder = ReverseGeocoder::new(settings, &transport, &mut cache, &mut sleeper);
    let mut statuses = BTreeMap::new();
    statuses.insert(
        ConnectionProvider::Amap,
        if settings.amap_key.is_empty() {
            ConnectionStatus::MissingKey
        } else if geocoder.amap(31.2304, 121.4737).is_some() {
            ConnectionStatus::Ok
        } else {
            ConnectionStatus::Failed
        },
    );
    statuses.insert(
        ConnectionProvider::Tianditu,
        if settings.tianditu_key.is_empty() {
            ConnectionStatus::MissingKey
        } else if geocoder.tianditu(31.2304, 121.4737).is_some() {
            ConnectionStatus::Ok
        } else {
            ConnectionStatus::Failed
        },
    );
    statuses.insert(
        ConnectionProvider::Nominatim,
        if geocoder.nominatim(51.5074, -0.1278).is_some() {
            ConnectionStatus::Ok
        } else {
            ConnectionStatus::Failed
        },
    );
    statuses
}

fn validate_proxy_address(address: &str) -> anyhow::Result<()> {
    let has_scheme = ["http://", "https://", "socks5://", "socks5h://"]
        .iter()
        .any(|scheme| address.starts_with(scheme));
    if has_scheme && reqwest::Proxy::all(address).is_ok() {
        Ok(())
    } else {
        Err(anyhow::anyhow!(
            "{}: {}",
            crate::strings::INVALID_PROXY_ADDRESS,
            address
        ))
    }
}

fn status_text(data: &Value) -> Option<String> {
    match data.get("status")? {
        Value::String(value) => Some(value.clone()),
        Value::Number(value) => Some(value.to_string()),
        _ => None,
    }
}

fn tianditu_rate_limited(data: &Value) -> bool {
    data.get("msg")
        .and_then(Value::as_str)
        .is_some_and(|message| message.contains("限流"))
}

fn fallback_city(province: Option<&str>, country: Option<&str>) -> Option<String> {
    let value = province?;
    if value.is_empty() || value.contains('国') || country.is_some_and(|country| country == value)
    {
        return None;
    }
    Some(clean_city(value))
}

fn string_value(value: Option<&Value>) -> Option<String> {
    match value? {
        Value::String(text) => Some(text.clone()),
        Value::Array(values) if values.is_empty() => Some(String::new()),
        _ => None,
    }
}

pub fn resolve_route(settings: &ProxySettings, group: ProviderGroup) -> ProxyRoute {
    let override_value = match group {
        ProviderGroup::Domestic => settings.domestic,
        ProviderGroup::Nominatim => settings.nominatim,
    };
    let forced_proxy = override_value == ProxyOverride::Proxy;
    let forced_direct = override_value == ProxyOverride::Direct;
    if forced_direct {
        return ProxyRoute::Direct;
    }
    if forced_proxy {
        if let Some(address) = explicit_proxy_address(settings) {
            return ProxyRoute::Custom(address);
        }
        return ProxyRoute::System;
    }
    match settings.mode {
        ProxyMode::Direct => ProxyRoute::Direct,
        ProxyMode::System => ProxyRoute::System,
        ProxyMode::Custom => explicit_proxy_address(settings)
            .map(ProxyRoute::Custom)
            .unwrap_or(ProxyRoute::System),
    }
}

fn alternate_route(
    settings: &ProxySettings,
    primary: &ProxyRoute,
    group: ProviderGroup,
) -> ProxyRoute {
    match primary {
        ProxyRoute::Direct => {
            if let Some(address) = explicit_proxy_address(settings) {
                ProxyRoute::Custom(address)
            } else {
                ProxyRoute::System
            }
        }
        ProxyRoute::System => ProxyRoute::Direct,
        ProxyRoute::Custom(_) => {
            let resolved = resolve_route(
                &ProxySettings {
                    mode: ProxyMode::System,
                    ..settings.clone()
                },
                group,
            );
            if resolved == *primary {
                ProxyRoute::Direct
            } else {
                resolved
            }
        }
    }
}

fn explicit_proxy_address(settings: &ProxySettings) -> Option<String> {
    if !settings.custom_url.is_empty() {
        return Some(settings.custom_url.clone());
    }
    [
        "PHOTO_SORT_CITY_PROXY",
        "HTTPS_PROXY",
        "HTTP_PROXY",
        "ALL_PROXY",
    ]
    .iter()
    .find_map(|name| std::env::var(name).ok().filter(|value| !value.is_empty()))
}

#[cfg_attr(not(feature = "gui"), allow(dead_code))]
pub fn proxy_label(route: &ProxyRoute) -> String {
    match route {
        ProxyRoute::Direct => crate::strings::PROXY_DIRECT.to_string(),
        ProxyRoute::System => crate::strings::PROXY_SYSTEM.to_string(),
        ProxyRoute::Custom(address) => {
            format!("{}:{}", crate::strings::PROXY_CUSTOM, mask_proxy(address))
        }
    }
}

#[cfg_attr(not(feature = "gui"), allow(dead_code))]
pub fn mask_proxy(address: &str) -> String {
    if let Some(index) = address.rfind('@') {
        let credentials = &address[..index];
        let rest = &address[index + 1..];
        let scheme = credentials
            .split_once("://")
            .map(|(scheme, _)| format!("{scheme}://"))
            .unwrap_or_default();
        format!("{scheme}***@{rest}")
    } else {
        address.to_string()
    }
}

fn percent_encode(value: &str) -> String {
    let mut output = String::with_capacity(value.len());
    for byte in value.as_bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            output.push(*byte as char);
        } else {
            output.push_str(&format!("%{byte:02X}"));
        }
    }
    output
}

pub fn clean_city(input: &str) -> String {
    let mut value = input.trim().to_string();
    for suffix in ["特别行政区", "自治区", "自治州", "地区", "盟", "省", "市"] {
        if value == suffix {
            return String::new();
        }
        if value.chars().count() > suffix.chars().count() && value.ends_with(suffix) {
            let remove_at = value.len() - suffix.len();
            value.replace_range(remove_at.., "");
            break;
        }
    }
    let cleaned = value
        .split_whitespace()
        .collect::<Vec<_>>()
        .join("_")
        .chars()
        .filter(|ch| {
            !matches!(ch, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') && !ch.is_control()
        })
        .collect::<String>()
        .trim_end_matches(['.', ' '])
        .to_string();
    if is_windows_reserved_name(&cleaned) {
        format!("_{cleaned}")
    } else {
        cleaned
    }
}

fn is_windows_reserved_name(value: &str) -> bool {
    let value = value.trim_end_matches(['.', ' ']);
    let Some((stem, _)) = value.split_once('.') else {
        return matches!(
            value.to_ascii_uppercase().as_str(),
            "CON" | "PRN" | "AUX" | "NUL"
        ) || (value.len() == 4
            && value[..3].eq_ignore_ascii_case("COM")
            && value[3..].parse::<u8>().is_ok())
            || (value.len() == 4
                && value[..3].eq_ignore_ascii_case("LPT")
                && value[3..].parse::<u8>().is_ok());
    };
    matches!(
        stem.to_ascii_uppercase().as_str(),
        "CON" | "PRN" | "AUX" | "NUL"
    ) || is_reserved_device_stem(stem)
}

fn is_reserved_device_stem(stem: &str) -> bool {
    let stem = stem.to_ascii_uppercase();
    stem.len() == 4
        && (stem.starts_with("COM") || stem.starts_with("LPT"))
        && stem[3..].parse::<u8>().is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct NoSleep;

    impl Sleeper for NoSleep {
        fn sleep(&mut self, _duration: Duration) {}
    }

    #[derive(Default)]
    struct FakeTransport {
        calls: std::sync::Mutex<Vec<ProxyRoute>>,
        failures: std::sync::Mutex<Vec<Result<Value, TransportError>>>,
    }

    impl HttpTransport for FakeTransport {
        fn get_json(&self, request: &GeocodeRequest) -> Result<Value, TransportError> {
            self.calls.lock().unwrap().push(request.route.clone());
            let index = self.calls.lock().unwrap().len() - 1;
            self.failures
                .lock()
                .unwrap()
                .get(index)
                .cloned()
                .unwrap_or_else(|| {
                    Ok(json!({
                        "status": 1,
                        "regeocode": {
                            "addressComponent": {"city": "杭州市", "province": "浙江省"}
                        }
                    }))
                })
        }
    }

    fn base_settings() -> Settings {
        Settings {
            amap_key: "test-key".into(),
            ..Settings::default()
        }
    }

    #[test]
    fn parses_real_provider_response_shapes() {
        let amap = amap_city(&json!({"status": 1, "regeocode": {"addressComponent": {
            "city": "阿克苏市", "province": "新疆维吾尔自治区", "country": "中国"
        }}}))
        .unwrap();
        assert_eq!(amap, "阿克苏");
        assert_eq!(
            amap_city(&json!({"status": 1, "regeocode": {"addressComponent": {
                "city": [], "province": "北京市", "country": "中国"
            }}}))
            .unwrap(),
            "北京"
        );
        assert_eq!(
            amap_city(&json!({"status": 1, "regeocode": {"addressComponent": {
                "city": [], "province": "中华人民共和国", "country": "中华人民共和国"
            }}})),
            None
        );
        let tianditu = tianditu_city(&json!({"status": 0, "result": {"addressComponent": {
            "city": "", "province": "澳门特别行政区", "nation": "中国"
        }}}))
        .unwrap();
        assert_eq!(tianditu, "澳门");
        assert_eq!(
            tianditu_city(&json!({"status": 1, "result": {
                "addressComponent": {"city": "福州市", "province": "福建省"}
            }})),
            None
        );
        let nominatim = nominatim_city(&json!({"address": {
            "city": "西湖区", "state": "杭州市"
        }}))
        .unwrap();
        assert_eq!(nominatim, "杭州");
        assert_eq!(nominatim_city(&json!({"address": {}})), None);
    }

    #[test]
    fn tianditu_rate_limited_responses_are_detected() {
        assert!(tianditu_rate_limited(&json!({"msg": "该tk已限流"})));
        assert!(!tianditu_rate_limited(&json!({"msg": "ok"})));
    }

    #[test]
    fn proxy_modes_and_group_overrides_resolve_to_concrete_routes() {
        let direct = ProxySettings {
            mode: ProxyMode::Direct,
            ..ProxySettings::default()
        };
        assert_eq!(
            resolve_route(&direct, ProviderGroup::Domestic),
            ProxyRoute::Direct
        );
        let system = ProxySettings {
            mode: ProxyMode::System,
            ..ProxySettings::default()
        };
        assert_eq!(
            resolve_route(&system, ProviderGroup::Nominatim),
            ProxyRoute::System
        );
        let custom = ProxySettings {
            mode: ProxyMode::Custom,
            custom_url: "socks5h://127.0.0.1:1080".into(),
            ..ProxySettings::default()
        };
        assert_eq!(
            resolve_route(&custom, ProviderGroup::Domestic),
            ProxyRoute::Custom("socks5h://127.0.0.1:1080".into())
        );
        let direct_with_proxy_group = ProxySettings {
            mode: ProxyMode::Direct,
            custom_url: "http://127.0.0.1:8080".into(),
            nominatim: ProxyOverride::Proxy,
            ..ProxySettings::default()
        };
        assert_eq!(
            resolve_route(&direct_with_proxy_group, ProviderGroup::Domestic),
            ProxyRoute::Direct
        );
        assert_eq!(
            resolve_route(&direct_with_proxy_group, ProviderGroup::Nominatim),
            ProxyRoute::Custom("http://127.0.0.1:8080".into())
        );
        let custom_with_direct_group = ProxySettings {
            domestic: ProxyOverride::Direct,
            ..custom
        };
        assert_eq!(
            resolve_route(&custom_with_direct_group, ProviderGroup::Domestic),
            ProxyRoute::Direct
        );
        assert_eq!(
            resolve_route(&custom_with_direct_group, ProviderGroup::Nominatim),
            ProxyRoute::Custom("socks5h://127.0.0.1:1080".into())
        );
    }

    #[test]
    fn network_failure_switches_route_once_and_returns_city() {
        let transport = FakeTransport {
            failures: std::sync::Mutex::new(vec![
                Err(TransportError::network()),
                Ok(json!({"status": 1, "regeocode": {"addressComponent": {"city": "苏州市"}}})),
            ]),
            ..FakeTransport::default()
        };
        let settings = Settings {
            amap_key: "key".into(),
            proxy: ProxySettings {
                mode: ProxyMode::Custom,
                custom_url: "http://127.0.0.1:8080".into(),
                auto_failover: true,
                ..ProxySettings::default()
            },
            ..Settings::default()
        };
        let mut cache = GeocodeCache::default();
        let mut sleeper = NoSleep;
        let mut geocoder = ReverseGeocoder::new(&settings, &transport, &mut cache, &mut sleeper);
        assert_eq!(geocoder.reverse_city(31.2, 121.2).as_deref(), Some("苏州"));
        let calls = transport.calls.lock().unwrap();
        assert_eq!(calls[0], ProxyRoute::Custom("http://127.0.0.1:8080".into()));
        assert_eq!(calls[1], ProxyRoute::System);
    }

    #[test]
    fn proxy_credentials_are_masked_and_urls_are_encoded() {
        assert_eq!(
            mask_proxy("http://user:secret@127.0.0.1:8080"),
            "http://***@127.0.0.1:8080"
        );
        assert_eq!(
            mask_proxy("socks5h://127.0.0.1:1080"),
            "socks5h://127.0.0.1:1080"
        );
        assert_eq!(
            percent_encode(r#"{"lon":120.0,"lat":31.2,"ver":1}"#),
            "%7B%22lon%22%3A120.0%2C%22lat%22%3A31.2%2C%22ver%22%3A1%7D"
        );
    }

    #[test]
    fn successful_cache_hits_do_not_make_requests() {
        let transport = FakeTransport::default();
        let settings = base_settings();
        let mut cache = GeocodeCache::default();
        cache.insert_success("31.2000,121.2000", "上海");
        let mut sleeper = NoSleep;
        let mut geocoder = ReverseGeocoder::new(&settings, &transport, &mut cache, &mut sleeper);
        assert_eq!(geocoder.reverse_city(31.2, 121.2).as_deref(), Some("上海"));
        assert!(transport.calls.lock().unwrap().is_empty());
    }

    #[test]
    fn cache_persists_only_successful_results() {
        struct CountingTransport {
            counter: AtomicUsize,
        }
        impl HttpTransport for CountingTransport {
            fn get_json(&self, _request: &GeocodeRequest) -> Result<Value, TransportError> {
                self.counter.fetch_add(1, Ordering::SeqCst);
                Err(TransportError::network())
            }
        }
        let settings = base_settings();
        let mut cache = GeocodeCache::default();
        let mut sleeper = NoSleep;
        let transport = CountingTransport {
            counter: AtomicUsize::new(0),
        };
        let mut geocoder = ReverseGeocoder::new(&settings, &transport, &mut cache, &mut sleeper);
        assert_eq!(geocoder.reverse_city(30.0, 120.0), None);
        assert!(transport.counter.load(Ordering::SeqCst) > 0);
        assert_eq!(cache.values.len(), 0);
    }

    #[test]
    fn city_names_strip_suffixes_and_windows_reserved_names() {
        assert_eq!(clean_city("澳门特别行政区"), "澳门");
        assert_eq!(clean_city("阿克苏 地 区"), "阿克苏_地_区");
        assert_eq!(clean_city("CON:"), "_CON");
        assert_eq!(clean_city("COM1"), "_COM1");
        assert_eq!(clean_city("杭州. "), "杭州");
    }

    #[test]
    fn empty_and_suffix_only_city_names_are_not_cached_as_success() {
        assert_eq!(clean_city("市"), "");
        assert_eq!(nominatim_city(&json!({"address": {"city": ""}})), None);
        assert_eq!(
            amap_city(&json!({"status": 1, "regeocode": {
                "addressComponent": {"city": "市", "province": "浙江省"}
            }})),
            None
        );
    }

    #[test]
    fn windows_reserved_names_are_detected_with_extensions() {
        assert_eq!(clean_city("COM1.txt"), "_COM1.txt");
        assert_eq!(clean_city("lpt9.dat"), "_lpt9.dat");
    }

    #[test]
    fn proxy_addresses_without_scheme_are_rejected_and_credentials_are_masked() {
        let invalid = ProxySettings {
            mode: ProxyMode::Custom,
            custom_url: "127.0.0.1:8080".into(),
            ..ProxySettings::default()
        };
        assert!(validate_proxy_settings(&invalid).is_err());
        let settings = ProxySettings {
            mode: ProxyMode::Custom,
            custom_url: "socks5://127.0.0.1:1080".into(),
            ..ProxySettings::default()
        };
        assert!(validate_proxy_settings(&settings).is_ok());
        assert_eq!(mask_proxy("user:pass@127.0.0.1:1080"), "***@127.0.0.1:1080");
    }
}
