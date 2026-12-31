//! Doorway membrane policy stage — per-source rate-limit and admission verdict.
//!
//! Pure logic lives in `elohim-peer-fabric::guard` (feature = "edge-defense").
//! This module provides:
//!   - `client_ip_from_xff`  — rightmost-untrusted IP from X-Forwarded-For
//!   - `derive_source`       — authenticated agent key or IP fallback
//!   - `EdgeClock`           — wall-clock `Clock` impl for the runtime
//!   - `EdgeGuardStore`      — evicting in-memory `GuardStore` for the edge
//!   - `is_page_file`        — the files a page brings with it, counted on their own budget
//!   - `assess_request`      — the verdict, on the budget the request belongs to
//!   - `edge_guard_config`   — interim edge `GuardConfig` with env overrides
//!   - `page_file_guard_config` — the larger thresholds for page files
//!
//! `apply_membrane` lives in `http.rs` where `to_boxed`, `resolve_agent_cid_from_request`,
//! and `admission_exempt` are already in scope.

use std::collections::{HashMap, VecDeque};
use std::net::SocketAddr;

use elohim_peer_fabric::guard::{assess, Clock, GuardConfig, GuardStore, Verdict};

// ─── Clock ────────────────────────────────────────────────────────────────────

/// Wall-clock seconds — runtime supplier for `assess`.
pub struct EdgeClock;

impl Clock for EdgeClock {
    fn now_secs(&self) -> u64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0)
    }
}

// ─── EdgeGuardStore ───────────────────────────────────────────────────────────

/// Per-source hit ring + ban map.  Evicts hits older than `window_secs` on every
/// `record` call for THAT source.  Calls `sweep_idle` opportunistically to evict
/// sources whose VecDeque has gone empty (idle eviction so the HashMap doesn't grow
/// without bound across distinct IPs).
struct SourceState {
    /// Timestamps (secs) of recent hits — oldest at front.
    hits: VecDeque<u64>,
    /// Ban expiry (`Some(until_secs)`) or `None` when not banned.
    ban_until: Option<u64>,
}

pub struct EdgeGuardStore {
    sources: HashMap<String, SourceState>,
    /// Window in seconds — used to prune stale hits on `record`.
    window_secs: u64,
    /// Epoch-secs of the last idle sweep.
    last_sweep_secs: u64,
    /// Active ban count — kept in sync with `sources` by `record`/`ban_until`/sweep.
    pub ban_count: i64,
}

impl EdgeGuardStore {
    pub fn new(window_secs: u64) -> Self {
        Self {
            sources: HashMap::new(),
            window_secs,
            last_sweep_secs: 0,
            ban_count: 0,
        }
    }

    /// Remove sources that have no in-window hits AND no active ban.  Called
    /// opportunistically (at most once per window) from `record` — keeps the
    /// HashMap bounded for high-IP-diversity traffic.
    pub fn sweep_idle(&mut self, now_secs: u64) {
        let cutoff = now_secs.saturating_sub(self.window_secs);
        let mut removed_bans = 0i64;
        self.sources.retain(|_, s| {
            // Prune expired hits first.
            while s.hits.front().is_some_and(|&t| t < cutoff) {
                s.hits.pop_front();
            }
            // Drop entry if no hits remain and ban has expired (or never set).
            let ban_active = s.ban_until.is_some_and(|until| until > now_secs);
            let keep = !s.hits.is_empty() || ban_active;
            if !keep && s.ban_until.is_some() {
                removed_bans += 1;
            }
            keep
        });
        self.ban_count -= removed_bans;
    }

    /// Opportunistically sweep once per window and update the Prometheus gauge.
    pub fn maybe_sweep(&mut self, now_secs: u64) {
        if now_secs.saturating_sub(self.last_sweep_secs) >= self.window_secs {
            self.sweep_idle(now_secs);
            self.last_sweep_secs = now_secs;
            crate::metrics::set_membrane_bans_active(self.ban_count);
        }
    }
}

