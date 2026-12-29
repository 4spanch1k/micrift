use micrift::{Engine, Mode, Params};
use std::error::Error;

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (mode, params) = parse_mode(&args)?;
    let mut engine = Engine::new(params);
    println!("Press Ctrl+C to stop. Counters reset after reconnect.");
    engine.start(mode, None);
    engine.wait();
    Ok(())
}

fn parse_mode(args: &[String]) -> Result<(Mode, Params), Box<dyn Error>> {
    let denoise = args.last().is_some_and(|arg| arg == "--denoise");
    let args = if denoise {
        &args[..args.len() - 1]
    } else {
        args
    };
    // The command-line voice mode keeps its fixed experimental shift.
    let voice = |window| {
        (
            Mode::Voice,
            Params {
                window,
                denoise,
                ..Params::default()
            },
        )
    };
    let plain = |mode| (mode, Params::default());
    match args {
        [] if !denoise => Ok(plain(Mode::Bypass)),
        [mode] if mode == "bypass" && !denoise => Ok(plain(Mode::Bypass)),
        [mode] if mode == "gain" && !denoise => Ok(plain(Mode::Gain)),
        [mode] if mode == "voice" => Ok(voice((0, 0))),
        [mode, preset] if mode == "voice" => {
            let config = match preset.as_str() {
                "performance" => (2880, 720),
                "balanced" => (4096, 1024),
                "quality" => (5760, 1440),
                _ => return Err("Unknown voice preset".into()),
            };
            Ok(voice(config))
        }
        [mode, window, interval] if mode == "voice" => {
            let window: usize = window.parse()?;
            let interval: usize = interval.parse()?;
            if !(256..=8192).contains(&window) || interval < 64 || interval > window / 2 {
                return Err("Window must be 256–8192 frames; interval must be 64–window/2 frames".into());
            }
            Ok(voice((window, interval)))
        }
        _ => Err("Usage: micrift [bypass|gain|voice [performance|balanced|quality|window interval] [--denoise]]".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn voice_configuration_rejects_invalid_values() {
        let args =
            |window: &str, interval: &str| vec!["voice".into(), window.into(), interval.into()];
        assert!(parse_mode(&args("1920", "480")).is_ok());
        assert!(parse_mode(&args("0", "0")).is_err());
        assert!(parse_mode(&args("1920", "1920")).is_err());
        assert!(parse_mode(&args("abc", "480")).is_err());
        let (mode, params) =
            parse_mode(&["voice".into(), "balanced".into(), "--denoise".into()]).unwrap();
        assert_eq!(mode, Mode::Voice);
        assert_eq!(params.window, (4096, 1024));
        assert!(params.denoise);
    }
}
