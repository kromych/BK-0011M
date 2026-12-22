//! `bk`: run the BK-0011M (or BK-0010) emulator in a window, or headless to
//! take a screenshot.

mod console;
mod font;
mod hostkey;
mod keys;
mod panel;
mod sound;
mod window;

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process;

use bk::{
    BinFile, Bk0010Rom, Config, DirFiles, DiskImage, Machine, Model, Monitor, Roms, SCREEN_HEIGHT,
    SCREEN_WIDTH, TapeSignal, Wav,
};

const USAGE: &str = "\
usage: bk [options]

  --roms DIR         directory with the ROM files (default: ./roms)
  --bk0010           emulate a BK-0010.01 (monitor and BASIC) instead of a
                     BK-0011M
  --focal            with --bk0010: the original BK-0010 (FOCAL instead of
                     BASIC)
  --mono             black-and-white monitor instead of color
  --fdd              floppy controller fitted (its ROM at 160000; on a
                     BK-0010, also 16 KB of RAM at 120000 in place of BASIC)
  --disk FILE        put a disk image (800 KB, .img/.bkd/.dsk) in the next
                     drive, 0 to 3; implies --fdd. Changes are written back
                     to the file on exit unless it is read-only
  --load FILE        load a .bin program after booting and start it
  --start ADDR       start address for --load, octal (default: the load
                     address, or 1000 if that's lower)
  --files DIR        fast tape: when a program loads or saves a named file,
                     use .bin files in DIR (default: the directory of --load)
  --tape FILE        put a recorded tape (.wav or .mp3, or either gzipped) in
                     the recorder; it plays while the BK runs the tape motor
  --record FILE.wav  record what the BK writes to tape, saved on exit
  --ay               an AY-3-8910 sound chip on the parallel port
  --covox            a Covox (8-bit DAC) on the parallel port
  --printer FILE     a printer on the parallel port (instead of a joystick):
                     what the BK prints (BASIC LPRINT, BOS's printer calls)
                     is added to FILE as text
  --serial-in FILE   BK-0010: the serial line's far end sends FILE's bytes
                     to the BK (the monitor's EMT 44 and 50 receive them)
                     With --restore, the saved input queue takes over.
  --serial-out FILE  BK-0010: what the BK sends on the serial line (EMT 42,
                     46) is added to FILE, as raw bytes
  --irq2-50hz        BK-0010: a 50 Hz interrupt on vector 100 once a program
                     has set the vector (FOCAL's FCLK counts them)
  --mute             no sound
  --tape-sound       hear the tape being read, as from the cassette recorder;
                     it then plays at its real speed (Alt+T switches)
  --no-motor-control the recorder isn't wired to the BK's motor relay: once
                     the BK starts the motor, the tape plays to its end, as
                     some protected tapes need (Alt+R switches)
  --invert-tape      invert the recording's signal, for loaders that need
                     the other polarity (Alt+I switches)
  --state FILE       where Alt+S saves the machine state and Alt+L loads it
                     (default: bk0011m.state or bk0010.state)
  --restore FILE     start from a saved state (same model, ROMs and devices)
                     Only matching mounted disks keep their write-back paths.
  --save-state FILE  headless: save the machine state when done
  --keys FILE        remap the keyboard from an INI file (default: bk-keys.ini
                     in the current directory, if there is one)
  --write-keys FILE  write the key map in use to FILE as an INI file, as a
                     starting point for your own, and exit
  --bin2wav FILE.bin OUT.wav
                     write FILE.bin as a tape recording in the standard BK
                     format, for a real BK or --tape, and exit
  --tape-name NAME   the name on the tape for --bin2wav (default: the file
                     name, without .bin, up to 16 characters)
  --wav2bin FILE DIR read every file on a tape recording (.wav or .mp3)
                     through the BK-0010 monitor ROM, write each to
                     DIR/NAME.bin, numbering collisions, and exit
  --symbols FILE     names for the debugger (NAME = ADDR lines, as the
                     assembler writes with a 4th argument); the ROMs' names
                     come from ./annotations if it is there. Repeatable
  --debug            start stopped in the debugger, which reads commands
                     from the terminal (h for help). Headless, it runs the
                     commands from stdin after the other options are done
  --frames N         headless: run N frames (default 150), then exit
  --type TEXT        headless: type TEXT after booting (\\n = Enter, \\NNN = key
                     code in octal up to 377, e.g. \\017 for ЛАТ or \\201 for
                     ПОВТ, \\p = pause for 1 second; Russian letters are typed
                     in РУС mode, switching back to ЛАТ after them)
  --wait N           headless: frames to run after typing (default 50)
  --screenshot FILE  headless: save the screen as PNG when done
  --video FILE       headless: record the whole run, picture and sound, as a
                     video (MP4; needs ffmpeg)
  --panel            with --screenshot or --video: include the keyboard
                     panel, as the window shows it
  --wav FILE         headless: save the sound as a WAV file

Keys (by default; --keys remaps them): letters, digits and punctuation as
on a US keyboard; left Ctrl = АР2, right Ctrl = СУ; Home = ЛАТ, End = РУС
(also F11, F10); Esc = STOP (also F12); F1 ПОВТ, F2 КТ, F3 =|=>|,
F4 |<==, F5 |==>, F6 ИНД СУ, F7 БЛОК РЕД, F8 ШАГ, F9 СБР.

Emulator commands (Cmd also works on a Mac): Alt+O opens a file (a .bin
program is loaded and started, a .wav or .mp3 goes in the tape recorder,
a disk image in drive 0, a .state is restored), Alt+S saves the state,
Alt+L loads it, Alt+D stops in the debugger, Alt+V types the text on the
clipboard into the BK, Alt+F fast-forwards the tape being read until it
stops (or not, pressed again), Alt+M
switches between the color and mono monitors (programs using 512-dot mode
look right only in mono), Alt+T switches the tape sound on and off, Alt+R
switches the recorder's motor control (see --no-motor-control), Alt+I
inverts the tape signal (see --invert-tape). The
emulator also runs fast by itself while the tape moves with a recording to
play or record, unless the tape sound is on.

The numeric keypad (8 4 6 2, fire 0 and 5) and any gamepad are a joystick
on the parallel port. The keyboard under the screen shows the keys
pressed; click its keys to type them (АР2, СУ and the register key ⇧ latch
for the next key), and click the СЕТЬ light to switch the power off and on
(a cold start: RAM is cleared). Close the window to quit.";

/// Frames to let the firmware boot before a program is loaded.
const BOOT_FRAMES: u64 = 150;

struct Options {
    roms: PathBuf,
    model: Model,
    bk0010_rom: Bk0010Rom,
    load: Option<PathBuf>,
    start: Option<u16>,
    config: Config,
    frames: Option<u64>,
    text: Option<String>,
    screenshot: Option<PathBuf>,
    video: Option<PathBuf>,
    files: Option<PathBuf>,
    disks: Vec<PathBuf>,
    tape: Option<PathBuf>,
    record: Option<PathBuf>,
    wav: Option<PathBuf>,
    mute: bool,
    tape_sound: bool,
    no_motor_control: bool,
    invert_tape: bool,
    wait: u64,
    state: Option<PathBuf>,
    restore: Option<PathBuf>,
    save_state: Option<PathBuf>,
    debug: bool,
    keys: Option<PathBuf>,
    write_keys: Option<PathBuf>,
    printer: Option<PathBuf>,
    serial_in: Option<PathBuf>,
    serial_out: Option<PathBuf>,
    symbols: Vec<PathBuf>,
    panel: bool,
    bin2wav: Option<(PathBuf, PathBuf)>,
    wav2bin: Option<(PathBuf, PathBuf)>,
    tape_name: Option<String>,
}

fn parse_args() -> Result<Options, String> {
    let mut o = Options {
        roms: PathBuf::from("roms"),
        model: Model::Bk0011m,
        bk0010_rom: Bk0010Rom::Basic,
        load: None,
        start: None,
        config: Config::default(),
        frames: None,
        text: None,
        screenshot: None,
        video: None,
        files: None,
        disks: Vec::new(),
        tape: None,
        record: None,
        wav: None,
        mute: false,
        tape_sound: false,
        no_motor_control: false,
        invert_tape: false,
        wait: 50,
        state: None,
        restore: None,
        save_state: None,
        debug: false,
        keys: None,
        write_keys: None,
        printer: None,
        serial_in: None,
        serial_out: None,
        symbols: Vec::new(),
        panel: false,
        bin2wav: None,
        wav2bin: None,
        tape_name: None,
    };
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let mut value = |name: &str| args.next().ok_or(format!("{name} needs a value"));
        match arg.as_str() {
            "--roms" => o.roms = value("--roms")?.into(),
            "--bk0010" => o.model = Model::Bk0010,
            "--focal" => o.bk0010_rom = Bk0010Rom::Focal,
            "--load" => o.load = Some(value("--load")?.into()),
            "--start" => {
                let v = value("--start")?;
                o.start =
                    Some(u16::from_str_radix(&v, 8).map_err(|_| "--start needs an octal address")?)
            }
            "--files" => o.files = Some(value("--files")?.into()),
            "--disk" => {
                o.disks.push(value("--disk")?.into());
                o.config.fdd = true;
            }
            "--tape" => o.tape = Some(value("--tape")?.into()),
            "--record" => o.record = Some(value("--record")?.into()),
            "--wav" => o.wav = Some(value("--wav")?.into()),
            "--mute" => o.mute = true,
            "--tape-sound" => o.tape_sound = true,
            "--no-motor-control" => o.no_motor_control = true,
            "--invert-tape" => o.invert_tape = true,
            "--state" => o.state = Some(value("--state")?.into()),
            "--restore" => o.restore = Some(value("--restore")?.into()),
            "--save-state" => o.save_state = Some(value("--save-state")?.into()),
            "--debug" => o.debug = true,
            "--symbols" => o.symbols.push(value("--symbols")?.into()),
            "--keys" => o.keys = Some(value("--keys")?.into()),
            "--panel" => o.panel = true,
            "--write-keys" => o.write_keys = Some(value("--write-keys")?.into()),
            "--bin2wav" => {
                let from = value("--bin2wav")?;
                o.bin2wav = Some((from.into(), value("--bin2wav")?.into()));
            }
            "--wav2bin" => {
                let from = value("--wav2bin")?;
                o.wav2bin = Some((from.into(), value("--wav2bin")?.into()));
            }
            "--tape-name" => o.tape_name = Some(value("--tape-name")?),
            "--wait" => {
                o.wait = value("--wait")?
                    .parse()
                    .map_err(|_| "--wait needs a number")?
            }
            "--mono" => o.config.monitor = Monitor::Mono,
            "--fdd" => o.config.fdd = true,
            "--ay" => o.config.ay = true,
            "--covox" => o.config.covox = true,
            "--printer" => {
                o.printer = Some(value("--printer")?.into());
                o.config.printer = true;
            }
            "--serial-in" => {
                o.serial_in = Some(value("--serial-in")?.into());
                o.config.serial = true;
            }
            "--serial-out" => {
                o.serial_out = Some(value("--serial-out")?.into());
                o.config.serial = true;
            }
            "--irq2-50hz" => o.config.irq2_50hz = true,
            "--frames" => {
                o.frames = Some(
                    value("--frames")?
                        .parse()
                        .map_err(|_| "--frames needs a number")?,
                )
            }
            "--type" => o.text = Some(unescape(&value("--type")?)?),
            "--screenshot" => o.screenshot = Some(value("--screenshot")?.into()),
            "--video" => o.video = Some(value("--video")?.into()),
            "-h" | "--help" => return Err(String::new()),
            _ => return Err(format!("unknown option {arg}")),
        }
    }
    Ok(o)
}

fn report(result: Result<(), String>) -> i32 {
    match result {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("bk: {e}");
            1
        }
    }
}

/// Attempt every independent output, even if an earlier one failed.
fn combine(results: impl IntoIterator<Item = Result<(), String>>) -> Result<(), String> {
    let errors: Vec<_> = results.into_iter().filter_map(Result::err).collect();
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("\nbk: "))
    }
}