impl GuardStore for EdgeGuardStore {
    fn record(&mut self, source: &str, ts_secs: u64) {
        let cutoff = ts_secs.saturating_sub(self.window_secs);
        let state = self
            .sources
            .entry(source.to_string())
            .or_insert_with(|| SourceState {
                hits: VecDeque::new(),
                ban_until: None,
            });
        // Prune in-window on record — bound the VecDeque for high-rate sources.
        while state.hits.front().is_some_and(|&t| t < cutoff) {
            state.hits.pop_front();
        }
        state.hits.push_back(ts_secs);
    }

    fn count_since(&self, source: &str, since_secs: u64) -> u32 {
        self.sources.get(source).map_or(0, |s| {
            s.hits.iter().filter(|&&t| t >= since_secs).count() as u32
        })
    }

    fn is_banned(&self, source: &str, now_secs: u64) -> bool {
        self.sources
            .get(source)
            .and_then(|s| s.ban_until)
            .is_some_and(|until| until > now_secs)
    }

    fn ban_until(&mut self, source: &str, until_secs: u64) {
        let state = self
            .sources
            .entry(source.to_string())
            .or_insert_with(|| SourceState {
                hits: VecDeque::new(),
                ban_until: None,
            });
        let was_banned = state.ban_until.is_some_and(|u| u > 0);
        state.ban_until = Some(until_secs);
        if !was_banned {
            self.ban_count += 1;
        }
    }
}

// ─── XFF / source key ─────────────────────────────────────────────────────────

/// Extract the client IP from `X-Forwarded-For` given the number of trusted
/// proxy hops.  Each trusted proxy writes, as the last entry, the address that
/// connected to IT; the nearest proxy is therefore `peer_addr` and is never in the
/// header. So the entry the outermost trusted proxy wrote, the client, is
/// `trusted_proxy_hops` from the right, and anything left of it came from the client.
///
/// Falls back to `peer_addr` when no proxy is trusted, or the header is absent or too short.
pub fn client_ip_from_xff(
    xff: Option<&str>,
    peer_addr: &SocketAddr,
    trusted_proxy_hops: usize,
) -> String {
    if trusted_proxy_hops == 0 {
        return peer_addr.ip().to_string();
    }
    let header = match xff {
        Some(h) if !h.is_empty() => h,
        _ => return peer_addr.ip().to_string(),
    };
    let parts: Vec<&str> = header.split(',').map(str::trim).collect();
    if parts.len() < trusted_proxy_hops {
        // Header too short — fall back to peer addr (conservative).
        return peer_addr.ip().to_string();
    }
    parts[parts.len() - trusted_proxy_hops].to_string()
}

/// Build the rate-limit source key.  Authenticated requests use the human_id
/// (so multi-IP sessions share a single budget); unauthenticated use the IP.
///
/// `human_id` MUST come only from a cryptographically VERIFIED token
/// (`resolve_agent_cid_from_request` returns `None` on an invalid token) — the
/// integrity of the `agent:` namespace depends on production JWT validation, so
/// `dev_mode` (which mints tokens with a well-known secret) MUST be false on
/// alpha/prod or an attacker could forge arbitrary `agent:` keys.
///
/// Known seam (v1, acceptable): an `ip:`-banned source that holds a valid token
/// can switch to `agent:` keying and resume with a fresh budget. Anonymous
/// floods (the primary threat) are correctly `ip:`-keyed and bannable;
/// authenticated abuse is bannable per-human. A future hardening checks BOTH
/// namespaces and takes the stricter verdict.
pub fn derive_source(human_id: Option<&str>, client_ip: &str) -> String {
    match human_id {
        Some(id) if !id.is_empty() => format!("agent:{id}"),
        _ => format!("ip:{client_ip}"),
    }
}

// ─── Edge GuardConfig ─────────────────────────────────────────────────────────

