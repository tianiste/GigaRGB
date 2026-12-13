//! gigargb: tiny debugging CLI over gigargb-core.

use std::process::ExitCode;

use gigargb_core::board::{self, ZONES};
use gigargb_core::protocol::{self, EffectType, Rgb, SPEED_MAX, SPEED_MIN};
use gigargb_core::{DeviceService, Zone, ZoneSetting};

const USAGE: &str = "\
usage:
  gigargb list
  gigargb set [--effect static|breathing|cycle|wave] [--color RRGGBB]
              [--zone strip|fans|all] [--brightness 0-100] [--speed 1-10] [--dry-run]
  gigargb off [--zone strip|fans|all] [--dry-run]

  --color is required for static and breathing. --speed: 1 slowest, 10 fastest (default 5).";

struct Opts {
    effect: EffectType,
    color: Option<Rgb>,
    zones: Vec<Zone>,
    brightness: u8,
    speed: u8,
    dry_run: bool,
}

fn parse_opts(args: &[String]) -> Result<Opts, String> {
    let mut o = Opts {
        effect: EffectType::Static,
        color: None,
        zones: ZONES.to_vec(),
        brightness: 255,
        speed: 5,
        dry_run: false,
    };
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut val = |name: &str| it.next().cloned().ok_or(format!("{name} needs a value"));
        match a.as_str() {
            "--effect" | "-e" => {
                let v = val("--effect")?;
                o.effect = EffectType::from_id(&v)
                    .filter(|e| *e != EffectType::Off)
                    .ok_or(format!("unknown effect '{v}', expected static, breathing, cycle or wave"))?;
            }
            "--color" | "-c" => {
                let v = val("--color")?;
                o.color = Some(Rgb::from_hex(&v).ok_or(format!("bad color '{v}', expected RRGGBB"))?);
            }
            "--zone" | "-z" => {
                let v = val("--zone")?;
                o.zones = if v.eq_ignore_ascii_case("all") {
                    ZONES.to_vec()
                } else {
                    let ids: Vec<&str> = ZONES.iter().map(|z| z.id).collect();
                    vec![*board::zone_by_id(&v).ok_or(format!("unknown zone '{v}', expected one of: {}, all", ids.join(", ")))?]
                };
            }
            "--brightness" | "-b" => {
                let v = val("--brightness")?;
                let pct: u32 = v.parse().ok().filter(|p| *p <= 100).ok_or(format!("bad brightness '{v}', expected 0-100"))?;
                o.brightness = ((pct * 255 + 50) / 100) as u8;
            }
            "--speed" | "-s" => {
                let v = val("--speed")?;
                o.speed = v
                    .parse()
                    .ok()
                    .filter(|s| (SPEED_MIN..=SPEED_MAX).contains(s))
                    .ok_or(format!("bad speed '{v}', expected {SPEED_MIN}-{SPEED_MAX}"))?;
            }
            "--dry-run" | "-n" => o.dry_run = true,
            other => return Err(format!("unknown option '{other}'")),
        }
    }
    Ok(o)
}

fn hex(p: &[u8]) -> String {
    let last = p.iter().rposition(|&b| b != 0).map_or(4, |i| (i + 1).max(4));
    let s: Vec<String> = p[..last].iter().map(|b| format!("{b:02X}")).collect();
    format!("{} …", s.join(" "))
}

fn write(settings: Vec<(Zone, ZoneSetting)>, dry_run: bool) -> Result<(), String> {
    if dry_run {
        println!("dry run, would send:");
        for (z, s) in &settings {
            println!("  {:<6} {}", z.id, hex(&protocol::effect_packet(z.index, s.effect, s.color, s.brightness, s.speed)));
        }
        println!("  apply  {}", hex(&protocol::apply_all()));
        return Ok(());
    }
    let svc = DeviceService::start();
    svc.call(move |c| c.apply(&settings)).map_err(|e| e.to_string())
}

fn list() -> Result<(), String> {
    let svc = DeviceService::start();
    let (info, path) = svc.call(|c| Ok((c.info().clone(), c.path().to_owned()))).map_err(|e| e.to_string())?;
    println!("controller: {} (firmware {})", info.name, info.firmware_string());
    println!("path:       {path}");
    if info.device_num != board::EXPECTED_DEVICE_NUM {
        println!("warning:    device_num {} (expected {} for B450 GAMING X)", info.device_num, board::EXPECTED_DEVICE_NUM);
    }
    println!("zones:");
    for z in ZONES {
        println!("  {:<6} zone {}  {}", z.id, z.index, z.name);
    }
    Ok(())
}

fn set(o: Opts) -> Result<(), String> {
    let color = match (o.effect.uses_color(), o.color) {
        (true, Some(c)) => c,
        (true, None) => return Err(format!("{} needs --color RRGGBB", o.effect.id())),
        (false, Some(_)) => return Err(format!("{} ignores --color; leave it out", o.effect.id())),
        (false, None) => Rgb::BLACK,
    };
    let s = ZoneSetting { effect: o.effect, color, brightness: o.brightness, speed: o.speed };
    write(o.zones.iter().map(|z| (*z, s)).collect(), o.dry_run)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("list") => list(),
        Some("set") => parse_opts(&args[1..]).and_then(set),
        Some("off") => parse_opts(&args[1..]).and_then(|o| {
            if o.color.is_some() {
                return Err("off takes no --color".into());
            }
            write(o.zones.iter().map(|z| (*z, ZoneSetting::OFF)).collect(), o.dry_run)
        }),
        Some("-h" | "--help" | "help") | None => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        Some(other) => Err(format!("unknown command '{other}'\n{USAGE}")),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}
