//! Common ids: `fab://<type>/<id>@<version>`.
//!
//! The same id links a logical object, its USD prim and its AAS asset.

/// `fab://<kind>/<id>`, with `@<version>` when a non-empty version is given.
pub fn fab_uri(kind: &str, id: &str, version: Option<&str>) -> String {
    match version {
        Some(v) if !v.is_empty() => format!("fab://{kind}/{id}@{v}"),
        _ => format!("fab://{kind}/{id}"),
    }
}

/// A valid USD prim name for an id (letters, digits, underscore; no leading digit).
pub fn usd_name(id: &str) -> String {
    let name: String = id.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' }).collect();
    if name.starts_with(|c: char| c.is_ascii_digit()) { format!("_{name}") } else { name }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uri() {
        assert_eq!(fab_uri("tool", "ETCH-01", Some("3")), "fab://tool/ETCH-01@3");
        assert_eq!(fab_uri("tool", "ETCH-01", None), "fab://tool/ETCH-01");
        assert_eq!(fab_uri("tool", "ETCH-01", Some("")), "fab://tool/ETCH-01");
    }

    #[test]
    fn usd() {
        assert_eq!(usd_name("1-bay"), "_1_bay");
        assert_eq!(usd_name("ETCH-01"), "ETCH_01");
        assert_eq!(usd_name("bay é"), "bay__");
        assert_eq!(usd_name(""), "");
    }
}