/// `--bin2wav`: a `.bin` file as a tape recording.
fn bin2wav(from: &Path, to: &Path, name: Option<&str>) -> Result<(), String> {
    let bytes = std::fs::read(from).map_err(|e| format!("{}: {e}", from.display()))?;
    let file = BinFile::parse(&bytes).map_err(|e| format!("{}: {e}", from.display()))?;
    let stem = from
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let name: String = name.unwrap_or(&stem).chars().take(16).collect();
    let tape = bk::encode_tape(&name, &file)?;
    std::fs::write(to, tape.to_wav().to_bytes()).map_err(|e| format!("{}: {e}", to.display()))?;
    eprintln!(
        "{}: {name:?}, {} bytes at {:06o}, {:.1} s of tape",
        to.display(),
        file.data.len(),
        file.address,
        tape.len_seconds()
    );
    Ok(())
}

/// `--wav2bin`: every file on a recording, read through the BK-0010 ROM.
fn wav2bin(roms_dir: &Path, from: &Path, dir: &Path) -> Result<(), String> {
    let roms = Roms::load_bk0010(roms_dir, Bk0010Rom::Basic)
        .map_err(|e| format!("can't load the BK-0010 ROMs: {e}"))?;
    let wav = read_recording(from)?;
    let files = bk::read_tape_files(roms, TapeSignal::from_wav(&wav))?;
    if files.is_empty() {
        return Err(format!("{}: no files found", from.display()));
    }
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    for f in &files {
        // A file name the host accepts: no spaces, no path separators.
        let safe: String = f
            .name
            .chars()
            .filter(|c| *c != ' ')
            .map(|c| {
                if matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                    '_'
                } else {
                    c
                }
            })
            .collect();
        let safe = if safe.is_empty() {
            "NONAME".to_string()
        } else {
            safe
        };
        // A file the recording ends inside is written as far as it was read.
        let part = if f.complete { "" } else { "-part" };
        let path = write_tape_file(dir, &safe, part, &f.file.to_bytes())?;
        let state = if !f.complete {
            format!(
                " — {}: {} of its {} bytes read",
                f.problem.as_deref().unwrap_or("incomplete"),
                f.file.data.len(),
                f.length
            )
        } else if !f.checksum_ok {
            " — CHECKSUM ERROR (damaged, or a file not meant to pass the ROM's check)".into()
        } else {
            String::new()
        };
        eprintln!(
            "{}: {:?}, {} bytes at {:06o}{state}",
            path.display(),
            f.name,
            f.file.data.len(),
            f.file.address,
        );
    }
    Ok(())
}

