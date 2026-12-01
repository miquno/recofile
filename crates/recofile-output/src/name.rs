// SPDX-License-Identifier: GPL-3.0-or-later

use std::fmt;

/// The maximum length of a [`SafeName`] in bytes (UTF-8).
///
/// File systems allow 255 bytes or 255 UTF-16 units per name. The limit
/// leaves room for a collision suffix such as ` (999)` and for
/// [`PARTIAL_SUFFIX`](crate::PARTIAL_SUFFIX).
pub const MAX_NAME_BYTES: usize = 232;

/// The name used when nothing usable is left of an untrusted name.
const FALLBACK: &str = "unnamed";

/// Extensions longer than this are not kept when a name is shortened.
const MAX_KEPT_EXTENSION_BYTES: usize = 16;

/// A file or directory name that is safe to create on Linux, macOS, and
/// Windows.
///
/// Names from disk metadata are untrusted. [`SafeName::new`] applies the
/// same rules on every platform, so recovered files can later be copied
/// between systems:
///
/// - The result is always a single, non-empty path component: path
///   separators (`/`, `\`), drive and stream separators (`:`), and the other
///   characters Windows does not allow (`<`, `>`, `"`, `|`, `?`, `*`) are
///   replaced with `_`.
/// - Control characters and invisible formatting characters (for example
///   right-to-left overrides that could disguise an extension) are replaced
///   with `_`.
/// - Trailing dots and spaces are removed. Empty names, `.`, and `..` become
///   `unnamed`.
/// - Reserved device names (`CON`, `PRN`, `AUX`, `NUL`, `COM0`–`COM9`,
///   `LPT0`–`LPT9`, also with superscript digits, `CONIN$`, `CONOUT$`) get a
///   leading `_`, with or without an extension and in any letter case.
/// - Names are shortened to [`MAX_NAME_BYTES`] without splitting a
///   character, keeping a short extension.
///
/// Invalid encodings are the job of the parser that reads the name: it
/// decodes the name with replacement characters (U+FFFD) before calling
/// [`SafeName::new`].
///
/// The [`Debug`](fmt::Debug) output does not show the name.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct SafeName(String);

impl SafeName {
    /// Creates a safe name from an untrusted name.
    pub fn new(untrusted: &str) -> Self {
        let replaced: String = untrusted
            .chars()
            .map(|c| if is_forbidden(c) { '_' } else { c })
            .collect();
        let shortened = shorten(&replaced);
        let trimmed = shortened.trim_end_matches(['.', ' ']);
        if trimmed.is_empty() {
            return Self(FALLBACK.to_owned());
        }
        if is_reserved_device_name(trimmed) {
            return Self(format!("_{trimmed}"));
        }
        Self(trimmed.to_owned())
    }

    /// Returns the name.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Returns the name with a collision suffix such as ` (2)` before the
    /// extension, or the name itself for `0`.
    ///
    /// The result stays within 255 bytes for any `number` up to 999, also
    /// with [`PARTIAL_SUFFIX`](crate::PARTIAL_SUFFIX) appended.
    pub(crate) fn with_collision_number(&self, number: u32) -> Self {
        if number == 0 {
            return self.clone();
        }
        let (stem, extension) = match self.0.rfind('.') {
            Some(dot) if dot > 0 => self.0.split_at(dot),
            _ => (self.0.as_str(), ""),
        };
        Self(format!("{stem} ({number}){extension}"))
    }
}

impl fmt::Debug for SafeName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SafeName").finish_non_exhaustive()
    }
}

/// Characters that must not appear in a name on any supported platform.
fn is_forbidden(c: char) -> bool {
    matches!(c, '/' | '\\' | ':' | '<' | '>' | '"' | '|' | '?' | '*')
        || c.is_control()
        || is_invisible_format(c)
}

/// Invisible formatting characters that can make a name look different
/// from what it is, such as bidirectional overrides and zero-width
/// characters.
fn is_invisible_format(c: char) -> bool {
    matches!(
        c,
        '\u{00AD}'
            | '\u{061C}'
            | '\u{180E}'
            | '\u{200B}'..='\u{200F}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2060}'..='\u{2064}'
            | '\u{2066}'..='\u{206F}'
            | '\u{FEFF}'
            | '\u{FFF9}'..='\u{FFFB}'
    )
}

/// Device names that Windows reserves in every directory, compared without
/// letter case and without extension.
fn is_reserved_device_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name).trim_end_matches(' ');
    let upper = stem.to_uppercase();
    if matches!(
        upper.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) {
        return true;
    }
    let Some(digit) = upper
        .strip_prefix("COM")
        .or_else(|| upper.strip_prefix("LPT"))
    else {
        return false;
    };
    let mut chars = digit.chars();
    matches!(
        (chars.next(), chars.next()),
        (Some('0'..='9' | '\u{00B9}' | '\u{00B2}' | '\u{00B3}'), None)
    )
}

/// Shortens `name` to at most [`MAX_NAME_BYTES`] bytes without splitting a
/// character, keeping a short extension if there is one.
fn shorten(name: &str) -> String {
    if name.len() <= MAX_NAME_BYTES {
        return name.to_owned();
    }
    let extension = name
        .rfind('.')
        .filter(|&dot| dot > 0)
        .and_then(|dot| name.get(dot..))
        .filter(|extension| extension.len() <= MAX_KEPT_EXTENSION_BYTES)
        .unwrap_or("");
    let budget = MAX_NAME_BYTES.saturating_sub(extension.len());
    let mut stem = String::new();
    for c in name.chars() {
        if stem.len().saturating_add(c.len_utf8()) > budget {
            break;
        }
        stem.push(c);
    }
    stem.push_str(extension);
    stem
}
