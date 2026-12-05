//! `fs` tests: the path base, the absolute answer, and the document readers.

use super::*;
use std::io::Write;

/// A .docx is a zip with word/document.xml inside; build the smallest real one.
fn docx(body: &str) -> Vec<u8> {
    let mut buffer = std::io::Cursor::new(Vec::new());
    {
        let mut writer = zip::ZipWriter::new(&mut buffer);
        let options: zip::write::SimpleFileOptions = Default::default();
        writer.start_file("word/document.xml", options).unwrap();
        writer
            .write_all(format!("<w:document><w:body>{body}</w:body></w:document>").as_bytes())
            .unwrap();
        writer.finish().unwrap();
    }
    buffer.into_inner()
}

fn text_of(out: &Result<CallToolResult, rmcp::ErrorData>) -> String {
    let out = out.as_ref().expect("the tool answers, never errors");
    serde_json::to_value(out).unwrap()["content"][0]["text"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

fn scratch_base(name: &str) -> PathBuf {
    let dir = std::env::temp_dir()
        .join("bionichat-fs-tests")
        .join(format!("{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("scratch base");
    dir
}

#[test]
fn a_relative_write_answers_with_the_path_it_wrote() {
    // The bug this fixes: the answer repeated the caller's string, so the
    // file could not be found without searching the drive.
    let base = scratch_base("write-path");
    let fs = Fs::new(base.clone());
    let mut args = Map::new();
    args.insert("path".into(), json!("notes/today.md"));
    args.insert("content".into(), json!("hello"));
    let text = text_of(&fs.call("write", &args));
    let written = base.join("notes").join("today.md");
    assert!(written.is_file(), "{text}");
    assert!(
        text.contains(&written.display().to_string()),
        "the answer must name the absolute path: {text}"
    );
    assert!(text.contains("wrote 5 bytes"), "{text}");
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn a_relative_edit_answers_with_the_path_it_edited() {
    let base = scratch_base("edit-path");
    let fs = Fs::new(base.clone());
    let mut write = Map::new();
    write.insert("path".into(), json!("a.txt"));
    write.insert("content".into(), json!("one two"));
    let _ = fs.call("write", &write);
    let mut edit = Map::new();
    edit.insert("path".into(), json!("a.txt"));
    edit.insert("oldString".into(), json!("two"));
    edit.insert("newString".into(), json!("three"));
    let text = text_of(&fs.call("edit", &edit));
    assert!(
        text.contains(&base.join("a.txt").display().to_string()),
        "the answer must name the absolute path: {text}"
    );
    assert_eq!(std::fs::read_to_string(base.join("a.txt")).unwrap(), "one three");
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn an_absolute_path_is_used_as_given() {
    let base = scratch_base("absolute");
    let elsewhere = std::env::temp_dir().join(format!("bionichat-fs-elsewhere-{}", std::process::id()));
    std::fs::create_dir_all(&elsewhere).unwrap();
    let target = elsewhere.join("outside.md");
    let fs = Fs::new(base.clone());
    let mut args = Map::new();
    args.insert("path".into(), json!(target.display().to_string()));
    args.insert("content".into(), json!("x"));
    let text = text_of(&fs.call("write", &args));
    assert!(target.is_file(), "an absolute path must not be joined to the base: {text}");
    assert!(!base.join("outside.md").exists());
    let _ = std::fs::remove_dir_all(&base);
    let _ = std::fs::remove_dir_all(&elsewhere);
}

#[test]
fn a_path_that_climbs_above_the_base_is_refused() {
    let base = scratch_base("climb");
    let fs = Fs::new(base.clone());
    let mut args = Map::new();
    args.insert("path".into(), json!("../escape.md"));
    args.insert("content".into(), json!("x"));
    let text = text_of(&fs.call("write", &args));
    assert!(text.contains("climbs above the base"), "{text}");
    assert!(!base.join("../escape.md").exists());
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn a_failed_edit_names_the_path_it_tried() {
    let base = scratch_base("edit-missing");
    let fs = Fs::new(base.clone());
    let mut args = Map::new();
    args.insert("path".into(), json!("absent.txt"));
    args.insert("oldString".into(), json!("a"));
    args.insert("newString".into(), json!("b"));
    let text = text_of(&fs.call("edit", &args));
    assert!(
        text.contains(&base.join("absent.txt").display().to_string()),
        "{text}"
    );
    let _ = std::fs::remove_dir_all(&base);
}

#[cfg(unix)]
#[test]
fn a_write_the_os_refuses_names_the_path_it_tried() {
    // A file the process cannot open for writing: the message must name it.
    use std::os::unix::fs::PermissionsExt as _;
    let base = scratch_base("write-refused");
    let target = base.join("locked.md");
    std::fs::write(&target, b"x").unwrap();
    std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o400)).unwrap();
    let fs = Fs::new(base.clone());
    let mut args = Map::new();
    args.insert("path".into(), json!("locked.md"));
    args.insert("content".into(), json!("y"));
    let text = text_of(&fs.call("write", &args));
    std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o600)).unwrap();
    assert!(text.contains(&target.display().to_string()), "{text}");
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn a_write_into_a_missing_parent_names_the_path_it_tried() {
    // A directory that cannot be created: the message must say which path.
    let base = scratch_base("bad-parent");
    std::fs::write(base.join("taken"), b"x").unwrap();
    let fs = Fs::new(base.clone());
    let mut args = Map::new();
    args.insert("path".into(), json!("taken/child.md"));
    args.insert("content".into(), json!("x"));
    let text = text_of(&fs.call("write", &args));
    assert!(
        text.contains(&base.join("taken").join("child.md").display().to_string()),
        "{text}"
    );
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn a_missing_file_is_named_by_its_absolute_path() {
    let base = scratch_base("read-missing");
    let fs = Fs::new(base.clone());
    let mut args = Map::new();
    args.insert("path".into(), json!("absent.txt"));
    let text = text_of(&fs.call("read", &args));
    assert!(
        text.contains(&base.join("absent.txt").display().to_string()),
        "a read failure must say where it looked: {text}"
    );
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn docx_keeps_paragraphs_and_tabs() {
    let bytes = docx(
        "<w:p><w:r><w:t>First line</w:t></w:r></w:p>\
         <w:p><w:r><w:t>Module</w:t></w:r><w:r><w:tab/><w:t>Marks</w:t></w:r></w:p>",
    );
    let text = docx_text(&bytes).expect("a real docx must read");
    assert!(text.contains("First line"));
    assert!(text.contains("Module\tMarks"), "tab must survive: {text:?}");
    assert_eq!(text.matches('\n').count(), 2, "one line per paragraph");
}

#[test]
fn encrypted_or_renamed_doc_is_named_as_such() {
    let mut ole = vec![0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
    ole.extend_from_slice(&[0u8; 64]);
    let error = docx_text(&ole).unwrap_err();
    assert!(error.contains("password protected"), "{error}");
}

#[test]
fn a_pdf_named_docx_is_not_read_as_text() {
    let error = docx_text(b"%PDF-1.7 not a zip at all").unwrap_err();
    assert!(error.contains("zip") || error.contains("archive"), "{error}");
}