/// Number duplicate names at creation time. A tape may itself contain
/// names like GAME~2, and the directory may already contain earlier saves.
fn write_tape_file(dir: &Path, name: &str, part: &str, bytes: &[u8]) -> Result<PathBuf, String> {
    let mut copy = 1;
    loop {
        let suffix = if copy == 1 {
            String::new()
        } else {
            format!("~{copy}")
        };
        let path = dir.join(format!("{name}{suffix}{part}.bin"));
        let mut file = match std::fs::File::create_new(&path) {
            Ok(file) => file,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                copy += 1;
                continue;
            }
            Err(e) => return Err(format!("{}: {e}", path.display())),
        };
        if let Err(e) = file.write_all(bytes) {
            // Don't leave a truncated copy ahead of a successful retry.
            drop(file);
            let _ = std::fs::remove_file(&path);
            return Err(format!("{}: {e}", path.display()));
        }
        return Ok(path);
    }
}

/// The key map: from `--keys FILE`, else from `bk-keys.ini` if it exists,
/// else the default.
fn load_keymap(path: Option<&Path>) -> Result<keys::Keymap, String> {
    let default = Path::new("bk-keys.ini");
    let path = match path {
        Some(p) => p,
        None if default.exists() => default,
        None => return Ok(keys::Keymap::default()),
    };
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let keymap = keys::Keymap::from_ini(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    eprintln!("key map from {}", path.display());
    Ok(keymap)
}

fn main() {
    let options = parse_args().unwrap_or_else(|e| {
        // An empty error is --help: the usage goes to stdout, and it's not
        // a failure.
        if e.is_empty() {
            println!("{USAGE}");
            process::exit(0);
        }
        eprintln!("bk: {e}\n");
        eprintln!("{USAGE}");
        process::exit(2);
    });
    let keymap = load_keymap(options.keys.as_deref()).unwrap_or_else(|e| {
        eprintln!("bk: {e}");
        process::exit(1);
    });
    if let Some((from, to)) = &options.bin2wav {
        let result = bin2wav(from, to, options.tape_name.as_deref());
        process::exit(report(result));
    }
    if let Some((from, to)) = &options.wav2bin {
        let result = wav2bin(&options.roms, from, to);
        process::exit(report(result));
    }
    if let Some(path) = &options.write_keys {
        if let Err(e) = std::fs::write(path, keymap.to_ini()) {
            eprintln!("bk: {}: {e}", path.display());
            process::exit(1);
        }
        eprintln!("wrote the key map to {}", path.display());
        return;
    }
    let roms = match options.model {
        Model::Bk0011m => Roms::load_bk0011m(&options.roms, options.config.fdd),
        Model::Bk0010 if options.config.fdd => {
            if options.bk0010_rom == Bk0010Rom::Focal {
                eprintln!("bk: the floppy controller goes with BASIC, not FOCAL (drop --focal)");
                process::exit(2);
            }
            Roms::load_bk0010(&options.roms, Bk0010Rom::Fdd)
        }
        Model::Bk0010 => Roms::load_bk0010(&options.roms, options.bk0010_rom),
    };
    let roms = roms.unwrap_or_else(|e| {
        eprintln!("bk: can't load ROMs: {e}");
        process::exit(1);
    });
    let mut machine = Machine::new(roms, options.config);
    machine.set_tape_sound(options.tape_sound);
    machine.set_motor_control(!options.no_motor_control);
    machine.set_tape_invert(options.invert_tape);
    // The snapshot already holds the unread bytes of the input file.
    if options.restore.is_none()
        && let Some(path) = &options.serial_in
    {
        match std::fs::read(path) {
            Ok(bytes) => machine.serial_send(&bytes),
            Err(e) => {
                eprintln!("bk: {}: {e}", path.display());
                process::exit(1);
            }
        }
    }
    let mut disks = DiskPaths::default();
    if options.disks.len() > disks.len() {
        eprintln!("bk: at most 4 disks");
        process::exit(2);
    }
    for (drive, path) in options.disks.iter().enumerate() {
        let result = read_disk(path).and_then(|image| machine.insert_disk(drive, image));
        if let Err(e) = result {
            eprintln!("bk: {}: {e}", path.display());
            process::exit(1);
        }
        disks[drive] = Some(path.clone());
    }
    if let Err(e) = set_up_tape(&mut machine, &options) {
        eprintln!("bk: {e}");
        process::exit(1);
    }
    if options.load.is_some() && options.restore.is_some() {
        eprintln!("bk: use --load or --restore, not both");
        process::exit(2);
    }
    if let Some(path) = &options.load
        && let Err(e) = boot_and_load(&mut machine, path, options.start)
    {
        eprintln!("bk: {}: {e}", path.display());
        process::exit(1);
    }
    if let Some(path) = &options.restore
        && let Err(e) = load_state(&mut machine, path, &mut disks)
    {
        eprintln!("bk: {e}");
        process::exit(1);
    }

    let headless = options.frames.is_some()
        || options.text.is_some()
        || options.screenshot.is_some()
        || options.video.is_some()
        || options.wav.is_some()
        || options.save_state.is_some();
    let state_file = options.state.clone().unwrap_or_else(|| {
        PathBuf::from(match machine.model() {
            Model::Bk0010 => "bk0010.state",
            Model::Bk0011m => "bk0011m.state",
        })
    });
    let result = if headless {
        run_headless(&mut machine, &options)
    } else {
        let label = model_label(&options);
        let panel = PanelSetup {
            fdd: options.config.fdd,
            label,
            keymap,
            disks: &mut disks,
            symbols: symbol_text(&options, machine.model()),
            outputs: Outputs::of(&options),
        };
        window::run(
            &mut machine,
            options.mute,
            &state_file,
            options.debug,
            panel,
        )
    };
    let result = combine([
        result,
        Outputs::of(&options).write(&mut machine),
        save_disks(&machine, &disks),
    ]);
    // A failed run may have recorded part of a tape, even within one frame.
    // Save those samples, but leave an existing tape alone on an empty take.
    let recording = machine
        .take_recording()
        .filter(|t| result.is_ok() || t.len_seconds() > 0.0);
    let tape = save_recording(recording, options.record.as_deref());
    if let Err(e) = combine([result, tape]) {
        eprintln!("bk: {e}");
        process::exit(1);
    }
}

fn set_up_tape(machine: &mut Machine, options: &Options) -> Result<(), String> {
    let files = options.files.clone().or_else(|| {
        let parent = options.load.as_ref()?.parent()?;
        Some(if parent.as_os_str().is_empty() {
            PathBuf::from(".")
        } else {
            parent.to_path_buf()
        })
    });
    if let Some(dir) = files {
        machine.set_tape_files(Some(Box::new(DirFiles { dir })));
    }
    if let Some(path) = &options.tape {
        let wav = read_recording(path)?;
        machine.insert_tape(Some(TapeSignal::from_wav(&wav)));
    }
    if options.record.is_some() {
        machine.start_recording();
    }
    Ok(())
}

fn save_state(machine: &Machine, path: &Path) -> Result<(), String> {
    std::fs::write(path, machine.save_state()).map_err(|e| format!("{}: {e}", path.display()))?;
    eprintln!("saved the state to {}", path.display());
    Ok(())
}

/// Host files are associated with individual disks. A snapshot can replace
/// any subset of drives, leaving gaps in the write-back paths.
type DiskPaths = [Option<PathBuf>; 4];

fn read_disk(path: &Path) -> Result<DiskImage, String> {
    let data = std::fs::read(path).map_err(|e| e.to_string())?;
    let read_only = std::fs::metadata(path)
        .map_err(|e| e.to_string())?
        .permissions()
        .readonly();
    Ok(DiskImage::new(data, read_only))
}

fn load_state(machine: &mut Machine, path: &Path, disks: &mut DiskPaths) -> Result<(), String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    machine
        .load_state_with(&bytes, |outgoing| save_disks(outgoing, disks))
        .map_err(|e| format!("{}: {e}", path.display()))?;
    // A state contains both the disk data and the dirty flag. Never write
    // those bytes to a different image just because it occupied this drive.
    for (drive, (slot, image)) in disks.iter_mut().zip(machine.disk_images()).enumerate() {
        let Some(file) = slot else { continue };
        let matches = image.is_some_and(|image| {
            read_disk(file)
                .is_ok_and(|host| host.read_only == image.read_only && host.data == image.data)
        });
        if !matches {
            eprintln!(
                "bk: drive {drive} does not match {}. Changes will only be kept in save states.",
                file.display()
            );
            *slot = None;
        }
    }
    eprintln!("loaded the state from {}", path.display());
    Ok(())
}

