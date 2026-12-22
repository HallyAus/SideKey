use super::*;
use crate::model::Binding;
use std::path::PathBuf;
use std::process::Command;
fn fixture() -> PathBuf {
    std::env::temp_dir().join(format!(
        "SideKey-pair-{}-{}-{}",
        std::process::id(),
        now(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    ))
}
fn test_data() -> Vec<u8> {
    (0..16387).map(|i| (i % 251) as u8).collect()
}
#[test]
fn local_peer() {
    // Only a newly-created, isolated test fixture supplied by the parent test.
    let Some(root) = std::env::var_os("SIDEKEY_OFFLINE_PAIR_TEST").map(PathBuf::from) else {
        return;
    };
    assert_eq!(root.parent(), Some(std::env::temp_dir().as_path()));
    assert!(root.symlink_metadata().unwrap().is_dir());
    assert!(root
        .file_name()
        .unwrap()
        .to_string_lossy()
        .starts_with("SideKey-pair-"));
    let handoff = root.join("Transfers");
    let list = latest(&handoff).unwrap();
    assert_eq!(list.len(), 3);
    assert_eq!(latest_local(&handoff).unwrap(), list);
    for item in &list {
        match item.header.kind {
            Kind::Text => assert_eq!(receive_text(&handoff, item).unwrap(), "Two PCs\nRésumé 🖱"),
            Kind::Profiles => {
                let cfg = profiles(&handoff, item, false).unwrap();
                assert!(!cfg.start);
                assert!(!cfg.precision && !cfg.indicators && !cfg.battery_history);
                assert_eq!(cfg.keyboard[2].action, 42);
                assert_eq!(cfg.profiles[0].buttons[0].action, 5);
                assert!(profiles(&handoff, item, true).unwrap().start);
            }
            Kind::File => {
                let dest = root.join("received.bin");
                receive_file(&handoff, item, &dest).unwrap();
                assert_eq!(fs::read(&dest).unwrap(), test_data());
                assert!(receive_file(&handoff, item, &dest).is_err());
            }
        }
    }
    send_text(&handoff, "Received on second instance").unwrap();
}
#[test]
fn independent_process_round_trip() {
    let root = fixture();
    fs::create_dir(&root).unwrap();
    let base = root.join("Transfers");
    assert!(latest(&base).unwrap().is_empty());
    let src = root.join("fixture.bin");
    fs::write(&src, test_data()).unwrap();
    send_file(&base, &src, &file_info(&src).unwrap()).unwrap();
    send_text(&base, "Two PCs\nRésumé 🖱").unwrap();
    let mut cfg = Config {
        start: true,
        precision: true,
        indicators: true,
        battery_history: true,
        ..Default::default()
    };
    cfg.keyboard[2] = Binding::preset(42);
    cfg.profiles[0].buttons[0] = Binding::preset(5);
    publish(&base, &cfg).unwrap();
    let output = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "share::tests::local_peer",
            "--test-threads=1",
            "--nocapture",
        ])
        .env("SIDEKEY_OFFLINE_PAIR_TEST", &root)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "peer failure {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let items = latest(&base).unwrap();
    assert_eq!(items.len(), 4);
    assert!(items
        .iter()
        .any(|i| receive_text(&base, i).is_ok_and(|s| s == "Received on second instance")));
    println!("Two local process instances exchanged Unicode text, a 16,387-byte binary file, a profile and a return message, using only a temporary folder.");
    for i in items {
        fs::remove_file(base.join(i.id)).unwrap()
    }
    fs::remove_file(src).unwrap();
    fs::remove_file(root.join("received.bin")).unwrap();
    fs::remove_dir(base).unwrap();
    fs::remove_dir(root).unwrap()
}
#[test]
fn reject_incomplete_and_unsafe_data() {
    for s in [
        "../card",
        r"C:\Windows\abc",
        "a:b",
        "evil\u{202e}exe.txt",
        "test.csv",
        "Data.CsV",
        "NUL.txt",
        "prN",
        "Com1.dat",
        "Lpt¹.txt",
        "COM³",
        "con .png",
        "CONOUT$.txt",
        "new\u{200b}file.png",
        " leading space",
        "..",
        "file.",
        "name ",
    ] {
        assert!(!filename(s))
    }
    let base = fixture();
    fs::create_dir(&base).unwrap();
    assert!(send_text(&base, "bad\0text").is_err());
    assert!(send_text(&base, "").is_err());
    assert!(filename("COM10.txt"));
    assert!(filename("Résumé 🖱.pdf"));
    assert!(!safe_id("sk-.skx"));
    assert!(!safe_id("sk-1234567891234-1-002.skx"));
    assert!(open(&base, "../xyz.skx", false).is_err());
    let item = send_text(&base, "test").unwrap();
    assert!(profiles(&base, &item, true).is_err());
    fs::write(base.join(&item.id), b"SKX2\xff\xff\xff\xff").unwrap();
    assert!(receive_text(&base, &item).is_err());
    assert!(latest(&base).is_err());
    assert!(latest_local(&base).is_err());
    fs::remove_file(base.join(item.id)).unwrap();
    fs::remove_dir(base).unwrap()
}

