fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Err(err) = kyne_cli::run_cli(&args, "kyne-lite") {
        eprintln!("error: {err}");
        std::process::exit(1);
    }
}