/// Write back disk images the BK changed.
fn save_disks(machine: &Machine, paths: &[Option<PathBuf>]) -> Result<(), String> {
    if paths.iter().all(Option::is_none) {
        return Ok(());
    }
    let mut results = Vec::new();
    for (path, image) in paths.iter().zip(machine.disk_images()) {
        let (Some(path), Some(image)) = (path, image) else {
            continue;
        };
        if image.dirty && !image.read_only {
            match std::fs::write(path, &image.data) {
                Ok(()) => eprintln!("saved changes to {}", path.display()),
                Err(e) => results.push(Err(format!("{}: {e}", path.display()))),
            }
        }
    }
    combine(results)
}

fn save_recording(tape: Option<TapeSignal>, path: Option<&Path>) -> Result<(), String> {
    let (Some(path), Some(tape)) = (path, tape) else {
        return Ok(());
    };
    std::fs::write(path, tape.to_wav().to_bytes())
        .map_err(|e| format!("{}: {e}", path.display()))?;
    eprintln!(
        "recorded {:.1} s of tape to {}",
        tape.len_seconds(),
        path.display()
    );
    Ok(())
}

/// Let the firmware boot, then load a `.bin` program and start it.
fn boot_and_load(machine: &mut Machine, path: &Path, start: Option<u16>) -> Result<(), String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let bin = BinFile::parse(&bytes)?;
    for _ in 0..BOOT_FRAMES {
        machine.run_frame();
    }
    // Both video and sound start with the loaded program.
    machine.take_audio();
    machine.load_bin(&bin)?;
    let start = start.unwrap_or_else(|| bin.start_address());
    machine.start_at(start);
    eprintln!(
        "loaded {} bytes at {:06o}, started at {start:06o}",
        bin.data.len(),
        bin.address
    );
    Ok(())
}

/// Stands for `\p` (a one-second pause) in `--type` text.
const PAUSE: char = '\u{fffe}';

/// `--type` text: `\n` is Enter and `\NNN` (octal) is any BK key code,
/// e.g. `\017` for ЛАТ.
fn unescape(s: &str) -> Result<String, String> {
    const RUS: char = '\x0e';
    const LAT: char = '\x0f';
    let mut out = String::new();
    // Inside a run of Russian letters, typed in РУС mode.
    let mut russian = false;
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if let Some(code) = bk::russian_key(c) {
            if !russian {
                out.push(RUS);
                russian = true;
            }
            out.push(char::from(code));
            continue;
        }
        // Back to ЛАТ when the run ends (spaces don't end it).
        if russian && c != ' ' {
            out.push(LAT);
            russian = false;
        }
        if c != '\\' {
            if !c.is_ascii() {
                return Err(format!(
                    "can't type {c:?}: only ASCII, Russian letters and \\NNN codes"
                ));
            }
            out.push(c);
            continue;
        }
        if chars.peek() == Some(&'n') {
            chars.next();
            out.push('\n');
            continue;
        }
        if chars.peek() == Some(&'p') {
            chars.next();
            out.push(PAUSE);
            continue;
        }
        let digits: String = std::iter::from_fn(|| chars.next_if(|d| ('0'..='7').contains(d)))
            .take(3)
            .collect();
        // Codes 200-377 (function keys and АР2 combinations) travel as
        // the characters U+0080-U+00FF.
        let code = u8::from_str_radix(&digits, 8)
            .map_err(|_| format!("bad escape in --type: \\{digits} (codes go up to 377)"))?;
        out.push(char::from(code));
    }
    if russian {
        out.push(LAT);
    }
    Ok(out)
}

fn run_headless(machine: &mut Machine, options: &Options) -> Result<(), String> {
    let panel = options
        .panel
        .then(|| (model_label(options), options.config.fdd));
    let mut recorder = match &options.video {
        Some(path) => Some(Recorder::start(path, panel)?),
        None => None,
    };
    // 3 seconds: BK-0011M BASIC drops a key typed before about 2.4.
    run_frames(machine, options.frames.unwrap_or(150), &mut recorder)?;
    if let Some(text) = &options.text {
        for (i, part) in text.split(PAUSE).enumerate() {
            if i > 0 {
                run_frames(machine, 50, &mut recorder)?;
            }
            type_text(machine, part, &mut recorder)?;
        }
        run_frames(machine, options.wait, &mut recorder)?;
    }
    // The movie ends here. A subsequent debugger session can run more
    // instructions, but those frames aren't in the video.
    let movie_audio = recorder.as_ref().map(|_| machine.take_audio());
    if options.debug {
        let mut console = console::Console::new();
        console.load_symbols(&symbol_text(options, machine.model()));
        console.run_headless(machine);
    }
    let cpu = machine.cpu();
    println!(
        "frames {}  PC {:06o}  PSW {:06o}  SP {:06o}{}",
        machine.frames(),
        cpu.pc(),
        cpu.psw,
        cpu.r[6],
        if cpu.is_halted() { "  HALTED" } else { "" }
    );
    let sound = Wav {
        rate: machine.audio_rate(),
        samples: movie_audio.unwrap_or_else(|| machine.take_audio()),
    };
    let mut outputs = Vec::new();
    if let Some(path) = &options.screenshot {
        outputs.push(save_png(machine, path, panel));
    }
    if let Some(path) = &options.save_state {
        outputs.push(save_state(machine, path));
    }
    if let Some(r) = recorder {
        outputs.push(r.finish(&sound));
    }
    if let Some(path) = &options.wav {
        outputs.push(
            std::fs::write(path, sound.to_bytes()).map_err(|e| format!("{}: {e}", path.display())),
        );
    }
    combine(outputs)
}

