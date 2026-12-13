//! gigargb: tiny debugging CLI over gigargb-core.

use std::process::ExitCode;

use gigargb_core::board::{self, ZONES};
use gigargb_core::protocol::{self, EffectType, Rgb, SPEED_MAX, SPEED_MIN};
use gigargb_core::{Controller, DeviceService, Keyboard, Zone, ZoneSetting};

const USAGE: &str = "\
usage:
  gigargb list
  gigargb set [--effect static|breathing|cycle|wave] [--color RRGGBB]
              [--zone strip|fans|all] [--brightness 0-100] [--speed 1-10] [--dry-run]
  gigargb off [--zone strip|fans|all] [--dry-run]
  gigargb leds --count N (--blocks K | --range A-B --color RRGGBB) [--dry-run]
              per-LED colors on D_LED1 (for mapping segments). --blocks paints
              blocks of K LEDs in a fixed palette; --range lights LEDs A..=B only.

  keyboard (Razer Huntsman V2 Tenkeyless):
  gigargb kb info
  gigargb kb set [--effect static|breathing|cycle|wave] [--color RRGGBB] [--brightness 0-100] [--dry-run]
  gigargb kb off [--dry-run]

  mouse (Logitech G502 LIGHTSPEED, through its receiver; no wave, shows spectrum):
  gigargb mouse info
  gigargb mouse set [--effect static|breathing|cycle] [--color RRGGBB] [--brightness 0-100] [--speed 1-10] [--dry-run]
  gigargb mouse off [--dry-run]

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
    format!("{} â€¦", s.join(" "))
}

fn write(settings: Vec<(Zone, ZoneSetting)>, dry_run: bool) -> Result<(), String> {
    if dry_run {
        println!("dry run, would send:");
        println!("  mask   {}  (built-in effects on, then 50 ms)", hex(&protocol::effect_disable_packet(0)));
        for (z, s) in &settings {
            println!("  {:<6} {}", z.id, hex(&protocol::effect_packet(z.index, s.effect, s.color, s.brightness, s.speed)));
        }
        println!("  apply  {}", hex(&protocol::apply_all()));
        return Ok(());
    }
    let svc = DeviceService::<Controller>::start("mb");
    svc.call(move |c| c.apply(&settings)).map_err(|e| e.to_string())
}

fn list() -> Result<(), String> {
    let svc = DeviceService::<Controller>::start("mb");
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

const PALETTE: [(&str, Rgb); 8] = [
    ("red", Rgb::new(255, 0, 0)),
    ("green", Rgb::new(0, 255, 0)),
    ("blue", Rgb::new(0, 0, 255)),
    ("yellow", Rgb::new(255, 200, 0)),
    ("cyan", Rgb::new(0, 255, 255)),
    ("magenta", Rgb::new(255, 0, 255)),
    ("white", Rgb::new(255, 255, 255)),
    ("orange", Rgb::new(255, 80, 0)),
];

fn leds(args: &[String]) -> Result<(), String> {
    let (mut count, mut blocks, mut range, mut color, mut dry_run) = (None, None, None, None, false);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut val = |name: &str| it.next().cloned().ok_or(format!("{name} needs a value"));
        match a.as_str() {
            "--count" => count = Some(val("--count")?.parse::<u16>().ok().filter(|n| (1..=1024).contains(n)).ok_or("bad --count, expected 1-1024")?),
            "--blocks" => blocks = Some(val("--blocks")?.parse::<u16>().ok().filter(|n| *n >= 1).ok_or("bad --blocks")?),
            "--range" => {
                let v = val("--range")?;
                let (a, b) = v.split_once('-').ok_or("bad --range, expected A-B")?;
                let (a, b): (u16, u16) = (a.parse().map_err(|_| "bad --range")?, b.parse().map_err(|_| "bad --range")?);
                if a > b {
                    return Err("bad --range, A must be <= B".into());
                }
                range = Some((a, b));
            }
            "--color" => color = Some(Rgb::from_hex(&val("--color")?).ok_or("bad --color")?),
            "--dry-run" | "-n" => dry_run = true,
            other => return Err(format!("unknown option '{other}'")),
        }
    }
    let count = count.ok_or("leds needs --count N")?;
    let colors: Vec<Rgb> = match (blocks, range) {
        (Some(k), None) => {
            println!("legend:");
            for start in (0..count).step_by(k as usize) {
                let (name, _) = PALETTE[(start / k) as usize % PALETTE.len()];
                println!("  LEDs {:>3}-{:<3} {name}", start, (start + k - 1).min(count - 1));
            }
            (0..count).map(|i| PALETTE[(i / k) as usize % PALETTE.len()].1).collect()
        }
        (None, Some((a, b))) => {
            let c = color.ok_or("--range needs --color")?;
            (0..count).map(|i| if (a..=b).contains(&i) { c } else { Rgb::BLACK }).collect()
        }
        _ => return Err("give exactly one of --blocks or --range".into()),
    };
    if dry_run {
        // Calibration as read from the user's controller (GRB); real runs use the live value.
        println!("dry run, would send (fresh connection):");
        for p in Controller::dled1_packets_preview([2, 0, 1, 0], &colors) {
            println!("  {}", hex(&p));
        }
        return Ok(());
    }
    let svc = DeviceService::<Controller>::start("mb");
    svc.call(move |c| c.set_dled1_leds(&colors)).map_err(|e| e.to_string())
}

