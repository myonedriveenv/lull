pub struct Config {
    pub media_pause_timeout_ms: u32,
    pub suspend_timeout_ms: u32,
    pub pause_only: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            media_pause_timeout_ms: 600_000, // 10 minutes
            suspend_timeout_ms: 60_000,      // 1 minute
            pause_only: false,
        }
    }
}

impl Config {
    pub fn parse_args() -> crate::Result<Option<Config>> {
        let mut config = Config::default();
        let args: Vec<String> = std::env::args().collect();
        let mut i = 1;
        while i < args.len() {
            match args[i].as_str() {
                "--media-timeout" | "-m" => {
                    config.media_pause_timeout_ms =
                        parse_minutes(&args, &mut i, "--media-timeout")?;
                }
                "--suspend-timeout" | "-s" => {
                    config.suspend_timeout_ms = parse_minutes(&args, &mut i, "--suspend-timeout")?;
                }
                "--pause-only" | "-p" => {
                    config.pause_only = true;
                }
                "--help" | "-h" => {
                    println!(
                        "Usage: lull [OPTIONS]\n\n\
                        Options:\n\
                        \t-m, --media-timeout <MINUTES>    Idle time before pausing media (default: 10)\n\
                        \t-s, --suspend-timeout <MINUTES>  Time after pause before suspend (default: 1)\n\
                        \t-p, --pause-only                 Only pause media, don't suspend\n\
                        \t-h, --help                       Show this help"
                    );
                    return Ok(None);
                }
                other => {
                    return Err(format!(
                        "Unknown argument: {other}. Try 'lull --help' for usage information."
                    )
                    .into());
                }
            }
            i += 1;
        }
        Ok(Some(config))
    }
}

fn parse_minutes(args: &[String], i: &mut usize, name: &str) -> crate::Result<u32> {
    *i += 1;
    let mins: u32 = args
        .get(*i)
        .ok_or(format!("{name} requires a value"))?
        .parse()
        .map_err(|_| format!("{name} requires a number (minutes)"))?;
    mins.checked_mul(60_000)
        .ok_or_else(|| format!("{name} value too large").into())
}
