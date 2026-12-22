//! Exercise the headless executable with real ROMs and isolated output files.

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::{env, fs, io};

use bk::vm1::asm::assemble;
use bk::{BinFile, Bk0010Rom, Config, DiskImage, IMAGE_BYTES, Machine, Model, Roms, Wav};

struct Run {
    dir: tempfile::TempDir,
    cmd: Command,
    roms: Roms,
}

fn cli(model: Model) -> Option<Run> {
    let roms = env::var_os("BK_ROMS")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../roms"));
    let required = match model {
        Model::Bk0010 => Roms::load_bk0010(&roms, Bk0010Rom::Basic),
        Model::Bk0011m => Roms::load_bk0011m(&roms, true),
    };
    let required = match required {
        Ok(roms) => roms,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            eprintln!("skipping: {e}");
            return None;
        }
        Err(e) => panic!("{e}"),
    };
    let dir = tempfile::tempdir().unwrap();
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_bk"));
    cmd.current_dir(&dir)
        .arg("--roms")
        .arg(roms.canonicalize().unwrap());
    if model == Model::Bk0010 {
        cmd.arg("--bk0010");
    }
    Some(Run {
        dir,
        cmd,
        roms: required,
    })
}

// Boot and use the disk ROM's .BBLCK to copy the boot sector to block 5,
// then run the tape motor so --record has samples to save.
fn boot_disk() -> Vec<u8> {
    let src = "NOP
               MOV #5, R0
               MOV #-400, R1
               MOV #1000, R2
               MOV #2000, R3
               JSR PC, @#160004
               MOV #20, @#177716
         DONE: BR DONE";
    let boot = assemble(src, 0o1000).unwrap().bytes;
    let mut disk = vec![0; IMAGE_BYTES];
    disk[..boot.len()].copy_from_slice(&boot);
    disk
}