/// Build the edge `GuardConfig` from environment overrides with calibrated defaults.
///
/// Thresholds — window 60s, shape 300, challenge 600, ban 1200, ban_secs 900, shape_delay 250ms.
///
/// CALIBRATED 2026-12-31 against live alpha. The landing makes 3 to 5 page requests. One signed-out
/// opening of a Lamad lesson that holds a game makes 177, of which 142 are files the page brings
/// with it. Those are counted apart (`is_page_file`), which leaves 35: eight openings in a window
/// before `shape`, seventeen before `challenge`.
/// Re-confirm with the `membrane-rate-limit` a2o scenario + the alert on `doorway_membrane_bans_active`.
pub fn edge_guard_config() -> GuardConfig {
    fn env_u64(key: &str, default: u64) -> u64 {
        std::env::var(key)
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(default)
    }
    fn env_u32(key: &str, default: u32) -> u32 {
        std::env::var(key)
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(default)
    }
    GuardConfig {
        window_secs: env_u64("DOORWAY_MEMBRANE_WINDOW_SECS", 60),
        shape_threshold: env_u32("DOORWAY_MEMBRANE_SHAPE_THRESHOLD", 300),
        challenge_threshold: env_u32("DOORWAY_MEMBRANE_CHALLENGE_THRESHOLD", 600),
        ban_threshold: env_u32("DOORWAY_MEMBRANE_BAN_THRESHOLD", 1200),
        ban_secs: env_u64("DOORWAY_MEMBRANE_BAN_SECS", 900),
        shape_delay_ms: env_u64("DOORWAY_MEMBRANE_SHAPE_DELAY_MS", 250),
    }
}

// ─── Page files ───────────────────────────────────────────────────────────────

/// How many times larger the page-file thresholds are than the page thresholds.
///
/// The heaviest lesson measured brings 142 files. Ten times `challenge` (6000) leaves room for
/// some forty openings of it in a window from one address, which can be a whole classroom.
const PAGE_FILE_FACTOR: u32 = 10;

/// Returns `true` for a file that a page brings with it: a script, style, font, image or an
/// embedded app's own file. One reader opening one page asks for a hundred or more at once.
///
/// This chooses which budget counts the request. Nothing is exempt: a flood of page files is
/// still refused, at `PAGE_FILE_FACTOR` times the page thresholds, and one that finds nothing is
/// charged as a page. The choice is made before routing, on the shape of the path alone, so a
/// static extension by itself is not enough: `/api/v1/content/x.js` and `/lamad/x.svg` stay page
/// requests. So do a page of an embedded app (`/apps/<id>/`, `index.html`, a route without an
/// extension) and `/apps/<id>/_capability`, which the doorway works out.
pub fn is_page_file(path: &str) -> bool {
    if ["/assets/", "/fonts/", "/chrome/"]
        .iter()
        .any(|directory| path.starts_with(directory))
    {
        return true;
    }
    let segments: Vec<&str> = path.trim_start_matches('/').split('/').collect();
    let name = segments.last().copied().unwrap_or_default();
    let Some((stem, ext)) = name.rsplit_once('.') else {
        return false;
    };
    if stem.is_empty() || ext.is_empty() {
        return false;
    }
    match segments.as_slice() {
        ["apps", id, _, ..] => !id.is_empty() && !matches!(ext, "html" | "htm"),
        // A built bundle's fonts and images: `/lamad/media/dm-sans-latin-X7UMQEPN.woff2`.
        ["media", _] | [_, "media", _] => {
            stem.rsplit_once('-')
                .is_some_and(|(base, hash)| !base.is_empty() && is_build_hash(hash))
                && matches!(
                    ext,
                    "woff2" | "woff" | "ttf" | "svg" | "png" | "jpg" | "webp"
                )
        }
        // A built bundle, at the root or one mount below it: `/main-XRBLJSW3.js`,
        // `/lamad/styles-FWGI2WKS.css`, `/lamad/chunk-B3TF6hCD.js`.
        [_] | [_, _] => {
            name == "favicon.ico"
                || (is_bundle_stem(stem) && matches!(ext, "js" | "css" | "map" | "woff2" | "woff"))
        }
        _ => false,
    }
}

/// The hash a build puts in a file's name: `XRBLJSW3`.
fn is_build_hash(hash: &str) -> bool {
    hash.len() == 8
        && hash
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
}

