//! The secret engine: a thin adapter over [`secretscan`] (R2-13).
//!
//! secretmask was first built against a stand-in written to the engine's
//! contract. Now this module only re-exports the engine and adds the two
//! choices that belong to the product:
//!
//! - [`scan`] reports every kind (the engine's default options);
//! - [`mask_with`] masks exactly the findings it is given, Invalid ones
//!   included, because secretmask has already chosen what to mask (Invalid
//!   findings are left out by default, `--mask-invalid` and the web app's
//!   chips put them in).
//!
//! [`kind_from_id`] also reads the kind ids that maps saved by the stand-in
//! used (`aws-key-id`, `private-key`, …), so an older map still loads.

pub use secretscan::check::{base62_6, crc32};
pub use secretscan::{
    Entry, Finding, Kind, Map, Masked, Mode, Restored, Verdict, mask, partial, restore,
};

/// Every secret in `text`, sorted by position, not overlapping.
pub fn scan(text: &str) -> Vec<Finding> {
    secretscan::scan(text, &secretscan::Options::default())
}

/// Mask `findings` (sorted, non-overlapping), whatever their verdict,
/// continuing `base`: a value already in it keeps its token.
pub fn mask_with(text: &str, findings: &[Finding], mode: Mode, base: &Map) -> Masked {
    let opts = secretscan::MaskOptions {
        mode,
        mask_invalid: true,
    };
    secretscan::mask_opts(text, findings, &opts, base)
}

/// [`Kind::from_id`], also accepting the ids of the stand-in engine.
pub fn kind_from_id(id: &str) -> Option<Kind> {
    Kind::from_id(id).or(match id {
        "github-pat" => Some(Kind::Github),
        "aws-key-id" => Some(Kind::AwsKeyId),
        "aws-secret" => Some(Kind::AwsSecret),
        "private-key" => Some(Kind::PrivateKey),
        "url-password" => Some(Kind::UrlPassword),
        "secret-value" => Some(Kind::Secret),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_findings_are_masked_when_asked() {
        let t = "token ghp_xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx end";
        let f = scan(t);
        assert_eq!(f.len(), 1);
        assert_eq!(f[0].verdict, Verdict::Invalid);
        let m = mask_with(t, &f, Mode::Full, &Map::default());
        assert_eq!(m.text, "token [GITHUB_TOKEN] end");
    }

    #[test]
    fn stand_in_kind_ids_still_load() {
        assert_eq!(kind_from_id("aws-key-id"), Some(Kind::AwsKeyId));
        assert_eq!(kind_from_id("aws_key_id"), Some(Kind::AwsKeyId));
        assert_eq!(kind_from_id("secret-value"), Some(Kind::Secret));
        assert_eq!(kind_from_id("nope"), None);
    }
}
