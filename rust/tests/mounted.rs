#![cfg(feature = "native-ops")]
use std::os::unix::fs::PermissionsExt;
use std::{fs, io::Write, path::PathBuf};
use terminal_tree::operations::{Engine, Transfer};

#[test]
#[ignore = "requires an isolated, size-limited mount created by CI"]
fn mount_policy_and_real_enospc() {
    assert!(!rustix::process::geteuid().is_root());
    let home = PathBuf::from(std::env::var_os("TT_TEST_HOME").expect("fixture home required"));
    let external =
        PathBuf::from(std::env::var_os("TT_TEST_EXTERNAL_ROOT").expect("fixture mount required"));
    let journal = home.join("journal");
    fs::create_dir(&journal).unwrap();
    fs::set_permissions(&journal, fs::Permissions::from_mode(0o700)).unwrap();
    let e = Engine::new_personal(&home, &journal, std::slice::from_ref(&external), &[]).unwrap();
    let source = home.join("source");
    fs::write(&source, b"preserved data").unwrap();
    assert!(e.destination(&external).is_err());
    assert!(e.destination(&external.join("nested/forbidden")).is_err());
    assert!(e.review(&external.join("nested")).is_err());
    let scoped = Engine::new(&external, &journal).unwrap();
    assert!(scoped
        .destination(&external.join("nested/forbidden"))
        .is_err());
    assert!(scoped
        .create(&external.join("nested/forbidden"), false)
        .is_err());
    assert!(!external.join("nested/forbidden").exists());
    let dest = external.join("small");
    assert!(e
        .transfer(&e.review(&source).unwrap(), &dest, Transfer::Move)
        .is_err());
    assert!(!dest.exists());
    e.transfer(&e.review(&source).unwrap(), &dest, Transfer::Copy)
        .unwrap();
    assert_eq!(fs::read(&dest).unwrap(), b"preserved data");
    let moving = home.join("retained-source");
    fs::write(&moving, b"retained original").unwrap();
    let moved = external.join("retained-target");
    let retained = e
        .move_retaining_source(
            &e.review(&moving).unwrap(),
            &e.destination(&moved).unwrap(),
            &mut |_| Ok(()),
        )
        .unwrap();
    assert!(!moving.exists());
    assert_eq!(fs::read(&moved).unwrap(), b"retained original");
    assert_eq!(fs::read(&retained).unwrap(), b"retained original");
    #[cfg(feature = "paranoid-preview")]
    {
        let id = retained
            .parent()
            .unwrap()
            .file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .strip_prefix(".terminal-tree-copy-")
            .unwrap();
        let recovered = home.join("recovered-source");
        let recovery = e
            .review_retained_recovery(&moving, &moved, id, &mut |_| Ok(()))
            .unwrap();
        e.copy_retained_recovery(&recovery, &e.destination(&recovered).unwrap(), &mut |_| {
            Ok(())
        })
        .unwrap();
        assert_eq!(fs::read(&recovered).unwrap(), b"retained original");
        assert_eq!(fs::read(&retained).unwrap(), b"retained original");
        assert_eq!(fs::read(&moved).unwrap(), b"retained original");
    }

    let interrupted = home.join("interrupted-source");
    fs::write(&interrupted, b"do not lose").unwrap();
    let interrupted_target = external.join("interrupted-target");
    assert!(e
        .move_retaining_source(
            &e.review(&interrupted).unwrap(),
            &e.destination(&interrupted_target).unwrap(),
            &mut |point| {
                if point == "retained-before-publish" {
                    Err(std::io::Error::other("injected interruption"))
                } else {
                    Ok(())
                }
            },
        )
        .is_err());
    assert_eq!(fs::read(&interrupted).unwrap(), b"do not lose");
    assert_eq!(fs::read(&interrupted_target).unwrap(), b"do not lose");
    for (index, point) in ["retained-before-sync", "retained-after-sync"]
        .into_iter()
        .enumerate()
    {
        let source = home.join(format!("interrupted-retention-{index}"));
        let destination = external.join(format!("interrupted-publication-{index}"));
        fs::write(&source, b"retention evidence").unwrap();
        let result = e.move_retaining_source(
            &e.review(&source).unwrap(),
            &e.destination(&destination).unwrap(),
            &mut |seen| {
                if seen == point {
                    Err(std::io::Error::other("injected interruption"))
                } else {
                    Ok(())
                }
            },
        );
        assert!(result.is_err());
        assert!(!source.exists());
        assert_eq!(fs::read(&destination).unwrap(), b"retention evidence");
        let records = e.pending().unwrap();
        let record = records
            .iter()
            .find(|record| record["source"].as_str() == source.to_str())
            .unwrap();
        assert_eq!(record["operation"], "retained-move");
        let retained = PathBuf::from(record["stage"].as_str().unwrap());
        assert!(retained.starts_with(&home));
        assert_eq!(fs::read(retained).unwrap(), b"retention evidence");
    }
    let denied = home.join("denied");
    fs::write(&denied, b"private").unwrap();
    fs::set_permissions(&denied, fs::Permissions::from_mode(0o0)).unwrap();
    assert!(e.review(&denied).is_err());
    fs::set_permissions(&denied, fs::Permissions::from_mode(0o600)).unwrap();
    let big = home.join("large");
    let mut file = fs::File::create(&big).unwrap();
    let block = vec![0x5a; 1024 * 1024];
    for _ in 0..16 {
        file.write_all(&block).unwrap();
    }
    file.sync_all().unwrap();
    let target = external.join("too-large");
    let err = e
        .transfer(&e.review(&big).unwrap(), &target, Transfer::Copy)
        .unwrap_err();
    assert_eq!(err.raw_os_error(), Some(28), "expected ENOSPC, got {err:?}");
    assert!(!target.exists());
    assert_eq!(fs::metadata(&big).unwrap().len(), 16 * 1024 * 1024);
    assert_eq!(fs::read(&source).unwrap(), b"preserved data");
    assert_eq!(fs::read(&dest).unwrap(), b"preserved data");
    assert_eq!(e.pending().unwrap().len(), 4);
    println!("TT_MOUNT_POLICY external copy, cross-device move refusal, nested bind mount refusal, permissions and real ENOSPC passed");
}
