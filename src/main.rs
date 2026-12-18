#![windows_subsystem = "windows"]

fn main() {
    if let Err(error) = gogoisland::app::run() {
        eprintln!("{error}");
        std::process::exit(1);
    }
}
