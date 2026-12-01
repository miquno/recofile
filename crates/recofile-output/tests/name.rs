// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests for `SafeName`, the sanitization of untrusted names.

use recofile_output::{MAX_NAME_BYTES, SafeName};

fn safe(name: &str) -> String {
    SafeName::new(name).as_str().to_owned()
}

#[test]
fn keeps_ordinary_names() {
    for name in [
        "report.txt",
        "Holiday photo 2024.jpg",
        "Übersicht.pdf",
        "写真.png",
        ".hidden",
        "archive.tar.gz",
    ] {
        assert_eq!(safe(name), name);
    }
}

#[test]
fn removes_path_traversal_and_absolute_paths() {
    assert_eq!(safe("../../etc/passwd"), ".._.._etc_passwd");
    assert_eq!(safe("/etc/passwd"), "_etc_passwd");
    assert_eq!(safe("..\\..\\Windows\\win.ini"), ".._.._Windows_win.ini");
    assert_eq!(safe("\\\\server\\share\\file"), "__server_share_file");
}

#[test]
fn removes_drive_letters_and_alternate_data_streams() {
    assert_eq!(safe("C:\\Users\\file.txt"), "C__Users_file.txt");
    assert_eq!(safe("file.txt:hidden"), "file.txt_hidden");
    assert_eq!(safe("file.txt::$DATA"), "file.txt__$DATA");
}

#[test]
fn replaces_characters_windows_does_not_allow() {
    assert_eq!(safe("a<b>c\"d|e?f*g"), "a_b_c_d_e_f_g");
}

#[test]
fn replaces_control_and_invisible_formatting_characters() {
    assert_eq!(safe("line\nbreak"), "line_break");
    assert_eq!(safe("nul\0byte"), "nul_byte");
    assert_eq!(safe("tab\there"), "tab_here");
    assert_eq!(safe("del\u{7f}"), "del_");
    assert_eq!(safe("c1\u{85}"), "c1_");
    // A right-to-left override can make "invoice\u{202E}fdp.exe" look like
    // "invoiceexe.pdf".
    assert_eq!(safe("invoice\u{202E}fdp.exe"), "invoice_fdp.exe");
    assert_eq!(safe("zero\u{200B}width"), "zero_width");
    assert_eq!(safe("\u{FEFF}bom"), "_bom");
}

#[test]
fn handles_empty_and_dot_names() {
    assert_eq!(safe(""), "unnamed");
    assert_eq!(safe("."), "unnamed");
    assert_eq!(safe(".."), "unnamed");
    assert_eq!(safe("..."), "unnamed");
    assert_eq!(safe(" . "), "unnamed");
}

#[test]
fn removes_trailing_dots_and_spaces() {
    assert_eq!(safe("name."), "name");
    assert_eq!(safe("name. . "), "name");
    assert_eq!(safe("name.txt  "), "name.txt");
    assert_eq!(safe("  leading"), "  leading");
}

#[test]
fn escapes_reserved_device_names() {
    for name in [
        "CON", "con", "Con", "PRN", "AUX", "NUL", "COM0", "COM1", "com9", "LPT1", "lpt9", "COM¹",
        "LPT³", "CONIN$", "conout$",
    ] {
        assert_eq!(safe(name), format!("_{name}"), "{name}");
    }
    assert_eq!(safe("con.txt"), "_con.txt");
    assert_eq!(safe("NUL.tar.gz"), "_NUL.tar.gz");
    assert_eq!(safe("CON .txt"), "_CON .txt");
    assert_eq!(safe("CON."), "_CON");
}

#[test]
fn keeps_names_that_only_look_like_device_names() {
    for name in ["CONSOLE", "COM10", "LPT", "COM", "NULL.txt", "xCON", "AUX1"] {
        assert_eq!(safe(name), name, "{name}");
    }
}

#[test]
fn shortens_long_names_and_keeps_the_extension() {
    let long = format!("{}.jpg", "a".repeat(400));
    let result = safe(&long);
    assert_eq!(result.len(), MAX_NAME_BYTES);
    assert!(result.ends_with(".jpg"));
    assert!(result.starts_with("aaaa"));
}

#[test]
fn shortens_without_splitting_characters() {
    let long = "ä".repeat(300);
    let result = safe(&long);
    assert!(result.len() <= MAX_NAME_BYTES);
    assert!(result.chars().all(|c| c == 'ä'));

    let emoji = "🦀".repeat(100);
    let result = safe(&emoji);
    assert!(result.len() <= MAX_NAME_BYTES);
    assert!(result.chars().all(|c| c == '🦀'));
}

#[test]
fn drops_long_extensions_when_shortening() {
    let long = format!("name.{}", "x".repeat(400));
    let result = safe(&long);
    assert!(result.len() <= MAX_NAME_BYTES);
    assert!(result.starts_with("name."));
}

#[test]
fn every_result_is_a_single_portable_component() {
    let hostile = [
        "",
        ".",
        "..",
        "/",
        "\\",
        "C:",
        "a/../../b",
        "CON",
        "nul.txt",
        "\u{202E}\u{202E}",
        "\0\0\0",
        "   ",
        "...\u{200B}...",
        &"/".repeat(1000),
        &"é.".repeat(500),
        &format!("{}.", "x".repeat(300)),
        "\u{FFFD}invalid\u{FFFD}",
    ];
    for name in hostile {
        let result = safe(name);
        assert!(!result.is_empty(), "{name:?}");
        assert!(result.len() <= MAX_NAME_BYTES, "{name:?}");
        assert!(result != "." && result != "..", "{name:?}");
        assert!(
            !result.contains(['/', '\\', ':', '<', '>', '"', '|', '?', '*']),
            "{name:?}"
        );
        assert!(!result.chars().any(char::is_control), "{name:?}");
        assert!(!result.ends_with(['.', ' ']), "{name:?}");
    }
}

#[test]
fn debug_output_does_not_contain_the_name() {
    let name = SafeName::new("private-name.txt");
    assert_eq!(format!("{name:?}"), "SafeName { .. }");
}
