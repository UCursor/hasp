//! Localization tables for `toolbx+` UI strings, aligned with `rustyfiles`'s `look.json`
//! `language` field.
//!
//! Pure Rust (edition 2024), `std`-only, zero external crates, zero `unsafe`.

/// Supported UI languages for `toolbx+`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Lang {
    #[default]
    En,
    Fr,
    Es,
}

impl Lang {
    /// All supported languages.
    pub const ALL: [Lang; 3] = [Lang::En, Lang::Fr, Lang::Es];

    /// Parses a BCP-47 language tag (e.g. `"en"`, `"en-US"`, `"fr-FR"`, `"es-MX"`)
    /// case-insensitively. Falls back to [`Lang::En`] for `"system"` or unknown tags.
    pub fn parse(raw: &str) -> Lang {
        let primary = raw
            .trim()
            .split(['-', '_'])
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();

        match primary.as_str() {
            "fr" => Lang::Fr,
            "es" => Lang::Es,
            "en" | "system" | "" => Lang::En,
            _ => Lang::En,
        }
    }

    /// Returns the canonical two-letter ISO 639-1 language code.
    pub fn code(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::Fr => "fr",
            Lang::Es => "es",
        }
    }
}

/// UI string keys across settings tabs, tray menu, overlays, and notifications.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    TabPicker,
    TabRuler,
    TabLauncher,
    TabHistory,
    TabGeneral,
    TrayPick,
    TrayRuler,
    TrayLaunch,
    TraySettings,
    TrayQuit,
    PickHotkeyTitle,
    PickHotkeySub,
    DefaultFormat,
    LoupeZoom,
    PickNow,
    PickHint,
    RulerHotkeyTitle,
    RulerHotkeySub,
    DefaultUnit,
    AngleSnapTitle,
    RulerNow,
    RulerHint,
    LaunchHotkeyTitle,
    LaunchPlaceholder,
    LaunchManage,
    AddEntry,
    Save,
    Run,
    Remove,
    Browse,
    HistoryTitle,
    ClearAll,
    HistoryEmpty,
    FollowLook,
    ShowToasts,
    StartWithWindows,
    OpenConfig,
    Copied,
    Conflict,
    HistoryCleared,
}

impl Key {
    pub const ALL: [Key; 40] = [
        Key::TabPicker, Key::TabRuler, Key::TabLauncher, Key::TabHistory, Key::TabGeneral,
        Key::TrayPick, Key::TrayRuler, Key::TrayLaunch, Key::TraySettings, Key::TrayQuit,
        Key::PickHotkeyTitle, Key::PickHotkeySub, Key::DefaultFormat, Key::LoupeZoom,
        Key::PickNow, Key::PickHint, Key::RulerHotkeyTitle, Key::RulerHotkeySub,
        Key::DefaultUnit, Key::AngleSnapTitle, Key::RulerNow, Key::RulerHint,
        Key::LaunchHotkeyTitle, Key::LaunchPlaceholder, Key::LaunchManage, Key::AddEntry,
        Key::Save, Key::Run, Key::Remove, Key::Browse, Key::HistoryTitle, Key::ClearAll,
        Key::HistoryEmpty, Key::FollowLook, Key::ShowToasts, Key::StartWithWindows,
        Key::OpenConfig, Key::Copied, Key::Conflict, Key::HistoryCleared,
    ];
}

pub fn tr(lang: Lang, key: Key) -> &'static str {
    match lang {
        Lang::En => tr_en(key),
        Lang::Fr => tr_fr(key),
        Lang::Es => tr_es(key),
    }
}