/// Type `text` (BK key codes) as [`Machine::type_text`] does, with the same
/// timing, but a frame at a time so that a recording has every frame.
fn type_text(
    machine: &mut Machine,
    text: &str,
    recorder: &mut Option<Recorder>,
) -> Result<(), String> {
    for c in text.chars() {
        let code = match c {
            '\0'..='\u{ff}' => c as u8,
            _ => continue,
        };
        // Until the program has read the last key.
        for _ in 0..500 {
            if !machine.key_pending() {
                break;
            }
            run_frames(machine, 1, recorder)?;
        }
        machine.key_down(code, false);
        run_frames(machine, 3, recorder)?;
        machine.key_up(code);
        let pause = match code {
            0o012 => 100,
            0o200.. => 10,
            _ => 3,
        };
        run_frames(machine, pause, recorder)?;
    }
    Ok(())
}

/// Run `n` frames, recording each when there is a recorder.
fn run_frames(
    machine: &mut Machine,
    n: u64,
    recorder: &mut Option<Recorder>,
) -> Result<(), String> {
    for _ in 0..n {
        machine.run_frame();
        if let Some(r) = recorder {
            r.frame(machine)?;
        }
    }
    Ok(())
}

/// Records a headless run as a video (`--video`): every frame goes to
/// ffmpeg as it is made, the sound is kept and added at the end.
struct Recorder {
    path: PathBuf,
    ffmpeg: process::Child,
    /// The picture alone, until the sound is added.
    silent: PathBuf,
    panel: Option<(&'static str, bool)>,
}

impl Recorder {
    fn start(path: &Path, panel: Option<(&'static str, bool)>) -> Result<Recorder, String> {
        let height = OUT_SCREEN_HEIGHT + if panel.is_some() { OUT_PANEL_HEIGHT } else { 0 };
        let silent = std::env::temp_dir().join(format!("bk-video-{}.mp4", process::id()));
        let ffmpeg = process::Command::new("ffmpeg")
            .args([
                "-loglevel",
                "error",
                "-y",
                "-f",
                "rawvideo",
                "-pix_fmt",
                "rgb24",
            ])
            .args([
                "-s",
                &format!("{OUT_WIDTH}x{height}"),
                "-r",
                "50",
                "-i",
                "-",
            ])
            .args(["-c:v", "libx264", "-pix_fmt", "yuv420p", "-crf", "18"])
            .arg(&silent)
            .stdin(process::Stdio::piped())
            .spawn()
            .map_err(|e| format!("--video needs ffmpeg: {e}"))?;
        Ok(Recorder {
            path: path.to_path_buf(),
            ffmpeg,
            silent,
            panel,
        })
    }

    fn frame(&mut self, machine: &Machine) -> Result<(), String> {
        let rgb: Vec<u8> = picture(machine, self.panel)
            .iter()
            .flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8])
            .collect();
        let stdin = self.ffmpeg.stdin.as_mut().ok_or("ffmpeg went away")?;
        stdin.write_all(&rgb).map_err(|e| format!("ffmpeg: {e}"))
    }

    /// Finish the picture and add the sound.
    fn finish(mut self, sound: &Wav) -> Result<(), String> {
        drop(self.ffmpeg.stdin.take());
        let ok = self.ffmpeg.wait().map_err(|e| e.to_string())?.success();
        if !ok {
            return Err("ffmpeg failed to encode the video".into());
        }
        let wav = self.silent.with_extension("wav");
        std::fs::write(&wav, sound.to_bytes()).map_err(|e| format!("{}: {e}", wav.display()))?;
        let muxed = process::Command::new("ffmpeg")
            .args(["-loglevel", "error", "-y", "-i"])
            .arg(&self.silent)
            .arg("-i")
            .arg(&wav)
            .args(["-c:v", "copy", "-c:a", "aac", "-b:a", "192k", "-shortest"])
            .arg(&self.path)
            .status()
            .map_err(|e| format!("ffmpeg: {e}"))?
            .success();
        let _ = std::fs::remove_file(&self.silent);
        let _ = std::fs::remove_file(&wav);
        if !muxed {
            return Err(format!(
                "{}: ffmpeg failed to add the sound",
                self.path.display()
            ));
        }
        eprintln!("bk: recorded {}", self.path.display());
        Ok(())
    }
}

/// The picture as shown: the BK's 512 x 256 dots at the 4:3 of a TV, each
/// dot 2 pixels wide and each line 3 high (1024 x 768).
const OUT_WIDTH: usize = 2 * SCREEN_WIDTH;
const OUT_SCREEN_HEIGHT: usize = 3 * SCREEN_HEIGHT;
/// The keyboard panel, drawn at its own size and doubled to match.
const OUT_PANEL_HEIGHT: usize = 2 * panel::PANEL_HEIGHT;

/// Keeps the emulator to the real clock: a 20 ms frame is due every 20 ms.
/// The sound device has a clock of its own, so with sound the queue of
/// samples waiting to be played trims the drift between the two.
struct Pacer {
    start: std::time::Instant,
    frames: u64,
}

impl Pacer {
    const FRAME_US: u128 = 20_000;
    /// Sound queued ahead of the speaker: the margin against the window
    /// pausing (dragged, covered) without a delay you'd hear.
    const QUEUE_MS: u64 = 60;

    fn new() -> Self {
        let now = std::time::Instant::now();
        // Start with the queue's worth of frames due, to fill it.
        let ahead = std::time::Duration::from_millis(Self::QUEUE_MS);
        Pacer {
            start: now.checked_sub(ahead).unwrap_or(now),
            frames: 0,
        }
    }

    /// Frames due and not yet run. After a stall (the window dragged, the
    /// computer busy) it starts afresh rather than racing to catch up.
    fn due(&mut self) -> u64 {
        let due = (self.start.elapsed().as_micros() / Self::FRAME_US) as u64;
        if due > self.frames + 10 {
            *self = Pacer::new();
            return 1;
        }
        due.saturating_sub(self.frames)
    }

    fn ran(&mut self) {
        self.frames += 1;
    }

