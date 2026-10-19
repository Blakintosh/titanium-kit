fn main() -> std::process::ExitCode {
    titanium_lint::run(std::env::args().skip(1).collect())
}