#[test]
fn restoring_a_dirty_disk_never_overwrites_a_different_image() {
    let Some(mut bk) = cli(Model::Bk0011m) else {
        return;
    };
    let mut m = Machine::new(
        bk.roms.clone(),
        Config {
            fdd: true,
            ..Default::default()
        },
    );
    m.insert_disk(0, DiskImage::new(boot_disk(), false))
        .unwrap();
    for _ in 0..500 {
        m.run_frame();
    }
    // The dirty raw track is still in the controller at the save point.
    let state = m.save_state();
    assert!(m.disk(0).unwrap().dirty);
    fs::write(bk.dir.path().join("a.state"), &state).unwrap();
    let b = bk.dir.path().join("b.dsk");
    let original = vec![2; IMAGE_BYTES];
    fs::write(&b, &original).unwrap();
    let out = bk
        .cmd
        .args(["--disk", "b.dsk", "--restore", "a.state", "--frames", "0"])
        .args(["--save-state", "restored.state"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    assert!(fs::read(b).unwrap() == original);
    assert!(fs::read(bk.dir.path().join("restored.state")).unwrap() == state);
}

#[test]
fn tape_extraction_preserves_all_copies_and_existing_files() {
    let Some(mut bk) = cli(Model::Bk0010) else {
        return;
    };
    let mut tape = Wav {
        rate: 44_100,
        samples: Vec::new(),
    };
    let bin = |id| BinFile {
        address: 0o1000,
        data: vec![id, 0],
    };
    for (id, name) in [(1, "GAME"), (2, "GAME"), (3, "GAME~2")] {
        tape.samples
            .extend(bk::encode_tape(name, &bin(id)).unwrap().to_wav().samples);
    }
    fs::write(bk.dir.path().join("tape.wav"), tape.to_bytes()).unwrap();
    fs::write(bk.dir.path().join("GAME.bin"), b"keep").unwrap();
    let out = bk
        .cmd
        .args(["--wav2bin", "tape.wav", "."])
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    assert_eq!(fs::read(bk.dir.path().join("GAME.bin")).unwrap(), b"keep");
    for (id, name) in [(1, "GAME~2.bin"), (2, "GAME~3.bin"), (3, "GAME~2~2.bin")] {
        assert_eq!(
            fs::read(bk.dir.path().join(name)).unwrap(),
            bin(id).to_bytes()
        );
    }
}

#[test]
fn basic_save_reports_a_missing_tape_directory() {
    let Some(mut bk) = cli(Model::Bk0010) else {
        return;
    };
    let recording = bk.dir.path().join("keep.wav");
    fs::write(&recording, b"old recording").unwrap();
    let out = bk
        .cmd
        .args(["--files", "missing"])
        .args(["--record", "keep.wav"])
        .args(["--type", r#"10 POKE 16000,4321\nCSAVE "T"\n"#])
        .args(["--wait", "400"])
        .output()
        .unwrap();
    assert!(!out.status.success(), "{out:?}");
    let path = PathBuf::from("missing").join("T.COD.bin");
    assert!(
        String::from_utf8_lossy(&out.stderr).contains(path.to_str().unwrap()),
        "{out:?}"
    );
    assert_eq!(fs::read(recording).unwrap(), b"old recording");
}

#[test]
fn wav_starts_with_the_loaded_program() {
    let Some(mut bk) = cli(Model::Bk0010) else {
        return;
    };
    // Alternate the speaker bit on each pass through the delay loop.
    let src = "MOV #220, R1
               MOV #100, R2
         LOOP: MOV R1, @#177716
               MOV #100, R0
        DELAY: SOB R0, DELAY
               XOR R2, R1
               BR LOOP";
    let bin = BinFile {
        address: 0o1000,
        data: assemble(src, 0o1000).unwrap().bytes,
    };
    fs::write(bk.dir.path().join("tone.bin"), bin.to_bytes()).unwrap();
    let out = bk
        .cmd
        .args(["--load", "tone.bin", "--frames", "1", "--wav", "tone.wav"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let wav = Wav::parse(&fs::read(bk.dir.path().join("tone.wav")).unwrap()).unwrap();
    assert!(
        wav.samples.len().abs_diff(wav.rate as usize / 50) <= 1,
        "{} samples",
        wav.samples.len()
    );
    let rising = wav
        .samples
        .windows(2)
        .filter(|s| s[0] <= 0.0 && s[1] > 0.0)
        .count();
    assert!(rising > 10, "expected a tone, got {rising} rising edges");
}

#[test]
fn missing_encoder_leaves_an_existing_tape_alone() {
    let Some(mut bk) = cli(Model::Bk0010) else {
        return;
    };
    let path = bk.dir.path().join("keep.wav");
    fs::write(&path, b"old recording").unwrap();
    let out = bk
        .cmd
        .env("PATH", bk.dir.path())
        .args(["--video", "out.mp4", "--record", "keep.wav"])
        .output()
        .unwrap();
    assert!(!out.status.success(), "{out:?}");
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("ffmpeg"),
        "{out:?}"
    );
    assert_eq!(fs::read(path).unwrap(), b"old recording");
}

#[test]
fn failed_screenshot_preserves_a_partial_frame_of_tape() {
    let Some(mut bk) = cli(Model::Bk0010) else {
        return;
    };
    let mut child = bk
        .cmd
        .args(["--frames", "0", "--debug", "--record", "partial.wav"])
        .args(["--screenshot", "missing/screen.png"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // Turn on the tape motor and loop for less than one frame.
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"e 1000 12737 20 177716 777\npc 1000\ns 1000\n")
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(!out.status.success(), "{out:?}");
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("screen.png"),
        "{out:?}"
    );
    let tape = Wav::parse(&fs::read(bk.dir.path().join("partial.wav")).unwrap()).unwrap();
    assert!(!tape.samples.is_empty());
    assert!(tape.samples.len() < tape.rate as usize / 50);
}

#[test]
fn failed_screenshot_and_recording_still_save_the_disk() {
    let Some(mut bk) = cli(Model::Bk0011m) else {
        return;
    };
    let disk = boot_disk();
    let path = bk.dir.path().join("boot.dsk");
    fs::write(&path, &disk).unwrap();
    let out = bk
        .cmd
        .args(["--disk", "boot.dsk", "--frames", "500"])
        .args(["--record", "missing/tape.wav"])
        .args(["--screenshot", "missing/screen.png"])
        .args(["--save-state", "saved.state"])
        .output()
        .unwrap();
    assert!(!out.status.success(), "{out:?}");
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.contains("screen.png") && err.contains("tape.wav"),
        "{err}"
    );
    let saved = fs::read(path).unwrap();
    assert_eq!(&saved[5 * 512..6 * 512], &disk[..512]);
    assert!(bk.dir.path().join("saved.state").exists());
}