    /// Nudge the clock to keep the sound queue near [`Pacer::QUEUE_MS`]:
    /// a fraction of a millisecond per update, too little to hear.
    fn trim(&mut self, queued: usize, rate: u32) {
        let ms = queued as u64 * 1000 / u64::from(rate.max(1));
        let step = std::time::Duration::from_micros(200);
        if ms > 2 * Self::QUEUE_MS {
            self.start += step;
        } else if ms < Self::QUEUE_MS / 2 {
            self.start = self.start.checked_sub(step).unwrap_or(self.start);
        }
    }
}

/// Render the screen into `out` at [`OUT_WIDTH`] x [`OUT_SCREEN_HEIGHT`].
fn tv_frame(machine: &Machine, frame: &mut [u32], out: &mut Vec<u32>) {
    machine.render(frame);
    out.clear();
    for line in frame.as_chunks::<SCREEN_WIDTH>().0 {
        let wide: Vec<u32> = line.iter().flat_map(|&p| [p, p]).collect();
        for _ in 0..3 {
            out.extend_from_slice(&wide);
        }
    }
}

/// Copy the panel drawn at its own size (`small`, [`SCREEN_WIDTH`] wide)
/// into `out` doubled.
fn double_panel(small: &[u32], out: &mut [u32]) {
    for (y, line) in small.as_chunks::<SCREEN_WIDTH>().0.iter().enumerate() {
        for dy in 0..2 {
            let row = &mut out[(2 * y + dy) * OUT_WIDTH..(2 * y + dy + 1) * OUT_WIDTH];
            for (x, &p) in line.iter().enumerate() {
                row[2 * x] = p;
                row[2 * x + 1] = p;
            }
        }
    }
}

/// The picture as the window shows it, [`OUT_WIDTH`] wide: the screen, and
/// with `panel` the keyboard panel under it (labelled `model`, with the
/// disk light when `fdd`), lighting the keys the BK holds down.
fn picture(machine: &Machine, panel: Option<(&str, bool)>) -> Vec<u32> {
    let mut frame = vec![0; SCREEN_WIDTH * SCREEN_HEIGHT];
    let mut pixels = Vec::new();
    tv_frame(machine, &mut frame, &mut pixels);
    if let Some((model, fdd)) = panel {
        let screen = pixels.len();
        pixels.resize(screen + OUT_WIDTH * OUT_PANEL_HEIGHT, 0);
        let mut small = vec![0; SCREEN_WIDTH * panel::PANEL_HEIGHT];
        let lights = panel::Lights {
            power: true,
            tape: machine.tape_motor_on(),
            tape_time: machine.tape_time(),
            tape_moving: machine.tape_busy(),
            disk: fdd.then(|| machine.disk_motor_on()),
            debugger: false,
            // As the window lights it: the tape moves, not heard, so the
            // emulator runs fast.
            fast: machine.tape_busy() && !machine.tape_sound(),
            model,
        };
        let held = machine.held_keys();
        panel::Panel::new(SCREEN_WIDTH).draw(&mut small, &lights, &|c| held.contains(&c), false);
        double_panel(&small, &mut pixels[screen..]);
    }
    pixels
}

/// Save the screen as a PNG; with `panel`, the keyboard panel under it, as
/// the window shows it (labelled `model`).
fn save_png(machine: &Machine, path: &Path, panel: Option<(&str, bool)>) -> Result<(), String> {
    let pixels = picture(machine, panel);
    let height = pixels.len() / OUT_WIDTH;
    let rgb: Vec<u8> = pixels
        .iter()
        .flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8])
        .collect();

    let file = std::fs::File::create(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut encoder = png::Encoder::new(
        std::io::BufWriter::new(file),
        OUT_WIDTH as u32,
        height as u32,
    );
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .write_header()
        .and_then(|mut w| w.write_image_data(&rgb))
        .map_err(|e| format!("{}: {e}", path.display()))
}

/// The joystick lines from the gamepads: the D-pad or the left stick for
/// the directions (bits 0 up, 1 right, 2 down, 3 left), the face buttons
/// for bits 5 (fire), 6, 4 and 7.
fn gamepad_lines(gilrs: &mut gilrs::Gilrs) -> u8 {
    use gilrs::{Axis, Button};
    while gilrs.next_event().is_some() {}
    let mut bits = 0;
    for (_, pad) in gilrs.gamepads() {
        let x = pad.value(Axis::LeftStickX);
        let y = pad.value(Axis::LeftStickY);
        let lines = [
            (pad.is_pressed(Button::DPadUp) || y > 0.5, 0),
            (pad.is_pressed(Button::DPadRight) || x > 0.5, 1),
            (pad.is_pressed(Button::DPadDown) || y < -0.5, 2),
            (pad.is_pressed(Button::DPadLeft) || x < -0.5, 3),
            (pad.is_pressed(Button::West), 4),
            (pad.is_pressed(Button::South), 5),
            (pad.is_pressed(Button::East), 6),
            (pad.is_pressed(Button::North), 7),
        ];
        for (on, line) in lines {
            if on {
                bits |= 1 << line;
            }
        }
    }
    bits
}

/// Alt+O: choose a file in a dialog and use it by its type: a program is
/// loaded and started, a recording goes in the tape recorder, a disk image
/// in drive 0 (the one there written back first), a state is restored.
fn open_file(machine: &mut Machine, disks: &mut DiskPaths) -> Result<(), String> {
    let Some(path) = rfd::FileDialog::new()
        .add_filter(
            "BK files",
            &["bin", "wav", "mp3", "gz", "dsk", "img", "bkd", "state"],
        )
        .add_filter("All files", &["*"])
        .pick_file()
    else {
        return Ok(());
    };
    open_path(machine, &path, disks)
}

/// Read a tape recording, WAV or MP3 ([`bk::parse_recording`]).
fn read_recording(path: &Path) -> Result<Wav, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    bk::parse_recording(bytes).map_err(|e| format!("{}: {e}", path.display()))
}

/// Use a file by its type, as [`open_file`] does.
fn open_path(machine: &mut Machine, path: &Path, disks: &mut DiskPaths) -> Result<(), String> {
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let shown = path.display();
    let read = || std::fs::read(path).map_err(|e| format!("{shown}: {e}"));
    match ext.as_str() {
        "bin" => {
            let bin = BinFile::parse(&read()?).map_err(|e| format!("{shown}: {e}"))?;
            machine
                .load_bin(&bin)
                .map_err(|e| format!("{shown}: {e}"))?;
            if let Some(dir) = path.parent() {
                machine.set_tape_files(Some(Box::new(DirFiles {
                    dir: dir.to_path_buf(),
                })));
            }
            machine.start_at(bin.start_address());
            eprintln!(
                "loaded {shown}: {} bytes at {:06o}",
                bin.data.len(),
                bin.address
            );
        }
        "wav" | "mp3" | "gz" => {
            let wav = read_recording(path)?;
            machine.insert_tape(Some(TapeSignal::from_wav(&wav)));
            eprintln!("tape {shown} in the recorder");
        }
        "dsk" | "img" | "bkd" => {
            // The new path may refer to the very same disk.
            save_disks(machine, &disks[..1])?;
            let image = read_disk(path).map_err(|e| format!("{shown}: {e}"))?;
            machine.insert_disk(0, image)?;
            disks[0] = Some(path.to_path_buf());
            eprintln!("disk {shown} in drive 0");
        }
        "state" => load_state(machine, path, disks)?,
        _ => {
            return Err(format!(
                "{shown}: not a .bin, .wav, disk image or .state file"
            ));
        }
    }
    Ok(())
}

