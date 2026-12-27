//! The real Trash (Linux): a file sent there with the system bin comes back
//! with put_back. Own test binary, since it points the Trash at a temp folder.
#![cfg(all(unix, not(target_os = "macos")))]

use murmur_core::files::{recycle, Bin, SystemBin};

#[test]
fn a_file_goes_to_the_trash_and_comes_back() {
    let home = tempfile::tempdir().unwrap();
    std::env::set_var("XDG_DATA_HOME", home.path().join("data"));
    std::fs::create_dir_all(home.path().join("data/Trash")).unwrap();
    let dir = tempfile::tempdir_in(home.path()).unwrap();
    let file = dir.path().join("song.opus");
    std::fs::write(&file, b"music").unwrap();

    recycle(&SystemBin, &file).unwrap();
    assert!(!file.exists());
    assert!(home.path().join("data/Trash/files/song.opus").exists());

    assert!(SystemBin.put_back(&file).unwrap());
    assert_eq!(std::fs::read(&file).unwrap(), b"music");
    // Nothing left to put back.
    assert!(!SystemBin.put_back(&file).unwrap());
}

#[test]
fn a_folder_is_never_binned() {
    let dir = tempfile::tempdir().unwrap();
    assert!(recycle(&SystemBin, dir.path()).is_err());
    assert!(dir.path().exists());
}
