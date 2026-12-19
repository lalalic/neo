use neo_neos_store::{dry_run, export_legacy, import, Result, Snapshot, StoreError};
use std::{env, path::Path};
fn run() -> Result<()> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let result = match args.as_slice() {
        [mode, source] if mode == "check" => dry_run(&Snapshot::from_file(Path::new(source))?)?,
        [mode, source, dest] if mode == "import" => {
            import(&Snapshot::from_file(Path::new(source))?, Path::new(dest))?
        }
        [mode, source, dest] if mode == "export" => {
            export_legacy(Path::new(source), Path::new(dest))?
        }
        _ => return Err(StoreError::Invalid(
            "usage: neos-store check SOURCE.json | neos-store import SOURCE.json PRIVATE_DEST.db | neos-store export PRIVATE_SOURCE.db NEW_PRIVATE_DEST.json"
                .into(),
        )),
    };
    println!("{result}");
    Ok(())
}
fn main() {
    if let Err(err) = run() {
        eprintln!("Neos storage: {err}");
        std::process::exit(1);
    }
}