/// Switch between the color and the mono monitor.
fn toggle_monitor(machine: &mut Machine) {
    let next = match machine.monitor() {
        Monitor::Color => Monitor::Mono,
        Monitor::Mono => Monitor::Color,
    };
    machine.set_monitor(next);
}

/// Queue the text on the host clipboard for typing into the BK.
fn paste(typist: &mut bk::Typist) -> Result<(), String> {
    let text = arboard::Clipboard::new()
        .and_then(|mut c| c.get_text())
        .map_err(|e| format!("clipboard: {e}"))?;
    let skipped = typist.push_text(&text);
    eprintln!(
        "pasting {} keys{}",
        typist.pending(),
        if skipped > 0 {
            format!(" ({skipped} characters the BK can't type left out)")
        } else {
            String::new()
        }
    );
    Ok(())
}

/// The debugger's symbols: the ROMs' names from `./annotations` (the files
/// for this model), and any `--symbols` files.
fn symbol_text(options: &Options, model: Model) -> String {
    let rom_files: &[&str] = match (model, options.config.fdd) {
        (Model::Bk0010, _) => &["devices.ann", "bk0010.ann", "monit10.ann"],
        (Model::Bk0011m, false) => &[
            "devices.ann",
            "bk0011m.ann",
            "b11m_bos.ann",
            "b11m_ext.ann",
            "b11m_mstd.ann",
        ],
        (Model::Bk0011m, true) => &[
            "devices.ann",
            "bk0011m.ann",
            "b11m_bos.ann",
            "b11m_ext.ann",
            "disk_327.ann",
        ],
    };
    let mut text = String::new();
    for f in rom_files {
        if let Ok(t) = std::fs::read_to_string(Path::new("annotations").join(f)) {
            text += &t;
            text.push('\n');
        }
    }
    for path in &options.symbols {
        match std::fs::read_to_string(path) {
            Ok(t) => {
                text += &t;
                text.push('\n');
            }
            Err(e) => eprintln!("bk: {}: {e}", path.display()),
        }
    }
    text
}

/// Files that collect what the BK sends out: the printer's text and the
/// serial line's bytes.
#[derive(Clone, Debug, Default)]
struct Outputs {
    printer: Option<PathBuf>,
    serial: Option<PathBuf>,
}

impl Outputs {
    fn of(options: &Options) -> Self {
        Outputs {
            printer: options.printer.clone(),
            serial: options.serial_out.clone(),
        }
    }

    /// Report fast-tape errors and drain each output independently.
    fn write(&self, machine: &mut Machine) -> Result<(), String> {
        let tape = machine.take_tape_error().map_or(Ok(()), Err);
        let printed = machine.take_printed();
        let sent = machine.take_serial();
        if printed.is_empty() && sent.is_empty() {
            return tape;
        }
        combine([
            tape,
            append(self.printer.as_deref(), printer_text(&printed).as_bytes()),
            append(self.serial.as_deref(), &sent),
        ])
    }
}

fn append(path: Option<&Path>, bytes: &[u8]) -> Result<(), String> {
    let Some(path) = path.filter(|_| !bytes.is_empty()) else {
        return Ok(());
    };
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .and_then(|mut f| f.write_all(bytes))
        .map_err(|e| format!("{}: {e}", path.display()))
}

/// What the printer printed, as text: KOI-8 decoded, line ends kept,
/// carriage returns and other control codes dropped (form feeds kept).
fn printer_text(printed: &[u8]) -> String {
    printed
        .iter()
        .filter_map(|&b| match b {
            0o012 => Some('\n'),
            0o014 => Some('\x0c'),
            0o040..=0o176 => Some(b as char),
            0o300..=0o377 => bk::vm1::koi8::decode(b),
            _ => None,
        })
        .collect()
}

/// The model's name on the panel.
fn model_label(options: &Options) -> &'static str {
    match (options.model, options.bk0010_rom) {
        (Model::Bk0011m, _) => "БК-0011М",
        (Model::Bk0010, Bk0010Rom::Basic | Bk0010Rom::Fdd) => "БК-0010.01",
        (Model::Bk0010, Bk0010Rom::Focal) => "БК-0010",
    }
}

