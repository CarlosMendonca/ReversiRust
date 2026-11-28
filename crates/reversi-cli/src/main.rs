mod console;

fn main() {
    if let Err(err) = console::run() {
        eprintln!("Error: {}", err);
        std::process::exit(1);
    }
}