#[test]
fn only_complete_verified_files_are_published() {
    let base = fixture();
    fs::create_dir(&base).unwrap();
    let h = Header {
        kind: Kind::File,
        name: "sample.bin".into(),
        size: 4,
    };
    for invalid in [&b"123"[..], &b"12345"[..]] {
        assert!(save(&base, h.clone(), invalid).is_err());
        assert_eq!(fs::read_dir(&base).unwrap().count(), 0);
    }
    let item = save(&base, h, &b"1234"[..]).unwrap();
    let path = base.join(&item.id);
    let target = base.join("new.bin");
    let clean = fs::read(&path).unwrap();
    let offset = 8 + u32::from_le_bytes(clean[4..8].try_into().unwrap()) as usize;
    let mut damaged = clean.clone();
    damaged[offset] ^= 1;
    fs::write(&path, damaged).unwrap();
    // The listing reads only the envelope. Receive verifies every byte.
    let listed = latest_local(&base).unwrap();
    assert_eq!(listed, vec![item.clone()]);
    assert!(receive_file(&base, &listed[0], &target).is_err());
    assert!(!target.exists());
    assert_eq!(fs::read_dir(&base).unwrap().count(), 1);

    let name = clean.windows(10).position(|b| b == b"sample.bin").unwrap();
    for pos in [name, offset + 4, clean.len() - 1] {
        let mut changed = clean.clone();
        changed[pos] ^= 1;
        fs::write(&path, changed).unwrap();
        assert!(latest(&base).is_err());
        assert!(receive_file(&base, &item, &target).is_err());
        assert!(!target.exists());
    }
    fs::write(&path, &clean[..clean.len() - FOOTER.len()]).unwrap();
    assert!(latest_local(&base).is_err());
    fs::remove_file(path).unwrap();
    fs::remove_dir(base).unwrap();
}

#[test]
fn same_length_replacement_invalidates_previous_selection() {
    let base = fixture();
    let original = send_text(&base, "first").unwrap();
    let other = send_text(&base, "other").unwrap();
    let first = base.join(&original.id);
    let second = base.join(&other.id);
    fs::write(&first, fs::read(&second).unwrap()).unwrap();
    assert!(receive_text(&base, &original).is_err());
    let mut altered = fs::read(&first).unwrap();
    let offset = altered.len() - TRAILER - 5;
    altered[offset] ^= 1;
    fs::write(&first, altered).unwrap();
    let listed = latest(&base).unwrap();
    let changed = listed.iter().find(|x| x.id == original.id).unwrap();
    assert!(receive_text(&base, changed).is_err());
    fs::write(&first, b"truncated").unwrap();
    assert_eq!(latest(&base).unwrap(), vec![other]);
    fs::remove_file(first).unwrap();
    fs::remove_file(second).unwrap();
    fs::remove_dir(base).unwrap();
}

#[test]
fn final_rename_refuses_a_newly_occupied_destination() {
    let base = fixture();
    fs::create_dir(&base).unwrap();
    let target = base.join("new.bin");
    let result = atomic(&target, |file| {
        file.write_all(b"candidate").map_err(err)?;
        assert!(!target.exists());
        fs::write(&target, b"original").map_err(err)
    });
    assert!(result.is_err());
    assert_eq!(fs::read(&target).unwrap(), b"original");
    assert_eq!(fs::read_dir(&base).unwrap().count(), 1);
    fs::remove_file(target).unwrap();
    fs::remove_dir(base).unwrap();
}

#[test]
fn selected_file_stays_locked_through_confirmation() {
    let root = fixture();
    fs::create_dir(&root).unwrap();
    let source = root.join("selected.bin");
    fs::write(&source, b"1234").unwrap();
    let selected = file_info(&source).unwrap();
    assert_eq!(selected.name, "selected.bin");
    assert_eq!(selected.size, 4);
    assert!(OpenOptions::new().write(true).open(&source).is_err());
    assert!(send_file(&root, &root.join("other.bin"), &selected).is_err());
    let item = send_file(&root, &source, &selected).unwrap();
    drop(selected);
    assert!(OpenOptions::new().write(true).open(&source).is_ok());
    fs::remove_file(root.join(item.id)).unwrap();
    fs::remove_file(source).unwrap();
    fs::remove_dir(root).unwrap();
}

#[test]
fn local_listing_filters_recall_flags_and_retains_newest_twelve() {
    assert!(!online_only(0));
    for flag in [
        FILE_ATTRIBUTE_OFFLINE,
        FILE_ATTRIBUTE_RECALL_ON_OPEN,
        FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS,
    ] {
        assert!(online_only(flag));
    }
    let base = fixture();
    let mut all: Vec<_> = (0..26)
        .map(|_| send_text(&base, "fixture").unwrap())
        .collect();
    all.sort_unstable_by(|a, b| b.id.cmp(&a.id));
    assert_eq!(latest_local(&base).unwrap(), all[..12]);
    assert_eq!(latest(&base).unwrap(), all[..12]);
    for item in all {
        fs::remove_file(base.join(item.id)).unwrap();
    }
    fs::remove_dir(base).unwrap();
}

#[test]
fn checksums_do_not_replace_profile_validation() {
    let base = fixture();
    let mut cfg = Config::default();
    cfg.profiles.clear();
    assert!(publish(&base, &cfg).is_err());
    let data = serde_json::to_vec(&cfg).unwrap();
    let header = Header {
        kind: Kind::Profiles,
        name: "SideKey profiles".into(),
        size: data.len() as u64,
    };
    let item = save(&base, header, &data[..]).unwrap();
    assert!(profiles(&base, &item, false).is_err());
    fs::remove_file(base.join(item.id)).unwrap();
    fs::remove_dir(base).unwrap();
}