/// What the panel under the screen shows that the machine doesn't know.
struct PanelSetup<'a> {
    fdd: bool,
    label: &'static str,
    keymap: keys::Keymap,
    /// The image file of each drive's disk, to write changes back to.
    disks: &'a mut DiskPaths,
    /// The debugger's symbols.
    symbols: String,
    /// Where the printer's and serial line's output goes.
    outputs: Outputs,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn roms_dir() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../roms")
    }

    /// The pacer starts with the sound queue's worth of frames due, and
    /// trims its clock against the queue: a full one slows it, an empty one
    /// speeds it up.
    #[test]
    fn the_pacer_fills_the_sound_queue_then_keeps_to_it() {
        let mut p = Pacer::new();
        let first = p.due();
        assert_eq!(
            first,
            (Pacer::QUEUE_MS * 1000 / Pacer::FRAME_US as u64),
            "frames due at the start"
        );
        for _ in 0..first {
            p.ran();
        }
        assert_eq!(p.due(), 0);
        let start = p.start;
        p.trim(48_000, 48_000); // a second queued: too much
        assert!(p.start > start);
        let start = p.start;
        p.trim(0, 48_000); // nothing queued: too little
        assert!(p.start < start);
    }

    /// `--type` takes Russian letters: РУС, their KOI-7 codes, then ЛАТ.
    #[test]
    fn typed_text_switches_to_russian_and_back() {
        assert_eq!(unescape("M\\nПЕРЕВАЛ\\n").unwrap(), "M\n\x0eperewal\x0f\n");
        assert_eq!(unescape("ДВА НЕГРА").unwrap(), "\x0edwa negra\x0f");
        assert_eq!(unescape("ab").unwrap(), "ab");
        assert!(unescape("π").is_err());
    }

    fn here(path: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(path)
    }

    fn disk_machine() -> Machine {
        // These tests only exercise mounting and snapshots, without booting.
        Machine::new(
            Roms::Bk0010 {
                blocks: [const { None }; 4],
            },
            Config {
                fdd: true,
                ..Default::default()
            },
        )
    }

    fn dirty_disk(byte: u8) -> DiskImage {
        let mut image = DiskImage::new(vec![byte; bk::IMAGE_BYTES], false);
        image.dirty = true;
        image
    }

    #[test]
    fn restore_keeps_only_matching_disk_paths() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let (a, b, state) = (dir.join("a.dsk"), dir.join("b.dsk"), dir.join("s.state"));
        let mut m = disk_machine();
        m.insert_disk(0, dirty_disk(1)).unwrap();
        m.insert_disk(1, dirty_disk(2)).unwrap();
        m.insert_disk(2, DiskImage::new(vec![5; bk::IMAGE_BYTES], true))
            .unwrap();
        save_state(&m, &state).unwrap();

        // Drive 0 has unsaved edits, 1 matches, 2 differs only in write protection.
        let c = dir.join("c.dsk");
        let mut paths = [Some(a.clone()), Some(b.clone()), Some(c.clone()), None];
        m.insert_disk(0, dirty_disk(3)).unwrap();
        m.insert_disk(2, dirty_disk(5)).unwrap();
        // A rejected state must not commit a pending disk write.
        let bad = dir.join("bad.state");
        let mut truncated = std::fs::read(&state).unwrap();
        truncated.pop();
        std::fs::write(&bad, truncated).unwrap();
        assert!(open_path(&mut m, &bad, &mut paths).is_err());
        assert!(!a.exists() && !b.exists() && !c.exists());
        assert_eq!(paths[0].as_ref(), Some(&a));
        open_path(&mut m, &state, &mut paths).unwrap();
        assert_eq!(paths, [None, Some(b.clone()), None, None]);
        assert_eq!(m.disk(0).unwrap().data[0], 1);
        m.insert_disk(1, dirty_disk(4)).unwrap();
        save_disks(&m, &paths).unwrap();
        assert!(std::fs::read(a).unwrap().iter().all(|&x| x == 3));
        assert!(std::fs::read(b).unwrap().iter().all(|&x| x == 4));
    }

    #[test]
    fn failed_disk_save_keeps_mounts_and_still_saves_later_drives() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let mut m = disk_machine();
        let state = dir.join("empty.state");
        save_state(&m, &state).unwrap();
        m.insert_disk(0, dirty_disk(1)).unwrap();
        m.insert_disk(1, dirty_disk(2)).unwrap();
        let b = dir.join("b.dsk");
        let mut paths = [Some(dir.join("missing/a.dsk")), Some(b.clone()), None, None];
        let before = paths.clone();
        assert!(
            load_state(&mut m, &state, &mut paths)
                .unwrap_err()
                .contains("a.dsk")
        );
        assert_eq!(paths, before);
        assert_eq!(m.disk(0).unwrap().data[0], 1);
        assert_eq!(std::fs::read(b).unwrap()[0], 2);
    }

    #[test]
    fn reopening_a_disk_reads_the_changes_just_saved() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let path = dir.join("work.dsk");
        std::fs::write(&path, vec![0; bk::IMAGE_BYTES]).unwrap();
        let mut paths = [Some(path.clone()), None, None, None];
        let mut m = disk_machine();
        m.insert_disk(0, dirty_disk(1)).unwrap();
        open_path(&mut m, &path, &mut paths).unwrap();
        let mut disk = m.eject_disk(0).unwrap();
        assert_eq!(disk.data[0], 1);
        disk.data[1] = 2;
        disk.dirty = true;
        m.insert_disk(0, disk).unwrap();
        save_disks(&m, &paths).unwrap();
        assert_eq!(&std::fs::read(path).unwrap()[..2], &[1, 2]);
    }

    /// An MP3 tape (stereo, 128 kbit/s, the right channel 2 samples late)
    /// reads back exactly through the ROM.
    #[test]
    fn mp3_tapes_read_back_exactly() {
        let Ok(roms) = Roms::load_bk0010(&roms_dir(), Bk0010Rom::Basic) else {
            eprintln!("skipping: no ROMs");
            return;
        };
        let wav = read_recording(&here("testdata/hello-stereo.mp3")).unwrap();
        assert_eq!(wav.rate, 44_100);
        let files = bk::read_tape_files(roms, TapeSignal::from_wav(&wav)).unwrap();
        let expected = BinFile::parse(&std::fs::read(here("testdata/hello.bin")).unwrap()).unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].name, "HELLO");
        assert!(files[0].checksum_ok);
        assert_eq!(files[0].file, expected);
        assert_eq!(
            bk::parse_recording(b"not audio".to_vec()).unwrap_err(),
            "not a WAV or MP3 file"
        );
    }

    /// A real cassette from the archive, read by a stereo head whose
    /// channels are 2 samples apart: averaged as they were, no file was
    /// found; lined up, the first file's header reads.
    #[test]
    fn stereo_channels_lined_up_on_a_real_tape() {
        let Ok(roms) = Roms::load_bk0010(&roms_dir(), Bk0010Rom::Basic) else {
            eprintln!("skipping: no ROMs");
            return;
        };
        let Ok(wav) = read_recording(&here("../../software/tapes/survey-4.mp3")) else {
            eprintln!("skipping: software/tapes/survey-4.mp3 missing");
            return;
        };
        let files = bk::read_tape_files(roms, TapeSignal::from_wav(&wav)).unwrap();
        assert!(files.iter().any(|f| f.name == "R&O-REKL1"), "{files:?}");
    }

    /// Alt+O's file handling: each type of file goes where it should.
    #[test]
    fn opened_files_go_where_they_belong() {
        let Ok(roms) = Roms::load_bk0011m(&roms_dir(), true) else {
            eprintln!("skipping: no ROMs");
            return;
        };
        let dir = std::env::temp_dir().join(format!("bk-open-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut m = Machine::new(
            roms,
            Config {
                fdd: true,
                ..Default::default()
            },
        );
        let mut disks = DiskPaths::default();

        let bin = BinFile {
            address: 0o1000,
            data: vec![0o001, 0o000, 0o377, 0o001],
        }; // WAIT, BR .
        std::fs::write(dir.join("p.bin"), bin.to_bytes()).unwrap();
        open_path(&mut m, &dir.join("p.bin"), &mut disks).unwrap();
        assert_eq!(
            (m.cpu().pc(), m.peek_word(0o1000)),
            (0o1000, Some(1)),
            "loaded and started"
        );

        let tape = bk::encode_tape("T", &bin).unwrap();
        std::fs::write(dir.join("t.wav"), tape.to_wav().to_bytes()).unwrap();
        open_path(&mut m, &dir.join("t.wav"), &mut disks).unwrap();
        assert_eq!(m.tape_position(), Some(0), "tape in");

        std::fs::write(dir.join("d.dsk"), vec![0; bk::IMAGE_BYTES]).unwrap();
        open_path(&mut m, &dir.join("d.dsk"), &mut disks).unwrap();
        assert!(m.disk(0).is_some());
        assert_eq!(
            disks[0],
            Some(dir.join("d.dsk")),
            "remembered for writing back"
        );

        std::fs::write(dir.join("s.state"), m.save_state()).unwrap();
        m.start_at(0o2000);
        open_path(&mut m, &dir.join("s.state"), &mut disks).unwrap();
        assert_eq!(m.cpu().pc(), 0o1000, "state restored");

        assert!(open_path(&mut m, &dir.join("x.txt"), &mut disks).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
