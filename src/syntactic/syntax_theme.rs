//! The syntax themes: the ones bundled in broot, coming from syntect, and
//! the ones read from .tmTheme files.
//!
//! The bundled themes are the ones from
//!  https://docs.rs/syntect/latest/syntect/highlighting/struct.ThemeSet.html

use {
    crate::{
        conf::ConfError,
        path::{
            PathAnchor,
            path_from,
        },
    },
    serde::{
        Deserialize,
        Deserializer,
    },
    std::{
        path::{
            Path,
            PathBuf,
        },
        str::FromStr,
    },
    syntect::highlighting::{
        Theme,
        ThemeSet,
    },
};

macro_rules! Themes {
    (
        $($enum_name:ident: $syntect_name: literal,)*
    ) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum BundledSyntaxTheme {
            $($enum_name,)*
        }
        impl FromStr for BundledSyntaxTheme {
            type Err = ConfError;
            fn from_str(s: &str) -> Result<Self, Self::Err> {
                use crate::syntactic::BundledSyntaxTheme::*;
                let s = s.to_lowercase();
                $(
                    if s == stringify!($enum_name).to_lowercase() {
                        return Ok($enum_name);
                    }
                    if s == $syntect_name.to_lowercase() {
                        return Ok($enum_name);
                    }
                )*
                Err(ConfError::InvalidSyntaxTheme { name: s.to_string() })
            }
        }
        impl BundledSyntaxTheme {
            pub fn name(self) -> &'static str {
                use crate::syntactic::BundledSyntaxTheme::*;
                match self {
                    $($enum_name => stringify!($enum_name),)*
                }
            }
            pub fn syntect_name(self) -> &'static str {
                use crate::syntactic::BundledSyntaxTheme::*;
                match self {
                    $($enum_name => $syntect_name,)*
                }
            }
        }
        impl Default for BundledSyntaxTheme {
            fn default() -> Self {
                Self::MochaDark
            }
        }
        pub static BUNDLED_SYNTAX_THEMES: &[BundledSyntaxTheme] = &[
            $(crate::syntactic::BundledSyntaxTheme::$enum_name,)*
        ];
    }
}

Themes! {
    GitHub: "InspiredGitHub",
    SolarizedDark: "Solarized (dark)",
    SolarizedLight: "Solarized (light)",
    EightiesDark: "base16-eighties.dark",
    MochaDark: "base16-mocha.dark",
    OceanDark: "base16-ocean.dark",
    OceanLight: "base16-ocean.light",
}

/// A syntax theme as given in configuration: the name of a bundled
/// theme, or the path to a .tmTheme file
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SyntaxThemeSource {
    Bundled(BundledSyntaxTheme),
    File(PathBuf),
}

impl SyntaxThemeSource {
    /// Return the source with a relative file path resolved from the
    /// directory of the given conf file
    pub fn anchored(
        self,
        conf_file: &Path,
    ) -> Self {
        match self {
            Self::File(file) => Self::File(path_from(
                conf_file,
                PathAnchor::Parent,
                &file.to_string_lossy(),
            )),
            bundled => bundled,
        }
    }
}

impl FromStr for SyntaxThemeSource {
    type Err = ConfError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let is_file = Path::new(s)
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("tmtheme"));
        if is_file {
            Ok(Self::File(PathBuf::from(s)))
        } else {
            BundledSyntaxTheme::from_str(s).map(Self::Bundled)
        }
    }
}

impl<'de> Deserialize<'de> for SyntaxThemeSource {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let s = String::deserialize(deserializer)?;
        FromStr::from_str(&s).map_err(serde::de::Error::custom)
    }
}

/// A syntax theme ready to be used for highlighting
#[derive(Debug, Clone)]
pub enum SyntaxTheme {
    Bundled(BundledSyntaxTheme),
    Custom(Box<Theme>),
}

impl Default for SyntaxTheme {
    fn default() -> Self {
        Self::Bundled(BundledSyntaxTheme::default())
    }
}

impl TryFrom<&SyntaxThemeSource> for SyntaxTheme {
    type Error = ConfError;
    fn try_from(source: &SyntaxThemeSource) -> Result<Self, Self::Error> {
        match source {
            SyntaxThemeSource::Bundled(theme) => Ok(Self::Bundled(*theme)),
            SyntaxThemeSource::File(path) => ThemeSet::get_theme(path)
                .map(|theme| Self::Custom(Box::new(theme)))
                .map_err(|e| ConfError::InvalidSyntaxThemeFile {
                    path: path.display().to_string(),
                    details: e.to_string(),
                }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_syntax_theme_source() {
        assert_eq!(
            "MochaDark".parse::<SyntaxThemeSource>().unwrap(),
            SyntaxThemeSource::Bundled(BundledSyntaxTheme::MochaDark),
        );
        assert_eq!(
            "base16-ocean.light".parse::<SyntaxThemeSource>().unwrap(),
            SyntaxThemeSource::Bundled(BundledSyntaxTheme::OceanLight),
        );
        assert_eq!(
            "~/themes/terafox.tmTheme".parse::<SyntaxThemeSource>().unwrap(),
            SyntaxThemeSource::File(PathBuf::from("~/themes/terafox.tmTheme")),
        );
        assert_eq!(
            "nord.TMTHEME".parse::<SyntaxThemeSource>().unwrap(),
            SyntaxThemeSource::File(PathBuf::from("nord.TMTHEME")),
        );
        assert!("MochaDrak".parse::<SyntaxThemeSource>().is_err());
    }
}
