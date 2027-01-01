//! Writes `src/lib/types/bindings.ts` (DR-03).
//!
//! Since `specta` rc.29 an `Option` field is also optional in TypeScript
//! (`x?: T | null`), because serde accepts a missing one. Kansha always
//! sends the key, and a key the frontend forgets must be a type error, not
//! a silent `None`. So a field may be left out only when Rust says so, with
//! `serde(default)` or `skip_serializing_if`.

use std::path::Path;

use specta::datatype::{DataType, Fields};
use specta_typescript::Typescript;
use tauri_specta::{BuilderConfiguration, LanguageExt};

/// How `specta-serde` recognizes an `Option` field.
const NULLABLE: &str = "specta:nullable";

/// The TypeScript exporter, with `Option` fields required.
pub struct Bindings;

impl LanguageExt for Bindings {
    type Error = specta_typescript::Error;

    fn export(self, cfg: &BuilderConfiguration, path: &Path) -> Result<(), Self::Error> {
        let mut cfg = cfg.clone();
        cfg.types.for_each_named_mut(|named| {
            if let Some(ty) = named.ty.as_mut() {
                require_options(ty);
            }
        });
        Typescript::default().export(&cfg, path)
    }
}

fn require_options(ty: &mut DataType) {
    match ty {
        DataType::Struct(s) => require_in(&mut s.fields),
        DataType::Enum(e) => {
            for (_, variant) in &mut e.variants {
                require_in(&mut variant.fields);
            }
        }
        _ => {}
    }
}

fn require_in(fields: &mut Fields) {
    if let Fields::Named(named) = fields {
        for (_, field) in &mut named.fields {
            field.attributes.remove(NULLABLE);
        }
    }
}
