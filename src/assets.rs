//! Ressources intégrées à l'exécutable (aucun fichier à côté de l'exe).

use gpui::{AssetSource, Result, SharedString};
use std::borrow::Cow;

/// Symbole simplifié pour les petites tailles (barre de titre).
pub const MARK_SMALL: &str = "brand/clickr-mark-small.svg";

pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        Ok(match path {
            MARK_SMALL => Some(Cow::Borrowed(include_bytes!(
                "../assets/brand/clickr-mark-small.svg"
            ))),
            _ => None,
        })
    }

    fn list(&self, _path: &str) -> Result<Vec<SharedString>> {
        Ok(vec![MARK_SMALL.into()])
    }
}