/// The names a build gives its own files: `chunk-…`, or an entry such as `main`, `main.<hash>`
/// or `main-<hash>`.
fn is_bundle_stem(stem: &str) -> bool {
    const ENTRIES: [&str; 6] = [
        "main",
        "polyfills",
        "runtime",
        "styles",
        "scripts",
        "vendor",
    ];
    stem.starts_with("chunk-")
        || ENTRIES.iter().any(|entry| {
            stem.strip_prefix(entry).is_some_and(|rest| {
                rest.is_empty()
                    || rest.starts_with('.')
                    || rest.strip_prefix('-').is_some_and(is_build_hash)
            })
        })
}

/// The page thresholds, `PAGE_FILE_FACTOR` times larger. Window, ban length and delay are the same.
pub fn page_file_guard_config(page: &GuardConfig) -> GuardConfig {
    GuardConfig {
        shape_threshold: page.shape_threshold.saturating_mul(PAGE_FILE_FACTOR),
        challenge_threshold: page.challenge_threshold.saturating_mul(PAGE_FILE_FACTOR),
        ban_threshold: page.ban_threshold.saturating_mul(PAGE_FILE_FACTOR),
        ..page.clone()
    }
}

/// The key a source's page files are counted under, beside the source's own key.
fn page_file_key(source: &str) -> String {
    format!("files:{source}")
}

/// Judge one request from `source`, on the page-file budget when it is a read of a page file and
/// on the page budget otherwise.
///
/// The budgets are apart, so a reader's files never use up their pages. A ban is not: a source
/// banned on either budget is refused on both.
pub fn assess_request<C: Clock>(
    store: &mut EdgeGuardStore,
    clock: &C,
    page: &GuardConfig,
    is_read: bool,
    path: &str,
    source: &str,
) -> Verdict {
    let files = page_file_key(source);
    let now = clock.now_secs();
    if store.is_banned(source, now) || store.is_banned(&files, now) {
        return Verdict::Deny;
    }
    if is_read && is_page_file(path) {
        assess(store, clock, &page_file_guard_config(page), &files)
    } else {
        assess(store, clock, page, source)
    }
}

/// Charge a page-file read that found nothing (404) as much as a page.
///
/// The larger budget is for files that exist. Counting a miss `PAGE_FILE_FACTOR` times refuses a
/// run of misses where it was refused before page files had their own budget.
pub fn charge_page_file_miss<C: Clock>(store: &mut EdgeGuardStore, clock: &C, source: &str) {
    let files = page_file_key(source);
    let now = clock.now_secs();
    // The request itself was already counted once.
    for _ in 1..PAGE_FILE_FACTOR {
        store.record(&files, now);
    }
}

/// Parse `DOORWAY_TRUSTED_PROXY_HOPS` (default 1 for single-ingress topology).
pub fn trusted_proxy_hops_from_env() -> usize {
    parse_trusted_proxy_hops(std::env::var("DOORWAY_TRUSTED_PROXY_HOPS").ok().as_deref())
}

/// `0` is a real setting: no proxy is trusted, so the connecting address counts.
fn parse_trusted_proxy_hops(value: Option<&str>) -> usize {
    value.and_then(|v| v.trim().parse().ok()).unwrap_or(1)
}