fn tr_en(key: Key) -> &'static str {
    match key {
        Key::TabPicker => "Color Picker",
        Key::TabRuler => "Screen Ruler",
        Key::TabLauncher => "Launcher",
        Key::TabHistory => "History",
        Key::TabGeneral => "General",
        Key::TrayPick => "Pick Color",
        Key::TrayRuler => "Measure Screen",
        Key::TrayLaunch => "Open Launcher",
        Key::TraySettings => "Settings",
        Key::TrayQuit => "Quit",
        Key::PickHotkeyTitle => "Color Picker Hotkey",
        Key::PickHotkeySub => "Global shortcut to sample any pixel on screen",
        Key::DefaultFormat => "Default Format",
        Key::LoupeZoom => "Loupe Zoom",
        Key::PickNow => "Pick Color Now",
        Key::PickHint => "Click to copy · Tab or wheel for format · Arrows to nudge · Esc to cancel",
        Key::RulerHotkeyTitle => "Screen Ruler Hotkey",
        Key::RulerHotkeySub => "Global shortcut to measure pixels, boxes, and angles",
        Key::DefaultUnit => "Default Unit",
        Key::AngleSnapTitle => "Angle Snap Step",
        Key::RulerNow => "Measure Now",
        Key::RulerHint => "Drag or click twice · Shift lock axis · A angle · U unit · G guides · C clear · Enter copy · Esc",
        Key::LaunchHotkeyTitle => "Launcher Hotkey",
        Key::LaunchPlaceholder => "Type to search apps…",
        Key::LaunchManage => "Manage Entries",
        Key::AddEntry => "Add Entry",
        Key::Save => "Save",
        Key::Run => "Run",
        Key::Remove => "Remove",
        Key::Browse => "Browse…",
        Key::HistoryTitle => "Color History",
        Key::ClearAll => "Clear All",
        Key::HistoryEmpty => "No colors sampled yet.",
        Key::FollowLook => "Follow rustyfiles theme (look.json)",
        Key::ShowToasts => "Show copy notifications",
        Key::StartWithWindows => "Start with Windows",
        Key::OpenConfig => "Open Config Folder",
        Key::Copied => "Copied to clipboard",
        Key::Conflict => "Hotkey already in use",
        Key::HistoryCleared => "History cleared",
    }
}

fn tr_fr(key: Key) -> &'static str {
    match key {
        Key::TabPicker => "Pipette",
        Key::TabRuler => "Règle",
        Key::TabLauncher => "Lanceur",
        Key::TabHistory => "Historique",
        Key::TabGeneral => "Général",
        Key::TrayPick => "Prélever une couleur",
        Key::TrayRuler => "Mesurer à l'écran",
        Key::TrayLaunch => "Ouvrir le lanceur",
        Key::TraySettings => "Paramètres",
        Key::TrayQuit => "Quitter",
        Key::PickHotkeyTitle => "Raccourci de la pipette",
        Key::PickHotkeySub => "Raccourci global pour prélever un pixel à l'écran",
        Key::DefaultFormat => "Format par défaut",
        Key::LoupeZoom => "Zoom de la loupe",
        Key::PickNow => "Prélever maintenant",
        Key::PickHint => "Clic pour copier · Tab/molette pour le format · Flèches pour ajuster · Échap annuler",
        Key::RulerHotkeyTitle => "Raccourci de la règle",
        Key::RulerHotkeySub => "Raccourci global pour mesurer distances, cadres et angles",
        Key::DefaultUnit => "Unité par défaut",
        Key::AngleSnapTitle => "Pas d'aimantation d'angle",
        Key::RulerNow => "Mesurer maintenant",
        Key::RulerHint => "Glisser ou cliquer ×2 · Maj axe · A angle · U unité · G repères · C effacer · Entrée copier · Échap",
        Key::LaunchHotkeyTitle => "Raccourci du lanceur",
        Key::LaunchPlaceholder => "Rechercher une application…",
        Key::LaunchManage => "Gérer les entrées",
        Key::AddEntry => "Ajouter",
        Key::Save => "Enregistrer",
        Key::Run => "Lancer",
        Key::Remove => "Supprimer",
        Key::Browse => "Parcourir…",
        Key::HistoryTitle => "Historique des couleurs",
        Key::ClearAll => "Tout effacer",
        Key::HistoryEmpty => "Aucune couleur prélevée pour le moment.",
        Key::FollowLook => "Suivre le thème rustyfiles (look.json)",
        Key::ShowToasts => "Afficher les notifications de copie",
        Key::StartWithWindows => "Lancer au démarrage de Windows",
        Key::OpenConfig => "Ouvrir le dossier de config",
        Key::Copied => "Copié dans le presse-papiers",
        Key::Conflict => "Raccourci déjà utilisé",
        Key::HistoryCleared => "Historique effacé",
    }
}

