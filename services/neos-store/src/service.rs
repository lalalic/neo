fn main() {
    #[cfg(unix)]
    let result = neo_neos_store::http::run_native();
    #[cfg(not(unix))]
    let result: Result<(), &str> = Err("native service requires Unix owner-private permissions");
    if let Err(err) = result {
        eprintln!("Neos service: {err}");
        std::process::exit(1);
    }
}
