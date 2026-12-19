//! The browser shell and stylesheets, owned by the Rust server.
//!
//! MARKT ships no `.html` or `.css` files. The server answers `/`,
//! `/index.html`, `/dashboard`, `/dashboard.html`, and `/assets/css/*.css`
//! from the constants below, so the bytes the browser receives are exactly the
//! bytes compiled into this crate. Markup that the frontend builds at runtime
//! lives in `frontend/src/`.

mod css;
mod shell_dashboard;
mod shell_index;
mod shell_ipo;
mod shell_news;

pub use css::{CHARTS_CSS, STYLES_CSS, TRADE_CSS};
pub use shell_dashboard::DASHBOARD_HTML;
pub use shell_index::INDEX_HTML;
pub use shell_ipo::IPO_HTML;
pub use shell_news::NEWS_HTML;

/// `Content-Type` for the document shells.
pub const HTML_TYPE: &str = "text/html; charset=utf-8";
/// `Content-Type` for the stylesheets.
pub const CSS_TYPE: &str = "text/css; charset=utf-8";

#[cfg(test)]
mod tests {
    use super::*;

    /// FNV-1a/64: a fingerprint that needs no extra dependency.
    fn fingerprint(bytes: &[u8]) -> u64 {
        let mut hash = 0xcbf2_9ce4_8422_2325u64;
        for byte in bytes {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
        hash
    }

    /// Fingerprints of the accepted output. A change here means the browser
    /// will receive different bytes. If the edit is intentional, confirm the
    /// new fingerprint is what you meant to ship and update the expectation.
    #[test]
    fn golden_bytes() {
        let expected: [(&str, &str, u64); 7] = [
            ("index.html", INDEX_HTML, 0xa0df_dd32_9d9c_22f4),
            ("dashboard.html", DASHBOARD_HTML, 0x6bdb_b510_5777_e344),
            ("ipo.html", IPO_HTML, 0xb8d9_38a6_21ca_7086),
            ("news.html", NEWS_HTML, 0x1a16_542c_dcf4_1fb4),
            ("styles.css", STYLES_CSS, 0xda82_82db_a059_0745),
            ("charts.css", CHARTS_CSS, 0x8dae_1a3a_1ef1_1fe6),
            ("trade.css", TRADE_CSS, 0x923b_83b2_6456_290a),
        ];
        for (name, body, digest) in expected {
            assert_eq!(
                fingerprint(body.as_bytes()),
                digest,
                "{name} bytes changed; update this fingerprint only on purpose"
            );
        }
    }

    #[test]
    fn shells_are_complete_documents() {
        for (name, body) in [
            ("index.html", INDEX_HTML),
            ("dashboard.html", DASHBOARD_HTML),
            ("ipo.html", IPO_HTML),
            ("news.html", NEWS_HTML),
        ] {
            assert!(body.starts_with("<!doctype html>"), "{name} doctype");
            assert!(body.trim_end().ends_with("</html>"), "{name} closing tag");
            assert!(body.contains("/assets/wasm/markt_frontend.js"), "{name} wasm boot");
        }
    }

    #[test]
    fn stylesheets_cover_both_pages() {
        assert!(STYLES_CSS.contains(":root{"));
        assert!(CHARTS_CSS.contains(".charts-grid"));
        assert!(TRADE_CSS.contains(".quote-bar"));
    }
}
