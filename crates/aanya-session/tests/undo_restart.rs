use aanya_session::{CheckpointManager, SessionError};
use std::error::Error;
use std::fs;

#[test]
fn write_delete_multi_undo_and_restart_persistence() -> Result<(), Box<dyn Error>> {
    let tmp = tempfile::tempdir()?;
    let ws = tmp.path().join("ws");
    let ckpt_dir = tmp.path().join("checkpoints");
    fs::create_dir_all(&ws)?;

    let target = ws.join("notes.txt");
    let ephem = ws.join("created.txt");
    fs::write(&target, b"v1_original\r\n")?;

    // Process 1: write -> delete -> second write across turns
    {
        let mut mgr = CheckpointManager::open(&ckpt_dir)?;

        // Turn 1: modify target (v1 -> v2) and create ephem
        mgr.begin_turn(1);
        mgr.snapshot_before_write(&target)?;
        mgr.snapshot_before_write(&ephem)?;
        fs::write(&target, b"v2_edited\n")?;
        fs::write(&ephem, b"new_file")?;

        // Turn 2: overwrite target (v2 -> v3)
        mgr.begin_turn(2);
        mgr.snapshot_before_write(&target)?;
        fs::write(&target, b"v3_final\n")?;

        // Turn 3: delete target
        mgr.begin_turn(3);
        mgr.snapshot_before_write(&target)?;
        fs::remove_file(&target)?;
        assert!(!target.exists());
    }

    // Simulated process restart: re-open from ckpt_dir
    let mut mgr2 = CheckpointManager::open(&ckpt_dir)?;

    // First /undo restores deleted file (v3_final)
    mgr2.rewind_last()?;
    assert_eq!(fs::read(&target)?, b"v3_final\n");

    // Second /undo restores v2_edited
    mgr2.rewind_last()?;
    assert_eq!(fs::read(&target)?, b"v2_edited\n");
    assert!(ephem.exists());

    // Simulate another restart before final undo
    drop(mgr2);
    let mut mgr3 = CheckpointManager::open(&ckpt_dir)?;

    // Third /undo restores exact original CRLF bytes and removes created file
    mgr3.rewind_last()?;
    assert_eq!(fs::read(&target)?, b"v1_original\r\n");
    assert!(!ephem.exists());

    // Further rewind returns NoCheckpoints
    assert!(matches!(
        mgr3.rewind_last(),
        Err(SessionError::NoCheckpoints)
    ));
    Ok(())
}