// ─── Tests ────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{IpAddr, Ipv4Addr};

    fn peer(ip: [u8; 4]) -> SocketAddr {
        SocketAddr::new(IpAddr::V4(Ipv4Addr::from(ip)), 12345)
    }

    // ── client_ip_from_xff ──────────────────────────────────────────────────

    #[test]
    fn xff_no_header_returns_peer() {
        assert_eq!(
            client_ip_from_xff(None, &peer([10, 0, 0, 1]), 1),
            "10.0.0.1"
        );
    }

    #[test]
    fn two_visitors_behind_one_ingress_are_two_sources() {
        // An ingress that replaces the header writes only the address that connected to it.
        let ingress = peer([10, 0, 0, 1]);
        assert_eq!(
            client_ip_from_xff(Some("203.0.113.5"), &ingress, 1),
            "203.0.113.5"
        );
        assert_eq!(
            client_ip_from_xff(Some("198.51.100.9"), &ingress, 1),
            "198.51.100.9"
        );
    }

    #[test]
    fn an_entry_the_visitor_sent_is_not_believed() {
        // An ingress that appends keeps what the visitor sent, to the left of its own entry.
        assert_eq!(
            client_ip_from_xff(Some("1.2.3.4, 203.0.113.5"), &peer([10, 0, 0, 1]), 1),
            "203.0.113.5"
        );
    }

    #[test]
    fn two_proxies_give_the_address_the_outer_one_saw() {
        // Outer proxy 172.16.0.1 saw 203.0.113.5; the ingress saw 172.16.0.1.
        assert_eq!(
            client_ip_from_xff(
                Some("1.2.3.4, 203.0.113.5, 172.16.0.1"),
                &peer([10, 0, 0, 1]),
                2
            ),
            "203.0.113.5"
        );
    }

    #[test]
    fn zero_trusted_proxies_can_be_configured_and_the_default_is_one() {
        assert_eq!(parse_trusted_proxy_hops(Some("0")), 0);
        assert_eq!(parse_trusted_proxy_hops(Some("2")), 2);
        assert_eq!(parse_trusted_proxy_hops(None), 1);
        assert_eq!(parse_trusted_proxy_hops(Some("many")), 1);
    }

    #[test]
    fn the_header_is_ignored_when_no_proxy_is_trusted() {
        assert_eq!(
            client_ip_from_xff(Some("1.2.3.4"), &peer([203, 0, 113, 5]), 0),
            "203.0.113.5"
        );
    }

    #[test]
    fn xff_too_short_falls_back_to_peer() {
        assert_eq!(
            client_ip_from_xff(Some("172.16.0.1"), &peer([10, 0, 0, 1]), 2),
            "10.0.0.1"
        );
    }

    // ── derive_source ───────────────────────────────────────────────────────

    #[test]
    fn derive_source_authenticated_uses_agent_prefix() {
        assert_eq!(
            derive_source(Some("human-abc"), "1.2.3.4"),
            "agent:human-abc"
        );
    }

    #[test]
    fn derive_source_unauthenticated_uses_ip_prefix() {
        assert_eq!(derive_source(None, "1.2.3.4"), "ip:1.2.3.4");
    }

    #[test]
    fn derive_source_empty_human_id_falls_back_to_ip() {
        assert_eq!(derive_source(Some(""), "5.6.7.8"), "ip:5.6.7.8");
    }

    // ── page files ──────────────────────────────────────────────────────────

    #[test]
    fn scripts_styles_and_asset_directories_are_page_files() {
        assert!(is_page_file("/main.abc123.js"));
        assert!(is_page_file("/styles.css"));
        assert!(is_page_file("/fonts/inter.woff2"));
        assert!(is_page_file("/assets/logo.png"));
    }

    #[test]
    fn api_and_html_are_not_page_files() {
        assert!(!is_page_file("/api/v1/content"));
        assert!(!is_page_file("/lamad"));
        assert!(!is_page_file("/health"));
        assert!(!is_page_file("/index.html"));
    }

    #[test]
    fn a_static_extension_alone_does_not_make_a_page_file() {
        // Appending a static extension to a dynamic/EPR path must not buy the larger budget.
        assert!(!is_page_file("/lamad/whatever.svg"));
        assert!(!is_page_file("/api/v1/content/x.js"));
        assert!(!is_page_file("/lamad/x.map"));
        assert!(!is_page_file("/anything.css"));
        assert!(!is_page_file("/api/v1/content/main.js"));
        assert!(!is_page_file("/db/content/chunk-1.js"));
        assert!(is_page_file("/lamad/main.abc123.js"));
        assert!(is_page_file("/chunk-9f.js"));
        assert!(is_page_file("/assets/img/logo.png"));
    }

    /// Names copied from the app and Lamad builds that alpha served on 2026-12-31.
    const BUILT: [&str; 7] = [
        "/main-T5SIFEAU.js",
        "/styles-C5IFY25U.css",
        "/lamad/main-XRBLJSW3.js",
        "/lamad/polyfills-X2TQPNDQ.js",
        "/lamad/styles-FWGI2WKS.css",
        "/lamad/chunk-B3TF6hCD.js",
        "/lamad/media/dm-sans-latin-wght-normal-X7UMQEPN.woff2",
    ];

    #[test]
    fn a_real_builds_files_are_page_files() {
        for path in BUILT {
            assert!(is_page_file(path), "{path}");
        }
        assert!(is_page_file("/apps/evolution-of-trust/js/main.js"));
        assert!(is_page_file("/apps/evolution-of-trust/assets/ui/sound.png"));
        assert!(is_page_file("/chrome/omni-element.9135624a.js"));
    }

    #[test]
    fn a_page_or_an_answer_is_not_a_page_file() {
        for path in [
            "/",
            "/lamad",
            "/lamad/path/foundations/step/32",
            "/db/content/evolution-of-trust",
            "/api/v1/cache/Content/x-ABCDEFGH.js",
            "/api/v1/content/main-ABCDEFGH.js",
            "/lamad/anything-ABCDEFGH.js",
            "/lamad/main-abcdefgh.js",
            "/lamad/main-ABC.js",
            "/lamad/media/x.woff2",
            "/lamad/media/x-ABCDEFGH.html",
            "/apps/evolution-of-trust",
            "/apps/evolution-of-trust/",
            "/apps/evolution-of-trust/index.html",
            "/apps/evolution-of-trust/some/route",
            "/apps//x.js",
            "/apps/some-app/_capability",
        ] {
            assert!(!is_page_file(path), "{path}");
        }
    }

    struct At(u64);
    impl Clock for At {
        fn now_secs(&self) -> u64 {
            self.0
        }
    }

    fn page_cfg() -> GuardConfig {
        GuardConfig {
            window_secs: 60,
            shape_threshold: 300,
            challenge_threshold: 600,
            ban_threshold: 1200,
            ban_secs: 900,
            shape_delay_ms: 250,
        }
    }

    fn ask(store: &mut EdgeGuardStore, is_read: bool, path: &str) -> Verdict {
        assess_request(store, &At(1000), &page_cfg(), is_read, path, "ip:1.2.3.4")
    }

    #[test]
    fn ten_openings_of_the_heaviest_lesson_in_a_minute_are_all_answered() {
        let mut store = EdgeGuardStore::new(60);
        for _ in 0..10 {
            for _ in 0..136 {
                let verdict = ask(&mut store, true, "/apps/evolution-of-trust/js/main.js");
                assert_eq!(verdict, Verdict::Allow);
            }
            for path in BUILT {
                assert_eq!(ask(&mut store, true, path), Verdict::Allow);
            }
            for _ in 0..35 {
                let verdict = ask(&mut store, true, "/api/v1/cache/Content/x");
                assert!(matches!(verdict, Verdict::Allow | Verdict::Shape { .. }));
            }
        }
    }

    const APP_FILE: &str = "/apps/evolution-of-trust/js/main.js";

    #[test]
    fn a_flood_of_page_files_is_refused_before_it_costs_the_reader_a_page() {
        let mut store = EdgeGuardStore::new(60);
        let verdicts: Vec<Verdict> = (0..6_001)
            .map(|_| ask(&mut store, true, APP_FILE))
            .collect();
        assert_eq!(verdicts[2_999], Verdict::Allow);
        assert_eq!(verdicts[5_999], Verdict::Shape { delay_ms: 250 });
        assert_eq!(verdicts[6_000], Verdict::Challenge);
        assert_eq!(ask(&mut store, true, "/lamad"), Verdict::Allow);
    }

    #[test]
    fn a_ban_on_either_budget_refuses_both() {
        let mut store = EdgeGuardStore::new(60);
        for _ in 0..12_001 {
            ask(&mut store, true, APP_FILE);
        }
        assert_eq!(ask(&mut store, true, "/lamad"), Verdict::Deny);

        let mut store = EdgeGuardStore::new(60);
        for _ in 0..1_201 {
            ask(&mut store, true, "/lamad");
        }
        assert_eq!(ask(&mut store, true, APP_FILE), Verdict::Deny);
    }

    #[test]
    fn a_run_of_files_that_do_not_exist_is_refused_as_early_as_a_run_of_pages() {
        let mut store = EdgeGuardStore::new(60);
        let refused_at = (0..2_000).position(|_| {
            let verdict = ask(&mut store, true, "/apps/evolution-of-trust/nothing.js");
            charge_page_file_miss(&mut store, &At(1000), "ip:1.2.3.4");
            verdict == Verdict::Challenge
        });
        assert_eq!(refused_at, Some(600));
    }

    #[test]
    fn a_flood_of_pages_is_refused_where_it_was() {
        let mut store = EdgeGuardStore::new(60);
        let verdicts: Vec<Verdict> = (0..1_201)
            .map(|_| ask(&mut store, true, "/lamad"))
            .collect();
        assert_eq!(verdicts[299], Verdict::Allow);
        assert_eq!(verdicts[600], Verdict::Challenge);
        assert_eq!(verdicts[1_200], Verdict::Deny);
    }

    #[test]
    fn a_write_to_a_page_file_path_stays_on_the_page_budget() {
        let mut store = EdgeGuardStore::new(60);
        let verdicts: Vec<Verdict> = (0..601).map(|_| ask(&mut store, false, APP_FILE)).collect();
        assert_eq!(verdicts[600], Verdict::Challenge);
    }

    // ── EdgeGuardStore ──────────────────────────────────────────────────────

    #[test]
    fn record_and_count_within_window() {
        let mut store = EdgeGuardStore::new(60);
        store.record("ip:1.2.3.4", 1000);
        store.record("ip:1.2.3.4", 1010);
        assert_eq!(store.count_since("ip:1.2.3.4", 990), 2);
    }

    #[test]
    fn count_excludes_hits_before_since() {
        let mut store = EdgeGuardStore::new(60);
        store.record("ip:1.2.3.4", 900); // old
        store.record("ip:1.2.3.4", 1000); // recent
                                          // since=950 → only hit at 1000 counts.
        assert_eq!(store.count_since("ip:1.2.3.4", 950), 1);
    }

    #[test]
    fn ban_and_is_banned() {
        let mut store = EdgeGuardStore::new(60);
        store.ban_until("ip:bad", 2000);
        assert!(store.is_banned("ip:bad", 1999));
        assert!(!store.is_banned("ip:bad", 2001));
    }

    #[test]
    fn sweep_idle_removes_empty_sources() {
        let mut store = EdgeGuardStore::new(60);
        // Record a hit 70 secs ago (out of window) and no ban.
        store.record("ip:old", 930);
        // At t=1000, cutoff=940, so 930 < 940 → hit is stale.
        store.sweep_idle(1000);
        assert_eq!(store.count_since("ip:old", 0), 0);
        assert!(
            !store.sources.contains_key("ip:old"),
            "idle source must be evicted"
        );
    }

    #[test]
    fn sweep_idle_keeps_active_ban() {
        let mut store = EdgeGuardStore::new(60);
        store.ban_until("ip:banned", 5000);
        store.sweep_idle(1000);
        assert!(
            store.sources.contains_key("ip:banned"),
            "banned source must survive sweep"
        );
    }

    #[test]
    fn ban_count_tracks_active_bans() {
        let mut store = EdgeGuardStore::new(60);
        assert_eq!(store.ban_count, 0);
        store.ban_until("ip:a", 5000);
        assert_eq!(store.ban_count, 1);
        store.ban_until("ip:b", 5000);
        assert_eq!(store.ban_count, 2);
        // Banning the same source again does NOT double-count.
        store.ban_until("ip:a", 6000);
        assert_eq!(store.ban_count, 2);
        // Sweep at t=10000 → both bans expired → both entries removed.
        store.sweep_idle(10000);
        assert_eq!(store.ban_count, 0);
    }

    // ── EdgeClock ───────────────────────────────────────────────────────────

    #[test]
    fn edge_clock_returns_nonzero_secs() {
        let clk = EdgeClock;
        assert!(
            clk.now_secs() > 0,
            "clock must return a positive unix timestamp"
        );
    }
}