fn tr_es(key: Key) -> &'static str {
    match key {
        Key::TabPicker => "Cuentagotas",
        Key::TabRuler => "Regla",
        Key::TabLauncher => "Lanzador",
        Key::TabHistory => "Historial",
        Key::TabGeneral => "General",
        Key::TrayPick => "Tomar color",
        Key::TrayRuler => "Medir pantalla",
        Key::TrayLaunch => "Abrir lanzador",
        Key::TraySettings => "Ajustes",
        Key::TrayQuit => "Salir",
        Key::PickHotkeyTitle => "Atajo del cuentagotas",
        Key::PickHotkeySub => "Atajo global para capturar cualquier píxel en pantalla",
        Key::DefaultFormat => "Formato predeterminado",
        Key::LoupeZoom => "Zoom de la lupa",
        Key::PickNow => "Tomar color ahora",
        Key::PickHint => "Clic para copiar · Tab o rueda para formato · Flechas para ajustar · Esc cancelar",
        Key::RulerHotkeyTitle => "Atajo de la regla",
        Key::RulerHotkeySub => "Atajo global para medir distancias, áreas y ángulos",
        Key::DefaultUnit => "Unidad predeterminada",
        Key::AngleSnapTitle => "Paso de ajuste angular",
        Key::RulerNow => "Medir ahora",
        Key::RulerHint => "Arrastra o haz clic ×2 · Mayús eje · A ángulo · U unidad · G guías · C limpiar · Enter copiar · Esc",
        Key::LaunchHotkeyTitle => "Atajo del lanzador",
        Key::LaunchPlaceholder => "Buscar aplicaciones…",
        Key::LaunchManage => "Gestionar entradas",
        Key::AddEntry => "Añadir entrada",
        Key::Save => "Guardar",
        Key::Run => "Ejecutar",
        Key::Remove => "Eliminar",
        Key::Browse => "Examinar…",
        Key::HistoryTitle => "Historial de colores",
        Key::ClearAll => "Borrar todo",
        Key::HistoryEmpty => "Aún no hay colores guardados.",
        Key::FollowLook => "Seguir el tema de rustyfiles (look.json)",
        Key::ShowToasts => "Mostrar avisos al copiar",
        Key::StartWithWindows => "Iniciar con Windows",
        Key::OpenConfig => "Abrir carpeta de configuración",
        Key::Copied => "Copiado al portapapeles",
        Key::Conflict => "Atajo ya en uso",
        Key::HistoryCleared => "Historial borrado",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lang_parse_bcp47_and_fallbacks() {
        assert_eq!(Lang::default(), Lang::En);
        assert_eq!(Lang::parse("en"), Lang::En);
        assert_eq!(Lang::parse("en-US"), Lang::En);
        assert_eq!(Lang::parse("fr-FR"), Lang::Fr);
        assert_eq!(Lang::parse("  fr_FR  "), Lang::Fr);
        assert_eq!(Lang::parse("es-MX"), Lang::Es);
        assert_eq!(Lang::parse("system"), Lang::En);
        assert_eq!(Lang::parse("de-DE"), Lang::En);
    }

    #[test]
    fn lang_codes() {
        assert_eq!(Lang::En.code(), "en");
        assert_eq!(Lang::Fr.code(), "fr");
        assert_eq!(Lang::Es.code(), "es");
    }

    #[test]
    fn all_lang_key_pairs_are_non_empty() {
        for lang in Lang::ALL {
            for key in Key::ALL {
                assert!(!tr(lang, key).trim().is_empty(), "empty for ({lang:?}, {key:?})");
            }
        }
    }
}