fn hex_all(p: &[u8]) -> String {
    let last = p[..89].iter().rposition(|&b| b != 0).unwrap_or(8).max(8);
    let s: Vec<String> = p[..=last].iter().map(|b| format!("{b:02X}")).collect();
    format!("{} … {:02X} {:02X}", s.join(" "), p[89], p[90])
}

fn kb(args: &[String]) -> Result<(), String> {
    use gigargb_core::razer::{self, Direction, Effect};
    let svc = || DeviceService::<Keyboard>::start("kb");
    match args.first().map(String::as_str) {
        Some("info") => {
            let (fw, path) = svc().call(|k| Ok((k.firmware_string(), k.path().to_owned()))).map_err(|e| e.to_string())?;
            println!("keyboard: Razer Huntsman V2 Tenkeyless (firmware {fw})");
            println!("path:     {path}");
            Ok(())
        }
        Some(cmd @ ("set" | "off")) => {
            let o = parse_opts(&args[1..])?;
            let s = if cmd == "off" {
                ZoneSetting::OFF
            } else {
                let color = match (o.effect.uses_color(), o.color) {
                    (true, Some(c)) => c,
                    (true, None) => return Err(format!("{} needs --color RRGGBB", o.effect.id())),
                    (false, Some(_)) => return Err(format!("{} ignores --color; leave it out", o.effect.id())),
                    (false, None) => Rgb::BLACK,
                };
                ZoneSetting { effect: o.effect, color, brightness: o.brightness, speed: o.speed }
            };
            if o.dry_run {
                let e = match s.effect {
                    EffectType::Off => Effect::Off,
                    EffectType::Static => Effect::Static(s.color),
                    EffectType::Pulse => Effect::Breathing(s.color),
                    EffectType::ColorCycle => Effect::Spectrum,
                    EffectType::Wave => Effect::Wave(Direction::LeftToRight),
                };
                println!("dry run, would send (each answered with a status read):");
                println!("  effect     {}", hex_all(&razer::effect(e)));
                if s.effect != EffectType::Off {
                    println!("  brightness {}", hex_all(&razer::brightness(s.brightness)));
                }
                return Ok(());
            }
            svc().call(move |k| k.apply(&s)).map_err(|e| e.to_string())
        }
        _ => Err("usage: gigargb kb info | set … | off".into()),
    }
}

fn mouse(args: &[String]) -> Result<(), String> {
    use gigargb_core::Mouse;
    use gigargb_core::logitech;
    let svc = || DeviceService::<Mouse>::start("mouse");
    let hex = |p: &[u8]| p.iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(" ");
    match args.first().map(String::as_str) {
        Some("info") => {
            let (fi, zones, path) = svc()
                .call(|m| Ok((m.feature_index(), m.zones().to_vec(), m.path().to_owned())))
                .map_err(|e| e.to_string())?;
            println!("mouse:   Logitech G502 LIGHTSPEED (RGB effects feature at index {fi})");
            println!("path:    {path}");
            for (i, z) in zones.iter().enumerate() {
                let effects: Vec<String> = z.effects.iter().map(|(id, slot)| format!("{slot}={id:04X}")).collect();
                println!("zone {i}:  location {:04X}, effects {}", z.location, effects.join(" "));
            }
            Ok(())
        }
        Some(cmd @ ("set" | "off")) => {
            let o = parse_opts(&args[1..])?;
            let s = if cmd == "off" {
                ZoneSetting::OFF
            } else {
                let color = match (o.effect.uses_color(), o.color) {
                    (true, Some(c)) => c,
                    (true, None) => return Err(format!("{} needs --color RRGGBB", o.effect.id())),
                    (false, Some(_)) => return Err(format!("{} ignores --color; leave it out", o.effect.id())),
                    (false, None) => Rgb::BLACK,
                };
                ZoneSetting { effect: o.effect, color, brightness: o.brightness, speed: o.speed }
            };
            if o.dry_run {
                // Slots come from the mouse; the dry run assumes the verified
                // G502 list (0 off, 1 static, 2 spectrum, 3 breathing) and index 7.
                let (effect, id) = Mouse::effect_for(&s);
                let slot = match id {
                    logitech::effect_id::OFF => 0,
                    logitech::effect_id::STATIC => 1,
                    logitech::effect_id::SPECTRUM => 2,
                    _ => 3,
                };
                println!("dry run, would send to each zone (each answered by the mouse):");
                for z in 0..2 {
                    println!("  zone {z}  {}", hex(&logitech::set_effect(7, z, slot, effect)));
                }
                return Ok(());
            }
            svc().call(move |m| m.apply(&s)).map_err(|e| e.to_string())
        }
        _ => Err("usage: gigargb mouse info | set … | off".into()),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("list") => list(),
        Some("set") => parse_opts(&args[1..]).and_then(set),
        Some("leds") => leds(&args[1..]),
        Some("kb") => kb(&args[1..]),
        Some("mouse") => mouse(&args[1..]),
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
