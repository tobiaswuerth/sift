use std::io::Write;
use std::process::ExitCode;

fn main() -> ExitCode {
    let mut input = std::io::stdin().lock();
    let mut output = std::io::stdout().lock();
    let library = format!("{}pdfium{}", std::env::consts::DLL_PREFIX, std::env::consts::DLL_SUFFIX);
    let mut pdf = sift_convert::PdfLibrary::beside(std::env::current_exe(), std::env::args_os().nth(1), &library);
    match sift_convert::serve_with(&mut input, &mut output, &mut pdf) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            let written = writeln!(std::io::stderr(), "sift-convert: {error}");
            drop(written);
            ExitCode::FAILURE
        }
    }
}
