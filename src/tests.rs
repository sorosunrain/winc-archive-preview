use super::*;
use crate::{
    android::{Dex, Manifest},
    archive::{human, Kind, Tree},
};
use std::collections::HashMap;

#[test]
fn dex_counts_defined_and_external_methods_separately() {
    fn word(bytes: &mut [u8], at: usize, n: u32) {
        bytes[at..at + 4].copy_from_slice(&n.to_le_bytes())
    }
    let mut b = vec![0; 228];
    b[..8].copy_from_slice(b"dex\n035\0");
    for (off, n) in [
        (32, 228),
        (36, 112),
        (40, 0x12345678),
        (56, 3),
        (60, 112),
        (64, 2),
        (68, 124),
        (88, 2),
        (92, 132),
        (96, 1),
        (100, 148),
        (112, 180),
        (116, 192),
        (120, 204),
        (128, 1),
        (136, 2),
        (140, 1),
        (144, 2),
        (172, 216),
    ] {
        word(&mut b, off, n)
    }
    b[180..187].copy_from_slice(b"\x05La/C;\0");
    b[192..199].copy_from_slice(b"\x05Lb/D;\0");
    b[204..209].copy_from_slice(b"\x03run\0");
    b[216..223].copy_from_slice(&[0, 0, 1, 0, 0, 1, 0]);
    let mapping = HashMap::from([("a.C".to_string(), "example.Main".to_string())]);
    let dex = Dex::parse(&b, &mapping).unwrap();
    assert_eq!(dex.classes, 1);
    assert_eq!(dex.tree.nodes[0].defined, 1);
    assert_eq!(dex.tree.nodes[0].refs, 2);
    assert!(dex
        .tree
        .nodes
        .iter()
        .any(|n| n.name == "Main" && !n.external));
    assert!(dex.tree.nodes.iter().any(|n| n.name == "D" && n.external));
    word(&mut b, 172, u32::MAX);
    assert!(Dex::parse(&b, &mapping).is_err());
}

#[test]
fn manifest_rejects_truncated_android_chunks() {
    for end in 0..=12 {
        let bytes = [3, 0, 8, 0, 48, 0, 0, 0, 1, 0, 28, 0];
        assert!(Manifest::decode(&bytes[..end]).is_err());
    }
    let xml =
        br#"<manifest package="org.sample" android:versionName="2.3" android:versionCode="14"/>"#;
    let summary = Manifest::decode(xml).unwrap();
    assert_eq!(
        (
            summary.package.as_str(),
            summary.version.as_str(),
            summary.code.as_str()
        ),
        ("org.sample", "2.3", "14")
    );
}

#[test]
fn find_retains_nested_paths_and_respects_sorting() {
    let mut tree = Tree::new(false);
    let f = tree.descend(0, "文档").unwrap();
    let a = tree.add(f, "one.TXT", Kind::File);
    let b = tree.add(f, "two.txt", Kind::File);
    tree.nodes[b].packed = 20;
    tree.rebuild("");
    assert_eq!(tree.visible, [0, f]);
    tree.order();
    tree.rebuild("文档/");
    assert_eq!(tree.visible, [b, a]);
    tree.rebuild(".txt");
    assert_eq!(tree.visible, [b, a]);
    tree.reveal(a);
    tree.rebuild("");
    assert_eq!(tree.visible, [0, f, b, a]);
    assert_eq!(human(29749), "29.1 KB");
}

#[test]
fn frame_target_is_never_created_or_overwritten() {
    use std::fs::File;
    let root = std::env::temp_dir().join(format!("winc-view-test-{}", std::process::id()));
    let builder = &mut std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(builder, 0o700);
    builder.create(&root).unwrap();
    let target = root.join("frame");
    assert!(write_frame(&target, b"pixels").is_err());
    File::create_new(&target).unwrap();
    write_frame(&target, b"pixels").unwrap();
    assert!(write_frame(&target, b"overwrite").is_err());
    assert_eq!(std::fs::read(&target).unwrap(), b"pixels");
    let empty = root.join("other");
    File::create_new(&empty).unwrap();
    let link = root.join("link");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&empty, &link).unwrap();
    #[cfg(windows)]
    std::fs::hard_link(&empty, &link).unwrap();
    assert!(write_frame(&link, b"pixels").is_err());
    assert_eq!(std::fs::metadata(empty).unwrap().len(), 0);
    std::fs::remove_dir_all(root).unwrap();
}
