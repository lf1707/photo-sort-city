#![cfg_attr(not(feature = "gui"), allow(dead_code))]

#[cfg(feature = "gui")]
pub const SPONSORS: &[(&str, &str)] = &[
    (
        crate::strings::GUI_SPONSOR_GITHUB,
        "https://github.com/sponsors/lf1707",
    ),
    (
        crate::strings::GUI_SPONSOR_PAYPAL,
        "https://paypal.me/lf1707",
    ),
];
