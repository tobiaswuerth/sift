use std::io::Write;
use std::process::ExitCode;

fn main() -> ExitCode {
    let mut input = std::io::stdin().lock();
    let mut output = std::io::stdout().lock();
    let mut pdf = sift_convert::PdfLibrary::beside(std::env::current_exe(), std::env::args_os().nth(1));
    match sift_convert::serve_with(&mut input, &mut output, &mut pdf) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            let written = writeln!(std::io::stderr(), "sift-convert: {error}");
            drop(written);
            ExitCode::FAILURE
        }
    }
}
