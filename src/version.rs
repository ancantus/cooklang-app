//! Build provenance: what revision this binary was built from.

/// The build info string, e.g. `0.1.0+abc1234` or `0.1.0+abc1234-dirty`.
///
/// Computed by `build.rs` (short git SHA plus a `-dirty` suffix for
/// uncommitted changes), with a plain `0.1.0` fallback when git is unavailable.
/// The same string is folded into the Android `versionName` by
/// `scripts/deploy_cooklang_android.sh`, so `dumpsys package org.cooklang.client`
/// reports the commit the device is actually running.
pub fn build_info() -> &'static str {
    option_env!("COOKLANG_BUILD_INFO").unwrap_or("0.1.0")
}

#[cfg(test)]
mod tests {
    #[test]
    fn build_info_has_expected_shape() {
        let info = super::build_info();
        assert!(info.starts_with("0.1.0"), "unexpected build info: {info}");
        if info.len() > "0.1.0".len() {
            assert!(
                info["0.1.0+".len()..].chars().next().is_some(),
                "build info should carry a build tag: {info}"
            );
        }
    }
}
